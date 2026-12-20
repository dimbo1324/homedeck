use std::time::Duration;

use reqwest::Method;
use reqwest::header::AUTHORIZATION;
use serde::de::DeserializeOwned;
use serde_json::Value;
use server_common::api::{ApiError, HEADER_ACTOR, HEADER_CHANNEL};

use crate::error::CliError;

pub(crate) const SHORT: Duration = Duration::from_secs(30);
pub(crate) const LONG: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy)]
pub(crate) enum Target {
    Api,
    Agent,
}

pub(crate) struct Client {
    http: reqwest::Client,
    api: String,
    agent: String,
    token: String,
}

impl Client {
    pub(crate) fn new(api: String, agent: String, token: String) -> Result<Self, CliError> {
        let http = reqwest::Client::builder()
            .build()
            .map_err(CliError::other)?;
        Ok(Self {
            http,
            api,
            agent,
            token,
        })
    }

    pub(crate) async fn call(
        &self,
        target: Target,
        method: Method,
        segments: &[&str],
        query: &[(&str, String)],
        body: Option<Value>,
        timeout: Duration,
    ) -> Result<Value, CliError> {
        let (base, name) = match target {
            Target::Api => (&self.api, "the control API"),
            Target::Agent => (&self.agent, "the agent"),
        };
        let mut url = reqwest::Url::parse(base)
            .map_err(|_| CliError::usage(format!("{name}'s address is not a valid URL")))?;
        {
            let mut path = url
                .path_segments_mut()
                .map_err(|()| CliError::usage(format!("{name}'s address cannot carry a path")))?;
            path.pop_if_empty().extend(segments);
        }
        let mut request = self
            .http
            .request(method, url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .header(HEADER_ACTOR, "cli")
            .header(HEADER_CHANNEL, "cli")
            .timeout(timeout);
        if !query.is_empty() {
            request = request.query(query);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|error| CliError::Transport {
            target: name.to_string(),
            reason: if error.is_timeout() {
                "the request timed out".to_string()
            } else if error.is_connect() {
                "the connection was refused or failed".to_string()
            } else {
                "the request failed".to_string()
            },
        })?;
        let status = response.status();
        let text = response.text().await.map_err(CliError::other)?;
        if status.is_success() {
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            return serde_json::from_str(&text)
                .map_err(|_| CliError::other("the answer is not valid JSON"));
        }
        let (code, message) = match serde_json::from_str::<ApiError>(&text) {
            Ok(error) => (error.code, error.message),
            Err(_) => (
                format!("http_{}", status.as_u16()),
                "the server refused the request".to_string(),
            ),
        };
        if matches!(status.as_u16(), 401 | 403) {
            return Err(CliError::Unauthorized(message));
        }
        Err(CliError::Api { code, message })
    }

    pub(crate) async fn get(
        &self,
        segments: &[&str],
        query: &[(&str, String)],
    ) -> Result<Value, CliError> {
        self.call(Target::Api, Method::GET, segments, query, None, SHORT)
            .await
    }

    pub(crate) async fn post(
        &self,
        segments: &[&str],
        body: Option<Value>,
    ) -> Result<Value, CliError> {
        self.call(Target::Api, Method::POST, segments, &[], body, SHORT)
            .await
    }
}

pub(crate) fn decode<T: DeserializeOwned>(value: Value) -> Result<T, CliError> {
    serde_json::from_value(value).map_err(|_| CliError::other("the answer has an unexpected shape"))
}

#[cfg(test)]
mod tests;
