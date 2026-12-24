//! The HTTP agent under a client: one request and its answer, as ureq makes
//! them, with the time limits, and TLS with the public roots. Redirects and
//! statuses come back as answers: following and refusing them is the
//! client's.

use std::borrow::Cow;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ureq::http::header;
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig, parse_pem};
use ureq::{Body, RequestBuilder};
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const READ_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest body of a redirect or a refusal read to its end, so that its
/// connection serves the next request.
const MAX_DISCARDED: u64 = 64 * 1024;

/// The connections, kept from one request to the next.
#[derive(Clone)]
pub struct Agent(ureq::Agent);

impl Agent {
    /// An agent that trusts the public roots, and `root_certificate` (PEM)
    /// in addition.
    pub fn new(root_certificate: Option<&Path>) -> Result<Self, String> {
        let roots = match root_certificate {
            Some(path) => with_public_roots(path)?,
            None => RootCerts::WebPki,
        };
        let tls = TlsConfig::builder().root_certs(roots).unversioned_rustls_crypto_provider(Arc::new(crypto_provider())).build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .proxy(None)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(READ_TIMEOUT))
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .build();
        Ok(Self(config.new_agent()))
    }

    /// One request, a GET unless `method` is POST, and its answer or what
    /// the transport reports; `within` limits the whole of it, the reading
    /// of the body included.
    pub fn ask(
        &self,
        method: &str,
        url: &Url,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        within: Option<Duration>,
    ) -> Result<Answer, String> {
        let url = url.as_str();
        let answer = match (method, body) {
            ("POST", body) => prepared(self.0.post(url), headers, within).send(body.unwrap_or_default()),
            (_, Some(body)) => prepared(self.0.get(url), headers, within).force_send_body().send(body),
            (_, None) => prepared(self.0.get(url), headers, within).call(),
        };
        answer.map(Answer).map_err(|error| match error {
            // In the system's own words, without the `io: ` ureq puts before.
            ureq::Error::Io(error) => error.to_string(),
            error => error.to_string(),
        })
    }
}

/// `request` with `headers`, their names written as given, and its limit.
fn prepared<B>(mut request: RequestBuilder<B>, headers: &[(&str, &str)], within: Option<Duration>) -> RequestBuilder<B> {
    for (name, value) in headers {
        request = request.header_raw(name, value.as_bytes());
    }
    match within {
        Some(within) => request.config().timeout_global(Some(within)).build(),
        None => request,
    }
}

/// The answer to one request, its body still to read.
pub struct Answer(ureq::http::Response<Body>);

impl Answer {
    pub fn status(&self) -> u16 {
        self.0.status().as_u16()
    }

    /// Where it redirects to, as its server wrote it.
    pub fn redirect(&self) -> Option<Cow<'_, str>> {
        if !matches!(self.status(), 301 | 302 | 303 | 307 | 308) {
            return None;
        }
        self.0.headers().get(header::LOCATION).map(|location| String::from_utf8_lossy(location.as_bytes()))
    }

    /// The headers that are text, the first of each name.
    pub fn headers(&self) -> Vec<(String, String)> {
        let headers = self.0.headers();
        headers.keys().filter_map(|name| Some((name.to_string(), headers.get(name)?.to_str().ok()?.to_string()))).collect()
    }

    pub fn into_body(self) -> impl Read + Send + 'static {
        self.0.into_body().into_reader()
    }

    /// Reads what is left of a short answer nobody needs.
    pub fn discard(self) {
        let _ = std::io::copy(&mut self.into_body().take(MAX_DISCARDED), &mut std::io::sink());
    }
}

/// The certificates of the file at `path` and the public roots.
fn with_public_roots(path: &Path) -> Result<RootCerts, String> {
    let pem = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut certificates: Vec<_> = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().map(|der| Certificate::from_der(der)).collect();
    for item in parse_pem(&pem) {
        if let PemItem::Certificate(certificate) = item.map_err(|e| e.to_string())? {
            certificates.push(certificate);
        }
    }
    Ok(certificates.into())
}

/// ring with its cipher suites in the order the CPU runs fastest. On 32-bit
/// ARM ring has no hardware AES, and ChaCha20-Poly1305 on NEON costs about
/// a third of AES-GCM on NEON: offered first, servers that follow the
/// client's preference pick it (Akamai's do, CloudFront's keep AES-128).
/// AES-128 comes before AES-256, which takes 14 rounds instead of 10.
/// rustls deprecates ring since 0.23.48 for its lack of post-quantum key
/// exchange alone; another library has to be measured on the TV first.
#[expect(deprecated)]
fn crypto_provider() -> rustls::crypto::CryptoProvider {
    use rustls::CipherSuite::*;
    let mut provider = rustls::crypto::ring::default_provider();
    if cfg!(target_arch = "arm") {
        provider.cipher_suites.sort_by_key(|suite| match suite.suite() {
            TLS13_CHACHA20_POLY1305_SHA256
            | TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256
            | TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256 => 0,
            TLS13_AES_128_GCM_SHA256 | TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 | TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 => 1,
            _ => 2,
        });
    }
    provider
}
