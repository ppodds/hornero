use std::fmt;

use hornero::RouteInfo;
use hornero::axum::http::StatusCode;
use hornero::openapi::ApiErrors;
use hornero::prelude::*;
use sea_orm::{DbErr, SqlErr};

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
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuthError::Unauthenticated => f.write_str("log in first"),
            AuthError::InvalidCredentials => f.write_str("invalid username or password"),
            AuthError::UsernameTaken(name) => write!(f, "the username \"{name}\" is taken"),
            AuthError::Hashing(_) => f.write_str("password hashing failed"),
            AuthError::Storage(_) => f.write_str("account storage failed"),
        }
    }
}

impl std::error::Error for AuthError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AuthError::Storage(err) => Some(err),
            _ => None,
        }
    }
}

impl From<DbErr> for AuthError {
    fn from(err: DbErr) -> Self {
        AuthError::Storage(err)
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

impl AuthError {
    /// The response for the error: what the filter answers with.
    pub fn http(&self) -> HttpError {
        match self {
            // Not `HttpError::unauthorized`: it adds `WWW-Authenticate: Bearer`, and this API
            // authenticates with a cookie.
            AuthError::Unauthenticated | AuthError::InvalidCredentials => {
                HttpError::new(StatusCode::UNAUTHORIZED, self.to_string())
            }
            AuthError::UsernameTaken(_) => HttpError::conflict(self.to_string()),
            AuthError::Hashing(_) | AuthError::Storage(_) => {
                HttpError::internal("internal server error")
            }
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
        err.http()
    }
}

/// Every route that needs a session documents its 401.
impl ApiErrors for AuthErrorFilter {
    fn responses() -> Vec<(u16, &'static str)> {
        vec![(401, "Not logged in, or the session has expired")]
    }

    fn applies(route: &RouteInfo) -> bool {
        route.meta::<Public>().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_map_to_their_statuses() {
        for (err, status) in [
            (AuthError::Unauthenticated, StatusCode::UNAUTHORIZED),
            (AuthError::InvalidCredentials, StatusCode::UNAUTHORIZED),
            (AuthError::UsernameTaken("al".into()), StatusCode::CONFLICT),
            (
                AuthError::Hashing("x".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ] {
            let mapped = err.http();
            assert_eq!(mapped.status(), status, "{err:?}");
            assert!(
                mapped.headers().get("www-authenticate").is_none(),
                "a cookie API asks for no bearer token"
            );
        }
        let hidden = AuthError::Hashing("bad parameters".into()).http();
        assert_eq!(hidden.message(), "internal server error");
    }
}
