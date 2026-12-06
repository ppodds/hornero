use hornero::BoxError;
use ledger::app::ServerConfig;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,ledger=debug,tower_http=debug")),
        )
        .init();

    let app = ledger::hornero().build().await?;
    let server = app
        .get::<ServerConfig>()
        .expect("ServerConfig is provided by the global ConfigModule");
    tracing::info!(
        "Swagger UI at http://{}{}/docs",
        server.address,
        ledger::API_PREFIX
    );
    app.listen(&server.address).await
}
