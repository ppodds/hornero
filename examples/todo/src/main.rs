use hornero::BoxError;
use todo::app::ServerConfig;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,todo=debug")),
        )
        .init();

    // Bootstrap first: the listen address is itself configuration. `App::listen` closes the
    // application (running its shutdown hooks) if the address cannot be bound.
    let app = todo::hornero().build().await?;
    let server = app
        .get::<ServerConfig>()
        .expect("ServerConfig is provided by the global ConfigModule");
    app.listen(&server.address).await
}
