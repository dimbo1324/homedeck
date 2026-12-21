//! Whether the control API takes the token this command line holds: one authenticated read.

use reqwest::Method;

use super::finding::{Finding, Group};
use crate::client::{Client, SHORT, Target};
use crate::error::CliError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AccessFact {
    NoToken(String),
    Unreachable(String),
    Rejected,
    Failed(String),
    Accepted,
}

pub(crate) fn classify(result: Result<(), CliError>) -> AccessFact {
    match result {
        Ok(()) => AccessFact::Accepted,
        Err(CliError::Unauthorized(_)) => AccessFact::Rejected,
        Err(CliError::Transport { reason, .. }) => AccessFact::Unreachable(reason),
        Err(CliError::Api { code, .. }) => AccessFact::Failed(code),
        Err(CliError::Usage(message) | CliError::Other(message)) => AccessFact::Failed(message),
    }
}

pub(crate) async fn gather(
    api_url: &str,
    agent_url: &str,
    token: Result<String, String>,
) -> AccessFact {
    let token = match token {
        Ok(token) => token,
        Err(reason) => return AccessFact::NoToken(reason),
    };
    let client = match Client::new(api_url.to_string(), agent_url.to_string(), token) {
        Ok(client) => client,
        Err(error) => return classify(Err(error)),
    };
    let result = client
        .call(
            Target::Api,
            Method::GET,
            &["v1", "status"],
            &[],
            None,
            SHORT,
        )
        .await
        .map(|_| ());
    classify(result)
}

pub(crate) fn judge(fact: &AccessFact) -> Vec<Finding> {
    let group = Group::Access;
    vec![match fact {
        AccessFact::NoToken(reason) => Finding::problem(
            "access.token",
            group,
            "The API token",
            reason.clone(),
            "pass --token-file <secrets folder>/internal_token.txt, or run it where the secret is: docker compose exec control-api hdctl doctor",
        ),
        AccessFact::Unreachable(reason) => Finding::problem(
            "access.reachable",
            group,
            "The control API",
            format!("cannot be reached: {reason}"),
            "is it running? docker compose ps control-api; from another machine give --api http://<TAILSCALE_IP>:8080",
        ),
        AccessFact::Rejected => Finding::problem(
            "access.token",
            group,
            "The control API refuses the token",
            "the token is not the one the control API holds",
            "use the content of the internal_token secret file; after changing it recreate the stack (the runbook's \"Change a token or a key\")",
        ),
        AccessFact::Failed(what) => Finding::problem(
            "access.status",
            group,
            "The control API",
            format!("answered with an error: {what}"),
            "docker compose logs --tail 50 control-api (in server/deploy)",
        ),
        AccessFact::Accepted => Finding::ok(
            "access.token",
            group,
            "The control API",
            "answers and takes the token",
        ),
    }]
}

#[cfg(test)]
mod tests;
