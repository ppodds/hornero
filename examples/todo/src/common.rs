//! Global interceptor and error format, registered on the `Hornero` builder in `lib.rs`.

use std::time::Instant;

use hornero::axum::extract::Request;
use hornero::axum::http::header::CONTENT_TYPE;
use hornero::prelude::*;
use serde_json::json;

/// Logs every handled route with its handler name, something a plain tower layer cannot know.
#[derive(Injectable)]
pub struct LoggingInterceptor;

impl Interceptor for LoggingInterceptor {
    async fn intercept(
        &self,
        ctx: &RouteContext,
        req: Request,
        next: CallHandler,
    ) -> Result<Response, HttpError> {
        let started = Instant::now();
        let result = next.handle(req).await;
        let status = match &result {
            Ok(response) => response.status(),
            Err(err) => err.status(),
        };
        tracing::info!(
            method = %ctx.method(),
            path = ctx.path(),
            handler = format!("{}::{}", ctx.controller(), ctx.handler()),
            status = status.as_u16(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "handled request"
        );
        result
    }
}

/// The application's error format: the default problem document plus the route that failed, for
/// the errors a route answers with (a 404 for an unknown path has none).
#[derive(Injectable)]
pub struct ProblemWithRoute;

impl ErrorRenderer for ProblemWithRoute {
    fn render(&self, err: &HttpError, route: Option<&RouteContext>) -> Response {
        let mut problem = err.to_problem();
        if let Some(route) = route {
            problem["instance"] = json!(route.path());
            problem["handler"] = json!(format!("{}::{}", route.controller(), route.handler()));
        }
        (
            err.status(),
            [(CONTENT_TYPE, "application/problem+json")],
            problem.to_string(),
        )
            .into_response()
    }
}
