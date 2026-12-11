use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::lifecycle::Hook;
use crate::util::BoxError;

/// One field a request fails on: an entry of the `errors` of a 422 from
/// [`HttpError::validation`].
///
/// `path` locates the field in the input as garde does, with dots and indices
/// (`split.shares[1].amount`), and is empty for the input as a whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError {
    path: String,
    message: String,
}

impl FieldError {
    /// The field at `path` fails with `message`.
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }

    /// The same error in the input that holds this one under `parent`: `value` within `split` is
    /// `split.value`, `[0]` within `shares` is `shares[0]`, and the whole input within `split` is
    /// `split`.
    pub fn within(mut self, parent: &str) -> Self {
        self.path = match self.path.as_str() {
            "" => parent.to_owned(),
            _ if parent.is_empty() => self.path,
            path if path.starts_with('[') => format!("{parent}{path}"),
            path => format!("{parent}.{path}"),
        };
        self
    }

    /// Where the field is, such as `split.shares[1].amount`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What is wrong with it.
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// An error that renders as an HTTP response. hornero's replacement for Nest's `HttpException`.
///
/// Built with a status (`HttpError::not_found`, say), it is an answer and renders as is. Any
/// `std::error::Error` converts into one through `?`, carrying the original as a domain error: the
/// [`ExceptionFilter`](crate::ExceptionFilter) for its type maps it, Nest's `@Catch(TodoError)`.
/// Without one it stays a 500 whose source (logged, never sent to the client) is the original
/// error. axum's own rejections keep their status.
///
/// Within a route the error travels as a value, through guards, interceptors and the handler, and
/// becomes a response once: through the application's [`ErrorRenderer`](crate::ErrorRenderer), or
/// as RFC 9457 `application/problem+json` by default. The response keeps the error in its
/// extensions, for [`in_response`](Self::in_response) and for logging the final 5xx.
pub struct HttpError {
    status: StatusCode,
    message: Cow<'static, str>,
    details: Option<Value>,
    source: Option<BoxError>,
    // Boxed: a `HeaderMap` inline would make every `Result<_, HttpError>` large.
    headers: Box<HeaderMap>,
    /// The type of the domain error `?` converted, until an exception filter maps it.
    raised: Option<&'static str>,
}

impl HttpError {
    /// An error with any status. `message` is sent to the client as the problem's `detail`.
    pub fn new(status: StatusCode, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            status,
            message: message.into(),
            details: None,
            source: None,
            headers: Box::default(),
            raised: None,
        }
    }

    /// 400 Bad Request.
    pub fn bad_request(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    /// 401 Unauthorized, carrying `WWW-Authenticate: Bearer`; replace the challenge with
    /// [`with_header`](Self::with_header). For a scheme with no challenge to give (a session
    /// cookie, say), build the 401 with [`new`](Self::new) instead, which adds no header.
    pub fn unauthorized(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message)
            .with_header(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"))
    }

    /// 403 Forbidden.
    pub fn forbidden(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }

    /// 404 Not Found.
    pub fn not_found(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    /// 409 Conflict.
    pub fn conflict(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }

    /// 422 Unprocessable Entity.
    pub fn unprocessable(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, message)
    }

    /// 422 "validation failed", listing what is wrong with each field under `errors`: the answer
    /// `Valid<E>` gives when validation fails, for a service that finds out later (a payer who is
    /// not a member, shares that do not add up) to answer the same way.
    pub fn validation(errors: impl IntoIterator<Item = FieldError>) -> Self {
        Self::unprocessable("validation failed")
            .with_details(errors.into_iter().collect::<Vec<_>>())
    }

    /// 500 Internal Server Error.
    pub fn internal(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    /// Wraps an arbitrary error as a 500, keeping it as the (private) source. Unlike `?` and
    /// [`raise`](Self::raise), this is the answer: exception filters do not see it.
    pub fn from_boxed(source: BoxError) -> Self {
        Self::internal("internal server error").with_source(source)
    }

    /// Raises `err` as `?` does, for errors `?` cannot convert: a [`BoxError`], or anything else
    /// that converts into one. Write `.map_err(HttpError::raise)?`.
    ///
    /// The exception filter for the type inside the box maps it, a typed `Box<TodoError>`'s too;
    /// without one it stays a 500 whose source is the original error. An axum rejection inside
    /// the box keeps its status and is an answer, as with `?`. Unlike
    /// [`from_boxed`](Self::from_boxed), which answers with a 500 right away, filters see the
    /// error.
    ///
    /// An `anyhow::Error` converts too, but anyhow boxes its own wrapper rather than the error
    /// inside, so no filter matches it: downcast it first (`err.downcast::<TodoError>()`) and
    /// raise the typed error for a filter to map it.
    pub fn raise<E: Into<BoxError>>(err: E) -> Self {
        // The box hides the type inside it, so the log names it generically.
        let raised = if std::any::type_name::<E>() == std::any::type_name::<BoxError>() {
            "boxed error"
        } else {
            std::any::type_name::<E>()
        };
        Self::raised(err.into(), raised)
    }

    /// A raised error: an axum rejection keeps its status as an answer; anything else is a 500
    /// for the filter of its type to map.
    fn raised(err: BoxError, raised: &'static str) -> Self {
        if let Some(answer) = Self::axum_rejection(err.as_ref()) {
            return answer.with_source(err);
        }
        let mut this = Self::internal("internal server error").with_source(err);
        this.raised = Some(raised);
        this
    }

    /// Reads a rejection that an axum extractor turned into a response: the `HttpError` it
    /// carries (a `Rejection = HttpError` extractor, or one that renders through `HttpError`),
    /// with the headers and status the response added around it; otherwise a new error with the
    /// response's status, body text and headers. A response that is neither 4xx nor 5xx (a
    /// redirect to a login page, say) is not an error and comes back as `Err`, to send as is.
    ///
    /// This is how hornero reads the rejections of handler parameters. An extractor that wraps
    /// another one, as `hornero-validation`'s `Valid` does, uses it to treat the inner rejection
    /// the same way.
    #[allow(
        clippy::result_large_err,
        reason = "the response is the caller's to send, as with axum's own `Result<_, Response>`"
    )]
    pub async fn from_rejection(mut response: Response) -> Result<HttpError, Response> {
        if let Some(err) = HttpError::take_from(&mut response) {
            return Ok(err);
        }
        let status = response.status();
        if !(status.is_client_error() || status.is_server_error()) {
            return Err(response);
        }
        let (parts, body) = response.into_parts();
        // An encoded body (gzip, say) is not text.
        let text = if parts.headers.contains_key(header::CONTENT_ENCODING) {
            None
        } else {
            axum::body::to_bytes(body, 64 * 1024).await.ok()
        };
        let message = match text {
            Some(bytes) if !bytes.is_empty() => String::from_utf8_lossy(&bytes).into_owned(),
            _ => status
                .canonical_reason()
                .unwrap_or("invalid request")
                .to_owned(),
        };
        Ok(HttpError::new(status, message).with_response_headers(parts.headers))
    }

    /// Structured details rendered under `errors` (validation failures, for example).
    pub fn with_details(mut self, details: impl Serialize) -> Self {
        self.details = match serde_json::to_value(details) {
            Ok(value) => Some(value),
            Err(err) => {
                // Details are best-effort, but a silently missing `errors` member is hard to debug.
                tracing::warn!(error = %err, "HttpError details failed to serialize and were dropped");
                None
            }
        };
        self
    }

    /// Sets a response header, replacing any existing value for `name`. Headers travel with the
    /// error: hornero adds them to whatever response the renderer builds.
    pub fn with_header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.insert(name, value);
        self
    }

    /// The underlying cause: logged with 5xx errors, never sent to the client.
    pub fn with_source(mut self, source: impl Into<BoxError>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// The response status.
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// The client-facing message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The structured details, if any.
    pub fn details(&self) -> Option<&Value> {
        self.details.as_ref()
    }

    /// The response headers set with [`with_header`](Self::with_header) (plus the default
    /// `WWW-Authenticate` of [`unauthorized`](Self::unauthorized)).
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// The underlying cause, if any.
    pub fn source(&self) -> Option<&(dyn std::error::Error + Send + Sync + 'static)> {
        self.source.as_deref()
    }

    /// The underlying cause as an `E`, when it is one: the error `?` converted, or the one passed
    /// to [`from_boxed`](Self::from_boxed) or [`with_source`](Self::with_source). A `Box<E>` (an
    /// error a service boxes to keep its `Result` small) is an `E` here, as for exception filters.
    pub fn downcast_ref<E: std::error::Error + 'static>(&self) -> Option<&E> {
        unboxed(self.source.as_deref()?)
    }

    /// Whether the underlying cause is an `E`; see [`downcast_ref`](Self::downcast_ref).
    pub fn is<E: std::error::Error + 'static>(&self) -> bool {
        self.downcast_ref::<E>().is_some()
    }

    /// The error `response` was rendered from, if any.
    ///
    /// For [`Middleware`](crate::Middleware), which wraps routes and only sees their responses:
    /// every error hornero answers with is here (a route's, after filters mapped it, and the 404,
    /// 405, panic and shutdown answers no route gives). An [`Interceptor`](crate::Interceptor)
    /// receives the error itself from `next.handle`.
    pub fn in_response(response: &Response) -> Option<&HttpError> {
        let ErrorExtension(err) = response.extensions().get::<ErrorExtension>()?;
        Some(err)
    }

    /// The RFC 9457 problem document used by the default rendering.
    pub fn to_problem(&self) -> Value {
        let mut problem = json!({
            "type": "about:blank",
            "title": self.status.canonical_reason().unwrap_or("Error"),
            "status": self.status.as_u16(),
            "detail": self.message,
        });
        if let Some(details) = &self.details {
            problem["errors"] = details.clone();
        }
        problem
    }

    /// Whether this carries a domain error no exception filter has mapped yet.
    pub(crate) fn is_raised(&self) -> bool {
        self.raised.is_some()
    }

    /// A filter's answer for `origin`. The original error becomes its source, replacing any the
    /// answer set, so `is` and `downcast_ref` find it whatever the filter returned; and the answer
    /// is never mapped again, even when the filter built it with `HttpError::from`.
    ///
    /// The headers added around `origin` (by a tuple, or `with_header`) stay, winning over the
    /// answer's as a tuple around it would: the filter only sees the domain error, so it could not
    /// keep them itself. The status is the filter's.
    pub(crate) fn caused_by(mut self, mut origin: HttpError) -> Self {
        if let Some(source) = origin.source.take() {
            self.source = Some(source);
        }
        self.headers.extend(*origin.headers);
        self.raised = None;
        self
    }

    /// Takes back the error a response was rendered from, so it travels as a value again, with
    /// what the response added around it: the headers and status of a `(headers, HttpError)` or
    /// `(StatusCode, HttpError)` tuple.
    pub(crate) fn take_from(response: &mut Response) -> Option<HttpError> {
        let ErrorExtension(err) = response.extensions_mut().remove::<ErrorExtension>()?;
        match Arc::try_unwrap(err) {
            Ok(mut err) => {
                err.status = response.status();
                Some(err.with_response_headers(std::mem::take(response.headers_mut())))
            }
            Err(shared) => {
                response.extensions_mut().insert(ErrorExtension(shared));
                None
            }
        }
    }

    /// Adds the headers of a response the error is taken from, repeated values included. What
    /// describes the old body (`Content-Type`, `Content-Length`, `Content-Encoding`) stays behind:
    /// the renderer writes a new one.
    pub(crate) fn with_response_headers(mut self, mut headers: HeaderMap) -> Self {
        headers.remove(header::CONTENT_TYPE);
        headers.remove(header::CONTENT_LENGTH);
        headers.remove(header::CONTENT_ENCODING);
        self.headers.extend(headers);
        self
    }

    /// Logs the error with its source chain. hornero's router calls this for responses that are
    /// still 5xx after exception filters ran.
    pub(crate) fn log(&self) {
        let chain = self.source.as_deref().map(source_chain);
        if let Some(raised) = self.raised {
            tracing::error!(
                status = %self.status,
                error = %chain.unwrap_or_default(),
                "unhandled {raised}: {}",
                unhandled_hint(raised),
            );
            return;
        }
        match chain {
            Some(chain) => {
                tracing::error!(status = %self.status, error = %chain, "{}", self.message)
            }
            None => tracing::error!(status = %self.status, "{}", self.message),
        }
    }
}

/// What to do about a raised error of the type `raised` that no filter mapped.
fn unhandled_hint(raised: &str) -> &'static str {
    match raised {
        // With hornero's feature on, these are answers and never raised: only axum's is on.
        raised if raised.starts_with("axum::extract::multipart::") => {
            "enable hornero's `multipart` feature for axum's multipart errors to keep their status"
        }
        // `raise` boxes anyhow's wrapper, not the error inside it.
        "anyhow::Error" => {
            "anyhow hides the error's type from filters; downcast it (`err.downcast::<E>()`) and raise the typed error for an ExceptionFilter to choose the status"
        }
        // Boxed into std's private string error type, which no filter can name.
        "&str" | "alloc::string::String" => {
            "a message has no type for a filter to match; raise a typed error, or answer with `HttpError::internal`"
        }
        _ => "add an ExceptionFilter for it to choose the status",
    }
}

/// `err` as an `E`, or the `E` in a `Box<E>`: `?` and `raise` box a `Box<E>` again rather than
/// unwrap it, so a filter for `E` would not find it otherwise.
pub(crate) fn unboxed<'a, E: std::error::Error + 'static>(
    err: &'a (dyn std::error::Error + 'static),
) -> Option<&'a E> {
    err.downcast_ref::<E>()
        .or_else(|| err.downcast_ref::<Box<E>>().map(|boxed| &**boxed))
}

/// `err` and each of its causes, separated by `: `.
fn source_chain(err: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    let mut chain = err.to_string();
    let mut cause = err.source();
    while let Some(err) = cause {
        chain.push_str(": ");
        chain.push_str(&err.to_string());
        cause = err.source();
    }
    chain
}

/// What `?` does: carries `err` to the exception filter for its type, as a 500 until one maps it.
/// axum's own rejections are answers instead, with their status, as when axum extracts them from
/// a handler parameter: no filter sees them either way. So are the errors of reading a
/// `Multipart` body, with the `multipart` feature. [`HttpError::raise`] does the same for errors
/// that are not an `E` here, such as a [`BoxError`].
impl<E: std::error::Error + Send + Sync + 'static> From<E> for HttpError {
    fn from(err: E) -> Self {
        Self::raised(Box::new(err), std::any::type_name::<E>())
    }
}

impl HttpError {
    /// axum's own rejections know their status: `Query::from_request_parts(..).await?` inside an
    /// `Extractor` answers 400, as the same extractor in a handler does. So does a rejection's
    /// variant forwarded on its own (`FailedToDeserializeQueryString`, say), and, with the
    /// `multipart` feature, the errors of reading a `Multipart` body (400, or 413 past the body
    /// limit). The types of axum's other optional features (`ws`) are not visible here: a filter
    /// maps them.
    fn axum_rejection(err: &(dyn std::error::Error + 'static)) -> Option<Self> {
        use axum::extract::rejection::*;
        macro_rules! known {
            ($($ty:ty),* $(,)?) => {
                $(if let Some(rejection) = unboxed::<$ty>(err) {
                    return Some(Self::new(rejection.status(), rejection.body_text()));
                })*
            };
        }
        // What extractors reject with.
        known!(
            JsonRejection,
            QueryRejection,
            FormRejection,
            RawFormRejection,
            PathRejection,
            RawPathParamsRejection,
            ExtensionRejection,
            MatchedPathRejection,
            NestedPathRejection,
            BytesRejection,
            StringRejection,
            FailedToBufferBody,
        );
        // Their variants.
        known!(
            JsonDataError,
            JsonSyntaxError,
            MissingJsonContentType,
            FailedToDeserializeQueryString,
            InvalidFormContentType,
            FailedToDeserializeForm,
            FailedToDeserializeFormBody,
            FailedToDeserializePathParams,
            InvalidUtf8InPathParam,
            MissingPathParams,
            MissingExtension,
            MatchedPathMissing,
            LengthLimitError,
            UnknownBodyError,
            InvalidUtf8,
        );
        #[cfg(feature = "multipart")]
        {
            use axum::extract::multipart::{InvalidBoundary, MultipartError, MultipartRejection};
            known!(MultipartRejection, InvalidBoundary, MultipartError);
        }
        None
    }
}

impl fmt::Debug for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpError")
            .field("status", &self.status)
            .field("message", &self.message)
            .field("details", &self.details)
            .field("source", &self.source)
            .finish()
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.status, self.message)
    }
}

/// Attached to responses produced from an [`HttpError`], so the error can be taken back as a value
/// (a handler's answer, an axum rejection), read by middleware and logged.
#[derive(Clone)]
pub(crate) struct ErrorExtension(pub(crate) Arc<HttpError>);

impl HttpError {
    /// Renders the default problem+json body without consuming the error.
    pub fn render(&self) -> Response {
        let mut response = (
            self.status,
            [(header::CONTENT_TYPE, "application/problem+json")],
            self.to_problem().to_string(),
        )
            .into_response();
        response.headers_mut().extend(self.headers.as_ref().clone());
        response
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let mut response = self.render();
        response
            .extensions_mut()
            .insert(ErrorExtension(Arc::new(self)));
        response
    }
}

/// Everything that went wrong while bootstrapping, reported together.
pub struct BootError {
    problems: Vec<Problem>,
}

/// One bootstrap problem. Rendered with a hint where hornero can guess the fix.
#[derive(Debug)]
#[non_exhaustive]
pub enum Problem {
    /// A dependency is not visible from the consumer's module.
    MissingDependency {
        /// The component that declares the dependency, with its module.
        consumer: String,
        /// Short type name of the missing dependency, with its qualifier (`Pool@Primary`) if any.
        dependency: String,
        /// How to make it visible: which module provides it, and what to import or export.
        hint: String,
    },
    /// A dependency is visible from several sources at the same level.
    AmbiguousDependency {
        /// The component that declares the dependency, with its module.
        consumer: String,
        /// Short type name of the dependency.
        dependency: String,
        /// Every provider it could resolve to.
        candidates: Vec<String>,
        /// How to settle it: import one source only, or, for instances of one module type, share
        /// one instance or give each instance's providers a type of its own.
        hint: String,
    },
    /// A module re-exports (`export_module`) several modules that export different providers of
    /// one type.
    AmbiguousReexport {
        /// The re-exporting module.
        module: String,
        /// Short type name of the re-exported type.
        dependency: String,
        /// Every provider it could resolve to.
        candidates: Vec<String>,
        /// How to settle it: provide and export the type in the re-exporting module, or re-export
        /// one source only; for instances of one module type, share one instance or give each
        /// instance's providers a type of its own.
        hint: String,
    },
    /// A module registers the same type, under the same qualifier, twice.
    DuplicateProvider {
        /// Short type name of the provider, with its qualifier if any.
        provider: String,
        /// The module registering it.
        module: String,
    },
    /// One list of enhancers names the same enhancer twice, so it would run twice: the global
    /// guards registered on `Hornero`, a controller's or a handler's guards, a module's
    /// middlewares, or the `AppGuard<G>` tokens of one module, say.
    DuplicateEnhancer {
        /// The enhancer, or the token that registers it (`AppGuard<AuthGuard>`).
        enhancer: String,
        /// The list, such as `the guards of TodoController::find`.
        list: String,
    },
    /// Providers depend on each other in a cycle.
    CircularDependency {
        /// The cycle, starting and ending at the same provider.
        path: Vec<String>,
    },
    /// Modules import each other in a cycle.
    CircularImport {
        /// The cycle, starting and ending at the same module.
        path: Vec<String>,
    },
    /// A module exports a type it neither provides nor imports.
    InvalidExport {
        /// The exporting module.
        module: String,
        /// Short type name of the export.
        export: String,
    },
    /// A module re-exports a module it does not import.
    InvalidModuleExport {
        /// The exporting module.
        module: String,
        /// Short type name of the re-exported module.
        export: String,
    },
    /// A module that carries data is imported more than once without declaring its
    /// [`Identity`](crate::Identity), so hornero cannot tell whether the imports are one module.
    UndeclaredModuleIdentity {
        /// The module.
        module: String,
        /// The module performing each import, `None` for the application root.
        imported_by: Vec<Option<String>>,
    },
    /// Several instances of one module type declare the same global enhancer, which would run
    /// once per instance on every route.
    DuplicateGlobalEnhancer {
        /// The registration, such as `AppGuard<AuthGuard>`.
        enhancer: String,
        /// The module type.
        module: String,
        /// The instances declaring it.
        instances: Vec<String>,
    },
    /// A component is transient but needs a single instance: a provider with hooks, or a controller.
    ScopeViolation {
        /// The offending component, with its module.
        item: String,
        /// What is wrong, e.g. `has lifecycle hooks but is transient; hooks only run on singletons`.
        reason: String,
    },
    /// An override replaces a type that no module provides, or an enhancer nothing uses.
    UnusedOverride {
        /// Short type name of the overridden type or enhancer.
        provider: String,
    },
    /// A provider registration that is itself malformed, such as `with_hooks::<T>()` on a provider
    /// of another type, or a transient value.
    InvalidProvider {
        /// The provider, with its module.
        provider: String,
        /// What is wrong with it.
        reason: String,
        /// How to fix it.
        hint: String,
    },
    /// A route axum cannot serve: `:param` path syntax, an unsupported method, or a path axum rejects.
    InvalidRoute {
        /// The handler, as `Controller::method`.
        handler: String,
        /// What is wrong with the route.
        reason: String,
    },
    /// A route takes the proof of a [`ProofGuard`](crate::ProofGuard) that does not run before
    /// what takes it: a handler's [`Guarded<G>`](crate::Guarded) parameter, or a guard that
    /// [`requires`](crate::Guard::requires) it.
    MissingGuard {
        /// The handler, as `Controller::method`.
        handler: String,
        /// Short type name of the guard whose proof is taken.
        guard: String,
        /// What takes the proof, such as `its parameter `Guarded<SessionGuard>``.
        required_by: String,
        /// How to fix it.
        hint: String,
    },
    /// Two handlers serve the same method and path.
    DuplicateRoute {
        /// The HTTP method.
        method: String,
        /// The full path, including prefixes.
        path: String,
        /// The handler registered first.
        first: String,
        /// The handler registered second.
        second: String,
    },
    /// A singleton failed to construct while the application booted.
    Construction {
        /// The provider, with its module.
        item: String,
        /// The error its constructor or factory returned.
        source: BoxError,
    },
    /// A lifecycle hook returned an error.
    Hook {
        /// The provider, with its module.
        item: String,
        /// The hook that failed.
        hook: Hook,
        /// The error the hook returned.
        source: BoxError,
    },
}

impl BootError {
    pub(crate) fn new(problems: Vec<Problem>) -> Self {
        debug_assert!(!problems.is_empty());
        Self { problems }
    }

    /// Every problem found, in the order they were detected.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }
}

impl Problem {
    fn title(&self) -> &'static str {
        match self {
            Problem::MissingDependency { .. } => "missing dependency",
            Problem::AmbiguousDependency { .. } => "ambiguous dependency",
            Problem::AmbiguousReexport { .. } => "ambiguous re-export",
            Problem::DuplicateProvider { .. } => "duplicate provider",
            Problem::DuplicateEnhancer { .. } => "duplicate enhancer",
            Problem::CircularDependency { .. } => "circular dependency",
            Problem::CircularImport { .. } => "circular module import",
            Problem::InvalidExport { .. } | Problem::InvalidModuleExport { .. } => "invalid export",
            Problem::UndeclaredModuleIdentity { .. } => "module imported more than once",
            Problem::DuplicateGlobalEnhancer { .. } => "duplicate global enhancer",
            Problem::ScopeViolation { .. } => "scope violation",
            Problem::UnusedOverride { .. } => "unused override",
            Problem::InvalidProvider { .. } => "invalid provider",
            Problem::InvalidRoute { .. } => "invalid route",
            Problem::MissingGuard { .. } => "missing guard",
            Problem::DuplicateRoute { .. } => "duplicate route",
            Problem::Construction { .. } => "provider construction failed",
            Problem::Hook { .. } => "lifecycle hook failed",
        }
    }

    fn write_body(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const INDENT: &str = "    ";
        match self {
            Problem::MissingDependency {
                consumer,
                dependency,
                hint,
            } => {
                writeln!(
                    f,
                    "{INDENT}{consumer} requires `{dependency}`, but no provider of it is visible there."
                )?;
                writeln!(f, "{INDENT}hint: {hint}")
            }
            Problem::AmbiguousDependency {
                consumer,
                dependency,
                candidates,
                hint,
            } => {
                writeln!(
                    f,
                    "{INDENT}{consumer} requires `{dependency}`, which is visible from several sources:"
                )?;
                for candidate in candidates {
                    writeln!(f, "{INDENT}  - {candidate}")?;
                }
                writeln!(f, "{INDENT}hint: {hint}")
            }
            Problem::AmbiguousReexport {
                module,
                dependency,
                candidates,
                hint,
            } => {
                writeln!(
                    f,
                    "{INDENT}{module} re-exports `{dependency}` from several sources that provide different instances:"
                )?;
                for candidate in candidates {
                    writeln!(f, "{INDENT}  - {candidate}")?;
                }
                writeln!(f, "{INDENT}hint: {hint}")
            }
            Problem::DuplicateProvider { provider, module } => {
                writeln!(
                    f,
                    "{INDENT}`{provider}` is registered more than once in {module}."
                )?;
                writeln!(
                    f,
                    "{INDENT}hint: register each instance under its own qualifier (`.qualified::<Q>()`), or use a newtype."
                )
            }
            Problem::DuplicateEnhancer { enhancer, list } => {
                writeln!(
                    f,
                    "{INDENT}`{enhancer}` is listed more than once in {list}."
                )?;
                writeln!(
                    f,
                    "{INDENT}hint: list it once; a repeated guard, interceptor or middleware would run twice for each request, and a repeated filter would never be reached. Lists at different levels, such as a controller's guards and a handler's, may name the same enhancer."
                )
            }
            Problem::CircularDependency { path } => {
                writeln!(f, "{INDENT}{}", path.join(" -> "))?;
                writeln!(
                    f,
                    "{INDENT}hint: hornero has no forwardRef; extract the shared logic into a new provider, or decouple with events or channels."
                )
            }
            Problem::CircularImport { path } => {
                writeln!(f, "{INDENT}{}", path.join(" -> "))?;
                writeln!(
                    f,
                    "{INDENT}hint: move the shared providers into a separate module that both modules import."
                )
            }
            Problem::InvalidExport { module, export } => {
                writeln!(
                    f,
                    "{INDENT}{module} exports `{export}`, but neither provides nor imports it."
                )?;
                writeln!(
                    f,
                    "{INDENT}hint: register it in `providers`, or import the module that exports it."
                )
            }
            Problem::InvalidModuleExport { module, export } => {
                writeln!(
                    f,
                    "{INDENT}{module} re-exports the module `{export}`, but does not import it."
                )?;
                writeln!(f, "{INDENT}hint: import `{export}` in {module}.")
            }
            Problem::UndeclaredModuleIdentity {
                module,
                imported_by,
            } => {
                let imports: Vec<String> = imported_by
                    .iter()
                    .map(|importer| match importer {
                        Some(importer) => format!("by {importer}"),
                        None => "as the application root".into(),
                    })
                    .collect();
                writeln!(
                    f,
                    "{INDENT}{module} carries data and is imported more than once: {}.",
                    imports.join(", ")
                )?;
                writeln!(
                    f,
                    "{INDENT}hint: say how its imports relate in `Module::identity`: `Identity::Instance` makes each import a module of its own (Nest's `forRoot`), `Identity::key(..)` merges imports with equal keys, and `Identity::Type` keeps the first import only."
                )
            }
            Problem::DuplicateGlobalEnhancer {
                enhancer,
                module,
                instances,
            } => {
                writeln!(
                    f,
                    "{INDENT}`{enhancer}` is declared by several instances of {module}, so it would run once per instance on every route:"
                )?;
                for instance in instances {
                    writeln!(f, "{INDENT}  - {instance}")?;
                }
                writeln!(
                    f,
                    "{INDENT}hint: declare it in a module imported once, such as the root module, or merge the instances with `Module::identity`."
                )
            }
            Problem::ScopeViolation { item, reason } => writeln!(f, "{INDENT}{item} {reason}."),
            Problem::UnusedOverride { provider } => {
                writeln!(
                    f,
                    "{INDENT}an override was registered for `{provider}`, but no module provides or uses it."
                )
            }
            Problem::InvalidProvider {
                provider,
                reason,
                hint,
            } => {
                writeln!(f, "{INDENT}{provider} is registered incorrectly: {reason}.")?;
                writeln!(f, "{INDENT}hint: {hint}")
            }
            Problem::InvalidRoute { handler, reason } => writeln!(f, "{INDENT}{handler} {reason}."),
            Problem::MissingGuard {
                handler,
                guard,
                required_by,
                hint,
            } => {
                writeln!(
                    f,
                    "{INDENT}{handler}: {required_by} takes the proof of `{guard}`, but `{guard}` does not run before it on this route."
                )?;
                writeln!(f, "{INDENT}hint: {hint}.")
            }
            Problem::DuplicateRoute {
                method,
                path,
                first,
                second,
            } => writeln!(
                f,
                "{INDENT}{method} {path} is handled by both {first} and {second}."
            ),
            Problem::Construction { item, source } => {
                writeln!(f, "{INDENT}{item} failed to construct: {source}")
            }
            Problem::Hook { item, hook, source } => {
                writeln!(f, "{INDENT}{item} failed in {hook}: {source}")
            }
        }
    }
}

/// Writes `"{headline}: N problem(s)"` followed by every problem, numbered.
fn write_problems(f: &mut fmt::Formatter<'_>, headline: &str, problems: &[Problem]) -> fmt::Result {
    let count = problems.len();
    writeln!(
        f,
        "{headline}: {count} problem{}",
        if count == 1 { "" } else { "s" }
    )?;
    for (index, problem) in problems.iter().enumerate() {
        writeln!(f)?;
        writeln!(f, "[{}] {}", index + 1, problem.title())?;
        problem.write_body(f)?;
    }
    Ok(())
}

impl fmt::Display for BootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_problems(f, "failed to bootstrap application", &self.problems)
    }
}

impl fmt::Debug for BootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for BootError {}

/// The application failed to shut down cleanly: one or more `on_module_destroy` or
/// `on_application_shutdown` hooks returned an error. Every hook still ran.
pub struct ShutdownError {
    problems: Vec<Problem>,
}

impl ShutdownError {
    pub(crate) fn new(problems: Vec<Problem>) -> Self {
        debug_assert!(!problems.is_empty());
        Self { problems }
    }

    /// Every hook failure, in the order they happened.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }
}

impl fmt::Display for ShutdownError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_problems(f, "failed to shut down application", &self.problems)
    }
}

impl fmt::Debug for ShutdownError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for ShutdownError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unhandled_hint_names_what_no_filter_can_match() {
        assert!(unhandled_hint("anyhow::Error").contains("downcast"));
        assert!(unhandled_hint(std::any::type_name::<&str>()).contains("typed error"));
        assert!(unhandled_hint(std::any::type_name::<String>()).contains("typed error"));
        assert!(unhandled_hint("my_app::TodoError").contains("add an ExceptionFilter"));
    }

    #[derive(Debug)]
    struct DiskFull;

    impl fmt::Display for DiskFull {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("disk full on /var")
        }
    }

    impl std::error::Error for DiskFull {}

    #[test]
    fn std_errors_become_500s_that_keep_their_source_private() {
        let err: HttpError = DiskFull.into();
        assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(err.message(), "internal server error");
        assert!(err.is::<DiskFull>());
        assert!(!err.is::<std::io::Error>());
        assert_eq!(err.source().unwrap().to_string(), "disk full on /var");
        assert!(!err.to_problem().to_string().contains("/var"));
    }

    #[test]
    fn raised_boxes_are_domain_errors_of_the_type_inside() {
        let boxed: BoxError = Box::new(DiskFull);
        let err = HttpError::raise(boxed);
        assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(err.is_raised());
        assert_eq!(err.raised, Some("boxed error"));
        assert!(err.is::<DiskFull>());

        // Anything else that converts into a box keeps its type name.
        assert_eq!(
            HttpError::raise(DiskFull).raised,
            HttpError::from(DiskFull).raised
        );

        // `from_boxed` is the answer instead.
        assert!(!HttpError::from_boxed(Box::new(DiskFull)).is_raised());
    }

    #[test]
    fn a_typed_box_is_the_error_inside_it() {
        // `?` and `raise` box a `Box<DiskFull>` again; it still reads as a `DiskFull`.
        let err = HttpError::from(Box::new(DiskFull));
        assert!(err.is_raised());
        assert!(err.is::<DiskFull>());
        assert!(HttpError::raise(Box::new(DiskFull)).is::<DiskFull>());

        // So does an axum rejection in a typed box: it keeps its status.
        let rejection = Box::new(axum::extract::rejection::MissingJsonContentType::default());
        let err = HttpError::raise(rejection);
        assert_eq!(err.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert!(!err.is_raised());
    }

    #[test]
    fn errors_without_a_source_downcast_to_nothing() {
        let err = HttpError::not_found("gone");
        assert!(err.source().is_none());
        assert!(err.downcast_ref::<DiskFull>().is_none());
    }

    #[test]
    fn field_errors_nest_under_their_parent() {
        assert_eq!(
            FieldError::new("amount", "m").within("split").path(),
            "split.amount"
        );
        assert_eq!(
            FieldError::new("[1]", "m").within("shares").path(),
            "shares[1]"
        );
        assert_eq!(FieldError::new("", "m").within("split").path(), "split");
        assert_eq!(FieldError::new("amount", "m").within("").path(), "amount");
    }

    #[test]
    fn validation_errors_list_their_fields() {
        let err = HttpError::validation([FieldError::new("payer_id", "is not a member")]);
        assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let problem = err.to_problem();
        assert_eq!(problem["detail"], "validation failed");
        assert_eq!(
            problem["errors"],
            json!([{ "path": "payer_id", "message": "is not a member" }])
        );
    }

    #[test]
    fn problems_carry_details_under_errors() {
        let err = HttpError::unprocessable("invalid body")
            .with_details(json!([{ "field": "title", "code": "length" }]));
        assert_eq!(
            err.to_problem(),
            json!({
                "type": "about:blank",
                "title": "Unprocessable Entity",
                "status": 422,
                "detail": "invalid body",
                "errors": [{ "field": "title", "code": "length" }],
            })
        );
    }

    #[test]
    fn statuses_without_a_canonical_reason_get_a_generic_title() {
        let status = StatusCode::from_u16(599).unwrap();
        let problem = HttpError::new(status, "upstream melted").to_problem();
        assert_eq!(problem["title"], "Error");
        assert_eq!(problem["status"], 599);
    }

    #[test]
    fn only_into_response_attaches_the_error_for_filters() {
        let rendered = HttpError::conflict("taken")
            .with_header(header::RETRY_AFTER, HeaderValue::from_static("5"))
            .render();
        assert_eq!(rendered.status(), StatusCode::CONFLICT);
        assert_eq!(
            rendered.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        assert_eq!(rendered.headers()[header::RETRY_AFTER], "5");
        assert!(HttpError::in_response(&rendered).is_none());

        let response = HttpError::conflict("taken").into_response();
        let attached = HttpError::in_response(&response).unwrap();
        assert_eq!(attached.message(), "taken");
    }

    #[test]
    fn unhandled_multipart_errors_point_to_hornero_s_feature() {
        assert!(unhandled_hint("axum::extract::multipart::MultipartError").contains("`multipart`"));
        assert!(unhandled_hint("app::TodoError").contains("ExceptionFilter"));
    }

    #[test]
    fn display_shows_the_status_and_the_client_message() {
        let err = HttpError::not_found("todo 9 not found").with_source(DiskFull);
        assert_eq!(err.to_string(), "404 Not Found: todo 9 not found");
    }

    #[test]
    fn boot_errors_count_and_number_their_problems() {
        let one = BootError::new(vec![Problem::UnusedOverride {
            provider: "Mailer".into(),
        }]);
        assert!(
            one.to_string()
                .starts_with("failed to bootstrap application: 1 problem\n"),
            "{one}"
        );

        let two = BootError::new(vec![
            Problem::UnusedOverride {
                provider: "Mailer".into(),
            },
            Problem::Hook {
                item: "Pool (in App)".into(),
                hook: Hook::ModuleInit,
                source: "connection refused".into(),
            },
        ]);
        let text = two.to_string();
        assert!(
            text.starts_with("failed to bootstrap application: 2 problems\n"),
            "{text}"
        );
        assert!(text.contains("[1] unused override"), "{text}");
        assert!(
            text.contains(
                "[2] lifecycle hook failed\n    Pool (in App) failed in on_module_init: connection refused"
            ),
            "{text}"
        );
        assert_eq!(
            format!("{two:?}"),
            text,
            "Debug reads like Display for `main`"
        );
    }
}
