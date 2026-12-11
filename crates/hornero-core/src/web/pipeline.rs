//! The axum layers around routes: 405 and 404 answers, DI middleware, and the outermost layer that
//! renders bare errors and logs 5xx. A route's own guards, interceptors and filters run in
//! [`chain`](super::chain).

use std::sync::Arc;

use axum::Router;
use axum::body::HttpBody;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;

use super::created;
use super::middleware::ErasedMiddleware;
use super::renderer::{self, SharedRenderer};
use crate::error::{ErrorExtension, HttpError};

/// Whether `response` is a bare answer with `status`, such as axum's own 404 and 405: no body, no
/// content type and no [`HttpError`] behind it. A handler or fallback that answers with a body or
/// an error keeps it.
fn is_bare(response: &Response, status: StatusCode) -> bool {
    response.status() == status && is_bare_error(response)
}

/// Whether `response` is an error status with nothing behind it: no body, no content type and no
/// [`HttpError`].
fn is_bare_error(response: &Response) -> bool {
    (response.status().is_client_error() || response.status().is_server_error())
        && response.body().is_end_stream()
        && !response.headers().contains_key(header::CONTENT_TYPE)
        && response.extensions().get::<ErrorExtension>().is_none()
}

/// Marks a bare error status a controller route answered with (a handler returning
/// `StatusCode::CONFLICT`, say), so [`finish`] leaves it alone: it was the route's choice.
pub(crate) fn mark_routed(response: &mut Response) {
    if is_bare_error(response) {
        response.extensions_mut().insert(Routed);
    }
}

#[derive(Clone)]
struct Routed;

/// Renders axum's bare 405 with the application's renderer.
///
/// axum adds the `Allow` header itself, after the layers, to whatever the fallback returns, so it
/// survives the replacement. This wraps the whole method router (fallback included), so it is the
/// one place that uses `layer` instead of `route_layer`.
pub(crate) fn with_rendered_405(route: MethodRouter, renderer: SharedRenderer) -> MethodRouter {
    route.layer(from_fn(move |req: Request, next: Next| {
        let renderer = renderer.clone();
        async move {
            let response = next.run(req).await;
            if !is_bare(&response, StatusCode::METHOD_NOT_ALLOWED) {
                return response;
            }
            let err = HttpError::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "method not allowed for this route",
            );
            renderer::respond(&*renderer, err, None)
        }
    }))
}

/// The application's fallback, for requests no route matches: the fallback of a router mounted at
/// `/` (an SPA's `index.html`, say), else a 404 in the application's error format.
///
/// It runs outside every module's layers and middleware, which only wrap that module's routes.
/// The mounted routers' routes are already in the application, inside their module's layers; here
/// they answer a bare 404, so a request that a global layer rewrote after routing cannot reach one
/// around those layers.
pub(crate) fn root_fallback(root_mounts: Vec<Router>, renderer: SharedRenderer) -> Router {
    let mut fallback = root_mounts.into_iter().fold(Router::new(), Router::merge);
    // `route_layer` panics on a router without routes, such as a mount that is only a fallback.
    if fallback.has_routes() {
        fallback = fallback.route_layer(from_fn(|_: Request, _: Next| async {
            StatusCode::NOT_FOUND.into_response()
        }));
    }
    fallback.layer(from_fn(move |req: Request, next: Next| {
        let renderer = renderer.clone();
        async move {
            let response = next.run(req).await;
            if !is_bare(&response, StatusCode::NOT_FOUND) {
                return response;
            }
            let err = HttpError::not_found("no route matches the request");
            renderer::respond(&*renderer, err, None)
        }
    }))
}

/// The outermost layer, around every other (panics included):
///
/// * renders, with the application's renderer, a bare error status that a tower layer or a
///   middleware answered with (a session store that failed, a timeout), so every error the
///   client gets is in the application's format; headers it set stay;
/// * warns about a [`Created`](crate::Created) whose location nothing resolved, because it was
///   not the answer of a controller handler;
/// * logs the `HttpError` behind every response that is still 5xx, exactly once.
pub(crate) fn finish(router: Router, renderer: SharedRenderer) -> Router {
    router.layer(from_fn(move |req: Request, next: Next| {
        let renderer = renderer.clone();
        async move {
            let mut response = next.run(req).await;
            if created::take_unresolved(&mut response) {
                tracing::warn!(
                    "a `Created` answer with a location relative to the route (`Created::child` or `Created::at`) was not the answer of a controller handler, so it has no `Location` header; use `Created::new`"
                );
            }
            if is_bare_error(&response) && response.extensions().get::<Routed>().is_none() {
                let status = response.status();
                let message = status
                    .canonical_reason()
                    .map_or_else(|| "error".to_owned(), str::to_lowercase);
                let (parts, _) = response.into_parts();
                let err = HttpError::new(status, message).with_response_headers(parts.headers);
                response = renderer::respond(&*renderer, err, None);
            }
            if response.status().is_server_error()
                && let Some(ErrorExtension(err)) = response.extensions().get::<ErrorExtension>()
            {
                err.log();
            }
            response
        }
    }))
}

pub(crate) fn with_middleware(router: Router, middleware: Arc<dyn ErasedMiddleware>) -> Router {
    router.layer(from_fn(move |req: Request, next: Next| {
        let middleware = middleware.clone();
        async move { middleware.handle(req, next).await }
    }))
}
