use hornero::RouteInfo;
use hornero::axum::extract::FromRequestParts;
use hornero::openapi::{ApiSecurity, SecurityScheme};
use hornero::prelude::*;
use tower_sessions::Session;

use super::error::AuthError;
use super::service::AuthService;
use super::{CurrentUser, Public};

/// Requires a session on every route but those marked `#[meta(Public)]`: registered with
/// `AppGuard`, so a new route is protected without anyone remembering to.
#[derive(Injectable)]
pub struct SessionGuard {
    auth: Arc<AuthService>,
}

impl Guard for SessionGuard {
    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        if ctx.route.meta::<Public>().is_some() {
            return Ok(());
        }
        // tower-sessions' own extractor: the `Sessions` middleware ran before every guard.
        let session = Session::from_request_parts(ctx.parts, &())
            .await
            .map_err(|(status, message)| HttpError::new(status, message))?;
        let user = self
            .auth
            .authenticate(&session)
            .await?
            .ok_or(AuthError::Unauthenticated)?;
        ctx.parts.extensions.insert(CurrentUser(user));
        Ok(())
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

    fn required(route: &RouteInfo) -> bool {
        route.meta::<Public>().is_none()
    }
}
