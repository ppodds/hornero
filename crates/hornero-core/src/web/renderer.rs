//! The application's error format: how every [`HttpError`] hornero answers with becomes a
//! response.

use std::sync::Arc;

use axum::response::Response;

use super::route::RouteContext;
use crate::error::{ErrorExtension, HttpError};

/// The application's error format, written once: it renders every error hornero answers with.
///
/// Registered with [`Hornero::error_renderer::<R>()`](crate::Hornero::error_renderer) and resolved
/// in the root module like the guards registered there, so it may depend on providers (the
/// environment, to decide whether to show details, say). Without one, errors render as RFC 9457
/// `application/problem+json` ([`ProblemJson`]).
///
/// It renders the errors of routes, after exception filters mapped them, and the answers no route
/// gives: the 404 of a request no route matches, the 405 of a method a route does not accept, the
/// 500 of a panic and the 503 of a request cancelled at shutdown. `route` tells them apart: it is
/// `None` for the latter. Responses a middleware builds itself are its own and are not rendered.
///
/// hornero then adds the error's headers (`WWW-Authenticate`, say) to the response and keeps the
/// error in its extensions, for middleware ([`HttpError::in_response`]) and the 5xx log. axum adds
/// the `Allow` header of a 405 after rendering, so it is on the response but not on the error. The
/// renderer must not panic: it also renders the panics of handlers.
///
/// ```ignore
/// #[derive(Injectable)]
/// struct HouseFormat {
///     env: Arc<Environment>,
/// }
///
/// impl ErrorRenderer for HouseFormat {
///     fn render(&self, err: &HttpError, route: Option<&RouteContext>) -> Response {
///         let handler = route.map(|route| route.handler());
///         let body = json!({ "error": err.message(), "handler": handler });
///         (err.status(), Json(body)).into_response()
///     }
/// }
///
/// Hornero::new(AppModule).error_renderer::<HouseFormat>()
/// ```
pub trait ErrorRenderer: Send + Sync + 'static {
    /// The response for `err`. `route` is the route that answered with it, or `None` for the
    /// 404, 405, panic and shutdown answers no route gives.
    fn render(&self, err: &HttpError, route: Option<&RouteContext>) -> Response;
}

/// hornero's default error format: RFC 9457 `application/problem+json`, as
/// [`HttpError::render`] writes it. A renderer can delegate to it for the errors it leaves alone.
pub struct ProblemJson;

impl ErrorRenderer for ProblemJson {
    fn render(&self, err: &HttpError, _route: Option<&RouteContext>) -> Response {
        err.render()
    }
}

/// The renderer every answer of one application goes through.
pub(crate) type SharedRenderer = Arc<dyn ErrorRenderer>;

/// Renders `err` and finishes the response as for every error hornero answers with: the error's
/// headers on top, and the error itself in the extensions.
pub(crate) fn respond(
    renderer: &dyn ErrorRenderer,
    err: HttpError,
    route: Option<&RouteContext>,
) -> Response {
    let mut response = renderer.render(&err, route);
    response.headers_mut().extend(err.headers().clone());
    response
        .extensions_mut()
        .insert(ErrorExtension(Arc::new(err)));
    response
}
