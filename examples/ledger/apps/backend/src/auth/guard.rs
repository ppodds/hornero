use hornero::RouteInfo;
use hornero::axum::extract::FromRequestParts;
use hornero::openapi::{ApiErrors, ApiSecurity, SecurityScheme};
use hornero::prelude::*;
use tower_sessions::Session;

use super::Public;
use super::dto::User;
use super::error::AuthError;
use super::service::AuthService;

/// Requires a session on every route but those marked `#[meta(Public)]`: registered with
/// `AppGuard`, so a new route is protected without anyone remembering to. Handlers take the
/// user it proves as [`CurrentUser`](super::CurrentUser).
#[derive(Injectable)]
pub struct SessionGuard {
    auth: Arc<AuthService>,
}

impl ProofGuard for SessionGuard {
    type Proof = User;

    /// Public routes do not run it, so their documents show neither the lock nor the 401.
    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<User, HttpError> {
        // tower-sessions' own extractor: its layer runs around every route.
        let session = Session::from_request_parts(ctx.parts, &())
            .await
            .map_err(|(status, message)| HttpError::new(status, message))?;
        Ok(self
            .auth
            .authenticate(&session)
            .await?
            .ok_or(AuthError::Unauthenticated)?)
    }
}

/// Documents the cookie: Swagger UI shows a lock on every protected route. Its "Authorize"
/// dialog cannot set a cookie for the browser, though: log in through `POST /api/auth/login`
/// in Swagger UI, and the browser sends the cookie from then on.
impl ApiSecurity for SessionGuard {
    fn scheme() -> (&'static str, SecurityScheme) {
        (
            "session",
            SecurityScheme::api_key_cookie(super::session::COOKIE)
                .description("Set by `POST /api/auth/login` and `POST /api/auth/register`"),
        )
    }
}

impl ApiErrors for SessionGuard {
    fn responses(_: &RouteInfo) -> Vec<(u16, &'static str)> {
        vec![(401, "Not logged in, or the session has expired")]
    }
}
