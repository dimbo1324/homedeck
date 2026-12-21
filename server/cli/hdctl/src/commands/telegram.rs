use std::io::Write;

use reqwest::Method;
use serde_json::{Value, json};
use server_common::api::{Accepted, LoginState};
use server_common::ctl::DialogWire;

use super::{Context, confirm};
use crate::args::TelegramCommand;
use crate::client::{SHORT, Target, decode};
use crate::error::CliError;
use crate::output::{opt, table};

const MAX_STEPS: usize = 4;

pub(crate) async fn run(context: &Context, command: TelegramCommand) -> Result<(), CliError> {
    match command {
        TelegramCommand::Login => login(context).await,
        TelegramCommand::Logout { yes } => {
            confirm(
                "Sign the collector out of Telegram? Collection stops until you sign in again.",
                yes,
            )?;
            let value = context
                .client
                .call(
                    Target::Api,
                    Method::POST,
                    &["v1", "telegram", "logout"],
                    &[("confirm", "true".to_string())],
                    None,
                    SHORT,
                )
                .await?;
            context.show(value, |_: Accepted| "signed out".to_string())
        }
        TelegramCommand::Dialogs => {
            let value = context
                .client
                .get(&["v1", "telegram", "dialogs"], &[])
                .await?;
            context.show(value, |dialogs: Vec<DialogWire>| {
                let rows: Vec<Vec<String>> = dialogs
                    .iter()
                    .map(|dialog| {
                        vec![
                            dialog.chat_id.to_string(),
                            dialog.kind.clone(),
                            opt(&dialog.username),
                            dialog
                                .members
                                .map_or_else(|| "-".to_string(), |count| count.to_string()),
                            dialog.title.clone(),
                        ]
                    })
                    .collect();
                table(&["id", "kind", "username", "members", "title"], &rows)
            })
        }
    }
}

fn prompt_line(label: &str) -> Result<String, CliError> {
    eprint!("{label}");
    std::io::stderr().flush().map_err(CliError::other)?;
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(CliError::other)?;
    Ok(line.trim().to_string())
}

fn prompt_hidden(label: &str) -> Result<String, CliError> {
    rpassword::prompt_password(label).map_err(CliError::other)
}

async fn step(context: &Context, name: &str, body: Value) -> Result<LoginState, CliError> {
    let value = context
        .client
        .post(&["v1", "telegram", "login", name], Some(body))
        .await?;
    decode(value)
}

/// Why the same input is asked for again.
fn tell_problem(state: &LoginState) {
    match (state.problem.as_deref(), state.wait_seconds) {
        (_, Some(seconds)) => eprintln!("Telegram asks to wait {seconds} s before the next try."),
        (Some(problem), None) => eprintln!("Not accepted: {problem}."),
        (None, None) => {}
    }
}

/// The interactive sign-in. Neither the phone number, the code nor the password is echoed
/// back, logged or kept; with `--json` the final state is printed.
async fn login(context: &Context) -> Result<(), CliError> {
    let phone = prompt_line("Phone number (international format): ")?;
    let mut state = step(context, "start", json!({ "phone": phone })).await?;
    for _ in 0..MAX_STEPS {
        match state.step.as_str() {
            "code_sent" => {
                tell_problem(&state);
                let code = prompt_hidden("Code from Telegram: ")?;
                state = step(context, "code", json!({ "code": code })).await?;
            }
            "password_needed" => {
                tell_problem(&state);
                let password = prompt_hidden("Two-step verification password: ")?;
                state = step(context, "password", json!({ "password": password })).await?;
            }
            _ => break,
        }
    }
    if context.json {
        return context.show_as_json(&state);
    }
    match state.step.as_str() {
        "signed_in" => {
            println!("Signed in.");
            Ok(())
        }
        other => Err(CliError::other(format!(
            "sign-in did not finish ({other}){}",
            state
                .problem
                .map(|problem| format!(": {problem}"))
                .unwrap_or_default()
        ))),
    }
}

#[cfg(test)]
mod tests;
