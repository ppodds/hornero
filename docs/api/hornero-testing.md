# `hornero-testing` API 參考

測試工具，相當於 `@nestjs/testing` 加上 supertest。request 在 process 內直接送進組好的 router（`tower::ServiceExt::oneshot`），所有 guard、interceptor、filter 與 middleware 都會執行，不會開 port。

```toml
[dev-dependencies]
hornero-testing = { path = "crates/hornero-testing" }
tokio = { version = "1", features = ["macros", "rt"] }
```

| 型別 | 用途 |
|---|---|
| [`TestApp`](#testapp) | 已啟動、可以測試的應用 |
| [`TestAppBuilder`](#testappbuilder) | 設定 override 與其他 `Hornero` 選項 |
| [`TestClient`](#testclient) | in-process 的 HTTP client |
| [`TestRequest`](#testrequest) | 建構中的 request，`.await` 就會送出 |
| [`MultipartForm`](#multipartform) | `multipart/form-data` body |
| [`TestResponse`](#testresponse) | 讀完 body 的回應 |

使用方式見 [測試](../guide/09-testing.md)。

---

## `TestApp`

```rust,ignore
pub struct TestApp { /* ... */ }
```

| 方法 | 說明 |
|---|---|
| `fn new(root: impl Module) -> TestAppBuilder` | 以根模組開始設定，相當於 `Test.createTestingModule` |
| `fn from_hornero(hornero: Hornero) -> TestAppBuilder` | 從現成的 `Hornero` builder 開始，例如 `main` 用的那個（含全域 guard、layer 等） |
| `fn client(&self) -> TestClient` | 新的 client，沒有預設 header |
| `fn get<T: ?Sized>(&self) -> Arc<T>` | 依型別取得 singleton；找不到時 panic，訊息會說明原因 |
| `fn try_get<T: ?Sized>(&self) -> Option<Arc<T>>` | 同上，找不到時回傳 `None` |
| `fn get_qualified<T: ?Sized, Q>(&self) -> Arc<T>` | 取得以 qualifier `Q` 註冊的 `T`；找不到時 panic |
| `fn app(&self) -> &App` | 底下的 `App` |
| `fn router(&self) -> Router` | 組好的 axum `Router`，可以用 `oneshot` 送任意 request |
| `async fn close(self) -> Result<(), ShutdownError>` | 執行關閉 hook（`on_module_destroy`、`on_application_shutdown`） |

`get`、`try_get` 與 `get_qualified` 只找得到 singleton：根模組看得到的那個，或整個應用唯一的那個。transient 的 provider 無法這樣取得。

---

## `TestAppBuilder`

```rust,ignore
pub struct TestAppBuilder { /* ... */ }
```

由 `TestApp::new` 或 `TestApp::from_hornero` 產生。每個方法都取得並回傳 `self`，對應 [`Hornero`](hornero-core.md#hornero) 的同名方法。

| 方法 | 說明 |
|---|---|
| `fn override_provider<T: ?Sized>(self, value: Arc<T>) -> Self` | 以 `value` 取代 `T` 的 provider，例如 `override_provider::<dyn Repo>(Arc::new(InMemoryRepo::default()))` |
| `fn override_value<T>(self, value: T) -> Self` | 同上，傳值 |
| `fn override_with(self, def: ProviderDef) -> Self` | 以任意 `ProviderDef` 取代，例如需要依賴其他 provider 的假物件，或帶 qualifier 的 provider：`override_with(ProviderDef::value(fake).qualified::<Primary>())` |
| `fn override_guard<G>(self, guard: impl Guard) -> Self` | 以 `guard` 取代所有用到 guard `G` 的地方；`G` 的 `applies` 仍決定它在哪些路由上執行 |
| `fn override_proof<G: ProofGuard>(self, proof: G::Proof) -> Self` | 以每次都放行、proof 固定是 `proof` 的 guard 取代 [`ProofGuard`](hornero-core.md#trait-proofguard-與-guardedg) `G`，`Guarded<G>` 參數拿到 `proof` |
| `fn override_interceptor<I>(self, interceptor: impl Interceptor) -> Self` | 同上，interceptor |
| `fn override_filter<F>(self, filter: impl ExceptionFilter) -> Self` | 同上，exception filter |
| `fn override_middleware<M>(self, middleware: impl Middleware) -> Self` | 同上，DI middleware：不論在 `Hornero`、模組的 `middlewares` 或 `AppMiddleware<M>` 註冊 |
| `fn override_error_renderer<R>(self, renderer: impl ErrorRenderer) -> Self` | 以 `renderer` 取代 `Hornero::error_renderer::<R>()` 註冊的 renderer |
| `fn override_extractor<E: Extractor>(self, extractor: impl Extractor<Output = E::Output>) -> Self` | 以 `Output` 相同的 `extractor` 取代所有 `Extracted<E>` 參數 |
| `fn configure(self, f: impl FnOnce(Hornero) -> Hornero) -> Self` | 任何其他 `Hornero` 設定：全域 enhancer、layer、`global_prefix` |
| `async fn build(self) -> Result<TestApp, BootError>` | 驗證並啟動應用 |

同一個 key 註冊多個 override 時，最後註冊的生效（可以在共用的 builder 上再疊一個 override），被取代的不會回報。override 掉的 provider 不會被建構，它原本的依賴也不再需要，所以可以只匯入要測的模組，再把它依賴的外部服務都換成假物件。override 一個沒有任何模組提供的型別，會得到 `Problem::UnusedOverride`。

替換的 guard、interceptor 或 filter 不需要實作 `Injectable`，可以是任何值，例如帶著測試資料的 struct。

---

## `TestClient`

```rust,ignore
#[derive(Clone)]
pub struct TestClient { /* ... */ }
```

| 方法 | 說明 |
|---|---|
| `fn with_header(self, name: &str, value: &str) -> Self` | 這個 client 送出的每個 request 都帶上這個 header |
| `fn with_bearer(self, token: &str) -> Self` | `with_header("authorization", "Bearer {token}")` |
| `fn with_cookies(self) -> Self` | 像瀏覽器一樣保存回應的 `Set-Cookie`，之後每個 request 都帶上（見下方說明） |
| `fn cookie(&self, name: &str) -> Option<String>` | `with_cookies` 保存、還沒過期的 cookie `name` 的值，不論它屬於哪個路徑 |
| `fn request(&self, method: Method, path: &str) -> TestRequest` | 任意 method 的 request |
| `fn get` / `post` / `put` / `patch` / `delete` / `head` / `options(&self, path: &str) -> TestRequest` | `request` 的簡寫 |

`path` 可以包含 query string，例如 `"/todos?done=true"`。無效的路徑、header 名稱或 header 值會直接 panic，因為那是測試本身寫錯。

`with_cookies` 讓使用 cookie session 的應用登入一次就能一直保持登入。cookie 由 [`cookie_store`](https://docs.rs/cookie_store) 保存，它依照 RFC 6265，行為和瀏覽器相同：

- 每個 request 都視為發往 `http://localhost` 加上 request 的路徑。
- `Set-Cookie` 會新增 cookie，或取代同名、同路徑的 cookie。已經過期的 cookie（`Max-Age=0`，或 `Expires` 是過去的時間）會被移除。
- 只送出路徑相符的 cookie。沒有 `Path` 的 cookie 屬於設定它的 URL 所在的目錄，例如 `/auth/login` 設定的屬於 `/auth`。要讓整個應用都收到，請設定 `Path=/`。
- 會檢查 `Domain`：指定 `localhost` 以外網域的 cookie 不會被保存。
- 帶 `Secure` 的 cookie 也會送出，因為瀏覽器把 `localhost` 視為安全的來源。
- 保存的 cookie 依設定的先後送出，接在 request 已有的 `cookie` header（`with_header` 或 `TestRequest::header` 設定的）後面。
- clone 出來的 client 共用同一份 cookie；`app.client()` 每次都是新的 client，不保存 cookie。

---

## `TestRequest`

```rust,ignore
pub struct TestRequest { /* ... */ }
impl IntoFuture for TestRequest { type Output = TestResponse; /* ... */ }
```

| 方法 | 說明 |
|---|---|
| `fn header(self, name: &str, value: &str) -> Self` | 加上 header（覆寫 client 的同名 header） |
| `fn bearer(self, token: &str) -> Self` | `header("authorization", "Bearer {token}")` |
| `fn peer_addr(self, addr: SocketAddr) -> Self` | 設定 handler 透過 `ConnectInfo<SocketAddr>` 看到的 client 位址；預設為 `127.0.0.1:40000` |
| `fn json<T: Serialize + ?Sized>(self, body: &T) -> Self` | JSON body，並設定 `content-type: application/json` |
| `fn multipart(self, form: MultipartForm) -> Self` | `multipart/form-data` body，並設定帶有 boundary 的 `content-type` |
| `fn body(self, body: impl Into<Body>) -> Self` | 任意 body，例如 `String`、`&'static str`、`Vec<u8>`；不會設定 `content-type` |
| `async fn send(self) -> TestResponse` | 送出 request 並讀完 body |

`TestRequest` 實作了 `IntoFuture`，所以 `client.get("/").await` 與 `client.get("/").send().await` 相同。

---

## `MultipartForm`

```rust,ignore
#[derive(Debug, Clone, Default)]
pub struct MultipartForm { /* ... */ }
```

[`TestRequest::multipart`](#testrequest) 的 body：文字欄位與檔案，依加入的順序送出。不需要任何 feature；讀取它的 handler 需要 `hornero` 的 `multipart` feature。

| 方法 | 說明 |
|---|---|
| `fn new() -> Self` | 空的 form |
| `fn text(self, name: &str, value: &str) -> Self` | 文字欄位 |
| `fn file(self, name: &str, file_name: &str, content_type: &str, data: impl Into<Bytes>) -> Self` | 檔案：欄位名稱、檔名、content type 與內容 |

boundary 會避開每個欄位的內容，所以內容可以是任意 bytes。欄位名稱或檔名含有 `"`、CR 或 LF，或 `content_type` 不是合法的 header 值時會 panic。要測試格式錯誤的 body，用 `header("content-type", ..)` 加上 `body(..)` 自己組。

---

## `TestResponse`

```rust,ignore
#[derive(Debug)]
pub struct TestResponse { /* ... */ }
```

| 方法 | 說明 |
|---|---|
| `fn status(&self) -> StatusCode` | 狀態碼 |
| `fn headers(&self) -> &HeaderMap` | 所有 header |
| `fn header(&self, name: &str) -> Option<&str>` | 一個 header 的值；不存在或不是 ASCII 時為 `None` |
| `fn bytes(&self) -> &Bytes` | body 原始內容 |
| `fn text(&self) -> String` | body 轉成字串（無效的 UTF-8 會被替換） |
| `fn json<T: DeserializeOwned>(&self) -> T` | 反序列化 body；失敗時 panic，並印出 body |
| `fn assert_status(self, expected: StatusCode) -> Self` | 狀態碼不符時 panic，並印出 body；回傳 `self` 以便串接 |

---

## 範例

```rust
use hornero::prelude::*;
use hornero_testing::TestApp;
use serde_json::{Value, json};

trait Greetings: Send + Sync {
    fn word(&self) -> String;
}

#[derive(Injectable)]
struct English;

impl Greetings for English {
    fn word(&self) -> String {
        "hello".into()
    }
}

struct Pirate;

impl Greetings for Pirate {
    fn word(&self) -> String {
        "ahoy".into()
    }
}

#[derive(Injectable)]
struct TokenGuard;

impl Guard for TokenGuard {
    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        match ctx.parts.headers.get("authorization") {
            Some(value) if value == "Bearer secret" => Ok(()),
            _ => Err(HttpError::unauthorized("missing token")),
        }
    }
}

#[controller("/greet")]
#[guards(TokenGuard)]
struct GreetController {
    greetings: Arc<dyn Greetings>,
}

#[routes]
impl GreetController {
    #[post("/")]
    fn greet(&self, Json(body): Json<Value>) -> Json<Value> {
        Json(json!({ "message": format!("{}, {}", self.greetings.word(), body["name"]) }))
    }
}

#[module(controllers = [GreetController], providers = [bind!(dyn Greetings => English)])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = TestApp::new(AppModule)
    .override_provider::<dyn Greetings>(Arc::new(Pirate))
    .build()
    .await
    .unwrap();

let client = app.client().with_bearer("secret");
let body: Value = client
    .post("/greet")
    .json(&json!({ "name": "ann" }))
    .await
    .assert_status(StatusCode::OK)
    .json();
assert_eq!(body["message"], r#"ahoy, "ann""#);

let res = app.client().post("/greet").json(&json!({})).await;
assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
assert_eq!(res.header("www-authenticate"), Some("Bearer"));

app.close().await.unwrap();
# }
```
