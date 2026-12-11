//! Testing utilities for hornero, the counterpart of `@nestjs/testing`.
//!
//! ```ignore
//! let app = TestApp::new(AppModule)
//!     .override_provider::<dyn TodoRepo>(Arc::new(InMemoryRepo::default()))
//!     .override_guard::<AuthGuard>(AllowAll)
//!     .build()
//!     .await?;
//!
//! let todo: Todo = app.client().get("/todos/1").await.assert_status(StatusCode::OK).json();
//! ```
//!
//! Requests go through the assembled router in-process (`tower::ServiceExt::oneshot`), with every
//! guard, interceptor, filter and middleware in place; no port is bound.

#![warn(missing_docs)]

use std::future::{Future, IntoFuture};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use bytes::Bytes;
use cookie_store::{CookieStore, RawCookie};
use hornero::{
    App, BootError, ErrorRenderer, ExceptionFilter, Extractor, Guard, Hornero, Interceptor,
    Middleware, Module, ProofGuard, ProviderDef, ShutdownError,
};
use http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, Uri};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tower::ServiceExt;
use url::Url;

/// A bootstrapped application under test.
pub struct TestApp {
    app: App,
}

/// Configures a [`TestApp`]: overrides and any other [`Hornero`] setting.
pub struct TestAppBuilder {
    hornero: Hornero,
}

impl TestApp {
    /// Starts configuring a test application, like Nest's `Test.createTestingModule`.
    #[allow(
        clippy::new_ret_no_self,
        reason = "reads like `Test.createTestingModule(...).compile()`"
    )]
    pub fn new(root: impl Module) -> TestAppBuilder {
        TestAppBuilder {
            hornero: Hornero::new(root),
        }
    }

    /// Starts from an existing builder, e.g. the one your `main` uses.
    pub fn from_hornero(hornero: Hornero) -> TestAppBuilder {
        TestAppBuilder { hornero }
    }

    /// A new client without default headers, which keeps no cookies until
    /// [`with_cookies`](TestClient::with_cookies).
    pub fn client(&self) -> TestClient {
        TestClient {
            router: self.app.router(),
            headers: HeaderMap::new(),
            cookies: None,
        }
    }

    /// The singleton registered under `T`. Panics with a helpful message when there is none.
    pub fn get<T: ?Sized + Send + Sync + 'static>(&self) -> Arc<T> {
        self.app.get::<T>().unwrap_or_else(|| {
            panic!(
                "no singleton `{}` is visible from the root module (transient providers cannot be fetched)",
                std::any::type_name::<T>()
            )
        })
    }

    /// Like [`get`](Self::get), returning `None` when there is no such singleton.
    pub fn try_get<T: ?Sized + Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.app.get::<T>()
    }

    /// The singleton of `T` registered under the qualifier `Q`. Panics when there is none.
    pub fn get_qualified<T: ?Sized + Send + Sync + 'static, Q: 'static>(&self) -> Arc<T> {
        self.app.get_qualified::<T, Q>().unwrap_or_else(|| {
            panic!(
                "no singleton `{}` qualified by `{}` is visible from the root module (transient providers cannot be fetched)",
                std::any::type_name::<T>(),
                std::any::type_name::<Q>()
            )
        })
    }

    /// The underlying [`App`].
    pub fn app(&self) -> &App {
        &self.app
    }

    /// The assembled router, for sending arbitrary requests with `tower::ServiceExt::oneshot`.
    pub fn router(&self) -> Router {
        self.app.router()
    }

    /// Runs the shutdown hooks.
    pub async fn close(self) -> Result<(), ShutdownError> {
        self.app.close().await
    }
}

impl TestAppBuilder {
    /// Replaces every provider of `T` with `value`, e.g.
    /// `override_provider::<dyn Repo>(Arc::new(InMemoryRepo::default()))`.
    pub fn override_provider<T: ?Sized + Send + Sync + 'static>(mut self, value: Arc<T>) -> Self {
        self.hornero = self.hornero.override_provider(value);
        self
    }

    /// Like [`override_provider`](Self::override_provider), taking the value itself.
    pub fn override_value<T: Send + Sync + 'static>(mut self, value: T) -> Self {
        self.hornero = self.hornero.override_value(value);
        self
    }

    /// Replaces every provider of `def.key()`, e.g. with a fake that has dependencies of its own,
    /// or a qualified provider: `override_with(ProviderDef::value(fake).qualified::<Primary>())`.
    pub fn override_with(mut self, def: ProviderDef) -> Self {
        self.hornero = self.hornero.override_with(def);
        self
    }

    /// Replaces every use of the guard `G` with `guard`.
    pub fn override_guard<G: 'static>(mut self, guard: impl Guard) -> Self {
        self.hornero = self.hornero.override_guard::<G>(guard);
        self
    }

    /// Replaces every use of the [`ProofGuard`] `G` with a guard that lets every request through
    /// with `proof`, which handlers receive as `Guarded<G>`.
    pub fn override_proof<G: ProofGuard>(mut self, proof: G::Proof) -> Self {
        self.hornero = self.hornero.override_proof::<G>(proof);
        self
    }

    /// Replaces every use of the interceptor `I` with `interceptor`.
    pub fn override_interceptor<I: 'static>(mut self, interceptor: impl Interceptor) -> Self {
        self.hornero = self.hornero.override_interceptor::<I>(interceptor);
        self
    }

    /// Replaces every use of the exception filter `F` with `filter`.
    pub fn override_filter<F: 'static>(mut self, filter: impl ExceptionFilter) -> Self {
        self.hornero = self.hornero.override_filter::<F>(filter);
        self
    }

    /// Replaces every use of the middleware `M` with `middleware`.
    pub fn override_middleware<M: 'static>(mut self, middleware: impl Middleware) -> Self {
        self.hornero = self.hornero.override_middleware::<M>(middleware);
        self
    }

    /// Replaces the error renderer `R` registered with `Hornero::error_renderer` with `renderer`.
    pub fn override_error_renderer<R: 'static>(mut self, renderer: impl ErrorRenderer) -> Self {
        self.hornero = self.hornero.override_error_renderer::<R>(renderer);
        self
    }

    /// Replaces every use of the extractor `E` with `extractor`, which outputs the same type.
    pub fn override_extractor<E: Extractor>(
        mut self,
        extractor: impl Extractor<Output = E::Output>,
    ) -> Self {
        self.hornero = self.hornero.override_extractor::<E>(extractor);
        self
    }

    /// Any other builder setting: global enhancers, layers, a global prefix.
    pub fn configure(mut self, configure: impl FnOnce(Hornero) -> Hornero) -> Self {
        self.hornero = configure(self.hornero);
        self
    }

    /// Validates and boots the application.
    pub async fn build(self) -> Result<TestApp, BootError> {
        Ok(TestApp {
            app: self.hornero.build().await?,
        })
    }
}

/// An in-process HTTP client for the application's router.
#[derive(Clone)]
pub struct TestClient {
    router: Router,
    headers: HeaderMap,
    /// Shared by clones; `None` until `with_cookies`.
    cookies: Option<Arc<Mutex<CookieStore>>>,
}

impl TestClient {
    /// A header sent with every request from this client.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.insert(header_name(name), header_value(value));
        self
    }

    /// Sends `authorization: Bearer {token}` with every request from this client.
    pub fn with_bearer(self, token: &str) -> Self {
        self.with_header(AUTHORIZATION.as_str(), &format!("Bearer {token}"))
    }

    /// Keeps the cookies responses set, and sends them with later requests, as a browser on
    /// `http://localhost` would: a test logs in once and stays logged in. The jar is
    /// [`cookie_store`]'s, which follows RFC 6265: `Path`, `Domain`, expiry and replacing a
    /// cookie work as in a browser, and `Secure` cookies are sent too, because browsers treat
    /// `localhost` as secure. Clones of the client share its cookies.
    pub fn with_cookies(mut self) -> Self {
        self.cookies.get_or_insert_with(Default::default);
        self
    }

    /// The value of the unexpired cookie `name` the client keeps, with
    /// [`with_cookies`](Self::with_cookies), whatever its path.
    pub fn cookie(&self, name: &str) -> Option<String> {
        let jar = self.cookies.as_ref()?;
        lock(jar)
            .iter_unexpired()
            .find(|cookie| cookie.name() == name)
            .map(|cookie| cookie.value().to_owned())
    }

    /// A request with any method. `path` may include a query string.
    pub fn request(&self, method: Method, path: &str) -> TestRequest {
        let mut request = Request::new(Body::empty());
        *request.method_mut() = method;
        *request.uri_mut() = path
            .parse()
            .unwrap_or_else(|err| panic!("invalid request path `{path}`: {err}"));
        *request.headers_mut() = self.headers.clone();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
        TestRequest {
            router: self.router.clone(),
            request,
            cookies: self.cookies.clone(),
        }
    }

    /// A `GET` request.
    pub fn get(&self, path: &str) -> TestRequest {
        self.request(Method::GET, path)
    }

    /// A `POST` request.
    pub fn post(&self, path: &str) -> TestRequest {
        self.request(Method::POST, path)
    }

    /// A `PUT` request.
    pub fn put(&self, path: &str) -> TestRequest {
        self.request(Method::PUT, path)
    }

    /// A `PATCH` request.
    pub fn patch(&self, path: &str) -> TestRequest {
        self.request(Method::PATCH, path)
    }

    /// A `DELETE` request.
    pub fn delete(&self, path: &str) -> TestRequest {
        self.request(Method::DELETE, path)
    }

    /// A `HEAD` request.
    pub fn head(&self, path: &str) -> TestRequest {
        self.request(Method::HEAD, path)
    }

    /// An `OPTIONS` request.
    pub fn options(&self, path: &str) -> TestRequest {
        self.request(Method::OPTIONS, path)
    }
}

/// A request being built. `.await` it (or call [`send`](TestRequest::send)) to get a response.
pub struct TestRequest {
    router: Router,
    request: Request<Body>,
    cookies: Option<Arc<Mutex<CookieStore>>>,
}

impl TestRequest {
    /// Sets a header, replacing the client's header of the same name.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.request
            .headers_mut()
            .insert(header_name(name), header_value(value));
        self
    }

    /// Sets `authorization: Bearer {token}`.
    pub fn bearer(self, token: &str) -> Self {
        self.header(AUTHORIZATION.as_str(), &format!("Bearer {token}"))
    }

    /// Sets the peer address handlers see through `ConnectInfo<SocketAddr>`; the default is
    /// `127.0.0.1:40000`.
    pub fn peer_addr(mut self, addr: SocketAddr) -> Self {
        self.request.extensions_mut().insert(ConnectInfo(addr));
        self
    }

    /// A JSON body, with `content-type: application/json`.
    pub fn json<T: Serialize + ?Sized>(mut self, body: &T) -> Self {
        let bytes = serde_json::to_vec(body).expect("request body serializes to JSON");
        self.request
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        *self.request.body_mut() = Body::from(bytes);
        self
    }

    /// A `multipart/form-data` body, with its `content-type` and boundary.
    pub fn multipart(mut self, form: MultipartForm) -> Self {
        let (boundary, bytes) = form.encode();
        let content_type = format!("multipart/form-data; boundary={boundary}");
        self.request
            .headers_mut()
            .insert(CONTENT_TYPE, header_value(&content_type));
        *self.request.body_mut() = Body::from(bytes);
        self
    }

    /// Any body. Does not set `content-type`.
    pub fn body(mut self, body: impl Into<Body>) -> Self {
        *self.request.body_mut() = body.into();
        self
    }

    /// Sends the request and buffers the response body. A client
    /// [`with_cookies`](TestClient::with_cookies) adds its cookies to the request, after any
    /// `cookie` header already set, and keeps the ones the response sets.
    pub async fn send(self) -> TestResponse {
        let Self {
            router,
            mut request,
            cookies,
        } = self;
        let url = cookie_url(request.uri());
        if let Some(jar) = &cookies {
            let jar = lock(jar);
            let sent: Vec<String> = jar
                .get_request_values(&url)
                .map(|(name, value)| RawCookie::new(name, value).to_string())
                .collect();
            if !sent.is_empty() {
                let sent = sent.join("; ");
                let value = match request.headers().get(COOKIE).and_then(|v| v.to_str().ok()) {
                    Some(set) => format!("{set}; {sent}"),
                    None => sent,
                };
                request.headers_mut().insert(COOKIE, header_value(&value));
            }
        }
        let response = router
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        if let Some(jar) = &cookies {
            let set_cookies = response.headers().get_all(SET_COOKIE).iter();
            let set_cookies = set_cookies
                .filter_map(|value| value.to_str().ok())
                .filter_map(|value| RawCookie::parse(value.to_owned()).ok());
            // Malformed and refused cookies are left out, as a browser would.
            lock(jar).store_response_cookies(set_cookies, &url);
        }
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("response body can be read");
        TestResponse {
            status,
            headers,
            body,
        }
    }
}

impl IntoFuture for TestRequest {
    type Output = TestResponse;
    type IntoFuture = Pin<Box<dyn Future<Output = TestResponse> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.send())
    }
}

/// A buffered response.
#[derive(Debug)]
pub struct TestResponse {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl TestResponse {
    /// The response status.
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// All response headers.
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// A header's value, or `None` when it is missing or not visible ASCII.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    /// The raw body.
    pub fn bytes(&self) -> &Bytes {
        &self.body
    }

    /// The body as text, with invalid UTF-8 replaced.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// Deserializes the body, panicking with the body text if it does not match `T`.
    pub fn json<T: DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body).unwrap_or_else(|err| {
            panic!(
                "response body is not a valid `{}`: {err}\nbody: {}",
                std::any::type_name::<T>(),
                self.text()
            )
        })
    }

    /// Panics with the response body when the status differs, then returns `self` for chaining.
    #[track_caller]
    pub fn assert_status(self, expected: StatusCode) -> Self {
        assert_eq!(
            self.status,
            expected,
            "unexpected status; body: {}",
            self.text()
        );
        self
    }
}

/// A `multipart/form-data` body for [`TestRequest::multipart`]: text fields and files, sent in the
/// order they are added.
///
/// ```ignore
/// let form = MultipartForm::new()
///     .text("title", "report")
///     .file("file", "report.pdf", "application/pdf", pdf_bytes);
/// app.client().post("/files").multipart(form).await;
/// ```
#[derive(Debug, Clone, Default)]
pub struct MultipartForm {
    parts: Vec<Part>,
}

#[derive(Debug, Clone)]
struct Part {
    name: String,
    /// The file name and content type, for a file.
    file: Option<(String, HeaderValue)>,
    data: Bytes,
}

impl MultipartForm {
    /// An empty form.
    pub fn new() -> Self {
        Self::default()
    }

    /// A text field. Panics when `name` contains `"`, CR or LF.
    pub fn text(mut self, name: &str, value: &str) -> Self {
        self.parts.push(Part {
            name: disposition_param("field name", name),
            file: None,
            data: Bytes::copy_from_slice(value.as_bytes()),
        });
        self
    }

    /// A file: its field name, file name, content type and contents. Panics when a name contains
    /// `"`, CR or LF, or when `content_type` is not a valid header value.
    pub fn file(
        mut self,
        name: &str,
        file_name: &str,
        content_type: &str,
        data: impl Into<Bytes>,
    ) -> Self {
        self.parts.push(Part {
            name: disposition_param("field name", name),
            file: Some((
                disposition_param("file name", file_name),
                header_value(content_type),
            )),
            data: data.into(),
        });
        self
    }

    /// The boundary, which occurs in no part, and the encoded body.
    fn encode(&self) -> (String, Vec<u8>) {
        let occurs = |boundary: &str| {
            self.parts.iter().any(|part| {
                part.data
                    .windows(boundary.len())
                    .any(|window| window == boundary.as_bytes())
            })
        };
        let boundary = (0..)
            .map(|attempt| format!("hornero-test-boundary-{attempt}"))
            .find(|boundary| !occurs(boundary))
            .expect("some boundary occurs in no part");

        let mut body = Vec::new();
        for part in &self.parts {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{}\"", part.name).as_bytes(),
            );
            if let Some((file_name, content_type)) = &part.file {
                body.extend_from_slice(format!("; filename=\"{file_name}\"\r\n").as_bytes());
                body.extend_from_slice(b"Content-Type: ");
                body.extend_from_slice(content_type.as_bytes());
            }
            body.extend_from_slice(b"\r\n\r\n");
            body.extend_from_slice(&part.data);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        (boundary, body)
    }
}

/// A quoted `Content-Disposition` parameter, which cannot hold `"` or a line break.
fn disposition_param(what: &str, value: &str) -> String {
    if value.contains(['"', '\r', '\n']) {
        panic!("invalid multipart {what} `{value}`: it contains `\"`, CR or LF");
    }
    value.to_owned()
}

fn header_name(name: &str) -> HeaderName {
    HeaderName::try_from(name).unwrap_or_else(|err| panic!("invalid header name `{name}`: {err}"))
}

fn header_value(value: &str) -> HeaderValue {
    HeaderValue::try_from(value)
        .unwrap_or_else(|err| panic!("invalid header value `{value}`: {err}"))
}

/// The URL a [`TestClient::with_cookies`] request counts as, for the cookie rules.
fn cookie_url(uri: &Uri) -> Url {
    let path = uri.path_and_query().map_or("/", |path| path.as_str());
    Url::parse(&format!("http://localhost{path}"))
        .unwrap_or_else(|err| panic!("invalid request path `{path}`: {err}"))
}

/// The jar, even after a test panicked while holding it.
fn lock(jar: &Mutex<CookieStore>) -> MutexGuard<'_, CookieStore> {
    jar.lock().unwrap_or_else(PoisonError::into_inner)
}
