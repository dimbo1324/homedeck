use std::io::Read;
use std::time::Duration;

use ureq::tls::{Certificate, RootCerts, TlsConfig};

use crate::UpdateError;
use crate::allowlist::ensure_allowed;

pub(crate) const USER_AGENT: &str = "homedeck-transcribe-updates";
const MAX_REDIRECT_HOPS: usize = 10;
const MAX_TEXT_BYTES: u64 = 16 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const TEXT_TIMEOUT: Duration = Duration::from_secs(60);
const DOWNLOAD_BODY_TIMEOUT: Duration = Duration::from_secs(6 * 60 * 60);

/// One opened response body: `200` (the whole file) or `206` (from the requested offset).
pub(crate) struct Download {
    pub status: u16,
    /// The length of this body, when the server said.
    pub content_length: Option<u64>,
    /// Where a `206` body starts, from `Content-Range`.
    pub range_start: Option<u64>,
    pub reader: Box<dyn Read + Send>,
}

/// The network, as far as this crate uses it. Callers go through [`get_text`] and
/// [`open_download`], which refuse a URL off the allowlist before the implementation sees
/// it; the real implementation checks again on every redirect hop.
pub(crate) trait Fetcher: Send + Sync {
    fn get_text(&self, url: &str) -> Result<String, UpdateError>;

    /// `range_from` above zero asks for the bytes from that offset on.
    fn open_download(&self, url: &str, range_from: u64) -> Result<Download, UpdateError>;
}

/// Attempts at a metadata request before its failure is reported. Hugging Face drops
/// connections now and then ("connection reset"); a pause and another try is what gets
/// through, as the standalone tool's notes found with `curl --retry`.
const TEXT_ATTEMPTS: u32 = 4;

pub(crate) fn get_text(fetcher: &dyn Fetcher, url: &str) -> Result<String, UpdateError> {
    ensure_allowed(url)?;
    let mut attempt = 1;
    loop {
        match fetcher.get_text(url) {
            Err(error) if is_transient(&error) && attempt < TEXT_ATTEMPTS => {
                std::thread::sleep(backoff(attempt));
                attempt += 1;
            }
            outcome => return outcome,
        }
    }
}

/// A failure worth another try: the connection dropped or timed out, or the server said
/// it is busy (429) or failing (5xx). A refusal, a missing file or a bad answer is not.
pub(crate) fn is_transient(error: &UpdateError) -> bool {
    match error {
        UpdateError::Network { .. } => true,
        UpdateError::HttpStatus { status, .. } => *status == 429 || *status >= 500,
        _ => false,
    }
}

/// 1 s, 2 s, 4 s, … capped at 30 s; a millisecond each under test.
pub(crate) fn backoff(attempt: u32) -> std::time::Duration {
    let unit = if cfg!(test) {
        std::time::Duration::from_millis(1)
    } else {
        std::time::Duration::from_secs(1)
    };
    (unit * 2u32.saturating_pow(attempt.saturating_sub(1))).min(unit * 30)
}

pub(crate) fn open_download(
    fetcher: &dyn Fetcher,
    url: &str,
    range_from: u64,
) -> Result<Download, UpdateError> {
    ensure_allowed(url)?;
    fetcher.open_download(url, range_from)
}

pub(crate) enum Hop {
    Done(Download),
    Redirect(String),
}

/// Follows redirects by hand so that every hop passes the allowlist.
pub(crate) fn follow_redirects(
    start: &str,
    mut hop: impl FnMut(&str) -> Result<Hop, UpdateError>,
) -> Result<Download, UpdateError> {
    let mut current = start.to_string();
    for _ in 0..=MAX_REDIRECT_HOPS {
        ensure_allowed(&current)?;
        match hop(&current)? {
            Hop::Done(download) => return Ok(download),
            Hop::Redirect(location) => current = resolve_location(&current, &location),
        }
    }
    Err(UpdateError::Network {
        url: start.to_string(),
        reason: format!("more than {MAX_REDIRECT_HOPS} redirects"),
    })
}

/// A `Location` against the URL that returned it: absolute, scheme-relative,
/// absolute-path or relative-path.
pub(crate) fn resolve_location(base: &str, location: &str) -> String {
    let location = location.trim();
    if location.contains("://") {
        return location.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    if let Some(network_path) = location.strip_prefix("//") {
        return format!("{scheme}://{network_path}");
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => rest.split_at(index),
        None => (rest, "/"),
    };
    if location.starts_with('/') {
        return format!("{scheme}://{authority}{location}");
    }
    let path = path.split(['?', '#']).next().unwrap_or("/");
    let directory = &path[..path.rfind('/').map_or(0, |index| index + 1)];
    format!("{scheme}://{authority}{directory}{location}")
}

/// The operating system's root certificates, as `ureq` wants them (see the root manifest
/// for why not `platform-verifier`). An unreadable store yields an empty list and the
/// handshake then fails with an ordinary transport error.
fn platform_roots() -> RootCerts {
    let loaded = rustls_native_certs::load_native_certs();
    let certs: Vec<Certificate<'static>> = loaded
        .certs
        .iter()
        .map(|der| Certificate::from_der(der.as_ref()).to_owned())
        .collect();
    RootCerts::new_with_certs(&certs)
}

pub(crate) struct UreqFetcher {
    agent: ureq::Agent,
}

#[derive(Clone, Copy)]
enum Purpose {
    Text,
    Download,
}

impl UreqFetcher {
    pub(crate) fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent(USER_AGENT)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(RESPONSE_TIMEOUT))
            .tls_config(TlsConfig::builder().root_certs(platform_roots()).build())
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    fn open(&self, url: &str, range_from: u64, purpose: Purpose) -> Result<Download, UpdateError> {
        follow_redirects(url, |current| self.hop(current, range_from, purpose))
    }

    fn hop(&self, url: &str, range_from: u64, purpose: Purpose) -> Result<Hop, UpdateError> {
        let accept = if url.starts_with("https://api.github.com/") {
            "application/vnd.github+json"
        } else {
            "*/*"
        };
        let mut request = self
            .agent
            .get(url)
            .header("User-Agent", USER_AGENT)
            .header("Accept", accept)
            .header("Accept-Encoding", "identity");
        if range_from > 0 {
            request = request.header("Range", format!("bytes={range_from}-"));
        }
        let request = match purpose {
            Purpose::Text => request.config().timeout_global(Some(TEXT_TIMEOUT)).build(),
            Purpose::Download => request
                .config()
                .timeout_recv_body(Some(DOWNLOAD_BODY_TIMEOUT))
                .build(),
        };
        let response = request.call().map_err(|error| UpdateError::Network {
            url: url.to_string(),
            reason: error.to_string(),
        })?;

        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        match status {
            301 | 302 | 303 | 307 | 308 => {
                header("Location")
                    .map(Hop::Redirect)
                    .ok_or_else(|| UpdateError::Network {
                        url: url.to_string(),
                        reason: format!("redirect {status} without a Location"),
                    })
            }
            200 | 206 => {
                let content_length = header("Content-Length").and_then(|v| v.trim().parse().ok());
                let range_start = header("Content-Range").and_then(|v| parse_range_start(&v));
                Ok(Hop::Done(Download {
                    status,
                    content_length,
                    range_start,
                    reader: Box::new(response.into_body().into_reader()),
                }))
            }
            _ => Err(UpdateError::HttpStatus {
                url: url.to_string(),
                status,
            }),
        }
    }
}

fn parse_range_start(value: &str) -> Option<u64> {
    let span = value.trim().strip_prefix("bytes ")?;
    span.split(['-', '/']).next()?.trim().parse().ok()
}

impl Fetcher for UreqFetcher {
    fn get_text(&self, url: &str) -> Result<String, UpdateError> {
        let download = self.open(url, 0, Purpose::Text)?;
        let mut bytes = Vec::new();
        download
            .reader
            .take(MAX_TEXT_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| UpdateError::Network {
                url: url.to_string(),
                reason: error.to_string(),
            })?;
        if bytes.len() as u64 > MAX_TEXT_BYTES {
            return Err(UpdateError::BadMetadata {
                source_name: url.to_string(),
                reason: format!("answer is larger than {MAX_TEXT_BYTES} bytes"),
            });
        }
        String::from_utf8(bytes).map_err(|_| UpdateError::BadMetadata {
            source_name: url.to_string(),
            reason: "answer is not UTF-8 text".to_string(),
        })
    }

    fn open_download(&self, url: &str, range_from: u64) -> Result<Download, UpdateError> {
        self.open(url, range_from, Purpose::Download)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done() -> Hop {
        Hop::Done(Download {
            status: 200,
            content_length: Some(0),
            range_start: None,
            reader: Box::new(std::io::empty()),
        })
    }

    #[test]
    fn locations_resolve_against_the_url_that_returned_them() {
        let base = "https://github.com/a/b/releases/download/v1/x.zip?z=1";
        assert_eq!(
            resolve_location(base, "https://objects.githubusercontent.com/p"),
            "https://objects.githubusercontent.com/p"
        );
        assert_eq!(
            resolve_location(base, "//cdn.huggingface.co/p?q=1"),
            "https://cdn.huggingface.co/p?q=1"
        );
        assert_eq!(
            resolve_location(base, "/other/path"),
            "https://github.com/other/path"
        );
        assert_eq!(
            resolve_location(base, "y.zip"),
            "https://github.com/a/b/releases/download/v1/y.zip"
        );
        assert_eq!(
            resolve_location("https://huggingface.co", "x"),
            "https://huggingface.co/x"
        );
    }

    #[test]
    fn a_redirect_to_an_allowed_host_is_followed() {
        let mut seen = Vec::new();
        let result = follow_redirects("https://github.com/a/b/x.zip", |url| {
            seen.push(url.to_string());
            if url.starts_with("https://github.com/") {
                Ok(Hop::Redirect(
                    "https://release-assets.githubusercontent.com/x".to_string(),
                ))
            } else {
                Ok(done())
            }
        });
        assert!(result.is_ok());
        assert_eq!(seen.len(), 2);
    }

    #[test]
    fn a_redirect_to_a_disallowed_host_is_refused_before_it_is_requested() {
        let mut seen = Vec::new();
        for target in [
            "https://evil.example/x",
            "http://huggingface.co/x",
            "https://huggingface.co.evil.com/x",
            "https://huggingface.co@evil.com/x",
        ] {
            seen.clear();
            let result = follow_redirects("https://huggingface.co/a/resolve/x/f", |url| {
                seen.push(url.to_string());
                Ok(Hop::Redirect(target.to_string()))
            });
            assert!(
                matches!(result, Err(UpdateError::HostNotAllowed { .. })),
                "{target}"
            );
            assert_eq!(
                seen,
                vec!["https://huggingface.co/a/resolve/x/f"],
                "{target}"
            );
        }
    }

    #[test]
    fn a_relative_redirect_stays_on_the_same_allowed_host() {
        let mut seen = Vec::new();
        let result = follow_redirects("https://huggingface.co/a/b", |url| {
            seen.push(url.to_string());
            if seen.len() == 1 {
                Ok(Hop::Redirect("/c/d".to_string()))
            } else {
                Ok(done())
            }
        });
        assert!(result.is_ok());
        assert_eq!(seen[1], "https://huggingface.co/c/d");
    }

    #[test]
    fn an_endless_chain_stops_after_ten_hops() {
        let mut requests = 0;
        let result = follow_redirects("https://github.com/a", |_| {
            requests += 1;
            Ok(Hop::Redirect("/again".to_string()))
        });
        assert!(matches!(result, Err(UpdateError::Network { .. })));
        assert_eq!(requests, MAX_REDIRECT_HOPS + 1);
    }

    #[test]
    fn content_range_start_is_read() {
        assert_eq!(parse_range_start("bytes 100-199/1000"), Some(100));
        assert_eq!(parse_range_start("bytes 0-9/*"), Some(0));
        assert_eq!(parse_range_start("bytes */1000"), None);
        assert_eq!(parse_range_start("items 1-2/3"), None);
    }
}
