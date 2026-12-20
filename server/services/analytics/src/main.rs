#[tokio::main]
async fn main() -> anyhow::Result<()> {
    analytics_service::app::run().await
}
