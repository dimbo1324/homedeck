#[tokio::main]
async fn main() -> anyhow::Result<()> {
    server_common::logging::service(analytics_service::app::SERVICE, analytics_service::app::run)
        .await
}
