//! Sessions, from the axum ecosystem: tower-sessions reads and writes the cookie and puts a
//! [`Session`] in every request, and its SQLite store keeps the data in the application's
//! database, in a table of its own, `tower_sessions`.

use hornero::prelude::*;
use hornero_sea_orm::Db;
use tower_sessions::cookie::SameSite;
use tower_sessions::cookie::time::{Duration, OffsetDateTime};
use tower_sessions::session::Error;
use tower_sessions::{ExpiredDeletion, Expiry, Session, SessionManagerLayer};
use tower_sessions_sqlx_store::SqliteStore;

use super::AuthConfig;
use crate::API_PREFIX;

/// The cookie that carries the session id.
pub const COOKIE: &str = "ledger_session";

/// Where the session keeps its user.
const USER_ID: &str = "user_id";

/// tower-sessions set up for the ledger: a provider, because the store needs the connection pool
/// DI opens, and a [`LayerProvider`], so `AppLayer<Sessions>` puts its layer around every route.
pub struct Sessions {
    store: SqliteStore,
    layer: SessionManagerLayer<SqliteStore>,
    days: u32,
}

#[injectable]
impl Sessions {
    /// Shares SeaORM's connection pool, and creates the store's table unless it exists.
    async fn new(db: Arc<Db>, config: Arc<AuthConfig>) -> Result<Self, BoxError> {
        let store = SqliteStore::new(db.conn().get_sqlite_connection_pool().clone());
        store.migrate().await?;
        // `HttpOnly` is the default; `SameSite=Lax` keeps the cookie off most cross-site
        // requests, and `Path` off everything but the API.
        let layer = SessionManagerLayer::new(store.clone())
            .with_name(COOKIE)
            .with_same_site(SameSite::Lax)
            .with_path(API_PREFIX)
            .with_secure(config.cookie_secure);
        Ok(Self {
            store,
            layer,
            days: config.session_days,
        })
    }

    /// Logs `user_id` in. The session gets a new id, so one planted before the login is worth
    /// nothing, and ends `auth.session_days` after the login: sessions do not slide. The layer
    /// saves it when the response is ready.
    pub async fn start(&self, session: &Session, user_id: i32) -> Result<(), Error> {
        session.cycle_id().await?;
        session.insert(USER_ID, user_id).await?;
        let end = OffsetDateTime::now_utc() + Duration::days(i64::from(self.days));
        session.set_expiry(Some(Expiry::AtDateTime(end)));
        Ok(())
    }

    /// The user of the session: none for a missing, made-up or expired one, which the store
    /// does not load.
    pub async fn user_id(session: &Session) -> Result<Option<i32>, Error> {
        session.get(USER_ID).await
    }

    /// Deletes the session from the store; the layer then clears the cookie.
    pub async fn end(session: &Session) -> Result<(), Error> {
        session.flush().await
    }

    /// Deletes every expired session. Expired ones are never loaded, so this only saves space.
    pub async fn delete_expired(&self) -> Result<(), Error> {
        self.store.delete_expired().await.map_err(Error::Store)
    }
}

impl LayerProvider for Sessions {
    type Layer = SessionManagerLayer<SqliteStore>;

    fn layer(&self) -> Self::Layer {
        self.layer.clone()
    }
}
