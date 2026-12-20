mod app;
mod calendar;
mod counters;
mod dups;
mod error;
mod flush;
mod hot;
mod jobs;
mod locks;
mod messages;
mod msg_handler;
mod rollups;
mod sketch;
mod threads;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    app::run().await
}
