//! Sessions, from the axum ecosystem: tower-sessions reads and writes the cookie and puts a
//! [`Session`] in every request, and its SQLite store keeps the data in the application's
//! database, in a table of its own, `tower_sessions`.

use hornero::axum::extract::Request;
use hornero::axum::middleware::Next;
use hornero::axum::response::Response;
use hornero::prelude::*;
use hornero_sea_orm::Db;
use tower::{Layer, ServiceExt};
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

/// tower-sessions set up for the ledger, and the global middleware that runs it.
///
/// tower-sessions is a tower layer, but `Hornero::layer` takes one before the application is
/// built, and the store needs the connection pool, which DI opens. So the layer is built here,
/// as a provider, and this middleware wraps it around the rest of the request: axum's `Next` is
/// a tower service.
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
    /// nothing, and ends `auth.session_days` after the login: sessions do not slide.
    ///
    /// Saved here, though the layer saves it again (the same row) when the response is ready:
    /// a failure the layer meets answers an empty 500, outside the API's errors, while one here
    /// is an `AuthError` like any other.
    pub async fn start(&self, session: &Session, user_id: i32) -> Result<(), Error> {
        session.cycle_id().await?;
        session.insert(USER_ID, user_id).await?;
        let end = OffsetDateTime::now_utc() + Duration::days(i64::from(self.days));
        session.set_expiry(Some(Expiry::AtDateTime(end)));
        session.save().await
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

impl Middleware for Sessions {
    async fn handle(&self, req: Request, next: Next) -> Response {
        let Ok(response) = self.layer.clone().layer(next).oneshot(req).await;
        response
    }
}
