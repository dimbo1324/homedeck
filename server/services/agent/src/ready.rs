use std::time::Duration;

use async_trait::async_trait;
use server_common::health::ReadinessCheck;

/// LiteLLM answers its readiness route. Only part of `/readyz` when the operator asks for it:
/// search and the tools work without a model.
pub(crate) struct LitellmReady {
    http: reqwest::Client,
    url: String,
}

impl LitellmReady {
    pub(crate) fn new(base_url: &str) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            http,
            url: format!("{}/health/readiness", base_url.trim_end_matches('/')),
        }
    }
}

#[async_trait]
impl ReadinessCheck for LitellmReady {
    fn name(&self) -> &'static str {
        "litellm"
    }

    async fn check(&self) -> Result<(), String> {
        match self.http.get(&self.url).send().await {
            Ok(response) if response.status().is_success() => Ok(()),
            Ok(response) => Err(format!("answered {}", response.status())),
            Err(_) => Err("not reachable".to_string()),
        }
    }
}

#[cfg(test)]
mod tests;
