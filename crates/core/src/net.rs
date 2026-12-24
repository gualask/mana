//! The HTTP base every request goes through: rustls with the public roots,
//! timeouts, User-Agent, gzip answers accepted and unpacked (RaiPlay's
//! 242 KB playlists travel as 7 KB), bodies read whole up to the bound the
//! caller gives or as they arrive, and URLs logged without tokens.
//! Request headers and an extra trusted CA belong to one source: only the
//! client made for that source carries them, and its credentials go only
//! to the origins the source names itself.

mod agent;

use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use url::{Origin, Url};

use crate::language::{Language, Localized, display_in_english};
use crate::text;

/// The longest value sent in one line of a request, a URL or a header
/// value: room for a JWT or a session cookie, well within the 8 KB a
/// server usually takes for a line.
pub const MAX_LINE_VALUE: usize = 4096;
/// The largest text document read: a playlist, an answer a source reads, a
/// channel list or an M3U list it includes. RaiPlay's playlists are 242 KB,
/// a two-hour window of 2 s segments is about 0.6 MB.
pub const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;
/// The most redirects followed for one request.
const MAX_REDIRECTS: usize = 4;
/// Desktop Chrome's: the requests are those of a browser's HLS player,
/// and servers refuse or treat differently clients they do not know. The
/// version is kept recent, as a years-old one stands out too.
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
/// Headers that carry credentials (RFC 9110 §11.6.2, §11.7.2, RFC 6265):
/// sent only to the origins the source names, as browsers keep them to
/// their protection space; the others (User-Agent, Referer, Origin) go
/// with every request, as the channels need them on their CDNs too.
const CREDENTIALS: [&str; 3] = ["Authorization", "Proxy-Authorization", "Cookie"];

/// A failed request; it names the URL as `loggable_path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    kind: Kind,
    /// The URL, as `loggable_path`.
    path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// An answer that was not a success, with its HTTP status.
    Status(u16),
    /// An answer longer than its bound: asking again brings the same.
    Oversized(u64),
    /// An answer with nothing in it.
    Empty,
    /// The transport, or the reading of the body, failed: what it reports,
    /// not translated.
    Transport(String),
}

impl Error {
    /// The HTTP status of an answer that was not a success.
    pub fn status(&self) -> Option<u16> {
        match self.kind {
            Kind::Status(code) => Some(code),
            _ => None,
        }
    }

    /// Whether the server refused the URL (its token expired, as RaiPlay's
    /// after 24 h, or no longer served, as a CDN's 484): only new URLs can
    /// help. Any 4xx, as hls.js retries none, but a 404, which a live
    /// segment not yet at the CDN gives, and 408 and 429, which ask to try
    /// again.
    pub fn is_refused(&self) -> bool {
        matches!(self.status(), Some(400..=499)) && !matches!(self.status(), Some(404 | 408 | 429))
    }

    /// Whether the answer was longer than what it may be.
    pub fn is_oversized(&self) -> bool {
        matches!(self.kind, Kind::Oversized(_))
    }

    /// An answer from `url` with nothing in it.
    pub fn empty(url: &Url) -> Self {
        Self { kind: Kind::Empty, path: loggable_path(url) }
    }

    /// An answer from `url` with the status `code`, for the tests of what
    /// reads answers.
    #[cfg(test)]
    pub(crate) fn with_status(url: &Url, code: u16) -> Self {
        Self { kind: Kind::Status(code), path: loggable_path(url) }
    }
}

/// What a request made with `send` brought back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The URL that served it, after redirects.
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Localized for Error {
    fn text(&self, language: Language) -> String {
        let path = &self.path;
        match &self.kind {
            Kind::Status(code) => text!(language, "net-status", code = code, path = path),
            Kind::Oversized(limit) => text!(language, "net-oversized", path = path, limit = limit),
            Kind::Empty => text!(language, "net-empty", path = path),
            Kind::Transport(detail) => format!("{path}: {detail}"),
        }
    }
}

display_in_english!(Error);

#[derive(Clone)]
pub struct Client {
    agent: agent::Agent,
    headers: Vec<(String, String)>,
    /// Where the CREDENTIALS among the headers go.
    credentials_for: Vec<Origin>,
}

impl Client {
    /// A client trusting the public roots only, without headers of its own.
    pub fn new() -> Result<Self, String> {
        Self::for_source(Vec::new(), &[], None)
    }

    /// A client for one source: its fixed request headers on every request,
    /// those with credentials only to the origins of `named`, the URLs the
    /// source gives itself (not those its playlists or answers lead to),
    /// and `root_certificate` (PEM) trusted in addition to the public roots.
    pub fn for_source(headers: Vec<(String, String)>, named: &[Url], root_certificate: Option<&Path>) -> Result<Self, String> {
        let agent = agent::Agent::new(root_certificate)?;
        Ok(Self { agent, headers, credentials_for: named.iter().map(Url::origin).collect() })
    }

    /// The body, of at most `limit` bytes: past it, the answer is refused
    /// rather than cut, also after decompression. Only the connection and
    /// each read have a time limit: a large segment may take long as a whole.
    pub fn get(&self, url: &Url, limit: u64) -> Result<Vec<u8>, Error> {
        Ok(self.fetch(url, limit, None)?.1)
    }

    /// The URL that served the body, after redirects, and the body, of at
    /// most `limit` bytes. A document's relative URLs resolve against the
    /// former: a CDN may redirect to a path that carries its token
    /// (RaiPlay's on netrw.it).
    pub fn get_with_final_url(&self, url: &Url, limit: u64) -> Result<(Url, Vec<u8>), Error> {
        self.fetch(url, limit, None)
    }

    /// The body, of at most `limit` bytes, given up when the whole request
    /// takes longer than `within`: a host that trickles a small resource
    /// must not hold the caller.
    pub fn get_small(&self, url: &Url, limit: u64, within: Duration) -> Result<Vec<u8>, Error> {
        Ok(self.fetch(url, limit, Some(within))?.1)
    }

    /// The URL that served the answer, after redirects, and its body to
    /// read as it arrives: for a stream that never ends. Only each read
    /// has a time limit.
    pub fn open(&self, url: &Url) -> Result<(Url, Box<dyn Read + Send>), Error> {
        let (served, answer) = self.request("GET", url, &[], None, None)?;
        Ok((served, Box::new(answer.into_body())))
    }

    /// A request as a source file writes it: `method` (GET or POST), its
    /// own `headers` on top of the client's, `body` if any; the answer's
    /// headers and its body, of at most `limit` bytes.
    pub fn send(&self, method: &str, url: &Url, headers: &[(String, String)], body: Option<&[u8]>, limit: u64) -> Result<Answer, Error> {
        let (served, answer) = self.request(method, url, headers, body, None)?;
        Ok(Answer { url: served, headers: answer.headers(), body: read_rest(url, answer.into_body(), limit)? })
    }

    fn fetch(&self, url: &Url, limit: u64, within: Option<Duration>) -> Result<(Url, Vec<u8>), Error> {
        let (served, answer) = self.request("GET", url, &[], None, within)?;
        Ok((served, read_rest(url, answer.into_body(), limit)?))
    }

    /// The URL that served the answer and the answer, after its redirects:
    /// a 307 or 308 asks for the same again, the others for a GET, as
    /// browsers do. Where a redirect leads is not a URL the source names:
    /// no credentials go there.
    fn request(
        &self,
        method: &str,
        url: &Url,
        own: &[(String, String)],
        body: Option<&[u8]>,
        within: Option<Duration>,
    ) -> Result<(Url, agent::Answer), Error> {
        let deadline = within.map(|within| Instant::now() + within);
        let (mut at, mut method, mut body) = (url.clone(), method, body);
        for redirects in 0..=MAX_REDIRECTS {
            let headers = self.headers_for(&at, own, redirects == 0);
            let left = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
            let answer = self.agent.ask(method, &at, &headers, body, left).map_err(|e| transport(url, e))?;
            let status = answer.status();
            if status >= 400 {
                answer.discard();
                return Err(Error { kind: Kind::Status(status), path: loggable_path(url) });
            }
            let Some(location) = answer.redirect() else { return Ok((at, answer)) };
            at = at.join(&location).map_err(|e| transport(url, format!("redirect: {e}")))?;
            if !matches!(status, 307 | 308) {
                (method, body) = ("GET", None);
            }
            answer.discard();
        }
        Err(transport(url, "too many redirects".into()))
    }

    /// The headers of a request to `url`: the client's and, in place of
    /// those of the same name, the request's `own`; with credentials only
    /// when `first`, not after a redirect, and the client's only to the
    /// origins its source names.
    fn headers_for<'a>(&'a self, url: &Url, own: &'a [(String, String)], first: bool) -> Vec<(&'a str, &'a str)> {
        let named = first && self.credentials_for.contains(&url.origin());
        let of_client = self.headers.iter().map(|header| (header, named));
        let of_request = own.iter().map(|header| (header, first));
        let mut headers = vec![("User-Agent", USER_AGENT)];
        for ((name, value), trusted) in of_client.chain(of_request) {
            if trusted || !CREDENTIALS.iter().any(|c| c.eq_ignore_ascii_case(name)) {
                headers.retain(|(other, _)| !other.eq_ignore_ascii_case(name));
                headers.push((name, value));
            }
        }
        headers
    }
}

/// The rest of an answer that `open` gave, of at most `limit` bytes, as
/// `get` reads one: a byte past it tells a longer answer from one that
/// ends there.
pub fn read_rest(url: &Url, body: impl Read, limit: u64) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    body.take(limit.saturating_add(1)).read_to_end(&mut data).map_err(|e| read_error(url, &e))?;
    if data.len() as u64 > limit {
        return Err(Error { kind: Kind::Oversized(limit), path: loggable_path(url) });
    }
    Ok(data)
}

/// Reading the body of an answer from `url` failed.
pub fn read_error(url: &Url, error: &std::io::Error) -> Error {
    transport(url, error.to_string())
}

fn transport(url: &Url, detail: String) -> Error {
    Error { kind: Kind::Transport(detail), path: loggable_path(url) }
}

/// The URL's path for the log, without what may carry a token: the query
/// string, and path segments with `=` in them (Akamai puts
/// `exp=…~hmac=…` in the path, as RaiPlay's playlists do).
pub fn loggable_path(url: &Url) -> String {
    url.path().split('/').map(|segment| if segment.contains('=') { "…" } else { segment }).collect::<Vec<_>>().join("/")
}

/// Host and path for the log, as `loggable_path`.
pub fn loggable(url: &Url) -> String {
    format!("{}{}", url.host_str().unwrap_or(""), loggable_path(url))
}

#[cfg(test)]
mod tests;
