use std::sync::Mutex;

use hornero::axum::extract::Request;
use hornero::axum::http::header::{COOKIE, SET_COOKIE};
use hornero::axum::http::{HeaderMap, HeaderName, HeaderValue};
use hornero::axum::middleware::Next;
use hornero::axum::response::AppendHeaders;
use hornero::prelude::*;
use hornero_testing::{MultipartForm, TestApp};
use http::StatusCode;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Item {
    name: String,
}

trait Inventory: Send + Sync {
    fn list(&self) -> Vec<Item>;
    fn add(&self, item: Item);
}

#[derive(Injectable)]
struct RealInventory {
    #[inject(default)]
    items: Mutex<Vec<Item>>,
}

impl Inventory for RealInventory {
    fn list(&self) -> Vec<Item> {
        self.items.lock().unwrap().clone()
    }
    fn add(&self, item: Item) {
        self.items.lock().unwrap().push(item);
    }
}

#[derive(Default)]
struct FakeInventory(Mutex<Vec<Item>>);

impl Inventory for FakeInventory {
    fn list(&self) -> Vec<Item> {
        let mut items = self.0.lock().unwrap().clone();
        items.push(Item {
            name: "fake".into(),
        });
        items
    }
    fn add(&self, item: Item) {
        self.0.lock().unwrap().push(item);
    }
}

#[derive(Injectable)]
struct TokenGuard;

impl Guard for TokenGuard {
    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        match ctx.parts.headers.get("authorization") {
            Some(value) if value == "Bearer secret" => Ok(()),
            _ => Err(HttpError::unauthorized("bad token")),
        }
    }
}

struct Open;

impl Guard for Open {
    async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
        Ok(())
    }
}

#[controller("/items")]
#[guards(TokenGuard)]
struct ItemController {
    inventory: Arc<dyn Inventory>,
}

#[routes]
impl ItemController {
    #[get("/")]
    async fn list(&self) -> Json<Vec<Item>> {
        Json(self.inventory.list())
    }

    #[post("/")]
    async fn add(&self, Json(item): Json<Item>) -> StatusCode {
        self.inventory.add(item);
        StatusCode::CREATED
    }
}

#[module(controllers = [ItemController], providers = [bind!(dyn Inventory => RealInventory)])]
struct AppModule;

#[tokio::test]
async fn client_sends_requests_through_the_full_pipeline() {
    let app = TestApp::new(AppModule).build().await.unwrap();
    let client = app.client();

    client
        .get("/items")
        .await
        .assert_status(StatusCode::UNAUTHORIZED);

    let authed = client.clone().with_bearer("secret");
    authed
        .post("/items")
        .json(&Item {
            name: "lamp".into(),
        })
        .await
        .assert_status(StatusCode::CREATED);
    let items: Vec<Item> = authed
        .get("/items")
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(
        items,
        [Item {
            name: "lamp".into()
        }]
    );

    let response = client.get("/items").bearer("wrong").send().await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.header("content-type"),
        Some("application/problem+json")
    );
    assert_eq!(response.json::<serde_json::Value>()["detail"], "bad token");
}

#[tokio::test]
async fn providers_and_guards_can_be_overridden() {
    let fake: Arc<dyn Inventory> = Arc::new(FakeInventory::default());
    let app = TestApp::new(AppModule)
        .override_provider(fake)
        .override_guard::<TokenGuard>(Open)
        .build()
        .await
        .unwrap();
    let items: Vec<Item> = app.client().get("/items").await.json();
    assert_eq!(
        items,
        [Item {
            name: "fake".into()
        }]
    );
    assert_eq!(app.get::<dyn Inventory>().list().len(), 1);
}

#[tokio::test]
#[should_panic(expected = "no singleton")]
async fn get_panics_for_unknown_types() {
    let app = TestApp::new(AppModule).build().await.unwrap();
    app.get::<String>();
}

#[tokio::test]
async fn configure_reaches_the_hornero_builder() {
    let app = TestApp::new(AppModule)
        .override_guard::<TokenGuard>(Open)
        .configure(|hornero| hornero.global_prefix("/api"))
        .build()
        .await
        .unwrap();
    app.client()
        .get("/api/items")
        .await
        .assert_status(StatusCode::OK);
    app.close().await.unwrap();
}

#[tokio::test]
async fn requests_carry_a_loopback_peer_address_that_can_be_changed() {
    use axum::extract::ConnectInfo;
    use std::net::SocketAddr;

    struct PeerModule;
    impl Module for PeerModule {
        fn define(&self, m: &mut ModuleDef) {
            m.mount_router(
                "/",
                axum::Router::new().route(
                    "/peer",
                    axum::routing::get(|ConnectInfo(addr): ConnectInfo<SocketAddr>| async move {
                        addr.to_string()
                    }),
                ),
            );
        }
    }
    let app = TestApp::new(PeerModule).build().await.unwrap();
    let client = app.client();
    assert_eq!(client.get("/peer").await.text(), "127.0.0.1:40000");
    let peer: SocketAddr = "10.1.2.3:5555".parse().unwrap();
    assert_eq!(
        client.get("/peer").peer_addr(peer).await.text(),
        "10.1.2.3:5555"
    );
}

#[controller("/files")]
struct FileController;

#[routes]
impl FileController {
    /// Each part on a line: name, file name, content type and contents.
    #[post("/")]
    async fn upload(&self, mut form: axum::extract::Multipart) -> Result<String, HttpError> {
        let mut parts = Vec::new();
        while let Some(field) = form.next_field().await? {
            let name = field.name().unwrap_or_default().to_owned();
            let file = field.file_name().map(str::to_owned);
            let content_type = field.content_type().map(str::to_owned);
            let text = field.text().await?;
            parts.push(format!("{name}|{file:?}|{content_type:?}|{text}"));
        }
        Ok(parts.join("\n"))
    }
}

#[module(controllers = [FileController])]
struct FileModule;

#[tokio::test]
async fn multipart_forms_reach_the_handler_part_by_part() {
    let app = TestApp::new(FileModule).build().await.unwrap();
    let form = MultipartForm::new().text("title", "report").file(
        "file",
        "notes.txt",
        "text/plain",
        "line one\r\nline two",
    );
    let body = app
        .client()
        .post("/files")
        .multipart(form)
        .await
        .assert_status(StatusCode::OK)
        .text();
    assert_eq!(
        body,
        "title|None|None|report\n\
         file|Some(\"notes.txt\")|Some(\"text/plain\")|line one\r\nline two"
    );

    // Contents that hold the first boundary tried get another one.
    let tricky = "\r\n--hornero-test-boundary-0--\r\n";
    let form = MultipartForm::new().text("note", tricky);
    let body = app.client().post("/files").multipart(form).await.text();
    assert_eq!(body, format!("note|None|None|{tricky}"));
}

#[test]
#[should_panic(expected = "invalid multipart field name")]
fn multipart_field_names_cannot_hold_quotes() {
    let _ = MultipartForm::new().text("a\"b", "x");
}

#[controller("/probe")]
struct ProbeController;

#[routes]
impl ProbeController {
    #[head("/")]
    async fn head(&self) -> [(&'static str, &'static str); 1] {
        [("x-probe", "head")]
    }

    #[options("/")]
    async fn options(&self) -> [(&'static str, &'static str); 1] {
        [("allow", "HEAD, OPTIONS")]
    }
}

/// Stamps every response; replaced in the test below.
#[derive(Injectable)]
struct Stamp;

impl Middleware for Stamp {
    async fn handle(&self, req: Request, next: Next) -> Response {
        let mut response = next.run(req).await;
        response
            .headers_mut()
            .insert("x-stamp", HeaderValue::from_static("real"));
        response
    }
}

struct FakeStamp;

impl Middleware for FakeStamp {
    async fn handle(&self, req: Request, next: Next) -> Response {
        let mut response = next.run(req).await;
        response
            .headers_mut()
            .insert("x-stamp", HeaderValue::from_static("fake"));
        response
    }
}

#[module(controllers = [ProbeController], providers = [AppMiddleware<Stamp>])]
struct ProbeModule;

#[tokio::test]
async fn head_and_options_requests_have_shorthands() {
    let app = TestApp::new(ProbeModule).build().await.unwrap();
    let client = app.client();
    let response = client.head("/probe").await.assert_status(StatusCode::OK);
    assert_eq!(response.header("x-probe"), Some("head"));
    assert_eq!(response.header("x-stamp"), Some("real"));
    let response = client.options("/probe").await.assert_status(StatusCode::OK);
    assert_eq!(response.header("allow"), Some("HEAD, OPTIONS"));
}

#[tokio::test]
async fn middleware_can_be_overridden() {
    let app = TestApp::new(ProbeModule)
        .override_middleware::<Stamp>(FakeStamp)
        .build()
        .await
        .unwrap();
    let response = app.client().head("/probe").await;
    assert_eq!(response.header("x-stamp"), Some("fake"));
}

/// The application's error format in production; the test below reads problem+json instead.
#[derive(Injectable)]
struct Terse;

impl ErrorRenderer for Terse {
    fn render(&self, err: &HttpError, _: Option<&RouteContext>) -> Response {
        (err.status(), "terse").into_response()
    }
}

#[tokio::test]
async fn the_error_renderer_can_be_overridden() {
    let app = TestApp::new(ProbeModule)
        .configure(|hornero| hornero.error_renderer::<Terse>())
        .override_error_renderer::<Terse>(hornero::ProblemJson)
        .build()
        .await
        .unwrap();
    let response = app
        .client()
        .get("/nowhere")
        .await
        .assert_status(StatusCode::NOT_FOUND);
    assert_eq!(
        response.header("content-type"),
        Some("application/problem+json")
    );
}

#[controller("/session")]
struct SessionController;

#[routes]
impl SessionController {
    #[post("/login")]
    async fn login(&self) -> AppendHeaders<[(HeaderName, &'static str); 2]> {
        AppendHeaders([
            (SET_COOKIE, "session=abc; Path=/; HttpOnly"),
            (SET_COOKIE, "theme=dark; Path=/"),
        ])
    }

    #[post("/rotate")]
    async fn rotate(&self) -> AppendHeaders<[(HeaderName, &'static str); 1]> {
        AppendHeaders([(SET_COOKIE, "session=xyz; Path=/; Max-Age=3600")])
    }

    /// Expires one cookie with `Max-Age`, the other with a date in the past.
    #[post("/logout")]
    async fn logout(&self) -> AppendHeaders<[(HeaderName, &'static str); 2]> {
        AppendHeaders([
            (SET_COOKIE, "session=; Path=/; Max-Age=0"),
            (
                SET_COOKIE,
                "theme=dark; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
            ),
        ])
    }

    /// One cookie for another path, one for this controller's: without `Path`, a cookie belongs
    /// to the directory of the URL that set it, `/session`. And one for another site.
    #[post("/scoped")]
    async fn scoped(&self) -> AppendHeaders<[(HeaderName, &'static str); 3]> {
        AppendHeaders([
            (SET_COOKIE, "admin=1; Path=/admin"),
            (SET_COOKIE, "local=1"),
            (SET_COOKIE, "foreign=1; Path=/; Domain=example.com"),
        ])
    }

    /// The `cookie` header the request carried.
    #[get("/echo")]
    async fn echo(&self, headers: HeaderMap) -> String {
        echo_cookies(&headers)
    }
}

#[controller("/elsewhere")]
struct ElsewhereController;

#[routes]
impl ElsewhereController {
    #[get("/echo")]
    async fn echo(&self, headers: HeaderMap) -> String {
        echo_cookies(&headers)
    }
}

fn echo_cookies(headers: &HeaderMap) -> String {
    headers
        .get(COOKIE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

#[module(controllers = [SessionController, ElsewhereController])]
struct SessionModule;

#[tokio::test]
async fn a_client_with_cookies_keeps_what_responses_set() {
    let app = TestApp::new(SessionModule).build().await.unwrap();
    let client = app.client().with_cookies();
    assert_eq!(client.get("/session/echo").await.text(), "");

    client.post("/session/login").await;
    assert_eq!(
        client.get("/session/echo").await.text(),
        "session=abc; theme=dark"
    );

    // Clones share the cookies; a new value replaces the old one in place.
    client.clone().post("/session/rotate").await;
    assert_eq!(client.cookie("session").as_deref(), Some("xyz"));
    assert_eq!(
        client.get("/session/echo").await.text(),
        "session=xyz; theme=dark"
    );

    // A `cookie` header set on the request comes first.
    let echoed = client
        .get("/session/echo")
        .header("cookie", "lang=en")
        .await
        .text();
    assert_eq!(echoed, "lang=en; session=xyz; theme=dark");

    client.post("/session/logout").await;
    assert_eq!(client.cookie("session"), None);
    assert_eq!(client.cookie("theme"), None);
    assert_eq!(client.get("/session/echo").await.text(), "");
}

#[tokio::test]
async fn cookies_go_only_where_their_path_says() {
    let app = TestApp::new(SessionModule).build().await.unwrap();
    let client = app.client().with_cookies();
    client.post("/session/login").await;
    client.post("/session/scoped").await;
    assert_eq!(
        client.get("/session/echo").await.text(),
        "session=abc; theme=dark; local=1"
    );
    assert_eq!(
        client.get("/elsewhere/echo").await.text(),
        "session=abc; theme=dark"
    );
    // Kept all the same, for the paths they name; another site's cookie is refused.
    assert_eq!(client.cookie("admin").as_deref(), Some("1"));
    assert_eq!(client.cookie("foreign"), None);
}

#[tokio::test]
async fn a_plain_client_keeps_no_cookies() {
    let app = TestApp::new(SessionModule).build().await.unwrap();
    let client = app.client();
    client.post("/session/login").await;
    assert_eq!(client.get("/session/echo").await.text(), "");
    assert_eq!(client.cookie("session"), None);
}
