use hornero::RouteInfo;
use hornero::openapi::{ApiSecurity, SecurityScheme};
use hornero::prelude::*;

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
        let token = super::cookie::token(&ctx.parts.headers).ok_or(AuthError::Unauthenticated)?;
        let user = self
            .auth
            .authenticate(token)
            .await
            .map_err(AuthError::Storage)?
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
            SecurityScheme::api_key_cookie(super::cookie::NAME)
                .description("Set by `POST /api/auth/login` and `POST /api/auth/register`"),
        )
    }

    fn required(route: &RouteInfo) -> bool {
        route.meta::<Public>().is_none()
    }
}
