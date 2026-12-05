use hornero::axum::extract::FromRequestParts;
use hornero::axum::http::request::Parts;
use hornero::axum::http::{HeaderName, HeaderValue};
use hornero::prelude::*;
use hornero_testing::TestApp;
use hornero_validation::garde::Validate;
use hornero_validation::{Valid, Validated};
use http_status::StatusCode;
use serde::Deserialize;
use serde_json::json;

mod http_status {
    pub use hornero::axum::http::StatusCode;
}

#[derive(Deserialize, Validate)]
struct CreateUser {
    #[garde(length(min = 2, max = 20))]
    name: String,
    #[garde(range(min = 18))]
    age: u8,
}

#[derive(Deserialize, Validate)]
struct Paging {
    #[garde(range(min = 1, max = 100))]
    limit: u32,
}

#[derive(Validate)]
struct Token {
    #[garde(length(min = 3))]
    value: String,
}

/// A custom extractor that rejects with an `HttpError` carrying a header of its own.
struct ApiToken(Token);

impl<S: Send + Sync> FromRequestParts<S> for ApiToken {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, HttpError> {
        let value = parts
            .headers
            .get("x-token")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| {
                HttpError::unauthorized("missing x-token header").with_header(
                    HeaderName::from_static("x-reason"),
                    HeaderValue::from_static("no-token"),
                )
            })?;
        if value == "revoked" {
            // A domain error, raised as a handler parameter's extractor would.
            return Err(TokenRevoked.into());
        }
        Ok(ApiToken(Token {
            value: value.to_owned(),
        }))
    }
}

#[derive(Debug)]
struct TokenRevoked;

impl std::fmt::Display for TokenRevoked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("token revoked")
    }
}

impl std::error::Error for TokenRevoked {}

#[derive(Injectable)]
struct RevokedTokens;

impl ExceptionFilter for RevokedTokens {
    type Error = TokenRevoked;

    async fn catch(&self, _: &TokenRevoked, _: &RouteContext) -> HttpError {
        HttpError::forbidden("the token was revoked")
    }
}

impl Validated for ApiToken {
    type Target = Token;
    fn target(&self) -> &Token {
        &self.0
    }
}

#[controller("/users")]
#[filters(RevokedTokens)]
struct UserController;

#[routes]
impl UserController {
    #[post("/")]
    async fn create(&self, Valid(Json(input)): Valid<Json<CreateUser>>) -> String {
        format!("{} ({})", input.name, input.age)
    }

    #[get("/")]
    async fn list(&self, Valid(Query(paging)): Valid<Query<Paging>>) -> String {
        format!("limit={}", paging.limit)
    }

    #[get("/me")]
    async fn me(&self, Valid(ApiToken(token)): Valid<ApiToken>) -> String {
        token.value
    }
}

#[module(controllers = [UserController])]
struct AppModule;

#[tokio::test]
async fn valid_payloads_pass_through() {
    let client = TestApp::new(AppModule).build().await.unwrap().client();
    let response = client
        .post("/users")
        .json(&json!({ "name": "ada", "age": 36 }))
        .await
        .assert_status(StatusCode::OK);
    assert_eq!(response.text(), "ada (36)");
    assert_eq!(client.get("/users?limit=10").await.text(), "limit=10");
}

#[tokio::test]
async fn rule_violations_are_422_with_every_field_error() {
    let client = TestApp::new(AppModule).build().await.unwrap().client();
    let response = client
        .post("/users")
        .json(&json!({ "name": "a", "age": 12 }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let problem: serde_json::Value = response.json();
    assert_eq!(problem["detail"], "validation failed");
    let paths: Vec<&str> = problem["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| error["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["age", "name"]);

    let response = client
        .get("/users?limit=500")
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.json::<serde_json::Value>()["errors"][0]["path"],
        "limit"
    );
}

#[tokio::test]
async fn malformed_input_becomes_a_problem_document() {
    let client = TestApp::new(AppModule).build().await.unwrap().client();

    let response = client
        .post("/users")
        .header("content-type", "application/json")
        .body("{not json")
        .await
        .assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(
        response.header("content-type"),
        Some("application/problem+json")
    );

    let response = client
        .get("/users")
        .await
        .assert_status(StatusCode::BAD_REQUEST);
    let detail = response.json::<serde_json::Value>()["detail"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(detail.contains("missing field `limit`"), "{detail}");
}

#[tokio::test]
async fn an_inner_http_error_rejection_is_kept_as_is() {
    let client = TestApp::new(AppModule).build().await.unwrap().client();

    // The inner extractor's own `HttpError`: its message and headers, not its rendered body.
    let response = client
        .get("/users/me")
        .await
        .assert_status(StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.json::<serde_json::Value>()["detail"],
        "missing x-token header"
    );
    assert_eq!(response.header("www-authenticate"), Some("Bearer"));
    assert_eq!(response.header("x-reason"), Some("no-token"));

    client
        .get("/users/me")
        .header("x-token", "ab")
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let response = client
        .get("/users/me")
        .header("x-token", "abc")
        .await
        .assert_status(StatusCode::OK);
    assert_eq!(response.text(), "abc");

    // A domain error it raised reaches its filter, as it would as a handler parameter.
    let response = client
        .get("/users/me")
        .header("x-token", "revoked")
        .await
        .assert_status(StatusCode::FORBIDDEN);
    assert_eq!(
        response.json::<serde_json::Value>()["detail"],
        "the token was revoked"
    );
}
