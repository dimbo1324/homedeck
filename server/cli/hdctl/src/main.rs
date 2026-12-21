//! The HomeDeck Server command line. Exit codes: 0 ok, 1 error, 2 usage, 3 unauthorized.

mod args;
mod check;
mod client;
mod commands;
mod doctor;
mod error;
mod layout;
mod output;

use std::process::ExitCode;

use clap::Parser;

use crate::args::{Cli, Command};
use crate::client::Client;
use crate::commands::Context;
use crate::error::CliError;

pub(crate) fn resolve_token(cli: &Cli) -> Result<String, CliError> {
    if let Some(token) = cli
        .token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        return Ok(token.to_string());
    }
    if let Some(path) = &cli.token_file {
        let text = std::fs::read_to_string(path).map_err(|error| {
            CliError::usage(format!("cannot read the token file: {}", error.kind()))
        })?;
        let token = text.trim();
        if token.is_empty() {
            return Err(CliError::usage("the token file is empty"));
        }
        return Ok(token.to_string());
    }
    match server_common::secret::read_optional_secret("internal_token") {
        Ok(Some(secret)) if !secret.is_empty() => Ok(secret.expose().to_string()),
        Ok(_) => Err(CliError::usage(
            "no token: pass --token-file, set HDCTL_TOKEN, or run where the internal_token secret exists",
        )),
        Err(error) => Err(CliError::usage(error.to_string())),
    }
}

async fn run(cli: Cli) -> Result<(), CliError> {
    match &cli.command {
        Command::Doctor(args) => return doctor::run(&cli, args, resolve_token(&cli)).await,
        Command::Check(args) => return check::run(&cli, args).await,
        _ => {}
    }
    let token = resolve_token(&cli)?;
    let client = Client::new(cli.api.clone(), cli.agent.clone(), token)?;
    let context = Context::new(client, cli.json);
    commands::dispatch(&context, cli.command).await
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hdctl: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
