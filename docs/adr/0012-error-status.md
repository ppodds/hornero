# ADR-0012：錯誤的狀態碼寫在錯誤型別上

- 狀態：已採納，修改 [ADR-0006](0006-openapi-inference.md)（錯誤回應的來源）
- 日期：2026-12-09

## 背景

一個 domain error 會變成哪個狀態碼，原本寫在三個地方：

1. exception filter 的 `catch`：`TransactionError::NotFound => HttpError::not_found(..)`；
2. filter 的 `ApiErrors::responses`：`(404, "No such transaction")`；
3. handler 的 `#[api_response(404)]`，在 filter 的描述不夠精確的時候。

ledger 有 6 個錯誤型別，每個都有一個 filter、一份 `ApiErrors` 與 filter 的單元測試，內容幾乎一樣。ADR-0006 寫明了限制的原因：「hornero 不知道哪條路由會拋出 filter 的錯誤型別」，所以 `ApiErrors` 要依路由猜，全域 filter 的錯誤會出現在每一條路由上。

## 決策

- **`#[derive(ErrorStatus)]`**：每個 variant 寫 `#[status(code, description = "..", details)]`，struct 寫在型別上。derive 實作 `ErrorStatus`：`answer()` 是執行期的回答（4xx 的訊息是 `Display`，5xx 是不透露細節的 `internal server error`；`details` 把唯一的欄位當成 `with_details`），`statuses()` 是給文件的靜態清單。`details` 有兩個限制：5xx 不接受（它不送出錯誤的任何內容）；422 的欄位必須是 `Vec<FieldError>`，文件才能把它記成 `ValidationProblem`。hornero 不產生 `Display`，那是 thiserror 的工作（ADR-0004，不包裝生態系）。
- **`StatusFilter<E>`** 以 `E::answer` 轉換 `E`。它仍然是一般的 exception filter，選擇規則（ADR-0008）不變，所以以 `AppFilter<StatusFilter<E>>` 或 `#[filters(..)]` 註冊。
- **`#[raises(E::Variant, ..)]`** 讓 handler 或 controller 宣告它會拋出的錯誤，`#[raises(E)]` 是 `E` 的每一個 4xx。variant 寫錯是編譯錯誤。型別可以寫成路徑：倒數第二段是小寫（依 Rust 的命名，是模組）時，整個路徑是型別，否則最後一段是 variant。開啟 `openapi` 時，文件列出它們的狀態碼與 `description`；路由上沒有 filter 轉換 `E` 時產生 warning，因為那個錯誤實際上是 500。
- 手寫的 `ExceptionFilter` 與 `ApiErrors` 照舊可用，給需要依路由或依賴決定狀態碼的情況。`#[raises]` 只接受 `ErrorStatus` 型別，因為只有它的狀態碼是靜態的。

## 理由

- 狀態碼、文件描述與執行期的回答來自同一處，不會漂移。
- 由 handler 宣告會拋出什麼，而不是由框架猜：ADR-0008 不要求每個 handler 宣告它的錯誤型別，因為宣告的成本比 catch-all 的風險高。`#[raises]` 是選用的，只為文件付出成本，不改變執行期的行為。

## 後果

- `#[raises]` 不被執行期驗證：handler 拋出沒有宣告的 variant 仍然會被正確轉換，只是文件少了它。宣告了卻不會拋出的 variant 也不會被發現。
- 5xx 的 variant 一律是 `internal server error`；要給 client 更多資訊，用 4xx 或手寫 filter。
- 錯誤回應的描述有了第四個來源，合併規則寫在 ADR-0006。
