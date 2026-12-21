//! The transcriber: `media.voice`, `media.video_note` and `media.audio` to text.

mod app;
mod config;
mod engine;
mod handler;
mod media;
mod models;
mod night;
mod process;
mod ready;
mod store;
mod waiting;
mod worker;

pub(crate) const SERVICE: &str = "transcriber";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    server_common::logging::service(SERVICE, app::run).await
}

#[cfg(test)]
mod it;
