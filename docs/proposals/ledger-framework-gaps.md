# 提案：從 ledger 看到的框架缺口與解法

- 狀態：已實作（2026-12-09）。決策記錄在 [ADR-0010](../adr/0010-guard-scope-and-proof.md)、[ADR-0011](../adr/0011-created-response.md)、[ADR-0012](../adr/0012-error-status.md)、[ADR-0013](../adr/0013-validation-rules-in-the-document.md)，以及 ADR-0006、0007、0008 的修改。開放問題採用本提案的選擇：合併包含明確的 `#[api_response]`（`replace` 退出）、`FieldError` 在 core、重新渲染不可關閉、`applies` 收 `&RouteContext`
- 日期：2026-12-09
- 來源：對 `examples/ledger` 的 review。各節的「現況」列出 ledger 為了缺口寫的 workaround

ledger 的路徑相對於 `examples/ledger/apps/backend/src`，框架的路徑相對於 `crates`。

文件中的程式碼都是設計草稿，不會被編譯：`docs/tests` 只檢查 `guide`、`api`、`adr` 與 `design.md`。

## 總覽

| 編號 | 解決的問題 | 做法 | 改動 | 階段 | 規模 |
|---|---|---|---|---|---|
| P1 | 「哪些路由要登入」寫了三次；文件靠路徑字串猜 guard 跑在哪些路由 | `Guard::applies`：組裝路由時決定 guard 是否作用於該路由 | core | 1 | S |
| P2 | guard 不能描述自己的錯誤回應；同一個狀態碼的描述互相覆蓋 | guard 與 extractor 也能實作 `ApiErrors`；同狀態碼的描述合併 | openapi、macros | 1 | S |
| P3 | 422 的欄位錯誤沒有公開型別，ledger 抄了一份，前端要轉型 | `hornero::FieldError`、`HttpError::validation`、文件的 `ValidationProblem` | core、validation、openapi | 1 | S |
| P4 | 201 + `Location` 分散在回傳型別、屬性、`modify` 與手拼的 URL | `Created<T>` | core、macros、openapi | 2 | M |
| P5 | guard 寫入、handler 讀取的資料沒有在啟動時配對 | `ProofGuard` 與 `Guarded<G>`，缺 guard 是 `BootError` | core、testing | 2 | M |
| P6 | handler 為了文件 extract 用不到的 path 參數 | guard 與 extractor 以 `ApiParams` 描述它們讀的參數 | openapi | 2 | S |
| P7 | 需要 provider 的 tower layer 只能包進 middleware；layer 的錯誤不經過 renderer | `AppLayer<P>`；渲染 layer 產生的空白錯誤回應 | core | 2 | M |
| P8 | 錯誤的狀態碼寫在 filter，文件寫在 `ApiErrors` 與 handler，彼此會漂移 | `#[derive(ErrorStatus)]`、`StatusFilter<E>`、`#[raises(...)]` | core、macros、openapi | 3 | L |
| P9 | garde 規則在 `#[schema]` 再寫一次，常數只能寫成數字 | `#[derive(ValidationDoc)]`：文件的限制從 garde 規則產生 | validation（新增 macro crate）、openapi | 3 | L |

依賴關係：

- P2 用到 P1：guard 不作用的路由，不列它的錯誤。
- P5 用到 P1：公開路由要求 `Guarded<SessionGuard>` 是啟動錯誤。
- P8 用到 P2 的合併規則與 P3 的 422 型別。
- 其餘互不依賴。

階段 1 都是小改動，直接消掉 ledger 的路徑字串比對與重複的描述。階段 2 是新的 API。階段 3 範圍大，可以等前兩階段用過一陣子再決定。

---

## P1：`Guard::applies`

### 現況

`SessionGuard` 跳過 `#[meta(Public)]` 路由的判斷寫了三次：

- `can_activate`（`auth/guard.rs:20`）
- `ApiSecurity::required`（`auth/guard.rs:49-51`）
- `AuthErrorFilter` 的 `ApiErrors`（`auth/error.rs:98`）

三處各自判斷，改了一處忘了另一處，文件就和行為不一致。根本原因是「guard 是否作用於某條路由」只存在於 `can_activate` 的執行期邏輯裡，路由表（`RouteInfo::guards`）和文件都看不到。

### 設計

```rust
pub trait Guard: Send + Sync + 'static {
    fn can_activate(
        &self,
        ctx: &mut GuardContext<'_>,
    ) -> impl Future<Output = Result<(), HttpError>> + Send;

    /// Whether the guard runs on `route` at all, decided once when the route is assembled.
    /// A guard that does not apply is left out of the route's chain and of `RouteInfo::guards`,
    /// so the document lists neither its security scheme nor its errors there.
    fn applies(route: &RouteContext) -> bool
    where
        Self: Sized,
    {
        true
    }
}
```

規則：

- 只能依據路由的靜態資訊判斷：method、完整路徑、controller、handler 與 metadata。不能看 request。
- 在建立路由表與組裝路由時各評估一次。不作用的 guard 不放進該路由的 chain，request 期間沒有成本。
- 全域、controller、handler 層級的 guard 都適用。
- `override_guard::<G>(r)` 只替換實例，沿用 `G::applies`：測試換掉的是行為，不是套用範圍。
- `ApiSecurity::required` 保留，預設仍為 `true`。文件改為建議用 `applies`，`required` 只留給「guard 會執行，但文件不標鎖頭」的少數情況。

### 實作

- `hornero-core/src/web/guard.rs`：新增方法。
- `hornero-core/src/web/enhancer.rs`：`EnhancerRef` 加上 `applies: fn(&RouteContext) -> bool`。不是 guard 的 enhancer 一律為 `true`。
- 目前每條路由的 guard 清單在兩個地方各算一次：`hornero-core/src/di/graph.rs` 的 `add_route_table`（路由表）與 `hornero-core/src/app.rs` 的組裝（約 775 行）。把兩者抽成同一個函式並在那裡套用 `applies`，避免兩份清單分歧。這個分歧的風險今天就存在。
- 路由表那一側也要建立 `RouteContext`；需要的欄位都已經在。

### ledger 改寫

```rust
impl Guard for SessionGuard {
    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        // 不再檢查 Public
    }
}

impl ApiSecurity for SessionGuard {
    fn scheme() -> (&'static str, SecurityScheme) { /* 不變 */ }
    // required() 刪除
}
```

`AuthErrorFilter` 的 `ApiErrors` 移到 `SessionGuard`，見 P2。

### 測試

- `applies` 為 false 的 guard 不執行、不在 `RouteInfo::guards`，文件裡也沒有它的 security。
- 每條路由的路由表 guard 清單與組裝時的清單相同。
- `override_guard` 之後 `applies` 不變。

### 相容性

純新增。預設為 `true`，既有 guard 的行為不變。

---

## P2：guard 與 extractor 的錯誤回應，以及描述合併

### 現況

- `ApiErrors` 只從 filter 讀取（`hornero-openapi/src/document.rs:590`）。`GroupGuard` 會回 404 與 403，卻只能由 `AccessErrorFilter` 代為描述，而它用 `route.path().contains("{group_id}")` 猜哪些路由會執行 `GroupGuard`（`access/mod.rs:165`）。
- 同一個狀態碼只取一段描述：路由的 `#[api_response]` 優先，其次是先被試到的 filter。所以功能模組的 404 要自己把 guard 的 404 也寫進去。「…, or no such group for you」在 6 個地方手動合併。

### 設計

1. **guard 與 extractor 可以實作 `ApiErrors`。** `#[derive(Injectable)]` 產生的 `describe` 已經會替任何型別記錄 `ApiErrors`（`hornero-macros/src/openapi.rs:224-239` 的 autoref probe），所以只要文件收集錯誤回應時，除了 `route.filters()`，也看 `route.guards()` 與 `route.extractors()`。配合 P1，不作用的 guard 本來就不在清單裡，`responses` 不必再自己判斷。

2. **同一個狀態碼的描述合併，而不是覆蓋。** 一個狀態碼的來源依序為：
   1. 路由的 `#[api_response]`：handler 的，再來是 controller 的
   2. P8 的 `#[raises(...)]`
   3. `Valid<..>` 推導的 422
   4. guard（依執行順序）、extractor（依參數順序）、filter（依嘗試順序）的 `ApiErrors`

   合併規則：
   - **描述**：去掉完全相同的文字。只剩一段時原樣使用；多段時依上面的順序組成 Markdown 清單。
   - **body**：第一個明確指定 `body` 的 `#[api_response]`。沒有的話用 `ProblemDetails`；422 則用 P3 的 `ValidationProblem`。
   - **`replace`**：`#[api_response(404, description = "..", replace)]` 讓這個狀態碼只用這一段，不合併推導出來的描述。這是目前「路由的描述優先」語意的明確寫法。

### 實作

- `hornero-openapi/src/document.rs`：`filter_responses` 改成 `error_responses(route)`，收集所有來源再依上述規則合併；`ResponseDoc` 加上 `replace`。
- `hornero-macros/src/openapi.rs`：`#[api_response]` 解析 `replace` 旗標。

### ledger 改寫

```rust
impl ApiErrors for GroupGuard {
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
        let mut responses = vec![(404, "No such group, or you are not a member of it")];
        if route.meta::<OwnerOnly>().is_some() {
            responses.push((403, "Only the group's owner may do this"));
        }
        responses
    }
}

impl ApiErrors for SessionGuard {
    fn responses(_: &RouteInfo) -> Vec<(u16, &'static str)> {
        vec![(401, "Not logged in, or the session has expired")]
    }
}
```

- 刪除 `AccessErrorFilter` 與 `AuthErrorFilter` 的 `ApiErrors`。
- 功能模組的 filter 與 handler 的 404 只描述自己的部分（例如「No such category in the group」），guard 的 404 由合併補上。

### 測試

- guard 與 extractor 的 `ApiErrors` 出現在它們作用的路由上，而且只在那些路由上。
- 合併：去重、順序、只有一段時不變成清單、`replace`、明確指定的 body 優先。
- ledger `tests/api/platform.rs` 裡對 404 描述的斷言改成合併後的結果。

### 相容性

文件的輸出會改變：原本依賴「路由的描述覆蓋推導的描述」的應用，描述會變長。需要舊行為時加上 `replace`。要更新 ADR-0006 與 `docs/guide/16-openapi.md`（「路由自己的 `#[api_response]` 優先」那段）。

---

## P3：`FieldError` 與 422 的型別

### 現況

- `hornero-validation` 在 `check()` 裡用 `json!` 組出 `{ path, message }`（`hornero-validation/src/lib.rs:120`），沒有公開的型別。
- service 發現的 422（付款人不是成員、分帳加總不對）要和驗證失敗長得一樣，所以 ledger 自己寫了 `FieldError` 與 `unprocessable()`（`common.rs:11-42`）。同一個回應格式有兩份實作。
- 文件裡 `ProblemDetails.errors` 沒有型別，前端只能轉型（`examples/ledger/apps/frontend/app/composables/useApi.ts:58`）。

### 設計

放在 hornero-core，理由有兩個：

- service 回報欄位錯誤，不該為此依賴驗證 crate。
- problem+json 的格式本來就由 core 負責。

```rust
/// One field a request fails on: an entry of a 422's `errors`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError { /* path, message */ }

impl FieldError {
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self;
    /// The same error under `parent`: `value` under `split` is `split.value`, and `` is `split`.
    pub fn within(self, parent: &str) -> Self;
    pub fn path(&self) -> &str;
    pub fn message(&self) -> &str;
}

impl HttpError {
    /// 422 "validation failed", listing `errors`: the answer `Valid<E>` gives.
    pub fn validation(errors: impl IntoIterator<Item = FieldError>) -> Self;
}
```

- **hornero-validation**：`check()` 改用 `HttpError::validation`，輸出的 JSON 不變。另外公開 `field_errors(&garde::Report) -> Vec<FieldError>`，給在 service 裡自己執行 garde 的情況。
- **hornero-openapi**：
  - 新增 component `FieldError` 與 `ValidationProblem`。`ValidationProblem` 是 `ProblemDetails` 加上必填的 `errors: FieldError[]`。
  - schema 手寫，和現在的 `ProblemDetails` 一樣，因為 hornero-core 不依賴 utoipa（ADR-0006）。
  - **每個沒有指定 body 的 422** 都用 `ValidationProblem`：`Valid` 推導的、`#[api_response(422)]`、P8 的 `#[raises]`。在 hornero 裡，422 就是欄位錯誤。
  - 加一個測試，把 `HttpError::validation` 實際渲染的 JSON 和 schema 的欄位比對，避免兩邊分歧。

### ledger 改寫

- 刪除 `common.rs` 的 `FieldError` 與 `unprocessable`，改用 `hornero::FieldError`。
- filter 裡改成 `TransactionError::Invalid(errors) => HttpError::validation(errors.clone())`。
- 前端的 `fieldErrors` 改讀 `Schemas['ValidationProblem']['errors']`，拿掉轉型。

### 測試

- core：`FieldError::within` 的路徑規則（空路徑、巢狀）；`HttpError::validation` 的 problem+json。
- validation：既有測試不變，因為 JSON 相同。
- openapi：422 用 `ValidationProblem`；schema 與實際輸出的欄位一致。

### 相容性

純新增，`Valid` 的輸出不變。文件裡 422 的 body 從 `ProblemDetails` 換成 `ValidationProblem`，後者是更精確的子型別。

---

## P4：`Created<T>`

### 現況

7 個建立資源的 handler 都有同樣的問題：

- **回傳型別要寫出完整的 tuple** `(StatusCode, [(HeaderName, String); 1], Json<T>)`。文件推導只看語法，型別別名會讓 body 消失（ledger README 第 115 行）。
- **201 寫兩次**：程式碼裡的 `StatusCode::CREATED`，加上 `#[api_response(201)]`。macro 看不出 tuple 裡的狀態碼。
- **`Location` 的文件是慣例，不是推導**：`openapi.rs:57` 的 `document_location` 替「每個 POST 的 201」補上這個 header。
- **URL 自己組**：`lib.rs:45` 的 `location()` 加上 `API_PREFIX`。

### 設計

```rust
/// 201 Created: the URL of what was created in `Location`, and `body` as JSON.
pub struct Created<T> { /* location, body */ }

impl<T> Created<T> {
    /// `Location` is the request's path plus `/{id}`:
    /// `POST /api/groups/1/transactions` → `/api/groups/1/transactions/42`.
    pub fn child(id: impl Display, body: T) -> Self;
    /// `Location` is `path` under the global prefix: `Created::at("/auth/me", user)` → `/api/auth/me`.
    pub fn at(path: impl Into<String>, body: T) -> Self;
    /// `Location` is `location` as given: an absolute URL, or a path that already has the prefix.
    pub fn new(location: impl Into<String>, body: T) -> Self;
}

impl<T: Serialize> IntoResponse for Created<T> { /* 201 and a JSON body */ }
```

**`child` 與 `at` 由 hornero 解析成完整路徑。**

- `IntoResponse` 只看得到自己，不知道 request 的路徑與 global prefix。所以它把待解析的位置放進 response extension。
- `RouteChain` 在 endpoint 回來之後、交給 interceptor 之前，把它換成 `Location` header。interceptor 看到的已經是最終的 header。
- `RouteChain` 要多保存 global prefix（組裝時就有），並在呼叫 endpoint 前保留 request 的 `Uri`。clone `Uri` 的成本只是一次 reference count。
- `child` 的 `id` 以 path segment 的規則做 percent-encoding。

**只在 controller handler 裡有效。** 在 mount 的 axum router 裡用 `child` 或 `at`，沒有人會解析位置。最外層的 pipeline layer 發現未解析的位置時記一筆 warning，並省略 header。文件要寫明這點；`new` 在任何地方都能用。

**文件推導。**

- `#[routes]` 認得回傳型別裡的 `Created<T>`，包括 `Result<Created<T>, _>`。
- 它記錄 201、body `T` 與 `Location` header，不再產生預設的 200。
- `#[api_response(201, description = "..")]` 仍可用來寫描述。

### 實作

- core：新檔 `web/created.rs`；`web/chain.rs` 負責解析；`web/pipeline.rs` 負責未解析時的 warning；從 prelude 匯出。
- macros：`describe_return` 加上 `"Created"`。
- openapi：新增 `OperationDoc::created(schema)`；document 產生 201 與 header。

### ledger 改寫

```rust
#[post("/")]
async fn create(
    &self,
    me: Guarded<GroupGuard>, // P5
    Valid(Json(input)): Valid<Json<CreateCategory>>,
) -> Result<Created<Category>, HttpError> {
    let category = self.categories.create(me.group_id, input).await?;
    Ok(Created::child(category.id, category))
}
```

- `register` 改成 `Created::at("/auth/me", user)`；`accept` 改成 `Created::at(format!("/groups/{group_id}/members/{}", user.id), member)`。
- 刪除：
  - `lib.rs` 的 `location()`
  - `openapi.rs` 的 `document_location` 與 `.modify(..)`
  - controller 裡的 `HeaderName`、`LOCATION` import
  - README 說明要寫完整 tuple 的段落
- `tests/api` 裡對 `location` header 的斷言不用改。

### 測試

- `child`、`at`、`new` 在有 global prefix、controller prefix 含參數時的結果；`id` 的編碼。
- interceptor 看得到 `Location`；`Result<Created<T>, HttpError>` 的錯誤分支不受影響。
- 文件：201 有 body 與 `Location`，沒有 200；位置未解析時的 warning。

### 相容性

純新增。

---

## P5：`ProofGuard` 與 `Guarded<G>`

### 現況

- `CurrentUser` 與 `Membership` 都是手寫的 `FromRequestParts`，從 extensions 讀 guard 寫入的值（`auth/mod.rs:67`、`access/mod.rs:48`）。
- 兩者的配對不被驗證，這也是 ADR-0007 列出的後果之一。例如在沒有掛 `GroupGuard` 的 `InvitationController` 加一個 `me: Membership` 參數，編譯與 `validate()` 都會通過，要到 request 才回 500。
- guard 忘了寫入、或寫錯型別，同樣要到 request 才發現。
- `GroupGuard` 讀 `CurrentUser` 的前提是 `SessionGuard` 已經執行過（`access/mod.rs:121-126`），這個順序也沒有被檢查。

### 設計

讓「guard 的結果」成為型別的一部分，handler 的參數本身就是宣告：

```rust
/// A guard whose decision produces a value: the proof a handler takes as `Guarded<G>`.
pub trait ProofGuard: Send + Sync + 'static {
    type Proof: Clone + Send + Sync + 'static;

    /// Checks the request and returns the proof; `Err` responds with that error instead.
    fn check(
        &self,
        ctx: &mut GuardContext<'_>,
    ) -> impl Future<Output = Result<Self::Proof, HttpError>> + Send;

    /// See `Guard::applies`.
    fn applies(route: &RouteContext) -> bool
    where
        Self: Sized,
    {
        true
    }
}

/// Every `ProofGuard` is a `Guard` that keeps its proof for `Guarded<G>`.
impl<G: ProofGuard> Guard for G { /* check, then extensions.insert(ProofOf::<G>(proof)) */ }

/// The proof of the guard `G`. As a handler parameter it requires `G` to run on the route:
/// a route that takes it without running `G` is a `BootError`.
pub struct Guarded<G: ProofGuard>(pub G::Proof); // Deref<Target = G::Proof>, into_inner()

impl GuardContext<'_> {
    /// The proof of a guard that ran earlier on this route, for guards that build on it.
    /// A 500 naming `G` when `G` did not run.
    pub fn proof<G: ProofGuard>(&self) -> Result<&G::Proof, HttpError>;
}
```

**不可能忘了寫入。** `check` 回傳的就是 proof，寫入由 blanket impl 負責。proof 以 guard 的型別為 key（`ProofOf<G>`），所以兩個 guard 的 proof 即使型別相同也不會互相覆蓋。

**啟動時驗證。**

- `Guarded<G>` 和 `Extracted<E>` 一樣是型別層的宣告（`HandlerParam::declare`），用 macro 或手寫的路由都一樣會被檢查。
- 組裝與 `validate()` 時，每條要求 `G` 的路由，其 guard 清單（套用 P1 的 `applies` 之後）必須包含 `G`。否則是新的 `BootError` 問題：

  ```text
  MissingGuard {
      handler: "InvitationController::preview",
      guard: "GroupGuard",
      hint: "add #[guards(GroupGuard)] to the handler or its controller, or register it globally",
  }
  ```

- `G` 有掛上、但 `applies` 回 false 時也是這個錯誤，hint 改為指出 `applies`。例如在 `Public` 路由上要求 `Guarded<SessionGuard>`。

**guard 之間的依賴（可選，建議一起做）。** `ProofGuard` 加上 `fn requires(r: &mut Requires) {}`。`GroupGuard` 宣告 `r.proof::<SessionGuard>()`，驗證時檢查 `SessionGuard` 在同一條路由上，而且排在 `GroupGuard` 前面。

**測試的替換。**

- 新增 `TestApp::override_proof::<G>(proof)`：把 `G` 換成一律放行、並提供固定 proof 的 guard。
- 用 `override_guard::<G>(plain_guard)` 換掉 ProofGuard 時，替換品不會提供 proof。文件要寫明這種情況改用 `override_proof`。

**和既有 API 的關係。** 既有的 `Guard` 不受影響。同一個型別不能既手寫 `Guard` 又實作 `ProofGuard`，coherence 會擋下，錯誤訊息清楚。

### 實作

- core：
  - `web/guard.rs`：`ProofGuard`、blanket impl、`GuardContext::proof`
  - 新檔 `web/proof.rs`：`Guarded`、`ProofOf`
  - `web/handler.rs`：新的 `ViaGuard` 與對應的 `HandlerParam` impl
  - `web/controller.rs`：`RouteDef` 記錄要求的 guard
  - `di/graph.rs`、`app.rs`：驗證
  - `error.rs`：`MissingGuard`
- testing：`override_proof`。
- macros：不需要改。文件推導本來就忽略不認識的參數型別（`hornero-macros/src/openapi.rs` 的 `describe_argument`）。

### ledger 改寫

```rust
impl ProofGuard for SessionGuard {
    type Proof = User;

    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<User, HttpError> {
        let session = Session::from_request_parts(ctx.parts, &())
            .await
            .map_err(|(status, message)| HttpError::new(status, message))?;
        Ok(self
            .auth
            .authenticate(&session)
            .await?
            .ok_or(AuthError::Unauthenticated)?)
    }
}

impl ProofGuard for GroupGuard {
    type Proof = Membership;

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<Membership, HttpError> {
        let Path(GroupPath { group_id }) =
            Path::<GroupPath>::from_request_parts(ctx.parts, &()).await?;
        let user = ctx.proof::<SessionGuard>()?.clone();
        // 查詢成員資格與 OwnerOnly 的檢查不變
        Ok(Membership { group_id, user, role })
    }
}

pub type CurrentUser = Guarded<SessionGuard>;
```

- 刪除 `CurrentUser` 與 `Membership` 的 `FromRequestParts` impl。
- handler 改用 `me: Guarded<GroupGuard>`。`group_id` 一律來自 `me.group_id`，不再同時有 `Path` 和 `Membership` 兩個來源。
- 型別別名不能當 tuple struct pattern，所以 auth controller 的 `CurrentUser(user): CurrentUser` 改成 `user: CurrentUser`。

### 測試

- `Guarded<G>` 用在沒有 `G` 的路由、`G` 不作用的路由、手寫的路由上，都是 `BootError`。全域、controller、handler 層級的 `G` 都算數。
- proof 傳到 handler；後面的 guard 用 `ctx.proof` 讀到前面的 proof；沒執行過時是 500，訊息指出是哪個 guard。
- `override_proof`。
- （可選）`requires` 的順序驗證。

### 相容性

純新增。要更新 ADR-0007 裡「guard 與 proof extractor 的配對仍不被驗證」那條：用 `Guarded<G>` 時已經驗證；自己讀 extensions 的 extractor 仍然不驗證。

---

## P6：guard 與 extractor 描述它們讀的參數

### 現況

handler 沒有 extract 的 path 參數，文件一律記成 string（`hornero-openapi/src/document.rs:232`）。所以有 6 個 handler 取出用不到的 `_group_id`（例如 `group/controller.rs:67`），只為了讓 `group_id` 在文件與前端型別裡是 integer。

### 設計

```rust
/// The parameters a guard or extractor reads from the request, for the document.
pub trait ApiParams {
    type Params: IntoParams;
}
```

- 和 `ApiSecurity` 一樣，由 `#[derive(Injectable)]` 的 `describe` 以 autoref probe 記錄。
- path 參數的 schema 依序取自：
  1. handler 的 `Path<..>`
  2. 該路由上 guard（依執行順序）與 extractor 的 `ApiParams`
  3. string
- **新的 warning**：由 macro 記錄的路由，若有 path 參數最後退化成 string，`warnings` 會列出它，並提示上面兩種做法。手寫的路由本來就只有字串參數（ADR-0006），不產生這個 warning。

### ledger 改寫

```rust
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
struct GroupPath {
    /// The group's id.
    group_id: i32,
}

impl ApiParams for GroupGuard {
    type Params = GroupPath;
}
```

- 只有 `{group_id}` 的路由，handler 不再 extract `Path`（例如 `PATCH /groups/{group_id}`、`GET /groups/{group_id}/balances`）。
- 有兩個參數的路由寫成 `Path((_, id)): Path<(i32, i32)>`。axum 的 tuple 需要每一個參數，`_` 表示不使用。

### 測試

- guard 的 `ApiParams` 補上 handler 沒有 extract 的參數；handler 有提供時以 handler 為準。
- 退化成 string 時產生 warning；手寫的路由不產生。

### 相容性

新的 warning 可能讓既有應用的 `warnings` 測試失敗。那些參數本來就被記成 string，只是過去沒有提示。實作前要先在 `examples/todo` 與 `docs` 的範例上跑一次，確認影響範圍。

---

## P7：`AppLayer<P>` 與 layer 的錯誤

### 現況

- `Hornero::layer` 在應用建立之前就要拿到 layer，但 tower-sessions 的 store 需要 DI 建立的連線池。
- 所以 ledger 照指南的寫法（`docs/guide/05-request-pipeline.md` 的「需要依賴的 tower layer」）把 layer 包進 DI middleware。結果是：
  - `Sessions` 同時是 store 的持有者、全域 middleware 與 session 的操作 API。
  - 每個 request 都要 `self.layer.clone().layer(next)` 重建一次 service。
- layer 在路由的 pipeline 之外，它產生的錯誤是空 body 的 500，不經過 renderer。所以 `Sessions::start` 先自己存一次 session，讓失敗變成 `AuthError`（`auth/session.rs:58-63` 的註解）。框架目前只重新渲染空白的 404 與 405（`hornero-core/src/web/pipeline.rs:20`）。

### 設計

```rust
/// A provider that builds a tower layer once its dependencies exist.
pub trait LayerProvider: Send + Sync + 'static {
    type Layer;
    fn layer(&self) -> Self::Layer;
}

/// Registers `P`'s layer around the whole application, from inside a module,
/// as `AppMiddleware<M>` does for middleware.
pub struct AppLayer<P>(PhantomData<fn() -> P>);
```

**註冊與建立。**

- `Provide for AppLayer<P>` 帶上 axum `Router::layer` 需要的所有 bound：`Layer<Route> + Clone + Send + Sync`、service 的 `Error: Into<Infallible>` 等。型別不合的 layer 在註冊的地方就是編譯錯誤。
- `P` 在宣告它的模組解析，和 `AppMiddleware` 相同。
- `layer()` 在組裝應用時呼叫一次，之後就是普通的 tower layer。dry run（`routes()`、`validate()`）不建立它。

**順序。** 和 `Hornero::layer` 屬於同一組（tower layer），排在它們內側。模組之間依 `AppMiddleware` 的規則：被 import 的模組在外層。

**模組範圍的版本**（只包住該模組的路由）可以用同一個機制實作，等有需要時再加。

**layer 的空白錯誤也交給 renderer。**

- `RouteChain` 在自己產生的 response 上加一個標記。
- 最外層新增一個 layer，把同時符合下列條件的 response 以 renderer 重新渲染（`HttpError::new(status, reason)`，保留原本的 header）：
  - 沒有標記
  - 狀態碼 ≥ 400
  - 沒有 body，也沒有 content type
- 這樣只會改到 middleware 與 layer 產生的回應。handler 自己回傳的空白 `StatusCode::CONFLICT` 有標記，不受影響；404 與 405 本來就已經渲染過。

### 實作

core：

- `web/enhancer.rs`：`AppLayer`
- `di/module.rs`：`Provide` impl
- `app.rs`：組裝時套用
- `web/chain.rs`：加上標記
- `web/pipeline.rs`：重新渲染

### ledger 改寫

```rust
impl LayerProvider for Sessions {
    type Layer = SessionManagerLayer<SqliteStore>;

    fn layer(&self) -> Self::Layer {
        self.layer.clone()
    }
}

// providers = [.., Sessions, AppLayer<Sessions>, ..]
```

- 刪除 `impl Middleware for Sessions`。
- `Sessions::start` 的提前存檔可以拿掉：layer 存檔失敗時，現在也會是 problem+json 的 500。

### 測試

- `layer()` 只呼叫一次；依賴缺少是 `BootError`；和 `Hornero::layer`、`AppMiddleware` 的相對順序。
- layer 產生的空白 500、408 經過 renderer；handler 回傳的空白狀態碼不變；404、405 不變。

### 相容性

`AppLayer` 是新增的，但重新渲染會改變現有行為。例如 `TimeoutLayer` 的 408 原本是空 body，之後會是 problem+json。這符合「錯誤一律由 renderer 渲染」的原則（ADR-0008、ADR-0009），要寫進 ADR-0008。指南裡包進 middleware 的寫法保留，但改為建議 `AppLayer`。

---

## P8：`ErrorStatus`：錯誤的狀態碼只寫一次

### 現況

一個錯誤會變成哪個狀態碼，寫在三個地方：

1. filter 的 `catch`（執行期）
2. filter 的 `ApiErrors`（文件，靠路徑字串猜哪些路由會拋出）
3. handler 的 `#[api_response(403 / 409 / 422)]`（文件）

例如 `TransactionErrorFilter` 把 `NotAllowed` 轉成 403、`FormerMember` 轉成 409、`Invalid` 轉成 422（`transaction/error.rs:63-71`），但 `ApiErrors` 只寫了 404，其他靠 handler 手寫（`transaction/controller.rs:78-87`）。兩邊可以各改各的，不會有測試發現。

此外，每個模組都重複同樣的樣板：

- `Display`、`Error::source`、`From<DbErr>`
- `Storage(_) => HttpError::internal(..)`
- filter 本身，以及它的單元測試

`GroupModule` 的 4 個 controller 也各寫一次 `#[filters(GroupErrorFilter)]`。

### 設計

狀態碼寫在錯誤型別上，執行期的對應與文件都從那裡來：

```rust
#[derive(Debug, thiserror::Error, ErrorStatus)]
pub enum TransactionError {
    #[error("transaction {0} not found")]
    #[status(404, description = "No such transaction in the group")]
    NotFound(i32),

    #[error("validation failed")]
    #[status(422, details)] // the one field becomes `errors`
    Invalid(Vec<FieldError>),

    #[error("only whoever recorded the transaction, or the group's owner, may change it")]
    #[status(403, description = "Only whoever recorded it, or the owner, may change it")]
    NotAllowed,

    #[error("a member involved has left the group, so the transaction can no longer change")]
    #[status(409, description = "Its payer or a participant has left the group")]
    FormerMember,

    #[error("transaction storage failed")]
    #[status(500)]
    Storage(#[from] DbErr),
}
```

**`#[derive(ErrorStatus)]`**（hornero-macros）產生 `impl ErrorStatus`：

- 4xx 的訊息是 `Display`。5xx 一律是 `"internal server error"`，原本的錯誤留在 source 裡，寫進 log。
- `details`：variant 唯一的欄位成為 `errors`。欄位是 `Vec<FieldError>` 時，結果就是 P3 的 422。
- `description` 是文件用的描述；省略時用狀態碼的 reason phrase。
- hornero 不產生 `Display`：那是 thiserror 的工作（ADR-0004，不包裝生態系）。

**hornero-core 的部分：**

```rust
pub trait ErrorStatus: std::error::Error + Send + Sync + 'static {
    fn answer(&self) -> HttpError;
    /// Every status the type answers with, by variant: name, status, description.
    fn statuses() -> &'static [VariantStatus];
}

/// The exception filter of any `ErrorStatus` type.
pub struct StatusFilter<E>(PhantomData<fn() -> E>); // Injectable, no dependencies
```

對應是靜態的，和路由無關，所以註冊成全域就好：`providers = [AppFilter<StatusFilter<GroupError>>]`。controller 不必再逐一寫 `#[filters]`。

**路由宣告會拋出哪些錯誤：`#[raises(...)]`。** handler 或 controller 層級都可以寫：

```rust
#[patch("/{id}")]
#[raises(
    TransactionError::NotFound,
    TransactionError::NotAllowed,
    TransactionError::FormerMember,
    TransactionError::Invalid
)]
async fn update(..)
```

- variant 名稱在編譯期檢查：macro 產生 `matches!(e, TransactionError::NotAllowed { .. })`，重新命名 variant 不會讓文件悄悄失效。
- `#[raises(TransactionError)]` 表示這個型別所有的 4xx 狀態碼。
- 描述依 P2 的規則，和其他來源合併。
- **文件檢查**：路由宣告了 `#[raises(E::..)]`，但它的 filter 裡沒有處理 `E` 的，`warnings` 會指出這些錯誤會變成 500。為此，filter 的 `EnhancerInfo` 要記錄它處理的錯誤型別（`TypeId`）。

**手寫的 `ExceptionFilter` 照舊可用**，給需要依路由或依賴決定狀態碼的情況。`#[raises]` 只接受 `ErrorStatus` 型別，因為只有它的狀態碼是靜態的。

### 實作

- core：`ErrorStatus`、`VariantStatus`、`StatusFilter`；filter 的 `EnhancerRef` 記錄 `F::Error` 的 `TypeId`。
- macros：`#[derive(ErrorStatus)]`；`#[routes]` 與 `#[controller]` 解析 `#[raises]`。沒有開 `openapi` feature 時照樣接受並移除，和 `#[api_*]` 一樣。
- openapi：`OperationDoc::raises::<E>(variants)`；合併；沒有 filter 時的 warning。

### ledger 改寫

- 6 個錯誤型別：`Display` 改用 thiserror，加上 `#[status]`。刪除各自的 filter、`ApiErrors` 與 filter 的單元測試，因為狀態碼已經寫在型別上。
  - `AccessError` 也一樣改。`GroupGuard` 的 `ApiErrors`（P2）保留，因為要依 `OwnerOnly` 決定列不列 403。
- 模組：各註冊一次 `AppFilter<StatusFilter<..>>`；controller 刪掉 `#[filters(..)]`。
- handler：`#[api_response(403 / 409 / 422 / 404, ..)]` 換成 `#[raises(..)]`；201 與 204 的描述保留。
- ledger 多一個 thiserror 依賴。

### 測試

- derive：每種 variant 形狀（unit、tuple、struct）、`details`、5xx 隱藏訊息並保留 source、沒有 description 時用 reason phrase。
- `#[raises]`：variant 不存在是編譯錯誤（trybuild）；整個型別；沒有 filter 時的 warning；與 `#[api_response]` 的合併。

### 相容性

純新增，現有的 filter 與 `ApiErrors` 不變。需要一份新的 ADR，說明它和 ADR-0006 中「hornero 不知道哪條路由會拋出 filter 的錯誤型別」的關係：`#[raises]` 讓 handler 自己宣告，而不是由框架推測。

### 風險

這是九項裡範圍最大的。如果只想先解決漂移，可以先做 `ErrorStatus` 與 `StatusFilter`（執行期的對應與描述放在同一處），`#[raises]` 晚一點再加。

---

## P9：`ValidationDoc`：文件的限制從 garde 規則產生

### 現況

- 22 條 length、range、pattern 規則裡，有 20 條在 `#[schema]` 或 `#[param]` 再寫了一次。
- 另外 2 條（`Login` 的兩個欄位）沒有寫，文件就少了這兩個限制。這已經是一次漂移。
- utoipa 的數值只接受字面值（`utoipa-gen` 的 `NumberValue` 是 `Literal`），常數只能改寫成數字：
  - `MAX_AMOUNT` 變成 `maximum = 100_000_000_000_i64`（`transaction/dto.rs:23-24`）
  - `MAX_MEMBERS` 變成 `max_items = 50`
- ADR-0006 已經把這列為已知的代價。

### 設計

**不改寫 utoipa 的屬性**，因為它只接受字面值。改為由 hornero-openapi 組文件時，把限制加到 utoipa 已經產生的 schema 上。數值在執行期計算，所以可以用常數。

```rust
#[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
pub struct CreateTransaction {
    #[garde(range(min = 1, max = MAX_AMOUNT))]
    pub amount: i64, // 文件：minimum 1、maximum 100000000000
    #[garde(length(chars, max = 200))]
    pub note: String, // 文件：maxLength 200
    #[garde(dive)]
    pub split: Option<SplitInput>, // 套用 SplitInput 自己的規則
}
```

**`#[derive(ValidationDoc)]`** 放在新的 `hornero-validation-macros`，由 hornero-validation 匯出。derive 看得到同一個 item 上其他 derive 的 helper attribute，所以能讀到 `#[garde(..)]`。它產生 hornero-openapi 的 `SchemaRules` impl：

```rust
pub trait SchemaRules {
    /// Adds the rules of `Self`'s fields to its component schema, and to the types it dives into.
    fn apply(schemas: &mut SchemaMap, warnings: &mut Vec<String>);
    /// The same, for the parameters `IntoParams` makes of `Self`.
    fn apply_params(params: &mut [Parameter], warnings: &mut Vec<String>);
}
```

**套用的時機。** `#[routes]` 對 body 與 query 型別的 probe 多呼叫一次 `rules`；用 autoref，型別沒有 impl 就什麼都不做。巢狀型別由 `dive` 欄位的 impl 遞迴套用。

**對應表：**

| garde | JSON Schema |
|---|---|
| `length(chars, min, max)`，字串 | `minLength`、`maxLength` |
| `length(min, max)`，`Vec` | `minItems`、`maxItems` |
| `range(min, max)` | `minimum`、`maximum` |
| `pattern(..)` | `pattern` |
| `email`、`url` | `format` |
| `inner(..)` | `Option<T>` 套用到 `T`；`Vec<T>` 套用到 `items` |
| `dive` | 套用該型別的 `SchemaRules` |
| 以 byte 計算的字串長度、`custom` 等 | 不轉換。byte 長度會產生 warning，因為 JSON Schema 的長度以字元計算 |

**衝突。** 欄位上已經有 `#[schema(max_length = ..)]` 時，值相同就不處理，值不同就產生 warning。所以可以逐步遷移：

1. 先加上 derive，讓 `every_route_is_fully_documented` 找出已經不一致的地方。
2. 再刪掉重複的 `#[schema]`。

### 實作

- 新 crate `hornero-validation-macros`。hornero-validation 新增 `openapi` feature，依賴開啟 openapi 的 hornero。
- hornero-openapi：`SchemaRules`、probe、套用與衝突的 warning。
- hornero-macros：body 與 query 的 probe 多一次呼叫。

### ledger 改寫

- DTO 加上 `ValidationDoc`。
- 刪掉與 garde 重複的 `#[schema(min_length / max_length / minimum / maximum / pattern / min_items / max_items)]`。
- garde 表達不了的資訊保留，例如 `example`、`nullable = false`、`format = Password`。
- `Login` 的兩個欄位自動補上限制。重新產生的 `openapi.json` 應該只多出這兩個限制。

### 風險（先做 spike）

- utoipa 6 產生的欄位 schema 有不同的位置：inline、`$ref`，以及 `Option` 包成 `oneOf` 的情況。要確認每一種都能穩定找到並修改。
- garde 0.23 的 `length` 預設模式，以及各模式的確切名稱。
- 只靠語法判斷欄位是字串還是 `Vec`，遇到型別別名會判斷錯。這時要產生 warning，不能默默套錯。

---

## 不做的部分

| 項目 | 不做的原因 | 替代做法 |
|---|---|---|
| 明確傳遞的交易：`create`／`create_in` 兩套 API；單一連線的測試在交易中誤用 `self.db.conn()` 會卡住 | ADR-0007 與 `design.md` 刻意選擇明確傳遞，不用 request scope，也不用隱含的交易 | ledger 自己調整：只有需要跨模組組合的方法收 `conn: &impl ConnectionTrait`，其餘不分兩套；測試設定較短的 `acquire_timeout`，讓卡住的情況很快以錯誤結束，不必等 30 秒 |
| `HttpError::unauthorized` 固定帶 `Bearer` | 文件已說明 cookie 驗證改用 `HttpError::new` | P8 之後，`#[status(401)]` 不會加 challenge |
| 模組層級的 filter | 和 Nest 一致；P8 的 `StatusFilter` 註冊成全域即可 | `AppFilter<StatusFilter<E>>` |

## ledger 全部改完之後

**刪除的程式碼：**

- `common.rs` 的 `FieldError` 與 `unprocessable`
- `lib.rs` 的 `location()`
- `openapi.rs` 的 `document_location`
- `CurrentUser` 與 `Membership` 的 `FromRequestParts`
- `Sessions` 的 `Middleware` impl
- 各模組的 error filter、`ApiErrors` 與 filter 單元測試（P8）

**handler 的樣子：**

- 沒有 `_group_id`，也沒有完整的 201 tuple。
- `group_id` 只有 `me.group_id` 一個來源。
- 錯誤以 `#[raises]` 宣告。

**新增的保護：**

- `Guarded<..>` 用在錯的路由，是啟動錯誤。
- 文件與執行期的狀態碼來自同一處。

**ledger 自己的修正，不依賴框架，可以先做：**

- `access/mod.rs:144-145` 與 `auth/error.rs:72-73` 的註解寫錯了：guard 的錯誤一樣會經過路由與 controller 的 filter（`hornero-core/src/web/chain.rs:111-116`）。用 `AppFilter` 的正確理由是：這些錯誤出現在許多模組的路由上，例如 `ReportController` 沒有掛任何 filter。
- 不必等 P1，就可以把 `AccessErrorFilter` 的路徑比對換成 `route.guards().iter().any(|g| g.is::<GroupGuard>())`。

## 文件與 ADR

- **新 ADR：**
  - guard 的套用範圍與 proof（P1、P5、P6）
  - `Created<T>`（P4）
  - `ErrorStatus` 與 `#[raises]`（P8）
  - garde 規則轉成文件（P9）
- **修改既有 ADR：**
  - ADR-0006：錯誤回應的來源與合併、`ValidationProblem`、guard 的 `ApiParams`；P9 之後刪掉「後果」裡 garde 那一條
  - ADR-0007：配對驗證
  - ADR-0008：layer 錯誤的渲染
- **指南：**
  - 05：`applies`、`ProofGuard`、`AppLayer`
  - 08：`ErrorStatus`、`FieldError`
  - 09：`override_proof`
  - 11：`FieldError`、`ValidationDoc`
  - 16：合併規則、`Created`、`ApiParams`、`#[raises]`
- **API 參考：** 每個新的公開型別、方法與欄位都要寫進去，`docs/tests` 會檢查有沒有遺漏。

## 開放問題

1. **命名**：`ProofGuard`／`Guarded<G>`、`Created::child`／`at`、`ErrorStatus`、`ValidationDoc`。
2. **P2 的合併要不要包含明確的 `#[api_response]`？** 本提案選擇包含，並提供 `replace`。另一個選項是保留「明確的描述覆蓋推導的」，只合併推導出來的描述：這樣相容，但 ledger 的成員路由仍要手動合併 404 描述。
3. **`FieldError` 放在 core（本提案）還是 hornero-validation？** 放在 core，service 不必依賴驗證 crate，文件也只有一個來源。
4. **P7 的重新渲染要不要做成可以關閉的設定？**
5. **`Guard::applies` 的參數**：用 `RouteContext`（本提案），還是新增一個只有靜態資訊的型別？
