# ADR-0013：garde 的規則寫進 OpenAPI 文件

- 狀態：已採納，修改 [ADR-0006](0006-openapi-inference.md)（刪除「garde 的規則不會轉成 schema 限制」的後果）
- 日期：2026-12-09

## 背景

ADR-0006 列出的代價之一：garde 的驗證規則不會轉成 schema 的限制，要再用 utoipa 的 `#[schema(min_length = .., max_length = ..)]` 寫一次。ledger 的 DTO 幾乎每個欄位都寫了兩次，而且已經漂移：`Login` 的 `username` 有 `#[garde(length(chars, min = 1, max = 64))]`，文件卻沒有限制。

## 決策

- **hornero-validation 的 `openapi` feature 提供 `#[derive(ValidationDoc)]`**（proc macro 在新的 `hornero-validation-macros` crate）。它讀 `#[garde(..)]`，實作 `hornero_openapi::__private::SchemaRules`：每個欄位的規則、以及 `dive` 的巢狀型別。
- **`#[routes]` 以 autoref specialization 取得規則**，和 `ToSchema` 的判斷方式相同：`Valid<Json<T>>`、`Valid<Form<T>>` 的 `T` 有 `SchemaRules` 時，文件在產生最後把規則加到 `T` 的 component；`Query<T>`、`Path<T>` 的規則加到這個 operation 的參數。沒有 derive 的型別照舊，沒有 warning。
- 對應：`length` → `minLength`／`maxLength`（字串）或 `minItems`／`maxItems`（集合），`range` → `minimum`／`maximum`，`pattern`、`email`、`url` → `pattern`、`format`，`inner` 套用到 `Option` 的值或陣列的元素。其他規則（`custom`、`ascii`、`if` 等）不寫進文件。
- **只寫得進正確的限制**：garde 0.23 的 `length` 預設以 byte 計算字串，JSON Schema 以字元計算，所以只有 `length(chars, ..)` 寫進文件，其他模式產生 warning。規則落在 `$ref` 的欄位上（utoipa 不能在引用上加限制）、或找不到欄位時也是 warning。
- **規則優先**：`#[schema]` 已經寫了不同的值時，文件用規則的值並產生 warning。utoipa 替無號整數加上的 `minimum: 0` 不算衝突。
- 限制的值在產生文件時計算，所以可以用常數（`max = MAX_TAGS`）；字串的 regex 可以用 garde 接受的 static。

## 理由

- 驗證規則是執行期真正檢查的東西，文件從那裡來就不會漂移。
- 規則在 hornero-validation（擁有 garde 的 crate）讀，在 hornero-openapi（擁有 utoipa 的 crate）套用，hornero-core 仍然不依賴兩者。
- derive 是選用的：只用 `Valid` 不需要 utoipa。

## 後果

- 讀的是 `#[garde]` 的語法，所以 macro 產生的、或用其他方式改名的欄位，要靠 warning 發現。serde 的 `rename`、`rename_all`、`skip`、`flatten` 已處理。
- 規則套在 component 上：同一個型別在不同路由用不同的驗證 context，文件只會有一份限制。
- 依 serde 的反序列化名稱對應欄位；只用 `#[schema(rename)]` 改名的欄位找不到。
