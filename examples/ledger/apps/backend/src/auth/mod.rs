//! Accounts and sessions: `/auth`, and the guard that makes every other route require a
//! session cookie.
//!
//! A session is an HttpOnly cookie rather than a bearer token: the front end reaches the API
//! through its own origin, so the browser sends the cookie with no CORS, and scripts cannot read
//! it. Writes are JSON or `DELETE`, which a cross-site page cannot send without a CORS preflight
//! the API never answers; with `SameSite=Lax` on top, that is enough CSRF protection here.

pub mod controller;
pub mod cookie;
pub mod dto;
pub mod error;
pub mod guard;
pub mod password;
pub mod service;

use std::convert::Infallible;
use std::ops::Deref;

use hornero::axum::extract::FromRequestParts;
use hornero::axum::http::request::Parts;
use hornero::prelude::*;
use serde::Deserialize;

use self::controller::AuthController;
use self::dto::User;
use self::error::{AuthError, AuthErrorFilter};
use self::guard::SessionGuard;
use self::password::Passwords;
use self::service::AuthService;
use crate::group::GroupModule;

/// The `[auth]` section of the configuration.
#[derive(Deserialize, Clone)]
pub struct AuthConfig {
    /// How long a session lasts. Sessions do not slide: they end this long after the login.
    pub session_days: u32,
    /// Whether the cookie is `Secure`: true behind HTTPS.
    pub cookie_secure: bool,
    pub password: PasswordConfig,
}

/// Argon2id parameters. Tests and the e2e suite turn them down: hashing is meant to be slow.
#[derive(Deserialize, Clone)]
pub struct PasswordConfig {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

/// Route metadata: `#[meta(Public)]` routes need no session.
pub struct Public;

/// The logged-in user. Taking it as a handler argument is proof the request has a session:
/// only [`SessionGuard`] puts one in the request.
#[derive(Clone, Debug)]
pub struct CurrentUser(pub User);

impl Deref for CurrentUser {
    type Target = User;

    fn deref(&self) -> &User {
        &self.0
    }
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, HttpError> {
        parts
            .extensions
            .get::<CurrentUser>()
            .cloned()
            .ok_or_else(|| {
                // Only a `Public` route can get here; asking it for a user is a bug.
                HttpError::raise(AuthError::Unauthenticated)
            })
    }
}

/// The session token the request carries, if any, for the routes that work either way.
pub struct SessionCookie(pub Option<String>);

impl<S: Send + Sync> FromRequestParts<S> for SessionCookie {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(Self(cookie::token(&parts.headers).map(str::to_owned)))
    }
}

#[module(
    imports = [GroupModule],
    controllers = [AuthController],
    providers = [
        AuthService,
        Passwords,
        SessionGuard,
        AppGuard<SessionGuard>,
        AuthErrorFilter,
        AppFilter<AuthErrorFilter>,
    ],
)]
pub struct AuthModule;
