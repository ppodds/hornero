use std::sync::Mutex;

use hornero::axum::extract::Request;
use hornero::axum::http::HeaderValue;
use hornero::axum::middleware::Next;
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
