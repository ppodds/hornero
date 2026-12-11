# 5. Request pipeline：guard、interceptor、filter、middleware

hornero 有四種可注入的 enhancer，加上錯誤 renderer 與 tower layer。enhancer 與 renderer 都是 provider，可以有依賴，也都會在啟動時驗證。

| 元件 | 知道是哪條路由嗎 | 用途 |
|---|---|---|
| **Guard** | 是 | 決定 request 能不能進到 handler（驗證身分、權限、功能開關） |
| **Interceptor** | 是 | 包住 handler：計時、log、快取、修改回應 |
| **Exception filter** | 是 | 依型別把 domain error 轉成 `HttpError`（狀態碼與訊息） |
| **Renderer** | 路由的錯誤知道；404、405、panic、關機的 503 不屬於任何路由 | 統一錯誤格式：渲染 hornero 回應的每一個錯誤 |
| **Middleware** | 否 | 需要 DI、但與路由無關的處理（API key、request id、租戶解析） |
| **tower layer** | 否 | 不需要 DI 的通用處理（trace、CORS、壓縮、timeout），可直接使用整個 tower-http 生態系 |

## 執行順序

由外到內：

```text
5xx log 與 layer 錯誤的渲染                     最外層，依最終回應記錄
全域 middleware      Hornero::middleware、AppMiddleware  包住所有路由與 404 fallback
全域 tower layer     Hornero::layer
DI 建立的 tower layer AppLayer<P>
CatchPanicLayer                                 panic → 500，由 renderer 渲染
  模組 middleware    #[module(middlewares = [..])]  只包住該模組的路由與 mount
  模組 tower layer   ModuleDef::layer
    renderer         Hornero::error_renderer::<R>()  路由的錯誤在這裡變成回應
    guards           global → controller → handler
    interceptors     global ⊃ controller ⊃ handler
    extractors → handler
```

同一組裡，**先註冊的在外層**。`CatchPanicLayer` 在全域 middleware 與 layer 的內側，所以 panic 產生的 500 也會經過它們（CORS header、request id、`TraceLayer` 都看得到）；它仍在路由之外，連 404 fallback 都涵蓋。

middleware 與 tower layer 是 axum 的 layer，處理的是回應。從 renderer 往內是 hornero 執行的路由：每一層都回傳 `Result`，錯誤以 `HttpError` 值往外傳。拋出的 domain error 離開 handler、extractor 或 interceptor 時，由 [exception filter](#exception-filter) 依型別轉換；最後在 renderer 變成回應。

這個順序帶來幾個結果：

- **interceptor 收到錯誤本身**：`next.handle(req).await` 回傳 `Result<Response, HttpError>`，`Err` 已經過 filter 轉換，原始錯誤仍是它的 source。
- **guard 的錯誤也經過 filter 與 renderer**，但 interceptor 在 guard 裡面，所以被 guard 擋下的 request 不會經過 interceptor。要記錄每一個 request，請用 `TraceLayer` 或 middleware。
- **method 不符的 405 不會執行任何 guard、interceptor 或 filter**：它不屬於任何路由，由 renderer 以 `route = None` 渲染，並保留 axum 設定的 `Allow` header。
- **middleware 不知道路由**：它在路由比對前後都看不到 controller 或 handler 的資訊。需要路由資訊時，請用 guard 或 interceptor。它看到的是渲染好的回應，背後的錯誤用 `HttpError::in_response(&response)` 讀取。

## Guard

<!-- ignore: trait 簽章摘要，真正的定義在 hornero-core -->
```rust,ignore
pub trait Guard: Send + Sync + 'static {
    fn can_activate(&self, ctx: &mut GuardContext<'_>) -> impl Future<Output = Result<(), HttpError>> + Send;
    /// 這個 guard 會不會在這條路由上執行；預設是會
    fn applies(route: &RouteContext) -> bool { true }
    /// 它讀取哪些 guard 的 proof，那些 guard 必須在它之前執行
    fn requires(guards: &mut RequiredGuards) {}
}

pub struct GuardContext<'a> {
    pub route: &'a RouteContext,  // controller、handler、method、路徑、metadata
    pub parts: &'a mut Parts,     // request head，可以讀寫 extensions
}
```

guard 回傳 `Result` 而不是 `bool`，所以 guard 可以自己決定回 401 還是 403，以及錯誤訊息。

### Proof：guard 證明的事

驗證身分的 guard 通常會找到一個東西：登入的使用者、呼叫者在群組裡的身分。實作 `ProofGuard` 而不是 `Guard`，`check` 通過時回傳這個 proof，handler 以 `Guarded<G>` 參數取得：

<!-- ignore: trait 簽章摘要，真正的定義在 hornero-core -->
```rust,ignore
pub trait ProofGuard: Send + Sync + 'static {
    type Proof: Clone + Send + Sync + 'static;
    fn check(&self, ctx: &mut GuardContext<'_>) -> impl Future<Output = Result<Self::Proof, HttpError>> + Send;
    fn applies(route: &RouteContext) -> bool { true }
    fn requires(guards: &mut RequiredGuards) {}
}
```

- **handler 拿 `Guarded<G>`**：`Deref` 到 proof，`into_inner()` 取出。常見做法是取個別名：`type CurrentUser = Guarded<AuthGuard>;`。
- **啟動時檢查**：handler 拿 `Guarded<G>`，`G` 卻沒有在那條路由上、在它之前執行，是啟動錯誤 `missing guard`，不會等到 request 才回 500。`G` 的 `applies` 排除了那條路由也一樣。
- **guard 讀別的 guard 的 proof**：在 `requires` 宣告，用 `ctx.proof::<AuthGuard>()` 讀取。宣告的 guard 不在它之前執行，同樣是啟動錯誤。

以下範例包含一個驗證 bearer token 的 guard，以及一個讀取 metadata 與前者 proof 的權限 guard：

```rust
use hornero::prelude::*;

/// 已驗證的呼叫者：AuthGuard 的 proof。
#[derive(Clone)]
struct AuthUser {
    name: String,
    admin: bool,
}

/// handler 參數裡有它，就證明 request 通過了 AuthGuard。
type CurrentUser = Guarded<AuthGuard>;

#[derive(Injectable)]
struct TokenStore;

impl TokenStore {
    fn verify(&self, token: &str) -> Option<AuthUser> {
        match token {
            "admin-token" => Some(AuthUser { name: "alice".into(), admin: true }),
            "user-token" => Some(AuthUser { name: "bob".into(), admin: false }),
            _ => None,
        }
    }
}

#[derive(Injectable)]
struct AuthGuard {
    tokens: Arc<TokenStore>, // guard 也是 provider，可以有依賴
}

impl ProofGuard for AuthGuard {
    type Proof = AuthUser;

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<AuthUser, HttpError> {
        let token = ctx
            .parts
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(|| HttpError::unauthorized("missing bearer token"))?;
        self.tokens
            .verify(token)
            .ok_or_else(|| HttpError::unauthorized("invalid token"))
    }
}

/// Route metadata：這條路由只有管理員能用。
struct AdminOnly;

#[derive(Injectable)]
struct AdminGuard;

impl Guard for AdminGuard {
    /// 只在 `AdminOnly` 的路由上執行。
    fn applies(route: &RouteContext) -> bool {
        route.meta::<AdminOnly>().is_some()
    }

    /// 讀 AuthGuard 的 proof，所以 AuthGuard 必須先執行。
    fn requires(guards: &mut RequiredGuards) {
        guards.proof::<AuthGuard>();
    }

    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        if !ctx.proof::<AuthGuard>()?.admin {
            return Err(HttpError::forbidden("administrators only"));
        }
        Ok(())
    }
}

#[controller("/accounts")]
#[guards(AuthGuard, AdminGuard)]
struct AccountController;

#[routes]
impl AccountController {
    #[get("/me")]
    fn me(&self, user: CurrentUser) -> String {
        user.name.clone()
    }

    #[delete("/{name}")]
    #[meta(AdminOnly)]
    fn remove(&self, Path(name): Path<String>) -> String {
        format!("removed {name}")
    }
}

#[module(controllers = [AccountController], providers = [TokenStore, AuthGuard, AdminGuard])]
struct AccountModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(AccountModule).build().await.unwrap();
let client = app.client();

let anonymous = client.get("/accounts/me").await;
assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
assert_eq!(anonymous.header("www-authenticate"), Some("Bearer"));

assert_eq!(client.get("/accounts/me").bearer("user-token").await.text(), "bob");
assert_eq!(client.delete("/accounts/carol").bearer("user-token").await.status(), StatusCode::FORBIDDEN);
assert_eq!(client.delete("/accounts/carol").bearer("admin-token").await.text(), "removed carol");
# }
```

路由表也記錄 `applies` 的結果：`RouteInfo::guards()` 只列出在那條路由上會執行的 guard，OpenAPI 文件依此決定哪些路由有 guard 的安全性方案與錯誤回應。

### 註冊與解析

| 範圍 | 寫法 |
|---|---|
| 整個 controller | `#[controller]` 下方加 `#[guards(AuthGuard)]`，或 `c.guard::<AuthGuard>()` |
| 單一路由 | `#[guards(RolesGuard)]` 或 `c.get(..).guard::<RolesGuard>()` |
| 全部路由，在模組裡宣告 | `#[module(providers = [AppGuard<AuthGuard>])]`，相當於 Nest 的 `{ provide: APP_GUARD, useClass: AuthGuard }` |
| 全部路由，在啟動時設定 | `Hornero::new(AppModule).guard::<AuthGuard>()` |

guard 依序執行：global、controller、handler，第一個回傳錯誤的 guard 會中止後續流程。global guard 裡，`Hornero::guard` 註冊的先執行，接著是模組宣告的 `AppGuard`：被 import 的模組先於 import 它的模組。

**同一個 enhancer 列兩次。** 同一份清單裡重複列出同一個 enhancer 是啟動錯誤 `duplicate enhancer`：`Hornero::guard::<G>()` 呼叫兩次、`#[guards(G, G)]`、一個模組的 `providers` 裡兩個 `AppGuard<G>`、`middlewares = [M, M]` 都是，interceptor、filter 與 middleware 也一樣。不同層級的清單可以列同一個 enhancer，而且每一層都會執行：controller 與它的 handler 都掛了 `RolesGuard` 時，它對那條路由執行兩次；`Hornero::guard::<G>()` 與模組的 `AppGuard<G>` 也各執行一次。

hornero 解析 guard 實例的規則和一般依賴相同：如果 controller 所屬的模組看得到 `AuthGuard` provider（自己提供的，或 import 進來的 export），就使用那個實例。看不到時，hornero 會在該模組建立一個**私有的隱式實例**（和 Nest 的 `@UseGuards(X)` 相同），此時 guard 的依賴必須在該模組可見。global guard 則在註冊它的地方解析：`Hornero::guard` 在根模組，`AppGuard<G>` 在宣告它的模組，所以可以依賴那個模組沒有 export 的 provider。

實務上，常見做法是讓 `AuthModule` 提供並 export guard，功能模組 import `AuthModule` 就能使用，不必知道 `TokenStore` 這類細節。`examples/todo/src/auth` 就是這樣寫的。要讓所有路由都需要登入時，在 `AuthModule` 的 `providers` 加上 `AppGuard<AuthGuard>`，功能模組連 import 都不用。

### 讀取路徑參數

guard 在路由比對之後執行，所以可以用 `Path::<T>::from_request_parts(ctx.parts, &())` 讀路徑參數。參數不合格時，和 handler 一樣回 400。`examples/ledger` 的 `GroupGuard` 就是這樣檢查呼叫者是不是路徑上那個群組的成員。

guard 讀過的參數，handler 不必再 extract：

- **guard 描述它讀的參數**：實作 `hornero::openapi::ApiParams`，指向一個 `IntoParams` 型別。它守的每條路由，文件都會記下這些參數的型別與說明。沒有描述、handler 也沒取的路徑參數，文件只能記成字串，並產生 warning。
- **handler 要的值從 proof 拿**：讓 guard 成為 `ProofGuard`，把讀到的值放進 proof，handler 從 `Guarded<G>` 讀，路徑參數就只有一個來源。
- **handler 自己取參數時**，依位置取（純量或 tuple）必須取到路徑上的全部參數，否則 axum 在執行時拒絕這個 request；用不到的參數寫成 `_`。具名的 struct 依名字對應，可以只取需要的欄位。

```rust
use hornero::axum::extract::FromRequestParts;
use hornero::openapi::{ApiParams, IntoParams, OpenApiConfig, document, warnings};
use hornero::prelude::*;
use serde::Deserialize;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
struct BoardPath {
    /// The board's id.
    board_id: u32,
}

/// 只讓人進入 board 1；proof 是 board 的 id。
#[derive(Injectable)]
struct BoardGuard;

impl ProofGuard for BoardGuard {
    type Proof = u32;

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<u32, HttpError> {
        let Path(BoardPath { board_id }) =
            Path::<BoardPath>::from_request_parts(ctx.parts, &()).await?;
        if board_id != 1 {
            return Err(HttpError::not_found(format!("board {board_id} not found")));
        }
        Ok(board_id)
    }
}

/// 文件從這裡得知 `{board_id}` 是整數。
impl ApiParams for BoardGuard {
    type Params = BoardPath;
}

#[controller("/boards/{board_id}/cards")]
#[guards(BoardGuard)]
struct CardController;

#[routes]
impl CardController {
    // 依位置：board_id 也要取，只是用不到
    #[get("/{id}")]
    async fn find(&self, Path((_, id)): Path<(u32, u32)>) -> String {
        format!("card {id}")
    }

    // board_id 從 proof 拿，handler 沒有取它
    #[get("/")]
    async fn list(&self, board: Guarded<BoardGuard>) -> String {
        format!("cards of board {}", *board)
    }
}

#[module(controllers = [CardController], providers = [BoardGuard])]
struct BoardModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(BoardModule).build().await.unwrap();
let client = app.client();
assert_eq!(client.get("/boards/1/cards/7").await.text(), "card 7");
assert_eq!(client.get("/boards/1/cards").await.text(), "cards of board 1");
assert_eq!(client.get("/boards/2/cards/7").await.status(), StatusCode::NOT_FOUND);
assert_eq!(client.get("/boards/x/cards/7").await.status(), StatusCode::BAD_REQUEST);

let routes = Hornero::new(BoardModule).routes().unwrap();
let config = OpenApiConfig::new("Boards", "1.0");
assert!(warnings(&routes, &config).is_empty());
let doc = serde_json::to_value(document(&routes, &config)).unwrap();
let board_id = &doc["paths"]["/boards/{board_id}/cards"]["get"]["parameters"][0];
assert_eq!(board_id["schema"]["type"], "integer");
assert_eq!(board_id["description"], "The board's id.");
# }
```

### 全域 guard 與公開路由

把驗證設成全域，再用 metadata 標出公開的路由，讓 guard 的 `applies` 排除它們。這裡用 `Hornero::guard` 註冊；在 `AppModule` 的 `providers` 寫 `AppGuard<ApiKeyGuard>` 效果相同：

```rust
use hornero::prelude::*;

/// 標記不需要 API key 的路由
struct Public;

#[derive(Injectable)]
struct ApiKeyGuard;

impl Guard for ApiKeyGuard {
    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        match ctx.parts.headers.get("x-api-key") {
            Some(key) if key == "secret" => Ok(()),
            _ => Err(HttpError::unauthorized("missing or invalid api key")),
        }
    }
}

#[controller("/health")]
#[meta(Public)]
struct HealthController;

#[routes]
impl HealthController {
    #[get("/")]
    fn health(&self) -> &'static str {
        "ok"
    }
}

#[controller("/reports")]
struct ReportController;

#[routes]
impl ReportController {
    #[get("/")]
    fn list(&self) -> &'static str {
        "[]"
    }
}

#[module(controllers = [HealthController, ReportController])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let hornero = Hornero::new(AppModule).guard::<ApiKeyGuard>();
let routes = hornero.routes().unwrap();
let health = routes.iter().find(|route| route.controller() == "HealthController").unwrap();
assert!(health.guards().is_empty(), "the guard does not apply to it");

let app = hornero_testing::TestApp::from_hornero(hornero).build().await.unwrap();
let client = app.client();
assert_eq!(client.get("/health").await.status(), StatusCode::OK);
assert_eq!(client.get("/reports").await.status(), StatusCode::UNAUTHORIZED);
assert_eq!(client.get("/reports").header("x-api-key", "secret").await.status(), StatusCode::OK);
# }
```

`applies` 只看路由的靜態資訊（method、路徑、metadata），在建立應用時決定。`can_activate` 裡判斷 metadata 也能達到同樣的效果，但路由表與文件就看不出來這條路由其實不需要驗證。

## Metadata

metadata 以型別作為 key，取代 Nest 的 `SetMetadata` 加 `Reflector`：

- 設定：在 controller（`#[controller]` 下方）或路由方法上加 `#[meta(Roles(&["admin"]))]`，或用 builder 的 `.meta(value)`。
- 讀取：guard 用 `ctx.route.meta::<Roles>()`，interceptor、filter 與 renderer 用 `ctx.meta::<Roles>()`。
- 同一型別同時設在 controller 與 handler 上時，handler 的值優先。

metadata 型別只需要 `Send + Sync + 'static`。用 newtype 包裝值，就不會和別人的 metadata 撞名。

## Interceptor

<!-- ignore: trait 簽章摘要，真正的定義在 hornero-core -->
```rust,ignore
pub trait Interceptor: Send + Sync + 'static {
    fn intercept(&self, ctx: &RouteContext, req: Request, next: CallHandler)
        -> impl Future<Output = Result<Response, HttpError>> + Send;
}
```

Nest 用 RxJS 寫的 interceptor，在 hornero 裡就是一個 `async fn(req, next) -> Result<Response, HttpError>`：

- 呼叫 `next.handle(req).await` 之前可以修改 request，之後可以處理結果：`Ok` 是回應，`Err` 是錯誤本身（已經過 exception filter 轉換，原始錯誤仍是 source）。`?` 把錯誤原樣往外傳，`map_err` 可以換掉它。
- 不呼叫 `next` 就能直接回應（例如快取命中、維護模式），或回傳 `Err` 拒絕 request。
- 錯誤到 renderer 才變成回應，所以對回應做的修改不會出現在錯誤回應上。兩邊都要處理時就 match 結果，例如下面的 `Timing` 用 `with_header` 讓錯誤帶上 header。
- 全域 interceptor 包住 controller 的，controller 的包住 handler 的。全域 interceptor 可以用 `Hornero::interceptor::<I>()` 註冊，或在模組的 `providers` 寫 `AppInterceptor<I>`（Nest 的 `APP_INTERCEPTOR`）；前者在外層。

```rust
use std::time::Instant;

use hornero::axum::extract::Request;
use hornero::axum::http::{HeaderName, HeaderValue};
use hornero::prelude::*;

const ELAPSED: HeaderName = HeaderName::from_static("x-elapsed-us");

#[derive(Injectable)]
struct Timing;

impl Interceptor for Timing {
    async fn intercept(
        &self,
        ctx: &RouteContext,
        req: Request,
        next: CallHandler,
    ) -> Result<Response, HttpError> {
        let started = Instant::now();
        let result = next.handle(req).await; // 執行內層 interceptor 與 handler
        let elapsed = started.elapsed().as_micros() as u64;
        tracing::debug!(handler = ctx.handler(), elapsed_us = elapsed, ok = result.is_ok(), "handled");
        match result {
            Ok(mut response) => {
                response.headers_mut().insert(ELAPSED, HeaderValue::from(elapsed));
                Ok(response)
            }
            Err(err) => Err(err.with_header(ELAPSED, HeaderValue::from(elapsed))),
        }
    }
}

/// metadata：要加上的 Cache-Control 值
struct CacheFor(&'static str);

#[derive(Injectable)]
struct CacheControl;

impl Interceptor for CacheControl {
    async fn intercept(
        &self,
        ctx: &RouteContext,
        req: Request,
        next: CallHandler,
    ) -> Result<Response, HttpError> {
        let mut response = next.handle(req).await?; // 錯誤不快取，原樣往外傳
        if let Some(CacheFor(value)) = ctx.meta::<CacheFor>() {
            response
                .headers_mut()
                .insert("cache-control", HeaderValue::from_static(value));
        }
        Ok(response)
    }
}

#[controller("/catalog")]
#[interceptors(Timing)]
struct CatalogController;

#[routes]
impl CatalogController {
    #[get("/")]
    #[interceptors(CacheControl)]
    #[meta(CacheFor("max-age=60"))]
    fn list(&self) -> &'static str {
        "[]"
    }

    #[get("/{id}")]
    fn find(&self, Path(id): Path<u64>) -> Result<String, HttpError> {
        Err(HttpError::not_found(format!("item {id} not found")))
    }
}

#[module(controllers = [CatalogController])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(AppModule).build().await.unwrap();
let res = app.client().get("/catalog").await;
assert_eq!(res.header("cache-control"), Some("max-age=60"));
assert!(res.header("x-elapsed-us").is_some());

let missing = app.client().get("/catalog/7").await;
assert_eq!(missing.status(), StatusCode::NOT_FOUND);
assert!(missing.header("x-elapsed-us").is_some()); // 錯誤帶著 header
# }
```

## Exception filter

<!-- ignore: trait 簽章摘要，真正的定義在 hornero-core -->
```rust,ignore
pub trait ExceptionFilter: Send + Sync + 'static {
    type Error: std::error::Error + Send + Sync + 'static; // 相當於 @Catch(Type)
    fn catch(&self, err: &Self::Error, ctx: &RouteContext) -> impl Future<Output = HttpError> + Send;
}
```

Rust 沒有 exception。guard、interceptor、extractor 與 handler 用 `?` 拋出 domain error，exception filter 依型別把它轉成 `HttpError`：

- **依錯誤型別處理**：`?` 把任何 `std::error::Error` 轉成拋出的 `HttpError`，原始錯誤保留為 source。filter 宣告 `type Error`，只收到這個型別的錯誤，`catch` 拿到的就是 `&TodoError`。完整範例見 [錯誤處理](08-errors.md#domain-error)。
- **狀態碼寫在錯誤型別上**：大多數 filter 只是把每個 variant 對應到一個狀態碼。`#[derive(ErrorStatus)]` 讓錯誤型別自己宣告，再註冊 `AppFilter<StatusFilter<E>>`，見 [錯誤處理](08-errors.md#errorstatus狀態碼寫在錯誤型別上)。
- **每個錯誤由一個 filter 處理**：依序查看 handler 層、controller 層、全域的 filter（同一層依註冊順序；全域的先看 `Hornero::filter::<F>()`，再看模組 `providers` 裡的 `AppFilter<F>`，即 Nest 的 `APP_FILTER`），第一個型別相符的處理它。沒有 filter 處理時是不透露細節的 500，log 會寫出它的型別。
- **filter 看不到回答**：用狀態碼建構的 `HttpError`（`HttpError::not_found(..)`、`from_boxed`）以及 axum extractor 的 rejection 本身就是回答，直接交給 renderer。
- **filter 只決定狀態碼與訊息**：回傳的 `HttpError` 帶著的 header 會加在回應上，格式交給 renderer（下一節）。
- **filter 看不到 request**：手上只有錯誤與路由。回應要依 request 內容變化時，見 [依 request 資料呈現錯誤](06-scopes.md#依-request-資料呈現錯誤)。

## Renderer

整個應用的錯誤格式是一個實作 `ErrorRenderer` 的 provider，用 `Hornero::error_renderer::<R>()` 註冊，在根模組解析；沒有註冊時渲染成 problem+json。它渲染 hornero 回應的每一個錯誤：路由上 guard、interceptor、extractor 與 handler 的錯誤、axum extractor 的 rejection，以及不屬於任何路由的 404、405、panic 與關機逾時的 503。收到的是 filter 轉換之後的錯誤；`route` 是回應它的路由，後面那四種是 `None`：

```rust
use hornero::axum::http::header::CONTENT_TYPE;
use hornero::prelude::*;
use serde_json::json;

/// 在預設的 problem document 上補上出錯的路由
#[derive(Injectable)]
struct ProblemWithRoute;

impl ErrorRenderer for ProblemWithRoute {
    fn render(&self, err: &HttpError, route: Option<&RouteContext>) -> Response {
        let mut problem = err.to_problem();
        if let Some(route) = route {
            problem["instance"] = json!(route.path());
            problem["handler"] = json!(format!("{}::{}", route.controller(), route.handler()));
        }
        (err.status(), [(CONTENT_TYPE, "application/problem+json")], problem.to_string()).into_response()
    }
}

#[controller("/orders")]
struct OrderController;

#[routes]
impl OrderController {
    #[get("/{id}")]
    fn find(&self, Path(id): Path<u64>) -> Result<String, HttpError> {
        Err(HttpError::not_found(format!("order {id} not found")))
    }
}

#[module(controllers = [OrderController])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let hornero = Hornero::new(AppModule).error_renderer::<ProblemWithRoute>();

let app = hornero_testing::TestApp::from_hornero(hornero).build().await.unwrap();
let problem: serde_json::Value = app.client().get("/orders/7").await.json();
assert_eq!(problem["status"], 404);
assert_eq!(problem["detail"], "order 7 not found");
assert_eq!(problem["instance"], "/orders/{id}");
assert_eq!(problem["handler"], "OrderController::find");

// 沒有路由的 404 也是同一個格式，只是沒有 instance
let problem: serde_json::Value = app.client().get("/nowhere").await.json();
assert_eq!(problem["status"], 404);
assert!(problem.get("instance").is_none());
# }
```

renderer 不必複製 `err.headers()`：hornero 會把錯誤攜帶的 header（例如 401 預設的 `WWW-Authenticate: Bearer`）加在它的回應上（405 的 `Allow` 則由 axum 在渲染之後加上），並把錯誤附在回應的 extensions，讓 middleware 與 5xx log 讀取。middleware 自己產生的回應不是 `HttpError`，不經過 renderer，見 [錯誤回應的流向](08-errors.md#錯誤回應的流向)。renderer 也負責 panic 的 500，所以它自己不能 panic。

## Middleware

<!-- ignore: trait 簽章摘要，真正的定義在 hornero-core -->
```rust,ignore
pub trait Middleware: Send + Sync + 'static {
    fn handle(&self, req: Request, next: Next) -> impl Future<Output = Response> + Send;
}
```

需要注入依賴、但與路由無關的處理就用 middleware：

```rust
use hornero::axum::extract::Request;
use hornero::axum::http::HeaderValue;
use hornero::axum::middleware::Next;
use hornero::prelude::*;

struct ServerName(&'static str);

#[derive(Injectable)]
struct PoweredBy {
    name: Arc<ServerName>,
}

impl Middleware for PoweredBy {
    async fn handle(&self, req: Request, next: Next) -> Response {
        let mut response = next.run(req).await;
        response
            .headers_mut()
            .insert("x-powered-by", HeaderValue::from_static(self.name.0));
        response
    }
}

#[controller("/ping")]
struct PingController;

#[routes]
impl PingController {
    #[get("/")]
    fn ping(&self) -> &'static str {
        "pong"
    }
}

#[module(
    controllers = [PingController],
    providers = [value(ServerName("hornero"))],
    middlewares = [PoweredBy], // 只包住這個模組的路由
)]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(AppModule).build().await.unwrap();
assert_eq!(app.client().get("/ping").await.header("x-powered-by"), Some("hornero"));
# }
```

- **模組 middleware**（`middlewares = [..]` 或 `m.middleware::<M>()`）只包住該模組的 controller 與 mount 的路由，包括 mount 在非 `/` 前綴（例如 `/admin`）的 router 自己的 fallback。交給應用 fallback 的 request（掛在 `/` 的 router 的 fallback，或 hornero 的 404）不經過任何模組的 middleware，即使那個 router 是該模組掛的。
- **全域 middleware** 包住所有路由，包括 404 fallback。有兩種註冊方式：在啟動時用 `Hornero::middleware::<M>()`（在根模組解析），或在模組的 `providers` 放 `AppMiddleware<M>`（在宣告的模組解析，可以依賴該模組沒有 export 的 provider；相當於 Nest 模組 `configure` 裡的 `consumer.apply(M).forRoutes('*')`）。順序和 `AppGuard` 相同：`Hornero` 上註冊的在最外層，接著是模組宣告的，被 import 的模組在 import 它的模組外層。
- middleware 看到的是渲染好的回應。路由的錯誤留在回應的 extensions 上，用 `HttpError::in_response(&response)` 讀取，例如依錯誤記錄 metric，或依 request 改寫錯誤的呈現方式（見 [依 request 資料呈現錯誤](06-scopes.md#依-request-資料呈現錯誤)）。

模組宣告的全域 middleware：

```rust
use hornero::axum::extract::Request;
use hornero::axum::http::HeaderValue;
use hornero::axum::middleware::Next;
use hornero::prelude::*;

/// 只在 TenantModule 裡可見
struct TenantName(&'static str);

#[derive(Injectable)]
struct TenantHeader {
    tenant: Arc<TenantName>,
}

impl Middleware for TenantHeader {
    async fn handle(&self, req: Request, next: Next) -> Response {
        let mut response = next.run(req).await;
        response
            .headers_mut()
            .insert("x-tenant", HeaderValue::from_static(self.tenant.0));
        response
    }
}

#[module(providers = [value(TenantName("acme")), AppMiddleware<TenantHeader>])]
struct TenantModule;

#[module(imports = [TenantModule])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(AppModule).build().await.unwrap();
// 包住整個應用：沒有路由符合的 404 也經過它
assert_eq!(app.client().get("/nowhere").await.header("x-tenant"), Some("acme"));
# }
```

## tower layer

不需要 DI 的處理，直接使用 tower layer：

```rust
use hornero::prelude::*;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

#[module]
struct AppModule;

let _hornero = Hornero::new(AppModule)
    .layer(TraceLayer::new_for_http()) // 最外層
    .layer(CorsLayer::permissive());
```

- `Hornero::layer` 包住整個應用（包括 404 fallback），先加的在外層。
- `ModuleDef::layer` 只包住該模組的路由，例如只對 admin 模組加上 rate limit。
- 同一層級裡，DI middleware 在 tower layer 外面。
- `axum::middleware::from_fn` 產生的 layer 也可以直接傳給 `layer`。

### 需要依賴的 tower layer

`Hornero::layer` 在應用建立之前就要拿到 layer。layer 需要 provider 時（設定值、資料庫連線池），讓一個 provider 實作 `LayerProvider` 建立它，再以 `AppLayer<P>` 註冊在模組的 `providers`：建立應用時，hornero 向它要一次 layer，套在每個路由外面，位置在 `Hornero::layer` 裡面、`CatchPanicLayer` 外面。

<!-- ignore: trait 簽章摘要，真正的定義在 hornero-core -->
```rust,ignore
pub trait LayerProvider: Send + Sync + 'static {
    type Layer: Layer<Route> + Clone + Send + Sync + 'static; // 產生的 service 要能回應 axum 的 request
    fn layer(&self) -> Self::Layer;
}
```

```rust
use std::time::Duration;

use hornero::prelude::*;
use tower_http::timeout::TimeoutLayer;

/// 從設定讀到的值，例如 hornero-config 的一個 section
struct HttpSettings {
    timeout: Duration,
}

#[derive(Injectable)]
struct RequestTimeout {
    settings: Arc<HttpSettings>,
}

impl LayerProvider for RequestTimeout {
    type Layer = TimeoutLayer;

    fn layer(&self) -> TimeoutLayer {
        TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, self.settings.timeout)
    }
}

#[controller("/report")]
struct ReportController;

#[routes]
impl ReportController {
    #[get("/")]
    async fn build(&self) -> &'static str {
        tokio::time::sleep(Duration::from_secs(5)).await;
        "done"
    }
}

#[module(
    controllers = [ReportController],
    providers = [
        value(HttpSettings { timeout: Duration::from_millis(20) }),
        AppLayer<RequestTimeout>,
    ],
)]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(AppModule).build().await.unwrap();
let timeout = app.client().get("/report").await;
assert_eq!(timeout.status(), StatusCode::REQUEST_TIMEOUT);
// layer 回的空白錯誤，也會渲染成應用的錯誤格式
assert_eq!(timeout.header("content-type"), Some("application/problem+json"));
# }
```

**layer 的錯誤。** tower layer 不知道 hornero，它擋下 request 時回的常常是沒有 body 的錯誤狀態碼，例如 `TimeoutLayer` 的 408、限流的 429、session layer 存檔失敗的 500。hornero 在最外層把這種回應交給 renderer 重新渲染，保留 layer 設定的 header，所以 API 的每一個錯誤都是同一個格式。controller handler 自己回傳的空白錯誤（例如 `StatusCode::CONFLICT`）不受影響。mount 的 axum router 回的空白錯誤會重新渲染，因為 hornero 分不出那是 router 裡的 handler 還是 layer 回的；要原樣送出，回應加上 body 或 `Content-Type`。

`examples/ledger` 的 session 也是這樣掛上的：tower-sessions 的 store 需要 DI 建立的連線池（`apps/backend/src/auth/session.rs`）。

## 該用哪一個？

| 需求 | 選擇 |
|---|---|
| 擋下沒有權限的 request | Guard |
| handler 需要已驗證的使用者 | [`ProofGuard`](#proofguard-證明的事)，handler 拿 `Guarded<G>` |
| handler 需要的資料要靠 provider 取得 | [`Extractor`](06-scopes.md#需要-provider-的-extractor)，只有要求它的 handler 才執行 |
| 依路由 metadata 決定行為（快取、權限、速率） | Guard 或 Interceptor |
| 計時、log handler 名稱、修改回應或錯誤 | Interceptor |
| 把 domain error 轉成狀態碼 | Exception filter |
| 統一錯誤格式 | Renderer（`Hornero::error_renderer::<R>()`） |
| 需要依賴、與路由無關（API key 驗證、租戶解析） | Middleware |
| 通用 HTTP 處理（trace、CORS、壓縮、timeout） | tower layer |
| tower layer，但它需要 provider（設定值、session store） | [`AppLayer<P>`](#需要依賴的-tower-layer) |
