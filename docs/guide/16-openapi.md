# 16. OpenAPI：hornero-openapi

`hornero-openapi` 從應用的路由產生 [OpenAPI 3.1](https://spec.openapis.org/oas/v3.1.0) 文件，並提供 Swagger UI，相當於 `@nestjs/swagger`。它建立在 [utoipa](https://docs.rs/utoipa) 之上，但不需要像 utoipa 那樣替每個 handler 寫 `#[utoipa::path(...)]`：路徑、參數、body、回應與身分驗證，大多直接從 handler 的簽名與 guard 推導出來。

```toml
[dependencies]
hornero = { path = "../hornero/crates/hornero", features = ["swagger-ui"] }
utoipa = "6"
serde = { version = "1", features = ["derive"] }
```

- `swagger-ui` feature 包含 `openapi`，並在 `/docs` 提供 Swagger UI；只需要 JSON 文件時開 `openapi` 即可。Swagger UI 的檔案在編譯時就嵌進執行檔，不需要網路。
- `utoipa` 必須加在你自己的依賴裡：`#[derive(ToSchema)]` 產生的程式碼會引用 `utoipa`，和 garde 的情況一樣。版本必須是 6。
- 需要 Rust 1.88 以上（utoipa 6 的要求）。

## 掛上文件

在根模組 import `OpenApiModule::for_root`，DTO 加上 `#[derive(ToSchema)]`：

```rust
use hornero::openapi::{OpenApiConfig, OpenApiModule, ToSchema};
use hornero::prelude::*;
use serde::{Deserialize, Serialize};

/// 一筆待辦事項。
#[derive(Serialize, ToSchema)]
struct Todo {
    id: u64,
    title: String,
}

#[derive(Deserialize, ToSchema)]
struct CreateTodo {
    title: String,
}

#[controller("/todos")]
struct TodoController;

#[routes]
impl TodoController {
    /// 列出所有待辦事項。
    #[get("/")]
    async fn list(&self) -> Json<Vec<Todo>> {
        Json(vec![Todo { id: 1, title: "寫文件".into() }])
    }

    /// 新增一筆待辦事項。
    #[post("/")]
    #[api_response(201)]
    async fn create(&self, Json(input): Json<CreateTodo>) -> (StatusCode, Json<Todo>) {
        (StatusCode::CREATED, Json(Todo { id: 2, title: input.title }))
    }
}

#[module(controllers = [TodoController])]
struct TodoModule;

#[module(imports = [
    OpenApiModule::for_root(OpenApiConfig::new("Todo API", "1.0")),
    TodoModule,
])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(AppModule).build().await.unwrap();
let doc: serde_json::Value = app.client().get("/docs/openapi.json").await.json();

let create = &doc["paths"]["/todos"]["post"];
assert_eq!(create["summary"], "新增一筆待辦事項。");
assert_eq!(
    create["requestBody"]["content"]["application/json"]["schema"]["$ref"],
    "#/components/schemas/CreateTodo"
);
assert_eq!(
    create["responses"]["201"]["content"]["application/json"]["schema"]["$ref"],
    "#/components/schemas/Todo"
);
assert_eq!(doc["components"]["schemas"]["Todo"]["description"], "一筆待辦事項。");

// Swagger UI
assert_eq!(app.client().get("/docs/").await.status(), StatusCode::OK);
# }
```

啟動後打開 `http://localhost:8000/docs` 就是 Swagger UI，`/docs/openapi.json` 是文件本身。兩者都在 `Hornero::global_prefix` 之下：前綴是 `/api` 時，網址是 `/api/docs`。

文件在啟動時由[路由表](../api/hornero-core.md#routesrouteinfo-與-enhancerinfo)產生一次，所以每個模組的 controller 路由都會出現，路徑也包含 global prefix 與 controller prefix。`mount_router` 與 `mount` 掛上的 axum router 不在文件裡，hornero 不知道它們的路由。

## 從簽名推導什麼

`#[routes]` 在編譯時讀 handler 的參數與回傳型別：

| handler 的寫法 | 文件中的結果 |
|---|---|
| `Path(id): Path<u64>` | path 參數，名稱取自路徑中的 `{id}` |
| `Path((a, b)): Path<(String, u32)>` | 依序對應路徑中的參數 |
| `Path(p): Path<Params>` | `Params` 的欄位，`Params` 需要 `#[derive(IntoParams)]` 或 `#[derive(ToSchema)]` |
| `Query(q): Query<Filter>` | query 參數，同上；`Option` 欄位不是必填 |
| `Json(body): Json<T>` | `application/json` 的 request body |
| `Form(body): Form<T>` | `application/x-www-form-urlencoded` 的 request body |
| `form: Multipart`（`multipart` feature） | `multipart/form-data` 的 request body。簽名說不出欄位，所以 schema 只是 `object`，並產生 warning；用 `#[api_body]` 描述欄位（見下一節的範例） |
| `Valid(..): Valid<E>` | `E` 的推導結果，加上 422 回應，body 是 `ValidationProblem`（見下方的錯誤回應）；`E` 的型別有 [`ValidationDoc`](11-validation.md#規則寫進-openapi-文件validationdoc) 時，garde 的規則也寫進 schema |
| 回傳 `Json<T>` | 200，`application/json` |
| 回傳 `Created<T>` | 201，`application/json`，加上 `Location` header |
| 回傳 `(StatusCode, Json<T>)`、`(StatusCode, HeaderMap, Json<T>)` | tuple 最後一個元素決定 body；狀態碼要用 `#[api_response]` 說明 |
| 回傳 `Result<T, E>` | `T` 的推導結果，加上 `default` 回應（problem+json） |
| 回傳 `String`、`&'static str` / `Html<_>` | `text/plain` / `text/html` 字串 |
| 回傳 `StatusCode`、`()`、`HeaderMap`、header 陣列、`Redirect`、`NoContent` | 沒有 body 的 200 |
| 回傳其他型別：型別別名、`Response`、`impl IntoResponse` | 沒有 body，並產生 warning（見下方的限制） |
| doc comment | 第一段是 `summary`，其餘是 `description` |
| `#[deprecated]` | `deprecated: true` |
| controller 名稱 | tag：`TodoController` 是 `Todo` |
| handler 名稱 | `operationId`：`TodoController_create` |

其他參數（`Guarded<G>`、自訂 extractor、`HeaderMap`、`Extension`）不影響文件。guard 與 extractor 讀的參數、會回的錯誤由它們自己描述，見 [身分驗證：從 guard 推導](#身分驗證從-guard-推導) 與 [錯誤回應](#錯誤回應從-guardextractor-與-filter-推導)。

**201 與 `Location`。** 建立資源的 handler 回傳 `Created<T>`：`Created::child(id, body)` 的 `Location` 是 request 的路徑加上 `/{id}`，`Created::at(path, body)` 是 global prefix 底下的 `path`，`Created::new(url, body)` 照原樣使用。文件從回傳型別就知道狀態碼、body 與 header，不必再寫 `#[api_response(201)]`：

```rust
use hornero::openapi::{OpenApiConfig, ToSchema, document};
use hornero::prelude::*;
use serde::Serialize;

#[derive(Serialize, ToSchema)]
struct Todo {
    id: u64,
}

#[controller("/todos")]
struct TodoController;

#[routes]
impl TodoController {
    #[post("/")]
    async fn create(&self) -> Created<Todo> {
        Created::child(42, Todo { id: 42 })
    }
}

#[module(controllers = [TodoController])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let hornero = Hornero::new(AppModule).global_prefix("/api");
let doc = serde_json::to_value(document(&hornero.routes().unwrap(), &OpenApiConfig::new("Todos", "1.0"))).unwrap();
let created = &doc["paths"]["/api/todos"]["post"]["responses"]["201"];
assert_eq!(created["headers"]["Location"]["schema"]["type"], "string");

let app = hornero_testing::TestApp::from_hornero(hornero).build().await.unwrap();
let res = app.client().post("/api/todos").await;
assert_eq!(res.status(), StatusCode::CREATED);
assert_eq!(res.header("location"), Some("/api/todos/42"));
# }
```

`child` 與 `at` 的位置由路由算出，所以只能當 controller handler 的回應；掛載的 axum router 裡請用 `Created::new`。

body 與參數的型別這樣對應到 schema：

| Rust 型別 | Schema |
|---|---|
| 有 `#[derive(ToSchema)]` 的 struct 或 enum | `$ref` 到 `components.schemas` 裡的同名 schema |
| 泛型，例如 `Page<Todo>` | 直接展開（泛型的各種實例共用一個名稱，不能放進 components） |
| `Vec<T>`、`[T]`、`HashSet<T>`、`BTreeSet<T>` | `array` |
| `Option<T>` | `T` 或 `null` |
| `HashMap<K, V>`、`BTreeMap<K, V>` | 以 `additionalProperties` 描述值的 object |
| `Box<T>`、`Arc<T>`、`Rc<T>`、`Cow<T>`、`&T` | 同 `T` |
| 數字、`bool`、`String`、`char` | 對應的基本型別 |
| `Uuid`、`DateTime`、`NaiveDate`、`Url`… | 帶 `format` 的字串（除非它自己實作了 `ToSchema`） |
| `serde_json::Value` | 任何值 |

推導只看語法，所以有兩個限制：

- **型別別名與自訂 extractor 認不出來**。
  - 參數：`type Body = Json<Todo>` 或自製的 body extractor，用 `#[api_body]` 說明。反過來，名稱是 `Multipart` 的型別都會當成 axum 的 `Multipart`。
  - 回傳型別：`type Made<T> = (StatusCode, Json<T>)`、`Response`、`impl IntoResponse` 這類型別看不出 body。成功回應（204 除外）因此沒有 body 時，會產生 warning。解決方法有兩種：在簽名直接寫出 `Json<T>`（或 `Created<T>`），或用 `#[api_response(201, body = T)]` 說明。只有 `#[api_response(201)]`、沒有寫 `body` 不夠，因為 2xx 的 body 仍然是從回傳型別推導的。
- **名稱是 `Created` 的型別都會當成 hornero 的 `Created<T>`**。

## 補充推導不出來的部分

| 屬性 | 位置 | 作用 |
|---|---|---|
| `#[api_response(status, description = "..", body = T, content_type = "..", replace)]` | handler，或 `#[controller]` 下方 | 一個回應；除了狀態碼都可以省略。錯誤狀態碼的說明會和推導出來的合併；`replace` 讓推導出來的說明不列入，handler 上的 `replace` 也蓋過 controller 的 |
| `#[raises(E::Variant, ..)]`、`#[raises(E)]` | handler，或 `#[controller]` 下方 | 這條路由會拋出的錯誤；狀態碼與說明來自 `E` 的 [`#[status]`](08-errors.md#errorstatus狀態碼寫在錯誤型別上)，`#[raises(E)]` 是 `E` 的每一個 4xx |
| `#[api_body(T, content_type = "..")]` | handler | request body，覆蓋推導的結果；`content_type` 預設 `application/json` |
| `#[api_tags("A", "B")]` | handler，或 `#[controller]` 下方 | 取代預設的 tag |
| `#[api_exclude]` | handler，或 `#[controller]` 下方 | 不出現在文件裡 |

沒有寫 `body` 的 `#[api_response]` 依狀態碼決定 body：

- **2xx**（204 除外）沿用從回傳型別推導的 body，所以 `#[api_response(201)]` 就足以把 `(StatusCode, Json<Todo>)` 說清楚。
- **4xx、5xx** 是 hornero 的錯誤格式：`application/problem+json` 的 `ProblemDetails` schema（見 [錯誤處理](08-errors.md)），422 一定列出欄位錯誤時（只有 `Valid<E>` 與 `#[status(422, details)]` 會回它）是 `ValidationProblem`，它的 `errors` 是必填的 `FieldError` 陣列；其他來源也可能回 422 時，仍是 `ProblemDetails`。guard、extractor 與 filter 產生的狀態碼可以不寫，見 [錯誤回應](#錯誤回應從-guardextractor-與-filter-推導)。用 `Hornero::error_renderer::<R>()` 換掉格式時，文件推導不出新的格式，請用 `.modify` 改寫錯誤回應的 media type 與 schema。
- 只要宣告了任何 2xx，就不會再自動加上 200。
- `description` 預設是狀態碼的標準說明，例如 `Not Found`。

寫在 `#[controller]` 下方的 `#[api_response]` 套用到每一條路由。成功的狀態碼，handler 自己寫了就以 handler 為準；錯誤的狀態碼則合併說明。

```rust
use hornero::axum::extract::Multipart;
use hornero::openapi::ToSchema;
use hornero::prelude::*;
use serde::Serialize;

/// `Multipart` 讀取的欄位，只用來寫文件。
#[derive(ToSchema)]
struct Upload {
    name: String,
    /// 檔案內容：二進位，不是數字陣列。
    #[schema(value_type = String, content_media_type = "application/octet-stream")]
    file: Vec<u8>,
}

#[derive(Serialize, ToSchema)]
struct Stored {
    names: Vec<String>,
}

#[controller("/files")]
#[api_tags("Files")]
#[api_response(401, description = "需要登入")]
struct FileController;

#[routes]
impl FileController {
    /// 上傳檔案。
    #[post("/")]
    #[api_body(Upload, content_type = "multipart/form-data")]
    #[api_response(200, body = Stored, description = "已儲存的檔名")]
    #[api_response(413)]
    async fn upload(&self, _form: Multipart) -> Response {
        StatusCode::OK.into_response()
    }

    #[get("/debug")]
    #[api_exclude]
    async fn debug(&self) -> &'static str {
        "ok"
    }
}

#[module(controllers = [FileController])]
struct AppModule;

let routes = Hornero::new(AppModule).routes().unwrap();
let doc = hornero::openapi::document(&routes, &hornero::openapi::OpenApiConfig::new("Files", "1.0"));
let doc = serde_json::to_value(&doc).unwrap();
let upload = &doc["paths"]["/files"]["post"];
assert_eq!(upload["tags"], serde_json::json!(["Files"]));
assert_eq!(
    upload["requestBody"]["content"]["multipart/form-data"]["schema"],
    serde_json::json!({ "$ref": "#/components/schemas/Upload" })
);
assert_eq!(
    doc["components"]["schemas"]["Upload"]["properties"]["file"],
    serde_json::json!({
        "type": "string",
        "contentMediaType": "application/octet-stream",
        "description": "檔案內容：二進位，不是數字陣列。",
    })
);
assert_eq!(upload["responses"]["401"]["description"], "需要登入");
assert_eq!(upload["responses"]["413"]["description"], "Payload Too Large");
assert!(doc["paths"]["/files/debug"].is_null());
```

## 身分驗證：從 guard 推導

替負責驗證身分的 guard 實作 `ApiSecurity`，經過它的每一條路由（全域的 `Hornero::guard`、模組的 `AppGuard`、controller 或 handler 上的 `#[guards]`）都會在文件裡要求這個 security scheme，Swagger UI 也會出現「Authorize」按鈕。不需要像 Nest 那樣在每個 controller 上重複 `@ApiBearerAuth()`：

```rust
use hornero::openapi::{ApiErrors, ApiSecurity, SecurityScheme};
use hornero::prelude::*;
use hornero::RouteInfo;

/// 標記不需要登入的路由：`#[meta(Public)]`。
struct Public;

#[derive(Injectable)]
struct AuthGuard;

impl Guard for AuthGuard {
    // Public 的路由不執行它，文件也就不要求 token。
    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn can_activate(&self, _ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        // 檢查 bearer token……
        Ok(())
    }
}

impl ApiSecurity for AuthGuard {
    fn scheme() -> (&'static str, SecurityScheme) {
        ("bearer", SecurityScheme::bearer_jwt())
    }
}

/// 沒有 token 時回 401：每條執行這個 guard 的路由都會列出它。
impl ApiErrors for AuthGuard {
    fn responses(_: &RouteInfo) -> Vec<(u16, &'static str)> {
        vec![(401, "Missing or invalid token")]
    }
}

#[controller("/me")]
struct MeController;

#[routes]
impl MeController {
    #[get("/")]
    async fn me(&self) -> &'static str {
        "alice"
    }

    #[get("/ping")]
    #[meta(Public)]
    async fn ping(&self) -> &'static str {
        "pong"
    }
}

#[module(controllers = [MeController], providers = [AppGuard<AuthGuard>])]
struct AppModule;

let routes = Hornero::new(AppModule).routes().unwrap();
let doc = hornero::openapi::document(&routes, &hornero::openapi::OpenApiConfig::new("Me", "1.0"));
let doc = serde_json::to_value(&doc).unwrap();
assert_eq!(doc["paths"]["/me"]["get"]["security"], serde_json::json!([{ "bearer": [] }]));
assert_eq!(doc["paths"]["/me"]["get"]["responses"]["401"]["description"], "Missing or invalid token");
assert!(doc["paths"]["/me/ping"]["get"]["security"].is_null());
assert!(doc["paths"]["/me/ping"]["get"]["responses"]["401"].is_null());
assert_eq!(doc["components"]["securitySchemes"]["bearer"]["bearerFormat"], "JWT");
```

- 文件只看在那條路由上執行的 guard，也就是 `applies` 回傳 `true` 的路由。guard 在 `can_activate` 裡自己判斷 metadata 放行時，改用 `ApiSecurity::required(route)` 說明哪些路由需要它。
- `scheme()` 回傳 scheme 的名稱與內容。名稱相同的 guard 共用一個 scheme。
- 一條路由經過好幾個實作 `ApiSecurity` 的 guard 時，全部都是必要條件。
- 自己驗證身分的 [`Extractor`](06-scopes.md#需要-provider-的-extractor) 也可以實作 `ApiSecurity`：handler 有這個參數的路由就會要求它的 scheme。
- `scopes(route)` 回傳 OAuth2 / OpenID Connect 需要的 scope，預設沒有。
- `SecurityScheme` 提供 `bearer()`、`bearer_jwt()`、`basic()`、`api_key_header(name)`、`api_key_query(name)`、`api_key_cookie(name)`；OAuth2 這類較複雜的 scheme，從 utoipa 的 `SecurityScheme` 轉換即可。

guard 讀的路徑或 query 參數，實作 `ApiParams` 描述，見 [讀取路徑參數](05-request-pipeline.md#讀取路徑參數)：它守的每條路由都會用這些描述，handler 不必為了文件再取一次參數。沒有描述、handler 也沒取的路徑參數會記成字串，並產生 warning。

guard 的 scheme 是 `#[derive(Injectable)]` 記錄下來的：開啟 `openapi` feature 時，derive 會在 [`Injectable::describe`](../api/hornero-core.md#trait-injectable) 裡檢查型別是否實作了 `ApiSecurity`。手寫 `Injectable` 的 guard 要自己呼叫 `hornero::openapi::describe_security::<Self>(meta)`，見 [API 參考](../api/hornero-openapi.md#describe_security)。

## 錯誤回應：從 guard、extractor 與 filter 推導

一條路由會回哪些錯誤，有四個來源，文件把它們合併：

1. **路由自己的 `#[api_response]`**（handler 或 controller 上的）。
2. **`#[raises(..)]`**：handler 宣告會拋出的錯誤，狀態碼與說明來自錯誤型別上的 [`#[status]`](08-errors.md#errorstatus狀態碼寫在錯誤型別上)。
3. **`Valid<E>`** 的 422。
4. **路由上的 guard、extractor 與 exception filter** 實作的 `ApiErrors`。guard 只算 `applies` 這條路由的；filter 算每一個會被試到的（handler、controller、全域）。

同一個狀態碼有好幾個說明時，全部列出：「- No such category in the group」「- No such group, or you are not a member of it」。路由的 `#[api_response(.., replace)]` 讓推導出來的說明不列入：寫在 handler 上時只剩它，寫在 controller 上時保留 handler 自己寫的說明。

```rust
use hornero::openapi::{ApiErrors, OpenApiConfig, document, warnings};
use hornero::prelude::*;
use hornero::RouteInfo;

#[derive(Debug, thiserror::Error, ErrorStatus)]
enum OrderError {
    #[error("order {0} not found")]
    #[status(404, description = "No order has this id")]
    Missing(u64),
    #[error("order {0} is shipped")]
    #[status(409, description = "The order has shipped")]
    Shipped(u64),
}

/// 只讓 shop 1 的人進來。
#[derive(Injectable)]
struct ShopGuard;

impl Guard for ShopGuard {
    async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
        Ok(())
    }
}

impl ApiErrors for ShopGuard {
    fn responses(_: &RouteInfo) -> Vec<(u16, &'static str)> {
        vec![(404, "No such shop")]
    }
}

#[controller("/orders")]
#[guards(ShopGuard)]
#[filters(StatusFilter<OrderError>)]
struct OrderController;

#[routes]
impl OrderController {
    #[get("/")]
    async fn list(&self) -> &'static str {
        "[]"
    }

    #[delete("/{id}")]
    #[raises(OrderError::Missing, OrderError::Shipped)]
    async fn cancel(&self, Path(id): Path<u64>) -> Result<StatusCode, HttpError> {
        Err(OrderError::Shipped(id))?
    }
}

#[module(controllers = [OrderController])]
struct AppModule;

let routes = Hornero::new(AppModule).routes().unwrap();
let config = OpenApiConfig::new("Orders", "1.0");
assert!(warnings(&routes, &config).is_empty());
let doc = serde_json::to_value(document(&routes, &config)).unwrap();
let cancel = &doc["paths"]["/orders/{id}"]["delete"]["responses"];
assert_eq!(cancel["404"]["description"], "- No order has this id\n- No such shop");
assert_eq!(cancel["409"]["description"], "The order has shipped");
let list = &doc["paths"]["/orders"]["get"]["responses"];
assert_eq!(list["404"]["description"], "No such shop");
assert!(list["409"].is_null());
```

- **`ApiErrors::responses(route)`** 依路由決定要列出什麼，例如 403 只列在有 `#[meta(OwnerOnly)]` 的路由；回傳空的清單就是這條路由什麼都不列。
- **`#[raises]` 的錯誤要有 filter 轉換**：路由上沒有任何 filter 處理 `E` 時，它實際上會回 500，所以文件產生 warning，提示註冊 `AppFilter<StatusFilter<E>>`。
- **手寫 `ExceptionFilter` 的錯誤**，hornero 不知道哪條路由會拋出它，所以每條會試到這個 filter 的路由都會呼叫它的 `responses(route)`，全域 filter 也一樣。錯誤型別能 derive `ErrorStatus` 時，用 `#[raises]` 比較精確。
- 和 `ApiSecurity` 一樣由 `#[derive(Injectable)]` 記錄；手寫 `Injectable` 的 guard、extractor 或 filter 呼叫 `hornero::openapi::describe_errors::<Self>(meta)`。

## 推導不出來的時候

型別沒有實作 `ToSchema`（或 query 型別沒有實作 `IntoParams` 也沒有 `ToSchema`）不會讓編譯失敗：那個 body 會被記成「任何值」，並在啟動時以 `tracing` 印出警告，說明是哪條路由、哪個型別。回傳型別認不出來、使得成功回應沒有 body 時也一樣。在測試裡檢查 `warnings` 是空的，就能確保文件完整：

```rust
use hornero::openapi::{OpenApiConfig, warnings};
use hornero::prelude::*;
use serde::Deserialize;

#[derive(Deserialize)] // 忘了 ToSchema
struct Note {
    text: String,
}

#[controller("/notes")]
struct NoteController;

#[routes]
impl NoteController {
    #[post("/")]
    async fn create(&self, Json(note): Json<Note>) -> String {
        note.text
    }
}

#[module(controllers = [NoteController])]
struct AppModule;

let routes = Hornero::new(AppModule).routes().unwrap();
assert_eq!(
    warnings(&routes, &OpenApiConfig::new("Notes", "1.0")),
    ["POST /notes (NoteController::create): `Note` does not implement `utoipa::ToSchema`, \
      so it is documented as any value; add `#[derive(ToSchema)]` to it"]
);
```

## 不啟動 server 輸出文件

`hornero::openapi::document` 只需要路由表。`Hornero::routes()` 不會建構任何 provider、也不會連資料庫，所以可以在測試或 build 步驟裡把文件寫成檔案，交給前端產生 client：

```rust,no_run
use hornero::openapi::{OpenApiConfig, document};
use hornero::prelude::*;
# #[module]
# struct AppModule;

let routes = Hornero::new(AppModule).global_prefix("/api").routes().unwrap();
let doc = document(&routes, &OpenApiConfig::new("Todo API", "1.0"));
std::fs::write("openapi.json", doc.to_pretty_json().unwrap()).unwrap();
```

## `OpenApiConfig`

| 方法 | 作用 |
|---|---|
| `new(title, version)` | 文件標題與 API 版本 |
| `.description(text)` | API 說明，可以用 Markdown |
| `.path(path)` | Swagger UI 的位置，預設 `/docs`；文件在 `{path}/openapi.json` |
| `.server(url)` | API 的網址；沒有設定時，Swagger UI 對提供文件的主機發 request |
| `.tag(name, description)` | 描述一個 tag；宣告過的 tag 排在前面 |
| `.schema::<T>()` | 把沒有出現在任何 handler 簽名裡的型別放進 `components.schemas` |
| `.filter(fn(&RouteInfo) -> bool)` | 只記錄部分路由 |
| `.modify(fn(&mut OpenApi))` | 最後修改產生的文件，處理 hornero 推導不了的任何東西 |

每次呼叫 `OpenApiModule::for_root` 都是一個獨立的模組，所以可以用 `path` 與 `filter` 提供兩份文件，例如對外 API 與後台 API：

```rust
use hornero::openapi::{OpenApiConfig, OpenApiModule};
use hornero::prelude::*;
# #[module]
# struct ShopModule;
# #[module]
# struct AdminModule;

#[module(imports = [
    OpenApiModule::for_root(
        OpenApiConfig::new("Shop API", "1.0").filter(|route| route.module() != "AdminModule")
    ),
    OpenApiModule::for_root(
        OpenApiConfig::new("Admin API", "1.0")
            .path("/admin/docs")
            .filter(|route| route.module() == "AdminModule")
    ),
    ShopModule,
    AdminModule,
])]
struct AppModule;
# Hornero::new(AppModule).validate().unwrap();
```

文件本身是公開的：`OpenApiModule` 掛上的是一般的 axum router，不經過任何 guard。不想在正式環境公開文件時，手寫根模組的 `define`，依設定決定要不要 `m.import(OpenApiModule::for_root(...))`（寫法見 [動態模組](03-modules.md#動態模組)）。

## 對照 @nestjs/swagger

| @nestjs/swagger | hornero |
|---|---|
| `DocumentBuilder` | `OpenApiConfig` |
| `SwaggerModule.setup('docs', app, document)` | `OpenApiModule::for_root(config)` |
| `SwaggerModule.createDocument` | `hornero::openapi::document(&routes, &config)` |
| `@ApiProperty()` | `#[derive(ToSchema)]`，欄位上的 `#[schema(...)]` |
| Swagger CLI plugin（從 TypeScript 型別推導） | `#[routes]` 從 handler 簽名推導，預設開啟 |
| `@ApiOperation({ summary })` | doc comment |
| `@ApiResponse()` | `#[api_response(...)]` |
| `@ApiBody()` | `#[api_body(...)]` |
| `@ApiTags()` | `#[api_tags(...)]`，預設是 controller 名稱 |
| `@ApiBearerAuth()` | 在 guard 上 `impl ApiSecurity` |
| `@ApiExcludeEndpoint()`、`@ApiExcludeController()` | `#[api_exclude]` |

完整的 API 見 [`hornero-openapi` API 參考](../api/hornero-openapi.md)，設計取捨見 [ADR 0006](../adr/0006-openapi-inference.md)。
