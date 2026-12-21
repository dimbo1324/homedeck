//! The secret files: present, filled, and written the way the services read them. What a
//! file holds is looked at here and dropped; no finding carries a secret's content or length.

use super::finding::{Finding, Group};
use crate::layout::{Layout, Mode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Generated,
    Owner,
    Provider,
}

pub(crate) const SECRETS: &[(&str, Kind)] = &[
    ("pg_password", Kind::Generated),
    ("nats_password", Kind::Generated),
    ("nats_linker_password", Kind::Generated),
    ("internal_token", Kind::Generated),
    ("mcp_token", Kind::Generated),
    ("litellm_key", Kind::Generated),
    ("tg_api_id", Kind::Owner),
    ("tg_api_hash", Kind::Owner),
    ("bot_token", Kind::Owner),
    ("gemini_api_key", Kind::Provider),
    ("groq_api_key", Kind::Provider),
    ("openrouter_api_key", Kind::Provider),
    ("mistral_api_key", Kind::Provider),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecretState {
    Missing,
    Unreadable,
    Read {
        empty: bool,
        byte_order_mark: bool,
        ends_with_whitespace: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SecretFact {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    pub(crate) state: SecretState,
}

/// Looks at a file's bytes and keeps three facts about them.
pub(crate) fn inspect(bytes: &[u8]) -> SecretState {
    let utf8_mark = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    let utf16_mark = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    let body = if utf8_mark { &bytes[3..] } else { bytes };
    let empty = body.iter().all(u8::is_ascii_whitespace);
    SecretState::Read {
        empty,
        byte_order_mark: utf8_mark || utf16_mark,
        ends_with_whitespace: !empty && body.last().is_some_and(u8::is_ascii_whitespace),
    }
}

pub(crate) fn gather(layout: &Layout) -> Vec<SecretFact> {
    SECRETS
        .iter()
        .map(|(name, kind)| {
            let state = match layout.secret_file(name) {
                None => SecretState::Missing,
                Some(path) => match std::fs::read(&path) {
                    Ok(bytes) => inspect(&bytes),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        SecretState::Missing
                    }
                    Err(_) => SecretState::Unreadable,
                },
            };
            SecretFact {
                name,
                kind: *kind,
                state,
            }
        })
        .collect()
}

const REWRITE: &str = "rewrite the file with only the value in it: [IO.File]::WriteAllText(<file>, <value>) in PowerShell";

pub(crate) fn judge(facts: &[SecretFact], mode: Mode, ai_on: bool) -> Vec<Finding> {
    let group = Group::Secrets;
    let mut findings = Vec::new();
    let mut clean = 0;
    let mut not_mounted = 0;
    let mut providers_filled = 0;
    let mut providers_seen = 0;
    for fact in facts {
        let title = format!("Secret {}", fact.name);
        if fact.kind == Kind::Provider {
            providers_seen += 1;
        }
        match fact.state {
            SecretState::Missing if mode == Mode::Container => not_mounted += 1,
            SecretState::Missing => {
                findings.push(Finding::problem(
                    "secrets.file",
                    group,
                    title,
                    "the file does not exist",
                    "run server\\deploy\\setup.ps1 (it makes the internal ones and empty files for yours), then fill yours in",
                ));
            }
            SecretState::Unreadable => findings.push(Finding::problem(
                "secrets.file",
                group,
                title,
                "the file cannot be read",
                "check its permissions: your account must be able to read it",
            )),
            SecretState::Read {
                empty,
                byte_order_mark,
                ends_with_whitespace,
            } => {
                if fact.kind == Kind::Provider && !empty {
                    providers_filled += 1;
                }
                if empty {
                    if fact.kind != Kind::Provider {
                        findings.push(empty_problem(fact, title));
                    }
                    continue;
                }
                if byte_order_mark {
                    findings.push(Finding::problem(
                        "secrets.byte_order_mark",
                        group,
                        title,
                        "the file starts with a byte-order mark, which becomes part of the value",
                        REWRITE,
                    ));
                } else if ends_with_whitespace {
                    findings.push(Finding::warning(
                        "secrets.trailing_whitespace",
                        group,
                        title,
                        "the file ends with a line break or a space",
                        REWRITE,
                    ));
                } else {
                    clean += 1;
                }
            }
        }
    }
    if providers_seen > 0 && providers_filled == 0 && mode == Mode::Host {
        findings.push(if ai_on {
            Finding::problem(
                "secrets.providers",
                group,
                "Model provider keys",
                "none of the four key files has a key",
                "put at least one key (Gemini, Groq, OpenRouter or Mistral) into its file in the secrets folder",
            )
        } else {
            Finding::ok(
                "secrets.providers",
                group,
                "Model provider keys",
                "none filled, and the ai profile is off",
            )
        });
    }
    if clean > 0 {
        findings.insert(
            0,
            Finding::ok(
                "secrets.clean",
                group,
                "Secret files",
                format!("{clean} present, filled, no line break or mark"),
            ),
        );
    }
    if not_mounted > 0 {
        findings.push(Finding::not_checked(
            "secrets.not_mounted",
            group,
            "Other secret files",
            format!(
                "{not_mounted} are not mounted in this container, which gets only what it needs; run hdctl doctor on the host"
            ),
        ));
    }
    findings
}

fn empty_problem(fact: &SecretFact, title: String) -> Finding {
    let fix = match fact.kind {
        Kind::Owner => {
            "paste your value into the file (the runbook's \"Change a token or a key\" says where it comes from)"
        }
        _ => {
            "put a value into the file; setup.ps1 writes the internal ones (see the runbook before changing pg_password of an existing database)"
        }
    };
    Finding::problem(
        "secrets.empty",
        Group::Secrets,
        title,
        "the file is empty",
        fix,
    )
}

#[cfg(test)]
mod tests;
