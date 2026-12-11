# ADR-0011：`Created<T>` 回應 201 與 `Location`

- 狀態：已採納
- 日期：2026-12-09

## 背景

ledger 的 7 個建立資源的 handler 都回傳 `(StatusCode::CREATED, [(LOCATION, location)], Json(body))`，其中 5 個再寫一次 `#[api_response(201)]`，因為 macro 看不出 tuple 裡的狀態碼。`Location` 由 `crate::location(&format!("groups/{group_id}/categories"), id)` 這樣的 helper 拼出來：路徑和路由各寫一份，prefix 是 helper 裡的常數，和 `global_prefix` 也是各寫一份。文件不知道有這個 header，ledger 另外寫了 `document_location` 用 `OpenApiConfig::modify` 補上。

## 決策

- **`Created<T>`** 是 hornero-core 的回應型別：201、JSON body、`Location` header。
  - `Created::child(id, body)`：request 的路徑加上 `/{id}`，`id` 以一個路徑片段做 percent-encoding。這是最常見的「在集合底下建立一筆」。
  - `Created::at(path, body)`：global prefix 底下的 `path`。給新資源不在 request 路徑底下的情況（`POST /auth/register` → `/auth/me`）。應用被 nest 在其他 router 底下時，兩者都加上那段路徑（`OriginalUri` 減去應用看到的路徑）。
  - `Created::new(location, body)`：照原樣。
- `child` 與 `at` 由路由算出位置：handler 回傳的 `Created` 在回應的 extensions 裡留下相對的位置，`RouteChain` 用 request 的路徑與 `Routes::prefix` 解析。沒有被解析（例如 mount 的 axum router 回傳了它）的回應沒有 `Location`，最外層以 `tracing::warn!` 記錄。
- **OpenAPI 從回傳型別推導**：名稱是 `Created` 的型別記成 201、body 是 `T`、帶有 `Location` header，不必寫 `#[api_response(201)]`。

## 理由

- 位置的計算依賴路由（request 路徑與 global prefix），只有 hornero 知道，所以由 hornero 做；handler 只說「在哪裡」。
- 一個具名的回應型別讓 macro 能以語法推導（ADR-0006），也讓 handler 的簽名說明它回 201。

## 後果

- 推導以型別名稱判斷，應用自己名稱是 `Created` 的型別也會被當成 hornero 的。
- 只回 201 加 JSON；其他 content type 或額外的 header 仍用 tuple 加上 `#[api_response]`。
- `T` 序列化失敗時回應是那個錯誤（500），和 `Json<T>` 相同。
