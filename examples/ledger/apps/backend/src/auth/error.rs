use hornero::prelude::*;
use sea_orm::{DbErr, SqlErr};
use tower_sessions::session;

/// What can go wrong with accounts and sessions. The 401s are built without a
/// `WWW-Authenticate: Bearer` challenge: this API authenticates with a cookie.
#[derive(Debug, thiserror::Error, ErrorStatus)]
pub enum AuthError {
    /// No session cookie, or one for no current session. Only `SessionGuard` raises it, and
    /// its `ApiErrors` describes the 401 on every route it guards.
    #[error("log in first")]
    #[status(401)]
    Unauthenticated,
    /// The same answer for an unknown username and a wrong password.
    #[error("invalid username or password")]
    #[status(
        401,
        description = "The username or the password is wrong; which one is not said"
    )]
    InvalidCredentials,
    #[error("the username \"{0}\" is taken")]
    #[status(409, description = "The username is taken, in any case")]
    UsernameTaken(String),
    #[error("password hashing failed")]
    #[status(500)]
    Hashing(String),
    #[error("account storage failed")]
    #[status(500)]
    Storage(#[from] DbErr),
    #[error("session storage failed")]
    #[status(500)]
    Session(#[from] session::Error),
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

#[cfg(test)]
mod tests {
    use hornero::axum::http::StatusCode;

    use super::*;

    #[test]
    fn a_cookie_api_asks_for_no_bearer_token() {
        for err in [AuthError::Unauthenticated, AuthError::InvalidCredentials] {
            let answer = err.answer();
            assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
            assert!(answer.headers().get("www-authenticate").is_none());
        }
    }
}
