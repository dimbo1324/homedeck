//! A read-only client of the Docker Engine API: `GET` only, over the local socket, the
//! Windows pipe, or HTTP (the Docker socket proxy of the `ops` profile). Nothing shells out.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::layout::Vars;

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_ANSWER: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Endpoint {
    Http(String),
    Unix(PathBuf),
    Pipe(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RawResponse {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
}

impl Endpoint {
    /// In a container only the proxy (`DOCKER_PROXY_URL`) can be reached; on the host,
    /// `DOCKER_HOST`, else the local default.
    pub(crate) fn resolve(vars: &Vars, in_container: bool) -> Option<Self> {
        let var = |name: &str| {
            vars.get(name)
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
        };
        if in_container {
            return var("DOCKER_PROXY_URL")
                .map(|url| Self::Http(url.trim_end_matches('/').to_string()));
        }
        match var("DOCKER_HOST") {
            Some(host) => Self::from_host_variable(host),
            None => Some(Self::local_default()),
        }
    }

    fn from_host_variable(host: &str) -> Option<Self> {
        if let Some(rest) = host.strip_prefix("tcp://") {
            return Some(Self::Http(format!("http://{}", rest.trim_end_matches('/'))));
        }
        if let Some(path) = host.strip_prefix("unix://") {
            return Some(Self::Unix(PathBuf::from(path)));
        }
        host.strip_prefix("npipe://")
            .map(|pipe| Self::Pipe(pipe.replace('/', "\\")))
    }

    #[cfg(windows)]
    fn local_default() -> Self {
        Self::Pipe(r"\\.\pipe\docker_engine".to_string())
    }

    #[cfg(not(windows))]
    fn local_default() -> Self {
        Self::Unix(PathBuf::from("/var/run/docker.sock"))
    }

    pub(crate) async fn get_json(&self, path: &str) -> Result<Value, String> {
        let body = self.get(path).await?;
        serde_json::from_slice(&body).map_err(|_| "Docker's answer is not JSON".to_string())
    }

    async fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let response = tokio::time::timeout(TIMEOUT, self.request(path))
            .await
            .map_err(|_| "Docker did not answer in time".to_string())??;
        if response.status != 200 {
            return Err(format!("Docker answered HTTP {}", response.status));
        }
        Ok(response.body)
    }

    async fn request(&self, path: &str) -> Result<RawResponse, String> {
        match self {
            Self::Http(base) => http_request(base, path).await,
            Self::Unix(socket) => unix_request(socket, path).await,
            Self::Pipe(name) => pipe_request(name, path).await,
        }
    }
}

async fn http_request(base: &str, path: &str) -> Result<RawResponse, String> {
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|_| "cannot build an HTTP client".to_string())?;
    let response = client
        .get(format!("{base}{path}"))
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "Docker did not answer in time".to_string()
            } else {
                "cannot connect to Docker over HTTP".to_string()
            }
        })?;
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|_| "Docker's answer was cut short".to_string())?
        .to_vec();
    Ok(RawResponse { status, body })
}

#[cfg(unix)]
async fn unix_request(socket: &Path, path: &str) -> Result<RawResponse, String> {
    let stream = tokio::net::UnixStream::connect(socket)
        .await
        .map_err(|error| format!("cannot open {}: {}", socket.display(), error.kind()))?;
    exchange(stream, path).await
}

#[cfg(not(unix))]
async fn unix_request(_socket: &Path, _path: &str) -> Result<RawResponse, String> {
    Err("a Unix socket does not exist on this system".to_string())
}

#[cfg(windows)]
async fn pipe_request(name: &str, path: &str) -> Result<RawResponse, String> {
    const ERROR_PIPE_BUSY: i32 = 231;
    const BUSY_RETRIES: u32 = 20;
    let mut attempts = 0;
    let client = loop {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(name) {
            Ok(client) => break client,
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < BUSY_RETRIES =>
            {
                attempts += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(error) => return Err(format!("cannot open {name}: {}", error.kind())),
        }
    };
    exchange(client, path).await
}

#[cfg(not(windows))]
async fn pipe_request(_name: &str, _path: &str) -> Result<RawResponse, String> {
    Err("a Windows pipe does not exist on this system".to_string())
}

/// One HTTP/1.0 request, which Docker answers without chunking and then closes.
pub(crate) async fn exchange<S>(mut stream: S, path: &str) -> Result<RawResponse, String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let request = format!(
        "GET {path} HTTP/1.0\r\nHost: docker\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| format!("cannot write to Docker: {}", error.kind()))?;
    let mut raw = Vec::new();
    (&mut stream)
        .take(MAX_ANSWER)
        .read_to_end(&mut raw)
        .await
        .map_err(|error| format!("cannot read from Docker: {}", error.kind()))?;
    parse_response(&raw)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Status, and the body with chunked encoding undone where the server used it.
pub(crate) fn parse_response(raw: &[u8]) -> Result<RawResponse, String> {
    let split = find(raw, b"\r\n\r\n")
        .ok_or_else(|| "Docker's answer has no end of headers".to_string())?;
    let head = std::str::from_utf8(&raw[..split])
        .map_err(|_| "Docker's answer headers are not text".to_string())?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "Docker's answer has no status".to_string())?;
    let mut chunked = false;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "transfer-encoding" => chunked = value.to_ascii_lowercase().contains("chunked"),
            "content-length" => length = value.trim().parse::<usize>().ok(),
            _ => {}
        }
    }
    let body = &raw[split + 4..];
    let body = if chunked {
        dechunk(body)?
    } else {
        match length {
            Some(length) if length <= body.len() => body[..length].to_vec(),
            _ => body.to_vec(),
        }
    };
    Ok(RawResponse { status, body })
}

fn dechunk(mut rest: &[u8]) -> Result<Vec<u8>, String> {
    let truncated = || "Docker's chunked answer is cut short".to_string();
    let mut out = Vec::new();
    loop {
        let line_end = find(rest, b"\r\n").ok_or_else(truncated)?;
        let size_text = std::str::from_utf8(&rest[..line_end])
            .map_err(|_| "Docker sent a bad chunk size".to_string())?;
        let size_text = size_text.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| "Docker sent a bad chunk size".to_string())?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if rest.len() < size {
            return Err(truncated());
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size..];
        rest = rest.strip_prefix(b"\r\n").unwrap_or(rest);
    }
}

#[cfg(test)]
mod tests;
