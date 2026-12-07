use std::fmt;

use hornero::RouteInfo;
use hornero::axum::http::StatusCode;
use hornero::openapi::ApiErrors;
use hornero::prelude::*;
use sea_orm::{DbErr, SqlErr};
use tower_sessions::session;

use super::Public;

/// What can go wrong with accounts and sessions.
#[derive(Debug)]
pub enum AuthError {
    /// No session cookie, or one for no current session.
    Unauthenticated,
    /// The same answer for an unknown username and a wrong password.
    InvalidCredentials,
    UsernameTaken(String),
    Hashing(String),
    Storage(DbErr),
    Session(session::Error),
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuthError::Unauthenticated => f.write_str("log in first"),
            AuthError::InvalidCredentials => f.write_str("invalid username or password"),
            AuthError::UsernameTaken(name) => write!(f, "the username \"{name}\" is taken"),
            AuthError::Hashing(_) => f.write_str("password hashing failed"),
            AuthError::Storage(_) => f.write_str("account storage failed"),
            AuthError::Session(_) => f.write_str("session storage failed"),
        }
    }
}

impl std::error::Error for AuthError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AuthError::Storage(err) => Some(err),
            AuthError::Session(err) => Some(err),
            _ => None,
        }
    }
}

impl From<DbErr> for AuthError {
    fn from(err: DbErr) -> Self {
        AuthError::Storage(err)
    }
}

impl From<session::Error> for AuthError {
    fn from(err: session::Error) -> Self {
        AuthError::Session(err)
    }
}

impl AuthError {
    /// A failed insert of a user: the unique index decides whether the name is taken.
    pub(crate) fn from_insert(err: DbErr, username: &str) -> Self {
        match err.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => {
                AuthError::UsernameTaken(username.to_owned())
            }
            _ => AuthError::Storage(err),
        }
    }
}

/// Maps `AuthError` to a status, for every route: the session guard raises it before any
/// controller's filters could. Registered with `AppFilter`.
#[derive(Injectable)]
pub struct AuthErrorFilter;

impl ExceptionFilter for AuthErrorFilter {
    type Error = AuthError;

    async fn catch(&self, err: &AuthError, _: &RouteContext) -> HttpError {
        match err {
            // Not `HttpError::unauthorized`: it adds `WWW-Authenticate: Bearer`, and this API
            // authenticates with a cookie.
            AuthError::Unauthenticated | AuthError::InvalidCredentials => {
                HttpError::new(StatusCode::UNAUTHORIZED, err.to_string())
            }
            AuthError::UsernameTaken(_) => HttpError::conflict(err.to_string()),
            AuthError::Hashing(_) | AuthError::Storage(_) | AuthError::Session(_) => {
                HttpError::internal("internal server error")
            }
        }
    }
}

/// Every route that needs a session documents its 401.
impl ApiErrors for AuthErrorFilter {
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
        if route.meta::<Public>().is_some() {
            return Vec::new();
        }
        vec![(401, "Not logged in, or the session has expired")]
    }
}

#[cfg(test)]
mod tests {
    use hornero::axum::http::Method;

    use super::*;

    /// What the filter answers `err` with, on any route.
    async fn answer(err: &AuthError) -> HttpError {
        AuthErrorFilter
            .catch(err, &RouteContext::new(Method::GET, "/"))
            .await
    }

    #[tokio::test]
    async fn errors_map_to_their_statuses() {
        for (err, status) in [
            (AuthError::Unauthenticated, StatusCode::UNAUTHORIZED),
            (AuthError::InvalidCredentials, StatusCode::UNAUTHORIZED),
            (AuthError::UsernameTaken("al".into()), StatusCode::CONFLICT),
            (
                AuthError::Hashing("x".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ] {
            let mapped = answer(&err).await;
            assert_eq!(mapped.status(), status, "{err:?}");
            assert!(
                mapped.headers().get("www-authenticate").is_none(),
                "a cookie API asks for no bearer token"
            );
        }
        let hidden = answer(&AuthError::Hashing("bad parameters".into())).await;
        assert_eq!(hidden.message(), "internal server error");
    }
}
