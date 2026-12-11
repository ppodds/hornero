# `hornero-validation` API 參考

以 [garde](https://docs.rs/garde) 驗證 request，相當於 Nest 的 `ValidationPipe`。serde 已經把 request 解析成型別，`Valid<E>` 再加上 serde 表達不了的規則（長度、範圍、格式…）。

```toml
[dependencies]
hornero-validation = { path = "crates/hornero-validation" }
garde = { version = "0.23", features = ["derive"] }   # derive macro 產生的程式碼使用 ::garde 路徑
```

| 項目 | 用途 |
|---|---|
| [`Valid<E>`](#valide) | 包住 extractor，驗證它取出的值 |
| [`Validated`](#trait-validated) | 可以被 `Valid` 包住的 extractor |
| [`field_errors`](#field_errors) | 把 garde 的 `Report` 轉成 `FieldError` 的清單 |
| [`ValidationDoc`](#derivevalidationdoc) | `openapi` feature：把 garde 的規則寫進 OpenAPI 文件 |
| `garde` | re-export 的 garde crate |

使用方式見 [驗證](../guide/11-validation.md)。

---

## `Valid<E>`

```rust,ignore
#[derive(Debug, Clone, Copy, Default)]
pub struct Valid<E>(pub E);

impl<S, E> FromRequest<S> for Valid<E>
where E: FromRequest<S> + Validated, <E::Target as Validate>::Context: Default { /* ... */ }

impl<S, E> FromRequestParts<S> for Valid<E>
where E: FromRequestParts<S> + Validated, <E::Target as Validate>::Context: Default { /* ... */ }
```

| 寫法 | 驗證的對象 |
|---|---|
| `Valid(Json(body)): Valid<Json<T>>` | JSON body |
| `Valid(Form(form)): Valid<Form<T>>` | form body |
| `Valid(Query(q)): Valid<Query<T>>` | query string |
| `Valid(Path(p)): Valid<Path<T>>` | 路徑參數（`T` 需要是 struct，例如 `#[derive(Deserialize, Validate)] struct Params { id: u64 }`） |

`T` 必須實作 `garde::Validate`，且它的 `Context` 實作 `Default`（沒有自訂 context 時就是 `()`）。

### 錯誤

| 狀況 | 回應 |
|---|---|
| 驗證失敗 | `422 Unprocessable Entity`，`detail` 為 `validation failed`，`errors` 列出每個欄位錯誤 |
| 內層 extractor 拒絕（JSON 格式錯誤、缺少 query 參數…） | 原本的狀態碼（400、415、422…），`detail` 為 axum 的錯誤訊息，rejection 的 header 保留 |
| 內層 extractor 以 `HttpError` 拒絕（`Rejection = HttpError` 的自訂 extractor） | 那個 `HttpError` 本身：狀態碼、訊息、細節與 header 都不變；它以 `?` 或 `raise` 拋出的 domain error 和當 handler 參數時一樣交給 exception filter |
| 內層 extractor 的 rejection 不是錯誤狀態（例如 `Redirect`） | 原樣送出 |

內層的 rejection 以 [`HttpError::from_rejection`](hornero-core.md#httperror) 讀取，和 hornero 讀取 handler 參數的 rejection 是同一段邏輯。
兩者都是 `HttpError`：在 controller 路由上由應用的 [renderer](hornero-core.md#errorrenderer) 渲染（預設 problem+json），在 mount 的 axum router 裡渲染成 problem+json。驗證失敗是 [`HttpError::validation`](hornero-core.md#httperror)：`errors` 的每一筆是 [`FieldError`](hornero-core.md#fielderror) `{ "path": "...", "message": "..." }`，巢狀欄位的 path 像 `address.city` 或 `tags[0]`。

---

## `field_errors`

```rust,ignore
pub fn field_errors(report: &garde::Report) -> Vec<FieldError>;
```

garde 的驗證結果，每個欄位錯誤一筆 [`FieldError`](hornero-core.md#fielderror)，依 path 排序：和 `Valid` 的 422 相同的內容。給自己呼叫 `validate()` 的程式，用 `HttpError::validation(field_errors(&report))` 回應同樣的 422。

---

## `#[derive(ValidationDoc)]`

```toml
hornero-validation = { path = "crates/hornero-validation", features = ["openapi"] }
```

開啟 `openapi` feature（它也開啟 hornero 的 `openapi`）時可用。讀 struct 欄位上的 `#[garde(..)]`，讓 OpenAPI 文件寫出同樣的限制：handler 的 `Valid<Json<T>>`、`Valid<Form<T>>` 加到 `T` 的 schema，`Valid<Query<T>>` 加到參數。限制的值在產生文件時計算，所以可以用常數。

| `#[garde(..)]` | JSON Schema |
|---|---|
| `length(chars, min, max)`，字串 | `minLength`、`maxLength` |
| `length(min, max)`，集合 | `minItems`、`maxItems` |
| `range(min, max)`，數字 | `minimum`、`maximum` |
| `pattern(..)` | `pattern`；字面值或 garde 接受的 static regex |
| `email`、`url` | `format`：`email`、`uri` |
| `inner(..)` | `Option` 的值，或陣列的元素 |
| `dive` | 那個欄位型別的規則；它也要 derive `ValidationDoc` |

其他規則（`custom`、`ascii`、`if` 等）不寫進文件。產生 [warning](hornero-openapi.md#document-與-warnings) 的情況：字串的 `length` 不是 `chars` 模式（JSON Schema 以字元計算）、規則套在 `$ref` 的欄位上、schema 找不到欄位（例如用了 serde 以外的改名方式），以及 `#[schema]` 或 `#[param]` 已經寫了不同的值，此時文件以規則為準。欄位名稱依 serde 的 `rename` 與 `rename_all`；`skip`、`skip_deserializing` 與 `flatten` 的欄位略過。

範例見 [驗證](../guide/11-validation.md#規則寫進-openapi-文件validationdoc)。

---

## `trait Validated`

```rust,ignore
pub trait Validated {
    type Target: Validate;
    fn target(&self) -> &Self::Target;
}
```

| 項目 | 說明 |
|---|---|
| `Target` | 要驗證的型別 |
| `target(&self)` | 取出要驗證的值 |

已經為 `Json<T>`、`Form<T>`、`Query<T>`、`Path<T>` 實作。為自己的 extractor 實作後，就能寫 `Valid<MyExtractor<T>>`。

---

## 範例

```rust
use garde::Validate;
use hornero::prelude::*;
use hornero_testing::TestApp;
use hornero_validation::Valid;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize, Validate)]
struct Search {
    #[garde(length(min = 2))]
    q: String,
    #[garde(range(max = 50))]
    limit: u32,
}

#[controller("/search")]
struct SearchController;

#[routes]
impl SearchController {
    #[get("/")]
    fn search(&self, Valid(Query(search)): Valid<Query<Search>>) -> String {
        format!("{} (max {})", search.q, search.limit)
    }
}

#[module(controllers = [SearchController])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = TestApp::new(AppModule).build().await.unwrap();

let res = app.client().get("/search?q=rust&limit=10").await;
assert_eq!(res.text(), "rust (max 10)");

let res = app.client().get("/search?q=r&limit=99").await;
assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
let problem: Value = res.json();
assert_eq!(problem["detail"], "validation failed");
assert_eq!(problem["errors"].as_array().unwrap().len(), 2);

let res = app.client().get("/search?q=rust").await; // 缺少 limit
assert_eq!(res.status(), StatusCode::BAD_REQUEST);
assert_eq!(res.header("content-type"), Some("application/problem+json"));
# }
```
