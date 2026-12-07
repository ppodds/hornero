use hornero::axum::http::header::{HeaderName, LOCATION};
use hornero::prelude::*;
use hornero_validation::Valid;
use tower_sessions::Session;

use super::dto::{Login, Register, User};
use super::service::AuthService;
use super::{CurrentUser, Public};
use crate::API_PREFIX;

/// `/auth`: accounts and sessions. Everything but `/me` is public.
#[controller("/auth")]
#[api_tags("Auth")]
pub struct AuthController {
    auth: Arc<AuthService>,
}

#[routes]
impl AuthController {
    /// Creates an account, and logs in.
    ///
    /// The account starts with a group of its own, 「我的帳本」. The response sets the session
    /// cookie.
    #[post("/register")]
    #[meta(Public)]
    #[api_response(
        201,
        description = "The new user, logged in; `Location` is `/api/auth/me`"
    )]
    #[api_response(409, description = "The username is taken, in any case")]
    async fn register(
        &self,
        session: Session,
        Valid(Json(input)): Valid<Json<Register>>,
    ) -> Result<(StatusCode, [(HeaderName, String); 1], Json<User>), HttpError> {
        let user = self.auth.register(input, &session).await?;
        let location = [(LOCATION, format!("{API_PREFIX}/auth/me"))];
        Ok((StatusCode::CREATED, location, Json(user)))
    }

    /// Logs in.
    ///
    /// Sets a new session cookie, valid for `auth.session_days` (30 days unless configured).
    #[post("/login")]
    #[meta(Public)]
    #[api_response(200, description = "The user; the response sets the session cookie")]
    #[api_response(
        401,
        description = "The username or the password is wrong; which one is not said"
    )]
    async fn login(
        &self,
        session: Session,
        Valid(Json(input)): Valid<Json<Login>>,
    ) -> Result<Json<User>, HttpError> {
        Ok(Json(self.auth.login(input, &session).await?))
    }

    /// Logs out.
    ///
    /// Ends the session, if there is one, and clears the cookie. Always succeeds.
    #[post("/logout")]
    #[meta(Public)]
    #[api_response(204, description = "Logged out; the cookie is cleared")]
    async fn logout(&self, session: Session) -> Result<StatusCode, HttpError> {
        self.auth.logout(&session).await?;
        Ok(StatusCode::NO_CONTENT)
    }

    /// The logged-in user.
    ///
    /// What the front end asks first, to know whether to show the login page.
    #[get("/me")]
    async fn me(&self, CurrentUser(user): CurrentUser) -> Json<User> {
        Json(user)
    }
}
