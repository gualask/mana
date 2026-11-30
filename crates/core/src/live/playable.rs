//! A stream to play, as a `.stream` file or a channel list describes it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use url::Url;

use crate::language::{Language, Localized, display_in_english};
use crate::log::log;
use crate::net::{self, loggable};
use crate::text;

/// The extension of the files that describe a stream to play.
pub const EXTENSION: &str = "stream";
/// The longest header value sent.
const MAX_HEADER_VALUE: usize = net::MAX_LINE_VALUE;

/// A stream to play, at a URL already known: a `.stream` file's `url = …`,
/// with any number of `header = Name: value` and optional `ca = file.pem`
/// (relative to the file) trusted in addition to the public roots; a
/// channel's URL; or where a source resolved a channel to, with the URLs
/// of its media segments rewritten when the source says how.
#[derive(Clone, Debug, PartialEq)]
pub struct Playable {
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub root_certificate: Option<PathBuf>,
    pub segment_url: Option<SegmentUrl>,
}

/// From the URL of a media segment, as its playlist lists it, to the URL
/// to download it at; None downloads it where it is listed. Asked once per
/// segment, on the download's thread, before its first attempt: the
/// retries go to the same URL. Playlists, keys and initialization sections
/// are downloaded where they are listed.
#[derive(Clone)]
pub struct SegmentUrl(Arc<Rewrite>);

type Rewrite = dyn Fn(&Url) -> Option<Url> + Send + Sync;

impl SegmentUrl {
    pub fn new(rewrite: impl Fn(&Url) -> Option<Url> + Send + Sync + 'static) -> Self {
        Self(Arc::new(rewrite))
    }

    /// Where to download the segment listed at `listed`, if not there.
    pub fn rewrite(&self, listed: &Url) -> Option<Url> {
        (self.0)(listed)
    }
}

impl std::fmt::Debug for SegmentUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("SegmentUrl")
    }
}

/// The same rewrite, not one that gives the same URLs.
impl PartialEq for SegmentUrl {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Playable {
    /// The stream at `url`, requested with `headers`, as a channel list
    /// gives them.
    pub fn direct(url: Url, headers: Vec<(String, String)>) -> Self {
        Self { url, headers: checked(headers), root_certificate: None, segment_url: None }
    }

    pub fn load(path: &Path) -> Result<Self, Error> {
        let file = || path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|e| Error::Read { file: file(), detail: e.to_string() })?;
        let (mut url, mut headers, mut root_certificate) = (None, Vec::new(), None);
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "url" => url = Some(Url::parse(value).map_err(|e| Error::Url { url: value.to_string(), detail: e.to_string() })?),
                "header" => {
                    // Not the value in the message: it may be a token.
                    let (name, header) = value.split_once(':').ok_or_else(|| Error::Header { file: file() })?;
                    headers.push((name.trim().to_string(), header.trim().to_string()));
                }
                "ca" => root_certificate = Some(path.parent().unwrap_or(Path::new(".")).join(value)),
                other => return Err(Error::UnknownKey { file: file(), key: other.to_string() }),
            }
        }
        let url = url.ok_or_else(|| Error::NoUrl { file: file() })?;
        Ok(Self { url, headers: checked(headers), root_certificate, segment_url: None })
    }

    /// For the log: host and path without what may carry a token.
    pub fn describe(&self) -> String {
        loggable(&self.url)
    }
}

/// Why a `.stream` file, or a stream's URL, cannot be used; `file` is the
/// file's path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file cannot be read, as the system says.
    Read { file: String, detail: String },
    /// A `header` line without `Name: value`.
    Header { file: String },
    UnknownKey { file: String, key: String },
    /// No `url`.
    NoUrl { file: String },
    /// A URL that does not parse, as the url crate says.
    Url { url: String, detail: String },
}

impl Localized for Error {
    fn text(&self, language: Language) -> String {
        match self {
            Self::Read { file, detail } => format!("{file}: {detail}"),
            Self::Header { file } => text!(language, "stream-header", file = file),
            Self::UnknownKey { file, key } => text!(language, "stream-unknown-key", file = file, key = key),
            Self::NoUrl { file } => text!(language, "stream-no-url", file = file),
            Self::Url { url, detail } => format!("{url}: {detail}"),
        }
    }
}

display_in_english!(Error);

/// `headers` without those a request cannot carry as they are, each logged
/// with its name and why, never its value, which may be a token.
fn checked(headers: Vec<(String, String)>) -> Vec<(String, String)> {
    headers
        .into_iter()
        .filter(|(name, value)| match header_problem(name, value) {
            Some(problem) => {
                log!("header {name:?} dropped: {problem}");
                false
            }
            None => true,
        })
        .collect()
}

/// Why a header cannot be sent, as ureq, OkHttp and browsers refuse it: a
/// name that is not an RFC 9110 token, a value with other than visible
/// ASCII, spaces and tabs, or one longer than MAX_HEADER_VALUE.
fn header_problem(name: &str, value: &str) -> Option<String> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)) {
        return Some("invalid name".into());
    }
    if !value.bytes().all(|b| b == b'\t' || (0x20..=0x7e).contains(&b)) {
        return Some("value with control or non-ASCII characters".into());
    }
    if value.len() > MAX_HEADER_VALUE {
        return Some(format!("value of {} bytes, over {MAX_HEADER_VALUE}", value.len()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(name: &str, value: &str) -> (String, String) {
        (name.into(), value.into())
    }

    #[test]
    fn headers_a_request_cannot_carry_are_named_with_the_reason() {
        assert_eq!(header_problem("User-Agent", "Mozilla/5.0 (X11; Linux)\tok"), None);
        assert_eq!(header_problem("Bad Name", "x"), Some("invalid name".into()));
        assert_eq!(header_problem("", "x"), Some("invalid name".into()));
        let control = Some("value with control or non-ASCII characters".into());
        assert_eq!(header_problem("Referer", "https://a.invalid/\r\nX-Injected: 1"), control);
        assert_eq!(header_problem("Referer", "caff\u{e8}"), control);
        assert_eq!(header_problem("Cookie", &"a".repeat(MAX_HEADER_VALUE)), None);
        let long = header_problem("Cookie", &"a".repeat(MAX_HEADER_VALUE + 1));
        assert_eq!(long, Some(format!("value of {} bytes, over {MAX_HEADER_VALUE}", MAX_HEADER_VALUE + 1)));
    }

    #[test]
    fn a_channel_list_s_bad_headers_are_left_out() {
        let headers = vec![header("User-Agent", "VLC/3.0"), header("Referer", "a\u{7}b"), header("Origin", "https://b.invalid")];
        let playable = Playable::direct("https://a.invalid/live.m3u8".parse().unwrap(), headers);
        assert_eq!(playable.headers, [header("User-Agent", "VLC/3.0"), header("Origin", "https://b.invalid")]);
    }

    #[test]
    fn a_stream_file_s_bad_headers_are_left_out() {
        let dir = std::env::temp_dir().join(format!("mana-playable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("headers.stream");
        let long = "a".repeat(MAX_HEADER_VALUE + 1);
        let text = format!("url = https://a.invalid/live.m3u8\nheader = User-Agent: VLC/3.0\nheader = Cookie: {long}\nheader = X\u{1}Y: z\n");
        std::fs::write(&path, text).unwrap();
        assert_eq!(Playable::load(&path).unwrap().headers, [header("User-Agent", "VLC/3.0")]);
    }
}
