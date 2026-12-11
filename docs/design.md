# hornero 設計文件

hornero 是建立在 tokio + axum 0.8 之上的 Web framework，提供 NestJS 式的分層抽象
（module / provider / controller / middleware / guard / interceptor / exception filter）與 DI，
但把 Nest 依賴 JS runtime reflection 的部分全部換成 Rust 慣用、能在啟動前驗證的設計。

重大決策各有一份 ADR：

| ADR | 決策 |
|---|---|
| [0001](adr/0001-runtime-di.md) | 執行期 TypeId 容器 + 啟動期整圖驗證，而非型別層級編譯期 DI |
| [0002](adr/0002-scope-bubbling.md) | ~~Singleton / Request / Transient，request scope 採 Nest 式傳染~~，已被 ADR-0007 取代 |
| [0003](adr/0003-strict-visibility.md) | 嚴格模組可見性：local > imports 的 exports > global |
| [0004](adr/0004-no-axum-wrapping.md) | 不包裝 axum：handler 參數就是 extractor，任何 tower layer 直接可用（路由內的 pipeline 由 ADR-0008 修改） |
| [0005](adr/0005-qualifiers.md) | 以 marker 型別作為 qualifier（`Pool@Primary`），並以 `Option<Arc<T>>` 表示可選依賴 |
| [0006](adr/0006-openapi-inference.md) | OpenAPI 文件從路由表與 handler 簽名推導，屬性只補充推導不出來的部分 |
| [0007](adr/0007-no-request-scope.md) | 移除 request scope：所有 provider 在啟動時建構，request 資料走 extractor |
| [0008](adr/0008-route-pipeline.md) | 路由 pipeline 由 hornero 執行：錯誤以 `HttpError` 值傳遞，filter 依型別轉換，renderer 統一格式 |
| [0009](adr/0009-injectable-error-renderer.md) | 錯誤 renderer 是可注入的 provider，也渲染 404、405、panic 與關機的 503 |
| [0010](adr/0010-guard-scope-and-proof.md) | guard 宣告套用範圍（`applies`）、證明的東西（`ProofGuard`、`Guarded<G>`）與依賴（`requires`），啟動時驗證 |
| [0011](adr/0011-created-response.md) | `Created<T>`：201 與由路由算出的 `Location` |
| [0012](adr/0012-error-status.md) | 錯誤的狀態碼寫在錯誤型別上（`ErrorStatus`），handler 以 `#[raises]` 宣告會拋出的錯誤 |
| [0013](adr/0013-validation-rules-in-the-document.md) | `ValidationDoc` 把 garde 的規則寫進 OpenAPI 文件 |

---

## 1. 設計原則

1. **不包裝 axum。** facade 直接 re-export axum；框架只負責「組裝」。
2. **DI 成本集中在啟動期。** 依賴邊在啟動時解析成具體 node，所有 provider 在 bind port 前建構完畢，request 期間不碰容器。
3. **Fail fast，錯誤訊息要好。** 缺依賴、循環、不可見、歧義、scope 違規、路由衝突，全部在 bind port 前一次回報，並附修正提示。
4. **漸進式。** 每個 macro 都只是公開 builder API 的語法糖。唯一的例外是 OpenAPI 推導：handler 簽名推導出的文件只有 `#[routes]` 產生（[ADR-0006](adr/0006-openapi-inference.md)），手寫路由用 `OpenApiConfig::modify` 補。
5. **Types as tokens。** 沒有字串 token；同型別多實例用 qualifier 型別（`.qualified::<Replica>()`、`#[inject(qualifier = Replica)]`），或泛型 tag（`Db<Replica>`）、newtype。見 [ADR-0005](adr/0005-qualifiers.md)。

## 2. 漸進式採用

| 層級 | 寫法 | 範例 |
|---|---|---|
| L0 | 把既有 axum `Router` 掛進模組 | `m.mount_router("/legacy", router)`、`m.mount("/x", \|db: Arc<Db>\| async { ... })` |
| L1 | 手寫 `impl Module` / `impl Injectable` / `impl Controller` | `crates/hornero-core/tests/*.rs` 全部用 L1 寫成 |
| L2 | `#[module]`、`#[derive(Injectable)]`、`#[injectable]`、`#[controller]`、`#[routes]` | `crates/hornero/tests/macros.rs`、`examples/todo` |
| L3 | 整合 crate | `hornero-config`、`hornero-validation`、`hornero-sea-orm`、`hornero-openapi`、`hornero-testing` |

## 3. Crate 結構

```text
crates/
  hornero/              facade：re-export hornero-core、hornero-macros、axum、tower；prelude
  hornero-core/         DI 容器、模組系統、HTTP pipeline、lifecycle、錯誤型別
    src/di/          key、injectable、provider、module、graph（驗證）、runtime、resolver
    src/web/         controller、handler、guard、interceptor、filter、middleware、enhancer、route、
                     chain（路由內 pipeline）、extractor（Extractor 與 slot）、renderer（錯誤格式）、
                     pipeline（405 / 404 / middleware layer）、routes（路由表）、cancel（關機時取消 request）
    src/app.rs       Hornero builder、App、路由組裝、graceful shutdown
  hornero-macros/       proc macros（展開成 hornero-core 的公開 API）
  hornero-testing/      TestApp、override_*、in-process TestClient
  hornero-config/       ConfigModule（figment：toml + env + defaults）
  hornero-validation/   Valid<E> extractor（garde）
  hornero-sea-orm/      SeaOrmModule、Db<Tag>
  hornero-openapi/      OpenApiModule、document、ApiSecurity、ApiErrors（utoipa + Swagger UI）
examples/todo/       完整範例 + e2e 測試
docs/               指南與 API 參考（hornero-docs crate：程式碼區塊會被編譯，或與真實檔案比對，或附上不編譯的理由）
```

> 計畫書中的 `http/` 目錄改名為 `web/`，避免與 `http` crate 在 `use http::...` 時撞名。

## 4. Provider 與 Module

### 4.1 Provider

所有註冊方式最後都產生一個 `ProviderDef`：key、依賴 key 清單、宣告的 scope、type-erased async factory。

| Nest | hornero |
|---|---|
| class provider | `m.provide::<T>()`，`T: Injectable`（`#[derive(Injectable)]` 或 `#[injectable] impl T { fn new(..) }`） |
| `useValue` | `m.provide_value(v)` / `value(expr)` |
| `useFactory`（含 async、inject） | `m.factory(\|a: Arc<A>\| async move { Ok::<_, BoxError>(..) })` / `factory(expr)` |
| `{ provide: TOKEN, useClass }` | `bind!(dyn Trait => Impl)` |
| `@Inject(TOKEN)` | 欄位型別 `Arc<dyn Trait>` 本身就是 token |

- `#[derive(Injectable)]`：每個 `Arc<T>` 欄位是一個依賴；其他欄位需要 `#[inject(default)]` 或 `#[inject(with = expr)]`，否則編譯錯誤並指出欄位。
- `#[injectable]` 放在 impl 上：使用 `new`（或標 `#[constructor]` 的函式）；可 async、可回傳 `Result<Self, E>`。
- `bind!` 需要 macro 的原因：stable Rust 無法在泛型裡把 `Arc<Impl>` unsize 成 `Arc<dyn Trait>`。
- 手寫 `Injectable` 時，`Resolver` 只包含宣告過的依賴；要求未宣告的型別會得到錯誤，而不是偷偷取用容器。

### 4.2 Module

<!-- ignore: 設計草圖：用到的型別都是示意，完整可編譯的版本見 examples/todo -->
```rust,ignore
#[module(
    imports = [AuthModule, ConfigModule::for_root(source).load::<AppConfig>()],
    controllers = [TodoController],
    providers = [TodoService, bind!(dyn TodoRepo => SeaOrmTodoRepo), value(AuditTrail::default())],
    exports = [TodoService, module(AuthModule)],
    middlewares = [RequestIdMiddleware],
    global,
)]
pub struct TodoModule;
```

- 動態模組（Nest 的 `forRoot`）就是帶設定的 struct 值；`Module::define(&self)` 只描述模組，I/O 放在 provider factory 裡（`validate()` 與 `build()` 都會呼叫 `define`）。
- 模組身分由 `Module::identity()` 宣告，作者不需要維護 id 或計數器。預設 `Identity::Auto`：零大小的模組（ZST）以型別為身分，重複 import 會 dedup 成同一實例（只有一個值，合併不會丟東西），對應 Nest 的靜態模組；帶資料的模組 import 一次沒問題，被 import 第二次而沒有宣告則是 `UndeclaredModuleIdentity` 啟動錯誤。不默默合併（會丟掉第二份設定），也不默默拆開（會複製 singleton、連線與 global enhancer），身分是否共用不取決於 struct 剛好是不是零大小。
- 動態模組宣告 `Identity::Instance`：每次 import 都是獨立實例，同 Nest v11 起以物件參照判斷 `forRoot()` 的身分；`SeaOrmModule`、`OpenApiModule`、`ConfigModule::for_root` 都是。依內容合併的模組（`ConfigModule::for_feature`）宣告 `Identity::key(..)`，以 (型別, key) 為身分，key 以 `==` 比較，不用 hash。
- `export_module::<M>()` 依型別比對，轉出所有型別為 `M` 的 import（同 Nest 以 class 比對 re-export）；其中有兩個實例 export 同一個 key 時是 `AmbiguousReexport` 啟動錯誤。模組自己 `export` 的 key 優先，與模組內 local 優先於 import 的規則一致。
- 循環 import 依身分偵測：`Type`、`Key` 身分在 import stack 上重複時回報 `CircularImport`，所以 key 不同的同型別模組可以巢狀；`Instance` 身分永遠不會重複，改以型別偵測，避免無限遞迴。
- 同一型別有多個實例時，診斷訊息與 route table 以 `CacheModule#2, imported by StorageModule` 區分它們。
- global enhancer（`AppGuard<G>` 等）在每個宣告它的模組各執行一次。同一模組型別的多個實例宣告同一個 enhancer 是 `DuplicateGlobalEnhancer` 啟動錯誤：重複來自 import 端，宣告處看不出來。
- 可見性規則見 ADR-0003。

### 4.3 Enhancer 也是 provider

`#[guards(AuthGuard)]` 會在 controller 所屬模組建立一個 *slot* node，slot 依賴 `AuthGuard`：

1. 若 `AuthGuard` 在該模組可見（例如 `AuthModule` export 了它），使用該實例，其依賴在 `AuthModule` 內解析；
2. 否則在該模組建立一個私有的隱式 provider（Nest 對 `@UseGuards(X)` 的行為相同）。

兩個可見來源都滿足 `AuthGuard` 時（例如同時 import 了兩個都 export 它的模組），和一般依賴一樣是 `AmbiguousDependency` 啟動錯誤，不會任選一個；模組 `exports` 轉出的型別有多個來源時也是，`export_module` 轉出的幾個模組提供不同實例時則是 `AmbiguousReexport`。

slot 以 `Arc<dyn ErasedGuard>` 儲存，因此 `override_guard::<AuthGuard>(AllowAll)` 可以換成任何 `Guard` 實作，且原本 guard 的依賴不再需要。interceptor、filter、extractor 與 middleware 也一樣（`override_interceptor`、`override_filter`、`override_extractor`、`override_middleware`）。

## 5. Scope 與 request 資料

詳見 ADR-0007。摘要：

- `Scope::{Singleton, Transient}`。scope 只決定實例數量：所有 provider 都在啟動時建構，request 期間不碰容器，handler 與 enhancer 直接持有 `Arc`。
- 啟動期限制：有 lifecycle hooks 的 provider 與 controller 不得是 transient（`ScopeViolation`）。固定值（`ProviderDef::value`、`from_arc`）也不得是 transient：每個使用者都會共用那一個實例，與 transient 的意義相反，所以是 `InvalidProvider`（過去會默默共用，屬於破壞性變更），要每次建立新實例請用 factory。
- 沒有 request scope。request 資料放在 request 的 extensions：guard、interceptor 與 middleware 寫入，handler 用 extractor 讀取，再用參數傳給 service。
- handler 的 state 是 `()`，所以 axum extractor 拿不到 provider。需要依賴的工作寫成 `Extractor`：它是 provider，handler 用 `Extracted<E>` 參數取得結果。參數本身就是宣告：`RouteHandler` 在型別層分辨 axum extractor 與 `Extracted<E>`，路由據此建立 slot，手寫路由與 type alias 也一樣在啟動時驗證。組裝路由時，每個 `Extracted<E>` 參數直接拿到自己的 slot（`RouteHandler::into_endpoint` 把 route 的 slot 交給 `HandlerParam::slot`），request 期間不查表、不經過 extensions，符合 ADR-0001 的「啟動後沒有執行期查表」；也因此 `Extracted<E>` 只能用在 controller handler。
- exception filter 與 renderer 在 request 被消耗之後才執行，只看得到錯誤與路由。依 request 呈現錯誤由 middleware（用 `HttpError::in_response` 取得錯誤）或 interceptor（收到錯誤本身）負責。

## 6. Request pipeline

```text
request
  → 全域 tower layers / DI middleware（Hornero::layer / Hornero::middleware / AppMiddleware）
  → DI 建立的 tower layer（AppLayer<P>：LayerProvider 在模組裡建立）
  → 模組 tower layers / DI middleware（只包住該模組的 controller）
  → routing（axum：路徑比對、405）
  → RouteChain（hornero 執行，每一層回傳 Result<_, HttpError>）
      → guards（global → controller → handler，依序；第一個失敗即停止）
      → interceptors（global 包 controller 包 handler；next.handle(req) 回傳 Result）
      → extractors（≈ Nest 的 Pipe；Valid<Json<T>> 做驗證；Extracted<E> 注入 provider）
      → handler（&self + extractors）
      錯誤離開 handler / extractor / interceptor 時：exception filter 依 domain error 的型別轉換
      最後：renderer（Hornero::error_renderer::<R>()，預設 problem+json）把錯誤渲染一次
```

routing 以外的部分是 tower layer 與 `axum::middleware::from_fn`。路由本身是一個 axum handler，裡面由 hornero 的 `RouteChain` 依序執行 guard、interceptor、extractor 與 handler（ADR-0008）：錯誤以 `HttpError` 值往外傳，在 renderer 才變成回應，所以 interceptor 拿得到錯誤本身，axum extractor 的 rejection 也走同一條路。`CatchPanicLayer` 在全域 middleware 與 tower layer 的內側、路由的外側作為保險（所以 panic 的 500 仍會經過 CORS、request id、trace 等全域處理，404 fallback 的 panic 也接得住），未匹配路由回 404；兩者都由 renderer 渲染（ADR-0009）。應用的 fallback 只由全域 middleware 與 layer 包住，不經過任何模組的 middleware 或 layer：axum `merge` 留下的 fallback 是最後合併的模組的，帶著該模組的 layer，所以 hornero 另外組 fallback。掛在 `/` 的 router 自己的 fallback（例如 SPA 的 `index.html`）會被使用，只有 axum 空的 404 才換成 renderer 的 404；這些 router 的路由在 fallback 裡一律回 404，免得全域 layer 在路由之後改寫路徑，繞過模組的 middleware 打到它們。mount 在非 `/` 前綴的 router 自己的 fallback 不在此列：axum `nest` 把它收在該前綴下，跟其他路由一樣經過模組的 middleware 與 layer。

`RouteChain` 以 `on(MethodFilter, ..)` 掛在該 route 註冊的 HTTP method 上：同一路徑上其他 method 的請求由 axum 回 405，不會執行任何 guard、interceptor 或 filter。405 不屬於任何路由，由 renderer 以 `route = None` 渲染，並保留 axum 設定的 `Allow` header。

| 抽象 | 簽名 | 說明 |
|---|---|---|
| `Guard` | `can_activate(&self, &mut GuardContext) -> Result<(), HttpError>` | 回傳 `Result` 而非 bool：自選 401/403；可寫入 `parts.extensions`。`applies(route)` 決定它在哪些路由上執行，`requires` 宣告它讀哪些 guard 的 proof（ADR-0010） |
| `ProofGuard` | `check(&self, &mut GuardContext) -> Result<Self::Proof, HttpError>` | 找到某個東西的 guard（使用者、成員身分）；handler 以 `Guarded<G>` 取得 proof，配對在啟動時驗證（ADR-0010） |
| `Interceptor` | `intercept(&self, &RouteContext, Request, CallHandler) -> Result<Response, HttpError>` | RxJS Observable 換成 async around-advice；`CallHandler::handle` 執行內層，錯誤以 `Err` 傳回（已經過 filter 轉換） |
| `ExceptionFilter` | `type Error` 與 `catch(&self, &Self::Error, &RouteContext) -> HttpError` | Nest 的 `@Catch(Type)`：只收到 `?` 拋出、型別相符的 domain error，回傳 HTTP 錯誤；格式交給 renderer。看不到 request（它已被消耗） |
| `ErrorRenderer` | `render(&self, &HttpError, Option<&RouteContext>) -> Response` | 應用的錯誤格式，`Hornero::error_renderer::<R>()` 註冊、在根模組解析；渲染 hornero 回應的每一個錯誤，不屬於任何路由的 404、405、panic 與 503 收到 `None`（ADR-0009） |
| `Middleware` | `handle(&self, Request, Next) -> Response` | 需要 DI 時才用；否則直接用 tower layer |
| `Extractor` | `extract(&self, &mut Parts) -> Result<Self::Output, HttpError>` | 需要 provider 的 extractor；handler 用 `Extracted<E>` 取得 `Output`，只有要求它的 handler 才執行 |

`RouteContext::meta::<T>()` 提供型別化 metadata（handler 層覆蓋 controller 層），取代 `SetMetadata` + `Reflector` 的字串 key。

**全域 enhancer 的兩種註冊方式。** `Hornero::guard::<G>()` 對應 `app.useGlobalGuards()`，在根模組解析。對應 `{ provide: APP_GUARD, useClass: G }` 的是模組 `providers` 裡的 token 型別 `AppGuard<G>`（以及 `AppInterceptor<I>`、`AppFilter<F>`、`AppMiddleware<M>`），不另開 `#[module]` 選項。`AppMiddleware<M>` 對應 Nest 模組 `configure` 裡的 `consumer.apply(M).forRoutes('*')`：和 `Hornero::middleware` 一樣包住整個應用（含 404 fallback），與只包住該模組路由的 `ModuleDef::middleware` 不同。

- Nest 靠 multi-provider 讓多個 `APP_GUARD` 共用一個 token；hornero 的 key 是型別。把 guard 型別放進 token 的泛型參數，每個 `AppGuard<X>` 就是不同的 key，不需要 multi-provider。
- `ModuleDef::provide` 接受 `T: Provide`：`impl<T: Injectable> Provide for T` 註冊 class provider，四個 token 各自有 `Provide` impl，把 enhancer 記到模組上。trait 與 token 都在 hornero-core，下游 crate 無法再為這些 token 實作 `Injectable`，所以兩組 impl 不會重疊。
- token 在宣告的模組解析（和 Nest 一樣，可以依賴該模組私有的 provider），解析規則與 `#[guards(G)]` 相同：模組看得到 `G` 就用那個實例，否則在該模組建立私有的隱式實例。
- 順序：`Hornero` 上註冊的先，接著是模組宣告的，被 import 的模組先於 import 它的模組（模組樹的後序），同一模組依宣告順序。middleware 也是：`Hornero::middleware` 在最外層，模組宣告的依後序由外往內。Nest 的 `APP_GUARD` 順序取決於模組初始化順序，hornero 把它固定下來。
- 重複：同一份清單列了兩次同一個 enhancer 是 `DuplicateEnhancer` 啟動錯誤，不會默默執行兩次。清單指的是 `Hornero` 上同一種 enhancer（`Hornero::guard` 呼叫兩次）、一個 controller 或一個 handler 的 guard / interceptor / filter（`#[guards(G, G)]`）、一個模組的 middleware，以及一個模組 `providers` 裡的 token（兩個 `AppGuard<G>`）。不同層級的清單可以重複，每一層各執行一次：controller 與它的 handler 都掛了同一個 guard、`Hornero::guard::<G>()` 與 `AppGuard<G>`、不同模組型別各自宣告 `AppGuard<G>`（見 §4.2）。這些通常是刻意的，而且分散在不同地方，看得出來；同一份清單裡的重複則幾乎一定是筆誤。

## 7. 錯誤模型

詳見 ADR-0008。摘要：

- guard、interceptor、extractor 與 handler 回傳 `Result<_, HttpError>`。`HttpError` 分兩種：用狀態碼建構的是**回答**，原樣渲染；任何 `std::error::Error` 透過 `?`（`From<E>`）轉成的是**拋出**的 domain error，記下型別、原始錯誤保留為 source，**不會**送給 client。
- 拋出的錯誤交給 exception filter：filter 以 `type Error` 宣告型別（Nest 的 `@Catch(Type)`），hornero 用 `downcast_ref` 在 handler > controller > global 中找第一個相符的，`catch` 回傳 `HttpError`，原始錯誤仍是 source。錯誤離開 handler、extractor、interceptor 時就轉換，所以外層 interceptor 看到的是 client 會收到的狀態碼。
- 狀態碼固定的 domain error 用 `#[derive(ErrorStatus)]` 把狀態碼寫在型別上，由 `StatusFilter<E>` 轉換；handler 以 `#[raises]` 宣告會拋出的錯誤，給文件使用（ADR-0012）。欄位錯誤是 `FieldError`，`HttpError::validation` 回應和 `Valid` 相同的 422。
- 沒有 filter 的拋出錯誤是框架內建的 catch-all：500，log 寫出型別與「add an ExceptionFilter for it to choose the status」（只開了 axum 的 `multipart` 時，改為提示開啟 hornero 的 `multipart` feature）。不在啟動時檢查每條路由是否有 filter。axum 預設 feature 的 rejection 型別（`JsonRejection` 等，以及組成它們的變體）與 `multipart` feature 下讀取 `Multipart` 的錯誤，經 `?` 轉換時保留原本的狀態碼。
- 保留 `impl<E: Error> From<E> for HttpError`：它讓 `?` 能用在任何錯誤上，代價是使用者無法替自己的錯誤型別寫 `From<E> for HttpError`（E0119）；有了依型別選擇的 filter，就不需要那個 `From`。
- 錯誤只渲染一次：`Hornero::error_renderer::<R>()` 註冊的 renderer（可注入的 provider，在根模組解析），預設 RFC 9457 `application/problem+json`。hornero 接著加上錯誤攜帶的 header（`with_header` / `headers()`，`unauthorized()` 預設帶 `WWW-Authenticate: Bearer`），並把錯誤放進 response extensions，供 middleware（`HttpError::in_response`）與 5xx log 讀取。`with_details` 序列化失敗時 `details` 維持空，並以 `tracing::warn!` 記錄。
- axum extractor 的 rejection 在 handler 參數處轉成 `HttpError`：帶有 `HttpError` 的回應（`Rejection = HttpError`、`hornero-validation` 的 `Valid`）取回原值；其他 4xx / 5xx 取狀態碼、body 文字與 header；非錯誤狀態（例如 `Redirect`）原樣送出。
- handler 回傳的 `IntoResponse` 先渲染成回應，再從 extensions 取回 `HttpError`，所以回傳 `Result<_, HttpError>` 或自訂 `IntoResponse` 的錯誤都以值的形式交給 interceptor。
- 5xx 的 log 寫在 router 最外層（所有全域 layer 之外），依**最終回應**決定：被 filter 轉成 4xx 的 domain error 不會留下 error log，panic 與沒被處理的錯誤各記錄一次。
- renderer 也渲染不屬於任何路由的錯誤：404 fallback、405、panic 與關機逾時的 503，`route` 是 `None`（ADR-0009）。tower layer 與 middleware 回傳的空白錯誤（沒有 body 的 4xx、5xx）在最外層由 renderer 重新渲染（ADR-0008）；有 body 的回應不變。
- 啟動錯誤是 `BootError`，一次列出所有問題，例如：

```text
failed to bootstrap application: 1 problem

[1] missing dependency
    UserService (in UsersModule) requires `Database`, but no provider of it is visible there.
    hint: `Database` is provided by PrivateDatabaseModule but not exported; add it to the exports of PrivateDatabaseModule and import PrivateDatabaseModule in UsersModule.
```

所有錯誤訊息都有 insta snapshot（`crates/hornero-core/tests/snapshots`）。

## 8. Lifecycle 與關機

- Hooks：`on_module_init` → `on_application_bootstrap`（依拓撲序），`on_module_destroy` → `on_application_shutdown`（拓撲反序）。
- Rust 沒有 specialization，無法偵測 provider 是否實作 `Lifecycle`，所以以 `#[inject(hooks)]` / `#[injectable(hooks)]` / `ProviderDef::with_hooks::<T>()` 明確宣告；`with_hooks` 的型別參數和 provider 的型別不符時，是啟動時的 `Problem::InvalidProvider`，不是 panic。
- 啟動順序：驗證 → 建構 singleton → 組裝 router → `on_module_init` → `on_application_bootstrap`。router 先於 init hook 組裝，所以路由衝突在任何 hook 做 I/O 之前就被發現。
- 啟動失敗會清理：建構之後任何一步失敗，`build` 先觸發 `Shutdown`，再對已建構的有 hook 的 singleton 依反向依賴順序執行 destroy 與 shutdown hook（包括 init 還沒跑的），清理失敗接在原本的 `BootError` 之後。
- `App::close()` 把 destroy / shutdown hook 的失敗收集成 `ShutdownError`，與啟動失敗的 `BootError` 分開。`serve` 為 handler 提供 `ConnectInfo<SocketAddr>`；`hornero-testing` 的 request 帶有 loopback 的 peer 位址（`TestRequest::peer_addr` 可改）。
- `Drop` 不能 await，需要 I/O 的清理放在 hook 裡；內建可注入的 `Arc<Shutdown>`（包 `CancellationToken`）供背景任務監聽。
- `App::serve` 處理 SIGINT/SIGTERM 與 `Shutdown::trigger()`：graceful shutdown 後執行 destroy hooks；即使某個 hook 失敗也會跑完其他 hook。
- 等待進行中 request 有上限（`Hornero::shutdown_timeout`，預設 10 秒）：逾時或收到第二次 SIGINT/SIGTERM 就取消仍在執行的 request（還沒回應的 handler 被 drop、client 收到 503，仍在串流的 body 被切斷），等這些連線關閉（最多 1 秒）後照常執行 destroy hooks。axum 為每條連線 spawn 獨立的 task，只 drop serve 的 future 停不了它們，所以 `serve` 給每條連線一個共同 token 的 child token：request 只等自己連線的 token，不同連線的 request 不會搶同一把鎖。503 在全域 middleware 與 layer 的內側產生，所以和其他錯誤一樣帶著 CORS header、由應用的 renderer 渲染、被 5xx log 記錄；卡在 `next` 之前的全域 middleware 由連線層再取消一次。限制：handler 自己 spawn 的 task（包括 upgrade 之後的 WebSocket 連線）不是 request，要自己監聽 `Shutdown`；不讀回應的 client 會讓 hyper 停止 poll body，這種連線在 1 秒後仍會留著，destroy hooks 照常執行。tokio 的訊號處理會取代預設的 Ctrl-C 終止行為，沒有這個機制時，一個卡住的 SSE 或慢 request 會讓第二次 Ctrl-C 也無效。
- `listen` 在 `build` 之後才綁定位址，因為 port 一開就會通過 TCP health check。綁定與綁定失敗的清理在 `App::listen`：綁定失敗（例如 port 已被占用）時會先 `close`，執行關閉 hook，再回傳錯誤，init hook 啟動的東西不會遺留；關閉 hook 也失敗時，錯誤的 `source()` 是 `ShutdownError`。`Hornero::listen` 就是 `build` 加 `App::listen`；位址來自設定（build 之後才讀得到）的應用，自己 `build`、讀設定，再呼叫 `App::listen`，得到同樣的保證。`App` 標了 `#[must_use]`，提醒要 `listen`、`serve` 或 `close` 它。

## 9. 測試

<!-- ignore: 節錄自 examples/todo 的測試，`todo::hornero()` 與 `InMemoryRepo` 屬於該範例 -->
```rust,ignore
let app = TestApp::from_hornero(todo::hornero())
    .override_value(DatabaseConfig { url: "sqlite::memory:".into(), max_connections: 1 })
    .override_provider::<dyn TodoRepo>(Arc::new(InMemoryRepo::default()))
    .override_guard::<AuthGuard>(AllowAll)
    .build()
    .await?;

let todo: Todo = app.client().with_bearer("t").post("/todos").json(&body).await
    .assert_status(StatusCode::CREATED)
    .json();
```

- override 會取代該 key 的所有 provider，且原 provider 的依賴不再需要；同一個 key 有多個 override 時，最後註冊的生效，被取代的不算「沒用到」；註冊了卻沒用到的 override 是啟動錯誤。
- `TestApp::get::<T>()` 與 `App::get::<T>()` 是 service locator，只用於測試與啟動程式碼（例如讀取要綁定的位址）；handler 與 provider 一律宣告依賴。
- `#[test] fn graph() { hornero().validate().unwrap(); }` 不連資料庫、不建任何 provider，可以在 CI 擋下接線錯誤。路由衝突以 dry-run 組裝 router 檢查（controller 路由用佔位 handler，`mount_router` 用真正的 router，與 `build` 共用同一段組裝程式），所以 axum 會 panic 的衝突在 `validate()` 就找得到；只有需要 DI 的 `mount(..)` factory 要等到 `build`。axum 的 panic 以 `catch_unwind` 接住並轉成 `InvalidRoute`，預設的 panic hook 仍會把訊息印到 stderr（不為此替換全域 hook）。

## 10. 整合 crate

| crate | 提供 | 備註 |
|---|---|---|
| `hornero-config` | `ConfigModule::for_root(Source::new().toml(..).env("APP_")).load::<T>().section::<U>("key")` | `for_root` 在根模組註冊一次，預設 global；feature 模組用 `ConfigModule::for_feature().section::<T>(key)` 取自己的型別（非 global）；`__` 分隔巢狀 env key；設定錯誤是啟動錯誤 |
| `hornero-validation` | `Valid<Json<T>>`、`Valid<Query<T>>`、`Valid<Form<T>>`、`Valid<Path<T>>`、`field_errors`、`#[derive(ValidationDoc)]`（`openapi` feature） | garde derive 需要應用程式直接依賴 `garde`；`ValidationDoc` 把 garde 的規則寫進文件（ADR-0013） |
| `hornero-sea-orm` | `SeaOrmModule::for_root(opts)` / `for_root_with(factory)` / `.tag::<Replica>()`，提供 `Arc<Db<Tag>>` | 預設 global；模組的 identity 是 `Identity::Instance`，每次 `for_root` 都是獨立的實例，同一個 tag 註冊兩次是歧義錯誤；shutdown 時關閉連線；不做 `forFeature` |
| `hornero-testing` | `TestApp`、`TestClient`、`TestResponse` | 走完整 pipeline，不 bind port |
| `hornero-openapi` | `OpenApiModule::for_root(OpenApiConfig::new(..))`、`document(&routes, &config)`、`ApiSecurity`、`ApiErrors` | 從 `Routes` 與 `#[routes]` 推導的 `RouteDoc` metadata 產生文件，security 來自 guard 的 `ApiSecurity`、錯誤回應來自 `#[raises]` 與 guard、extractor、filter 的 `ApiErrors`（同狀態碼的描述合併）、guard 讀的參數來自 `ApiParams`；型別能力以 autoref specialization 判斷，缺少 `ToSchema` 是 warning 而非編譯錯誤；見 [ADR-0006](adr/0006-openapi-inference.md) |

## 11. Nest 習慣 → Rust 替代方案

| Nest 習慣 | 在 Rust 的問題 | hornero 的做法 |
|---|---|---|
| reflect-metadata 執行期 DI、字串 token | 沒有 reflection；字串無型別 | TypeId 當 key、啟動期整圖驗證 |
| 每個 service 都抽 interface | dyn dispatch + async trait boxing，噪音多 | 預設注入具體型別；只在邊界（repo、外部 client）用 `Arc<dyn Trait>` |
| `forwardRef` | `Arc` 循環會洩漏，建構順序不存在 | 啟動錯誤並印出循環路徑 |
| Request scope 靜默傳染 | 隱性效能懸崖；建構失敗延到 request 期間 | 不提供 request scope：request 資料走 extractor，service 用參數接收 |
| `throw HttpException` | 沒有例外 | `Result` + `?` + `HttpError` + filter |
| Pipes | — | extractor / newtype：parse, don't validate |
| Guard 回 bool + 字串 metadata | 無型別 | `Result<(), HttpError>` + 型別化 metadata + 證明型 extractor |
| `ModuleRef` / service locator | 依賴隱藏 | 依賴寫在建構子與 handler 簽名；locator（`App::get`）只用於測試與啟動程式碼 |
| service 上的可變欄位 | 跨 task 共享 | 方法只吃 `&self`；狀態用 `Mutex` / atomic 明示 |
| 注入 Logger | — | `tracing` |
| `configService.get('KEY')` | 無型別 | serde typed config 注入 |
| CLS 隱式交易 | `tokio::spawn` 後失效 | 明確傳遞 transaction |
| 自動掃描註冊（`inventory` / `ctor`） | life-before-main、linker 可能丟棄 | 明確模組樹 |
| 重度 proc-macro DSL | 錯誤訊息差、IDE 體驗差 | macro 只做薄糖衣；trybuild 鎖定錯誤訊息 |

## 12. 已知限制與後續

- **自訂 HTTP method**（如 `PURGE`）：axum 的 `MethodFilter` 不支援，會在啟動時回報 `invalid route`。`#[route("METHOD", ..)]` 的 method 字串本身若不是合法的 token（例如含空白），則在編譯期就被拒絕。
- **路由 pattern 級 middleware**（Nest 的 `consumer.apply(..).forRoutes(..)`）：目前 middleware 以模組或全域為單位。
- **dyn async trait**：Rust 尚不支援 `async fn` 的 dyn dispatch，以 `BoxFuture` 回傳（見 `examples/todo/src/todo/repo.rs`）。
- **型別名稱**：診斷訊息使用 `std::any::type_name`，其格式不保證穩定（例如目前會省略預設泛型參數，`Db<Primary>` 顯示為 `Db`）。
- **sea-orm 驅動**：`sqlx-postgres` / `sqlx-mysql` 0.9 目前依賴尚未正式發布的 `hmac` / `sha1` 版本，因此 `hornero-sea-orm` 只提供 `sqlite` feature；其他驅動由應用程式自己的 `sea-orm` 依賴啟用。
- **檔案上傳**：`multipart` feature 只提供 axum 的 `Multipart`。typed multipart（以 derive 讀成 struct）、路由級的 body 上限與 `ws` feature 的 rejection 都尚未支援；body 上限以 `Hornero::layer` 或模組的 `m.layer(DefaultBodyLimit::max(..))` 設定。
- **後續**：排程、typed events、每個 request 一個交易的 interceptor、無相依 singleton 平行建構。
