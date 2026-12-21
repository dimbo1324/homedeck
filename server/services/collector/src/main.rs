//! The collector: `homedeck-telegram` as a daemon. It stays up while the account is not
//! signed in, so the login commands can reach it.

mod alerts;
mod app;
mod commands;
mod convert;
mod events;
mod host;
mod pump;
mod settings;
mod status;
mod switch;
mod wipe;

pub(crate) const SERVICE: &str = "collector";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    server_common::logging::service(SERVICE, app::run).await
}
