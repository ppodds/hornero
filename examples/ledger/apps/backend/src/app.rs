use hornero::openapi::OpenApiModule;
use hornero::prelude::*;
use hornero_config::{ConfigModule, Source};
use hornero_sea_orm::SeaOrmModule;
use hornero_sea_orm::sea_orm::ConnectOptions;
use serde::Deserialize;

use crate::auth::{AuthConfig, AuthModule};
use crate::category::CategoryModule;
use crate::group::GroupModule;
use crate::migration::MigrationModule;
use crate::report::ReportModule;
use crate::settlement::SettlementModule;
use crate::transaction::TransactionModule;

#[derive(Deserialize)]
pub struct ServerConfig {
    pub address: String,
}

#[derive(Deserialize, Clone)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
    /// How long a query waits for a free connection before it fails; sqlx's default, 30 seconds,
    /// when absent.
    #[serde(default)]
    pub acquire_timeout_secs: Option<u64>,
}

#[module(imports = [
    ConfigModule::for_root(Source::new().toml_required("config.toml").env("LEDGER_"))
        .section::<ServerConfig>("server")
        .section::<DatabaseConfig>("database")
        .section::<AuthConfig>("auth"),
    SeaOrmModule::for_root_with(|config: Arc<DatabaseConfig>| async move {
        let mut options = ConnectOptions::new(config.url.clone());
        options.max_connections(config.max_connections).sqlx_logging(false);
        if let Some(secs) = config.acquire_timeout_secs {
            options.acquire_timeout(std::time::Duration::from_secs(secs));
        }
        Ok::<_, BoxError>(options)
    }),
    // Swagger UI at `/api/docs`, the document at `/api/docs/openapi.json`.
    OpenApiModule::for_root(crate::openapi::config()),
    MigrationModule,
    AuthModule,
    GroupModule,
    CategoryModule,
    TransactionModule,
    ReportModule,
    SettlementModule,
])]
pub struct AppModule;
