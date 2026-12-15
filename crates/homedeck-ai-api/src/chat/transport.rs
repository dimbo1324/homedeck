//! One HTTP exchange with a provider: timeouts, the host policy, retries, no redirects.
//!
//! Nothing an error says comes from the response: a provider's error payload can quote the
//! request back, and the request holds the user's messages. The body of a refused request is
//! read only to tell which kind of refusal it was, and is dropped.

use std::io::Read;
use std::time::{Duration, Instant};

use homedeck_ai::error::AiError;
use homedeck_ai::profile::{ProfileError, ProviderProfile};
use homedeck_core::CancellationToken;
use ureq::Agent;
use ureq::http::Response;
use ureq::tls::TlsConfig;

use crate::providers::anthropic::platform_roots;

const CONNECT: Duration = Duration::from_secs(15);
const FIRST_BYTE: Duration = Duration::from_secs(120);
const BODY: Duration = Duration::from_secs(900);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
const HINT_BYTES: u64 = 8192;
const SLICE: Duration = Duration::from_millis(50);

pub(crate) type Reply = Response<ureq::Body>;

/// A request the provider did not accept, with a lower-cased scrap of its reason that only
/// the caller's classification reads.
#[derive(Debug)]
pub(crate) struct Rejected {
    pub error: AiError,
    pub status: u16,
    pub hint: String,
}

impl Rejected {
    fn plain(error: AiError) -> Self {
        Self {
            error,
            status: 0,
            hint: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Transport {
    pub provider: String,
    pub model: String,
    pub pauses: Vec<Duration>,
    pub max_retry_after: Duration,
}

impl Transport {
    pub(crate) fn new(provider: &str, model: &str) -> Self {
        Self {
            provider: provider.to_string(),
            model: model.to_string(),
            pauses: vec![Duration::from_secs(1), Duration::from_secs(3)],
            max_retry_after: MAX_RETRY_AFTER,
        }
    }

    pub(crate) fn post_json(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &serde_json::Value,
        cancel: &CancellationToken,
    ) -> Result<Reply, Rejected> {
        self.send(url, headers, Some(body), cancel)
    }

    pub(crate) fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
        cancel: &CancellationToken,
    ) -> Result<Reply, Rejected> {
        self.send(url, headers, None, cancel)
    }

    fn send(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: Option<&serde_json::Value>,
        cancel: &CancellationToken,
    ) -> Result<Reply, Rejected> {
        let agent = agent();
        let mut server_errors = 0usize;
        let mut rate_limited = false;
        loop {
            if cancel.is_cancelled() {
                return Err(Rejected::plain(AiError::Cancelled));
            }
            let outcome = match body {
                Some(body) => {
                    let mut request = agent.post(url);
                    for (name, value) in headers {
                        request = request.header(name, value);
                    }
                    request.send_json(body)
                }
                None => {
                    let mut request = agent.get(url);
                    for (name, value) in headers {
                        request = request.header(name, value);
                    }
                    request.call()
                }
            };
            let response = match outcome {
                Ok(response) => response,
                Err(error) => {
                    let kind = transport_kind(&error);
                    if retryable_transport(&error)
                        && let Some(pause) = self.pauses.get(server_errors)
                    {
                        server_errors += 1;
                        pause_with(*pause, cancel)?;
                        continue;
                    }
                    return Err(Rejected::plain(AiError::Transport {
                        provider: self.provider.clone(),
                        kind,
                    }));
                }
            };
            let status = response.status().as_u16();
            if (200..300).contains(&status) {
                return Ok(response);
            }
            let retry_after = retry_after(&response);
            let hint = read_hint(response);
            if status == 429 {
                let wait = retry_after.unwrap_or(Duration::from_secs(5));
                if !rate_limited && wait <= self.max_retry_after {
                    rate_limited = true;
                    pause_with(wait, cancel)?;
                    continue;
                }
                return Err(Rejected {
                    error: AiError::RateLimited {
                        provider: self.provider.clone(),
                        retry_after_secs: wait.as_secs().max(1),
                    },
                    status,
                    hint,
                });
            }
            if matches!(status, 500 | 502 | 503 | 504)
                && let Some(pause) = self.pauses.get(server_errors)
            {
                server_errors += 1;
                pause_with(*pause, cancel)?;
                continue;
            }
            return Err(Rejected {
                error: self.status_error(status, &hint),
                status,
                hint,
            });
        }
    }

    fn status_error(&self, status: u16, hint: &str) -> AiError {
        let provider = self.provider.clone();
        match status {
            404 => AiError::ModelNotFound {
                provider,
                model: self.model.clone(),
            },
            400 if hint.contains("context") && hint.contains("long")
                || hint.contains("context_length")
                || hint.contains("maximum context") =>
            {
                AiError::ContextTooLong { provider }
            }
            _ => AiError::Status { provider, status },
        }
    }
}

fn agent() -> Agent {
    let config = Agent::config_builder()
        .tls_config(TlsConfig::builder().root_certs(platform_roots()).build())
        .timeout_connect(Some(CONNECT))
        .timeout_recv_response(Some(FIRST_BYTE))
        .timeout_recv_body(Some(BODY))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .build();
    Agent::new_with_config(config)
}

fn pause_with(total: Duration, cancel: &CancellationToken) -> Result<(), Rejected> {
    let until = Instant::now() + total;
    while Instant::now() < until {
        if cancel.is_cancelled() {
            return Err(Rejected::plain(AiError::Cancelled));
        }
        std::thread::sleep(SLICE.min(until.saturating_duration_since(Instant::now())));
    }
    Ok(())
}

fn retry_after(response: &Reply) -> Option<Duration> {
    let seconds = response
        .headers()
        .get("retry-after")?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(Duration::from_secs(seconds))
}

fn read_hint(response: Reply) -> String {
    let mut text = String::new();
    let _ = response
        .into_body()
        .into_reader()
        .take(HINT_BYTES)
        .read_to_string(&mut text);
    text.to_lowercase()
}

fn retryable_transport(error: &ureq::Error) -> bool {
    matches!(error, ureq::Error::ConnectionFailed | ureq::Error::Io(_))
}

fn transport_kind(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => "timed out".to_string(),
        ureq::Error::ConnectionFailed => "could not connect".to_string(),
        ureq::Error::HostNotFound => "host not found".to_string(),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "TLS failure".to_string(),
        _ => "transport error".to_string(),
    }
}

/// The address of a profile, or why it may not be used. Plain `http` is for this computer only.
pub(crate) fn checked_base(profile: &ProviderProfile) -> Result<String, AiError> {
    profile.validate().map_err(|error| AiError::BadEndpoint {
        reason: match error {
            ProfileError::BadId => "the profile id is not valid".to_string(),
            ProfileError::BadUrl => "the address is not an http(s) URL".to_string(),
            ProfileError::InsecureRemote => {
                "http is allowed only for a server on this computer".to_string()
            }
        },
    })?;
    Ok(profile.base_url.trim_end_matches('/').to_string())
}
