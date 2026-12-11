# ADR-0006：OpenAPI 文件從路由表與 handler 簽名推導

- 狀態：已採納。錯誤格式的前提（「錯誤一律是 problem+json」）由 [ADR-0008](0008-route-pipeline.md) 與 [ADR-0009](0009-injectable-error-renderer.md) 修改：應用可以換掉錯誤格式，文件仍以 `ProblemDetails` 描述，做法見 [OpenAPI 指南](../guide/16-openapi.md#補充推導不出來的部分)。2026-12-05 補上 exception filter 推導錯誤回應（`ApiErrors`），並寫明推導只有 macro 提供。2026-12-06 補上：回傳型別認不出來、使得成功回應沒有 body 時產生 warning。2026-12-09 補上：錯誤回應的四個來源與合併、`ValidationProblem`、guard 與 extractor 的 `ApiErrors` 與 `ApiParams`；security 與錯誤回應只看 `applies` 的 guard（[ADR-0010](0010-guard-scope-and-proof.md)），`#[raises]`（[ADR-0012](0012-error-status.md)），garde 的規則寫進文件（[ADR-0013](0013-validation-rules-in-the-document.md)），`Created<T>`（[ADR-0011](0011-created-response.md)）。
- 日期：2026-10-18

## 背景

`@nestjs/swagger` 從 decorator 的 metadata 收集路由，再以 CLI plugin 讀 TypeScript 型別，幾乎不用手寫就能產生文件。Rust 生態系的 [utoipa](https://docs.rs/utoipa) 能從型別產生 schema（`#[derive(ToSchema)]`），但每個 handler 都要再寫一次 `#[utoipa::path(get, path = "/todos/{id}", params(..), responses(..))]`，而且路徑必須和路由重複一份，改了一邊忘了另一邊就不一致。

hornero 已經知道兩件 utoipa 不知道的事：完整的路由表（global prefix、controller prefix、handler 路徑，以及每條路由會經過哪些 guard），以及 `#[routes]` 看得到的 handler 簽名。

討論時考慮過的做法：

1. **包裝 `#[utoipa::path]`**：讓使用者照 utoipa 的方式寫，hornero 只負責收集。最少新程式碼，但路徑與參數仍要重複寫。
2. **只從路由表產生骨架**：路徑與 method 正確，參數與 body 全部靠屬性補。
3. **從路由表與 handler 簽名推導，屬性只補充**：`Path`、`Query`、`Json`、`Valid` 參數與 `Json`、`Result` 回傳型別都看得出來，只有狀態碼、錯誤回應這類型別表達不了的資訊才需要 `#[api_response]`。

## 決策

採用方案 3。

- **hornero-core 不依賴 utoipa**。它提供不建構任何東西的路由表 `Routes`（`Hornero::routes()`、`App::routes()`、可注入的 `Arc<Routes>`），以及讓 enhancer 描述自己的 `Injectable::describe` hook，結果放在每條路由的 `EnhancerInfo::meta`。
- **推導在 macro 裡以語法完成，型別能力以 autoref specialization 判斷**。`#[routes]` 只看得到語法，看不出 `Todo` 是否實作 `ToSchema`。產生的程式碼對 `&&Probe<Todo>` 呼叫方法，method resolution 會選實作了 `ToSchema` 的版本，否則選只記錄 warning 的 fallback。guard 的 `ApiSecurity` 也是同樣的做法，由 `#[derive(Injectable)]` 產生的 `describe` 檢查。
- **缺少 impl 不是編譯錯誤**，而是文件中的「任何值」加上啟動時的 warning；`hornero::openapi::warnings` 讓測試可以要求文件完整。
- **security 從 guard 推導**：實作 `ApiSecurity` 的 guard 執行到的每一條路由都要求它的 scheme。`Guard::applies` 排除的路由本來就不在 `RouteInfo::guards` 裡（ADR-0010）；`required(route)` 只給在 `can_activate` 裡自己放行的 guard 使用。
- **錯誤回應統一是 `ProblemDetails`**：hornero 的錯誤一律是 problem+json，所以 4xx、5xx 的 `#[api_response]` 不需要指定 body。422 一定列出欄位錯誤時是 `ValidationProblem`：同樣的欄位加上必填的 `errors`（`FieldError` 的陣列）。「一定」指這個狀態碼的來源只有 `Valid<E>` 與 `#[status(422, details)]`（derive 要求它的欄位是 `Vec<FieldError>`）；其他來源（`#[status(422)]`、`ApiErrors`）不保證有 `errors`，所以只要有其中之一就是 `ProblemDetails`，否則生成的 client 會相信一個不存在的欄位。schema 手寫，因為 hornero-core 不依賴 utoipa。（ADR-0008 之後應用可以用 renderer 換掉格式；文件推導不出新格式，換格式的應用以 `OpenApiConfig::modify` 改寫錯誤回應。）
- **錯誤回應從 exception filter 推導**（2026-12-05 補充）：domain error 的狀態碼由 filter 決定，所以文件也從 filter 推導，不必在每個 handler 重複 `#[api_response(404)]`。路由表依比對順序列出每條路由的 filter（`RouteInfo::filters`），實作 `ApiErrors` 的 filter 由 `#[derive(Injectable)]` 的 `describe` 以同樣的 autoref specialization 記錄回應。路由自己的 `#[api_response]` 優先；多個 filter 列出同一個狀態碼時，先被試到的優先。hornero 不知道哪條路由會拋出 filter 的錯誤型別，所以 `ApiErrors::responses(route)` 依路由回答：同一個 filter 可以在每條路由列出 404，只在 owner 限定的路由列出 403。（2026-12-06 修改：原本是固定的 `responses()` 加上整份套用或不套用的 `applies(route)`，無法只對部分路由列出某個狀態碼。）
- **錯誤回應有四個來源，描述合併**（2026-12-09 修改）：依序是路由自己的 `#[api_response]`、`#[raises]` 宣告的錯誤（ADR-0012）、`Valid<E>` 的 422，以及路由上的 guard、extractor 與 filter 的 `ApiErrors`。同一個狀態碼的描述全部列出、重複的只列一次，不再是「路由的描述優先、先被試到的 filter 優先」：那讓功能模組的 404 要自己把 guard 的 404 也寫進去，ledger 有 6 個地方這樣手動合併。`#[api_response(.., replace)]` 是原本「路由的描述優先」的明確寫法：推導出來的說明不列入；handler 上的也蓋過 controller 的，controller 上的保留 handler 自己寫的，和成功回應「handler 優先」一致。guard 與 extractor 的 `ApiErrors` 和 filter 的一樣由 `#[derive(Injectable)]` 記錄；guard 只算 `applies` 這條路由的。
- **guard 與 extractor 用 `ApiParams` 描述它們讀的參數**（2026-12-09 補充）：handler 不取、只有 guard 讀的路徑參數（例如群組 id）不必為了文件在 handler 再取一次。macro 記錄的路由最後仍有字串的路徑參數時產生 warning。
- **推導只有 macro 提供**：`#[routes]` 記錄的文件型別（`RouteDoc`、`OperationDoc`）在 `hornero_openapi::__private`，不是公開 API。手寫 `impl Controller` 的路由仍在文件裡（路徑、method、tag，路徑上的參數以字串記錄，以及從 guard、filter 推導的 security 與錯誤回應），參數的型別、query 參數、body 與回應的 schema 用 `OpenApiConfig::modify` 補。這是「每個 macro 都只是公開 API 的語法糖」唯一的例外。
- **feature 關閉時 attribute 仍然被接受**：`#[routes]` 永遠讀取並移除 `#[api_*]`，只有開啟 `openapi` 時才產生程式碼，同一份程式碼在兩種設定下都能編譯。
- 文件以 `OpenApiModule::for_root` 掛上，相當於 `SwaggerModule.setup`；Swagger UI 用 `utoipa-swagger-ui` 的 vendored 檔案，build 時不需要網路。

## 理由

- 路徑只有一個來源。路由表就是 axum 實際使用的路徑，文件不可能和路由不一致。
- 簽名本來就描述了 request 的形狀，推導讓文件的成本接近零，和 Nest 的 CLI plugin 一樣是預設行為，而不是額外的工作。
- autoref specialization 讓推導在 feature unification 下也安全：依賴圖中任何一個 crate 開了 `openapi`，所有 crate 的 derive 都會產生 `describe`，但不會因此出現新的 trait bound 或編譯錯誤。
- hornero-core 保持與文件格式無關。路由表與 `describe` 也能用來產生其他格式（例如 AsyncAPI 或路由清單）。

### 與 ADR-0007 的立場

[ADR-0007](0007-no-request-scope.md) 以「macro 比對參數名稱做不到」為理由，讓 `Extracted<E>` 在型別層宣告依賴；這裡的推導卻正是比對型別名稱的語法推導。兩者的差別在於漏掉時的後果：

- **依賴是正確性。** 漏掉一個 provider，路由要到 request 才失敗。所以依賴必須從型別得知，手寫路由與 type alias 也要在啟動時驗證，macro 看不到的情況不能存在。
- **文件是描述。** 推導漏掉的部分退化成「任何值」加上 warning，`warnings` 讓測試要求文件完整，程式的行為不受影響。要在型別層推導，就得讓每個 handler 參數都實作文件用的 trait，hornero-core 因此依賴文件格式，也會讓沒有實作的 extractor 無法當參數；這些成本對描述性的資訊不值得。

所以兩份 ADR 並不衝突：會影響執行結果的宣告走型別，只影響文件的推導可以走語法。

## 後果

- 推導只看語法：型別別名、自訂 extractor 與重新命名的 import 認不出來，需要 `#[api_body]` 或 `#[api_response(body = ..)]`。回傳型別認不出來時，macro 記下簽名上的型別；成功回應（204 除外）最後沒有 body 時，`warnings` 會列出這條路由。否則型別別名會讓 body 從文件消失，而且沒有任何提示。`StatusCode`、`()`、header 這類本來就沒有 body 的型別不會產生 warning。
- 手寫路由只有路由表上的路徑參數（以字串記錄）；參數的型別、query 參數與 body 不在文件裡，要用 `OpenApiConfig::modify` 補（見上方「推導只有 macro 提供」）。
- 全域 filter 會試到每一條路由，所以它的 `responses(route)` 要自己判斷哪些路由會拋出它的錯誤；照抄同一份清單，就會出現在每一條路由上。`ErrorStatus` 型別改用 `#[raises]` 由 handler 宣告（ADR-0012）。
- 描述合併之後，原本靠路由的描述覆蓋推導描述的應用，描述會變長；需要舊行為時加上 `replace`。
- ~~garde 的驗證規則不會轉成 schema 限制，要再用 utoipa 的 `#[schema(..)]` 寫一次。~~ 由 ADR-0013 的 `ValidationDoc` 解決。
- 泛型 body（`Page<Todo>`）直接展開，不放進 `components.schemas`，因為 utoipa 的 `ToSchema::name` 無法區分泛型的不同實例。
- 使用者必須自己依賴 `utoipa` 6：它的 derive 產生的程式碼引用 `utoipa` 路徑。utoipa 6 要求 Rust 1.88，workspace 的 MSRV 因此從 1.85 提高到 1.88。
- `mount_router` 與 `mount` 掛上的 axum router 不在路由表裡，也不在文件裡；需要時用 `OpenApiConfig::modify` 補上。
