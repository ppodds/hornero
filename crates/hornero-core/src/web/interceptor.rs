use std::future::Future;
use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;

use super::chain::RouteChain;
use super::route::RouteContext;
use crate::error::HttpError;
use crate::util::BoxFuture;

/// Wraps a handler with route awareness: logging, timing, caching, response envelopes.
///
/// Nest's RxJS-based interceptors become a plain `async fn(req, next) -> Result<Response, HttpError>`.
/// An error from inside (an inner interceptor, an extractor, the handler) arrives as the
/// `HttpError` itself, already mapped by exception filters, with the original domain error still
/// its source: `?` passes it on untouched and `map_err` replaces it. It becomes a response only at
/// the renderer, so changes to an `Ok` response do not reach error responses. Interceptors run
/// after guards; global ones wrap controller ones, which wrap handler ones.
pub trait Interceptor: Send + Sync + 'static {
    /// Handles the request; call `next.handle(req).await` to run the inner stages and the handler.
    fn intercept(
        &self,
        ctx: &RouteContext,
        req: Request,
        next: CallHandler,
    ) -> impl Future<Output = Result<Response, HttpError>> + Send;
}

/// The rest of the route: inner interceptors, extractors and the handler. Nest's `CallHandler`.
///
/// hornero builds one for every interceptor it runs. To test an interceptor on its own, build one
/// with [`from_fn`](Self::from_fn).
pub struct CallHandler {
    inner: Inner,
}

/// The inner, `Send + Sync` boxed function a [`CallHandler::from_fn`] stands in with.
type InnerFn =
    Box<dyn FnOnce(Request) -> BoxFuture<'static, Result<Response, HttpError>> + Send + Sync>;

enum Inner {
    /// The route's own stages, from `index` on.
    Route {
        chain: Arc<RouteChain>,
        index: usize,
    },
    /// A stand-in for them.
    Fn(InnerFn),
}

impl CallHandler {
    pub(crate) fn new(chain: Arc<RouteChain>, index: usize) -> Self {
        Self {
            inner: Inner::Route { chain, index },
        }
    }

    /// A `CallHandler` whose [`handle`](Self::handle) calls `inner` in place of the rest of a
    /// route, to test an interceptor without an application: `inner` answers what the handler
    /// would, an `Ok` response or an `Err`.
    ///
    /// ```
    /// use hornero_core::{CallHandler, HttpError, Interceptor, RouteContext};
    /// use axum::extract::Request;
    /// use axum::http::{Method, StatusCode};
    /// use axum::response::{IntoResponse, Response};
    ///
    /// /// Answers 503 in place of any 500.
    /// struct Unavailable;
    ///
    /// impl Interceptor for Unavailable {
    ///     async fn intercept(
    ///         &self,
    ///         _ctx: &RouteContext,
    ///         req: Request,
    ///         next: CallHandler,
    ///     ) -> Result<Response, HttpError> {
    ///         next.handle(req).await.map_err(|err| match err.status() {
    ///             StatusCode::INTERNAL_SERVER_ERROR => HttpError::new(StatusCode::SERVICE_UNAVAILABLE, "try again"),
    ///             _ => err,
    ///         })
    ///     }
    /// }
    ///
    /// # tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
    /// let route = RouteContext::new(Method::GET, "/");
    /// let failing = CallHandler::from_fn(|_req| async { Err(HttpError::internal("boom")) });
    /// let err = Unavailable.intercept(&route, Request::default(), failing).await.unwrap_err();
    /// assert_eq!(err.status(), StatusCode::SERVICE_UNAVAILABLE);
    ///
    /// let fine = CallHandler::from_fn(|_req| async { Ok(StatusCode::OK.into_response()) });
    /// let response = Unavailable.intercept(&route, Request::default(), fine).await.unwrap();
    /// assert_eq!(response.status(), StatusCode::OK);
    /// # });
    /// ```
    pub fn from_fn<F, Fut>(inner: F) -> Self
    where
        F: FnOnce(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Response, HttpError>> + Send + 'static,
    {
        Self {
            inner: Inner::Fn(Box::new(move |req| Box::pin(inner(req)))),
        }
    }

    /// Runs the inner interceptors, the extractors and the handler.
    pub fn handle(self, req: Request) -> impl Future<Output = Result<Response, HttpError>> + Send {
        match self.inner {
            Inner::Route { chain, index } => chain.run_from(index, req),
            Inner::Fn(inner) => inner(req),
        }
    }
}

#[doc(hidden)]
pub trait ErasedInterceptor: Send + Sync {
    fn intercept<'a>(
        &'a self,
        ctx: &'a RouteContext,
        req: Request,
        next: CallHandler,
    ) -> BoxFuture<'a, Result<Response, HttpError>>;
}

impl<I: Interceptor> ErasedInterceptor for I {
    fn intercept<'a>(
        &'a self,
        ctx: &'a RouteContext,
        req: Request,
        next: CallHandler,
    ) -> BoxFuture<'a, Result<Response, HttpError>> {
        Box::pin(Interceptor::intercept(self, ctx, req, next))
    }
}
