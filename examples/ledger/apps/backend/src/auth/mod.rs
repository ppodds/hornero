//! Accounts and sessions: `/auth`, and the guard that makes every other route require a
//! session cookie. Sessions come from tower-sessions, see [`session`].
//!
//! A session is an HttpOnly cookie rather than a bearer token: the front end reaches the API
//! through its own origin, so the browser sends the cookie with no CORS, and scripts cannot read
//! it. Writes are JSON or `DELETE`, which a cross-site page cannot send without a CORS preflight
//! the API never answers; with `SameSite=Lax` on top, that is enough CSRF protection here.

pub mod controller;
pub mod dto;
pub mod error;
pub mod guard;
pub mod password;
pub mod service;
pub mod session;

use hornero::prelude::*;
use serde::Deserialize;

use self::controller::AuthController;
use self::error::AuthError;
use self::guard::SessionGuard;
use self::password::Passwords;
use self::service::AuthService;
use self::session::Sessions;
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

/// The logged-in user, which [`SessionGuard`] proves: a handler taking it runs only on routes
/// that need a session, which the bootstrap checks.
pub type CurrentUser = Guarded<SessionGuard>;

#[module(
    imports = [GroupModule],
    controllers = [AuthController],
    providers = [
        AuthService,
        Passwords,
        Sessions,
        AppLayer<Sessions>,
        AppGuard<SessionGuard>,
        AppFilter<StatusFilter<AuthError>>,
    ],
)]
pub struct AuthModule;
