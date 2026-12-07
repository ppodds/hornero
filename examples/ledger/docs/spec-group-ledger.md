# 規格：多人記帳（帳號、群組、分帳、結算）

- 狀態：**實作中**（決定見 3.1）。本文件是 ledger 範例的追蹤文件，之後的發現與決定請接著更新這一份，不要另開。
- 基準：`main` @ `799255d`，`examples/ledger` 在工作目錄中尚未進版控。行號以此為準。
- 優先度：P0 = MVP 必須一起交付（少了任何一項功能就不成立）；P1 = 緊接著做；P2 = 之後或不做。
- 語言：本文件用繁體中文；API、程式碼識別字用英文。

## 0. 摘要

把單人記帳改成「登入的使用者 → 群組 → 群組內的收支、分帳、餘額、結算」。所有既有資源（分類、收支、報表）都改成群組範圍。分帳支援平均、指定金額、依比例三種方式，金額一律是整數分，進位規則固定且可預測。結算用「最少轉帳筆數」演算法：先抵銷金額相同的一正一負，剩下的非零餘額不超過 16 人時用 bitmask DP 求精確最小值，超過時退回貪婪法，並在回應中標示 `optimal: false`。結算流程是先預覽再確認，用群組的 `revision` 做樂觀鎖。

## 1. 動機

目前 ledger 沒有使用者概念，所有資料是全域的（`category/service.rs:21-27`、`transaction/service.rs:132-168` 的查詢都沒有任何擁有者條件）。使用者要的是多人共用帳本：一起出遊、合租時，每個人記下誰付了錢、該怎麼分，最後算出誰該給誰多少，而且轉帳次數越少越好。結算是核心：數字錯一分錢、或者結算後帳目被悄悄改掉，使用者就不會再信任這個工具。

## 2. 範圍

**包含（P0）**

- 帳號註冊、登入、登出；密碼雜湊；HttpOnly cookie session。
- 群組建立、改名、刪除；用邀請連結／邀請碼加入成員；成員退出、被移除；owner / member 兩種角色。
- 群組範圍的分類（每個群組建立時放入預設分類）、收支、報表。
- 每筆收支指定付款人（單一）與分帳方式：平均、指定金額、依比例（權重）。
- 每位成員的淨餘額；最少轉帳筆數的結算方案預覽；確認結算並產生結算紀錄；結算歷史；復原結算。
- 前端：登入／註冊、群組列表與切換、成員管理、表單中的分帳編輯器、餘額、結算預覽與確認、結算歷史。
- 各層測試與 README 更新。

**明確不包含**

- Email（驗證信、忘記密碼、邀請信）、OAuth / 第三方登入、兩步驟驗證。
- 多幣別、匯率；真正的付款或金流串接。
- 多位付款人的單筆紀錄（P2；可用兩筆紀錄代替）。
- 百分比分帳的獨立模式（「依比例」的權重可以表達 30/70；P2 才考慮）。
- 手動記錄單筆還款／部分結算（P1）、每筆轉帳的「已付款」狀態（P1，見決策 D4）。
- 邀請需要被邀請者以外的人審核、指定對象的邀請（P2）、轉移 owner（P1）。
- 登入速率限制、session 管理頁（列出／撤銷裝置）、刪除帳號、修改密碼（P2）。
- 舊 `ledger.db` 的資料遷移（見決策 D6）。

## 3. 需要使用者決定的事項

每一項都附上建議的預設值；沒有回覆時就照預設實作。

| # | 決策 | 建議預設 | 取捨 |
|---|---|---|---|
| D1 | 原本的「個人記帳」怎麼處理？ | 註冊時自動建立一個只有自己的群組「我的帳本」，之後一切都是群組範圍，不做特例 | 只有一條程式路徑，原本的總覽、收支頁面原封不動地變成「某個群組的」頁面。代價是群組列表永遠至少有一個，且「個人帳本」其實可以邀請別人。另一個選項是不自動建立，第一次登入引導建立群組 |
| D2 | 怎麼「把別人拉進群組」？ | 任何成員輸入對方的使用者名稱，直接加入，不需要對方同意 | 最簡單，沒有 email 也能運作。代價：可能被拉進不想加入的群組（可以自己退出），並且可以藉此確認某個使用者名稱存在（註冊時的 409 本來就會透露）。替代方案：邀請碼／連結，或邀請後由對方接受，需多一張表與待處理邀請 UI |
| D3 | 已結算的收支還能修改或刪除嗎？ | **不能**。結算時把當下所有未結算的紀錄標記為該次結算的一部分並鎖定；要修改就先「復原最近一次結算」 | 數字一旦結清就不會被悄悄改動，最能建立信任，還能在列表上顯示「已結算」。代價是發現舊錯誤時要先復原結算。替代方案（Splitwise 式）：隨時可改，餘額重新出現，下次結算再處理；比較彈性但容易出現「我明明結清了，怎麼又欠錢」 |
| D4 | 「確認結算」代表什麼？ | 照字面需求：確認後立即新增結算紀錄（a 給 b 多少錢），餘額歸零；實際付款在 app 外進行 | 簡單、與需求一致。替代方案：產生「待付款」的轉帳，由收款人逐筆按「已收到」，才算結清；比較貼近真實但流程與狀態變多（P1） |
| D5 | 誰可以修改或刪除一筆收支？ | 建立者與群組 owner；其他成員 403 | 避免別人改掉你記的帳。替代方案：所有成員都能改（較自由，但任何人都能改變你欠的錢） |
| D6 | 既有的 `ledger.db` 可以直接丟掉嗎？ | 可以。根目錄 `.gitignore` 已忽略 `*.db`；新版啟動時偵測到舊 schema 就啟動失敗，並提示刪除檔案 | 舊資料沒有使用者，無法歸屬到任何人，遷移意義不大。若需要保留，得另寫遷移：建立一個預設帳號與群組承接舊資料 |

### 3.1 決定（2026-12-06）

| # | 決定 | 對規格的影響 |
|---|---|---|
| D1 | 照建議：註冊時自動建立「我的帳本」 | 照 4.1 |
| D2 | **邀請連結／邀請碼** | 取代「用使用者名稱直接加入」，見 4.3 的「邀請」；新增 `group_invites` 表 |
| D3 | **隨時可改**（Splitwise 式） | 結算不鎖定紀錄；`transactions` 沒有 `settlement_id`；結算只是一組轉帳，任何一次都可以復原（4.8） |
| D4 | 照建議：確認後立即新增結算紀錄 | 照 4.8 |
| D5 | 照建議：建立者與 owner | 照 4.5 |
| D6 | 照建議：捨棄舊 `ledger.db` | 照 4.2 |

本文件其餘部分已依上表修改。

以下是我直接決定、不需要使用者選擇的技術取捨，理由在後文：使用 HttpOnly cookie session 而不是 bearer token（4.1）；分類改為每個群組各自一份（4.4）；非成員一律回 404（5.2）。

## 4. 行為

### 4.1 帳號與登入（P0）

- **註冊** `POST /api/auth/register`，body `{ username, display_name, password }`：
  - `username`：先 trim、轉小寫，符合 `^[a-z0-9_]{3,32}$`；不分大小寫唯一（以 unique index 保證，不先查再寫），重複時回 409。
  - `display_name`：trim 後 1–50 個字元，不可全為空白（沿用 `common::not_blank`，`common.rs:6-11`）。
  - `password`：8–128 個字元，不 trim、沒有組成規則；上限是為了限制雜湊成本。
  - 成功時回 201，`Location: /api/auth/me`，body 是 `User`，並同時登入（`Set-Cookie`）。D1 採預設時，在同一個 DB transaction 內建立「我的帳本」群組。
- **登入** `POST /api/auth/login`，body `{ username, password }`：成功回 200 與 `User`，並發一個**新的** session（每次登入都換新的 session id，避免 session fixation），同時刪除所有已過期的 session。帳號不存在或密碼錯誤一律回 401，訊息相同（`invalid username or password`），不透露是哪一個錯。
- **登出** `POST /api/auth/logout`：公開且冪等。有有效 session 就刪除；不論如何都回 204。request 帶著 session cookie 時，回應送出 `Max-Age=0` 的 cookie 清除它。
- **目前使用者** `GET /api/auth/me`：200 回 `User`，沒有或無效的 session 回 401。SPA 啟動時用它判斷是否已登入。
- **密碼儲存**：Argon2id（`argon2` crate，PHC 字串）。雜湊與驗證是 CPU 密集的工作，放進 `tokio::task::spawn_blocking`。參數由設定決定（見 7.3），讓測試與 e2e 可以用便宜的參數。
- **Session**（2026-12-06 修改：原本是自己寫的 `sessions` 表與 cookie 處理，改用 axum 生態系的套件，因為 hornero 的設計就是直接使用 axum 生態系）：
  - 用 `tower-sessions`，資料由 `tower-sessions-sqlx-store` 的 `SqliteStore` 存在同一個資料庫的 `tower_sessions` 表，和 SeaORM 共用連線池。表由 store 在啟動時建立，不在 SeaORM 的 schema 裡。
  - session id 是 tower-sessions 產生的 128 bits 亂數。store 直接用它當 key，所以資料庫外洩時，未過期的 session 可以直接使用。這是採用官方 store 的取捨；原本的設計只存 SHA-256。
  - cookie：`ledger_session=<id>; HttpOnly; SameSite=Lax; Path=/api; Max-Age=<剩餘秒數>`，`Secure` 依設定（預設 false，因為範例在 `http://localhost` 執行）。
  - 有效期是固定的 30 天（可設定），不做滑動延長：登入時設定 `Expiry::AtDateTime`，之後不再修改 session，所以 store 不會延長它。過期的 session 不會被載入，視為不存在（401）。
  - 掛載方式：store 需要 DI 建立的連線池，所以 `Sessions` 是一個 provider，以 `AppMiddleware<Sessions>` 註冊成全域 middleware，在裡面把 `SessionManagerLayer` 包在 axum 的 `Next` 外面。handler 與 `SessionGuard` 都用 tower-sessions 的 `Session` extractor。
- **為什麼用 cookie，不用 bearer**：前端經 Nuxt `/api/**` proxy 與 API 同源（`nuxt.config.ts:31-34`），cookie 不需要 CORS；HttpOnly 讓 XSS 拿不到 token；`examples/todo` 已經示範 bearer（`examples/todo/src/auth/mod.rs:71-98`），ledger 改示範 cookie 與 `SecurityScheme::api_key_cookie`，對框架展示的覆蓋面更好。CSRF：所有寫入都是 JSON body（跨站請求需要 CORS preflight，API 不回 CORS header）或 DELETE（同樣需要 preflight），再加上 `SameSite=Lax`，對範例來說足夠；在 README 說明這個前提。
- Swagger UI 的「Authorize」無法替瀏覽器設定 cookie（瀏覽器限制）。文件說明改為：在 Swagger UI 先執行 `POST /api/auth/login`，瀏覽器會保存 cookie，之後的「Try it out」就會帶上。

### 4.2 既有資料與 `ledger.db`（P0）

> 2026-12-06 修改：下面的 `PRAGMA user_version` 做法已改用 sea-orm-migration（`apps/backend/src/migration/`），理由和 session 改用 tower-sessions 相同：直接使用生態系的套件，不自己維護。啟動時先檢查：資料庫有 `categories` 或 `transactions` 表、卻沒有 `seaql_migrations` 時拒絕啟動，訊息同下；接著執行 `Migrator::up`。

- 目前每個模組用 lifecycle hook 執行 `CREATE TABLE IF NOT EXISTS`（`category/schema.rs:32-45`、`transaction/schema.rs:15-29`），不會修改已存在的表。舊的 `ledger.db` 缺少新欄位，新程式碰到它只會在 request 時出現 500，這是最傷信任的失敗方式。
- 新增一個 `SchemaVersion` provider，所有模組的 schema provider 都依賴它，所以它的 `on_module_init` 會最先執行（hook 依依賴順序執行，`docs/guide/07-lifecycle.md:9`）：
  - 讀 `PRAGMA user_version`。資料庫裡已有 `categories` 或 `transactions` 表、但版本不是目前的 `SCHEMA_VERSION`（例如 2）時，回傳錯誤，啟動失敗（lifecycle hook 錯誤會中止啟動，`07-lifecycle.md:102-105`）。訊息要說清楚：`ledger.db was created by an older version of the example; delete it and start again`。
  - 在 `on_application_bootstrap`（所有 `on_module_init` 之後）設定 `PRAGMA user_version = SCHEMA_VERSION`。
- 啟動時不再放入全域預設分類（`category/schema.rs:46-60` 移除），改在建立群組時放入（4.4）。

### 4.3 群組與成員（P0）

- **建立** `POST /api/groups { name }`：name trim 後 1–50 字元、不可全空白、不必唯一。建立者成為 owner。同一個 transaction 內放入預設分類。201 + `Location`。
- **列表** `GET /api/groups`：只列出自己所在的群組，每筆附 `my_role`、`member_count`、`my_balance`（自己在該群組的淨餘額，正數是應收）。依 id 排序。
- **詳情** `GET /api/groups/{group_id}`：名稱、建立時間、`my_role`、目前成員。
- **改名** `PATCH /api/groups/{group_id}`：只有 owner，其他成員 403。
- **刪除** `DELETE /api/groups/{group_id}`：只有 owner；任何成員的餘額不為 0 時回 409（`settle up first`）。連同分類、收支、分帳、結算一起刪除（FK cascade，見 6；需要整合測試驗證 SQLite 在 cascade 時對 `transactions.category_id` 的 `NO ACTION` 檢查不會擋下，否則改成在 transaction 內依序刪除）。
- **邀請**（D2）：任何成員都可以產生邀請；拿到連結或代碼的人登入後接受，就成為 member。
  - **產生** `POST /api/groups/{group_id}/invites { expires_in_days? }`：1–30 天，預設 7。代碼是 16 bytes CSPRNG 亂數的 base64url（22 字元），資料庫只存 SHA-256，所以**代碼只在這個回應出現一次**。201，`Location: /api/groups/{group_id}/invites/{id}`，body `CreatedInvite { id, code, created_by, created_at, expires_at }`。前端組成連結 `/invite/{code}`。
  - **列表** `GET /api/groups/{group_id}/invites`：尚未過期的邀請（不含代碼），新到舊。
  - **撤銷** `DELETE /api/groups/{group_id}/invites/{id}`：建立者或 owner，其他成員 403；204。撤銷就是刪除。
  - **預覽** `GET /api/invites/{code}`：任何已登入的使用者；回 `InvitePreview { group: { id, name, member_count }, invited_by: UserRef, expires_at, already_member }`。
  - **接受** `POST /api/invites/{code}/accept`：201，`Location: /api/groups/{group_id}/members/{user_id}`，body 是 `Member`。已經是成員：409。群組已滿（`MAX_MEMBERS = 50`）：409。
  - 代碼不存在、已撤銷或已過期，一律 404（`this invite is invalid or has expired`），不區分是哪一種。
  - 一個邀請在期限內可以被多人使用（貼在群組聊天室的情境）；過期的邀請在列表中過濾掉，不另外清除。
- **退出／移除** `DELETE /api/groups/{group_id}/members/{user_id}`：
  - 自己（`user_id` 是自己）：退出。別人：只有 owner 可以，其他成員 403。
  - 被移除或退出的人餘額不為 0：409（`this member still owes or is owed money; settle up first`）。
  - owner 不能退出（409，提示刪除群組；轉移 owner 是 P1）。
  - 被移除的人立刻失去群組存取權（之後對該群組的任何請求都是 404）。他經手的歷史紀錄保留，以 `UserRef` 顯示名字，前端標示「已退出」。
- **不變式**：非成員的餘額永遠是 0。以下規則共同保證這件事：退出要求餘額為 0；付款人或分帳對象中有非成員的紀錄不能修改或刪除（4.5）；轉帳涉及非成員的結算不能復原（4.8）。曾退出的人可以用新的邀請再加入。

### 4.4 分類（P0）

- 分類改為每個群組一份：`categories` 加上 `group_id`，唯一鍵從 `(kind, name)`（`entity/category.rs:14-19`）改為 `(group_id, kind, name)`。
- 理由：如果分類仍是全域共用，任何使用者新增、改名、刪除分類都會影響所有人，也會讓別的群組看到你的分類名稱，等於資料外洩。
- 群組建立時放入目前 `category/schema.rs:9-22` 的 12 個預設分類。
- 任何成員都可以新增、修改、刪除群組的分類；其餘規則不變（同群組、同類型不能同名 → 409；仍有紀錄時不能刪除 → 409）。
- 收支引用其他群組的分類 id 時，回 422（`category_id` 視為不存在），不透露那個分類屬於別的群組。

### 4.5 收支紀錄（P0）

- 路徑改為 `/api/groups/{group_id}/transactions[/{id}]`，篩選、排序、分頁不變（`transaction/dto.rs:79-115`）。群組的所有成員都能看到所有紀錄。
- **新增欄位**（`CreateTransaction`）：
  - `payer_id`：選填，預設是呼叫者。支出時是付錢的人，收入時是收到錢的人。必須是目前成員，否則 422（`payer_id`）。
  - `split`：選填，預設是所有目前成員平均分攤。格式見 4.6。
- **收入在分帳中的意義**：收入是支出的鏡像，例如共同的退款、押金退回、團體獎金：收款人手上拿著屬於大家的錢。設 `sign = +1`（支出）或 `-1`（收入）：付款人／收款人的餘額 `+= sign × amount`，每個分帳對象的餘額 `-= sign × share`。
- **權限**（D5 預設）：建立者或 owner 可以修改、刪除；其他成員 403。
- **修改（PATCH）**：
  - 只改 `amount` 而沒有送 `split` 時：平均與依比例用原本的對象與權重重新計算；指定金額無法自動調整，回 422（`split`：`resend the split when the amount of an exact split changes`）。
  - 送出 `split` 時整個取代原本的分帳。
  - 紀錄的付款人或任何分帳對象已經不是成員：409（`a member involved has left the group`）。
  - D3：結算過的紀錄照樣可以修改或刪除；餘額會重新出現，留待下一次結算。
  - 每次成功寫入都在同一個 DB transaction 中遞增群組的 `revision`（4.8）。
- **回應**改為 DTO（不再直接回傳 entity model），加上 `payer`、`created_by`（`UserRef`）、`split_method`、`shares: [{ user: UserRef, value, amount }]`。注意：目前 entity 用 `#[schema(as = Transaction)]`（`entity/transaction.rs:11`），新的 DTO 也叫 `Transaction` 時要移除 entity 上的 `as`，否則 OpenAPI 會警告兩個不同的 schema 同名。
- 沒有「已結算」的紀錄狀態：結算是一組轉帳，與個別紀錄無關。餘額永遠是「所有紀錄 + 所有轉帳」的加總。

### 4.6 分帳方式與進位（P0）

請求格式（扁平結構，對 garde 驗證、utoipa 與 openapi-typescript 最單純）：

```json
{ "method": "equal",  "participants": [{ "user_id": 1 }, { "user_id": 2 }] }
{ "method": "exact",  "participants": [{ "user_id": 1, "value": 700 }, { "user_id": 2, "value": 500 }] }
{ "method": "shares", "participants": [{ "user_id": 1, "value": 2 }, { "user_id": 2, "value": 1 }] }
```

| 方式 | `value` | 規則 |
|---|---|---|
| `equal` | 不可出現 | 等同所有權重為 1 的 `shares` |
| `exact` | 分，0 到 `amount` | 加總必須**剛好**等於 `amount`，否則 422（`split`） |
| `shares` | 整數權重 1–1000 | 依權重分配，進位見下 |

- 共同驗證：`participants` 1 到 `MAX_MEMBERS` 人；`user_id` 不可重複（422，`split.participants[i].user_id`）；每個人都必須是目前成員（在 service 檢查，回 422，路徑格式與 garde 相同）。
- **進位（最大餘數法）**，所有計算都在整數上進行：
  1. 依 `user_id` 由小到大排序對象。
  2. `W = Σ 權重`；每人先得 `floor(amount × w / W)`（中間值用 `i128`，避免 `100_000_000_000 × 1000` 等級的乘積溢位）。
  3. 剩下的 `amount − Σ` 分（必定少於人數）一人一分，依「`amount × w mod W` 由大到小，相同時 `user_id` 由小到大」分配。
  4. 結果一定加總等於 `amount`，可能出現 0（例如 1 分錢平均分給 3 人是 `[1, 0, 0]`），這是允許的。
- 儲存時同時存輸入的 `value` 與算出的 `amount`：編輯表單可以原樣還原，餘額只是 `SUM`，日後改進位規則也不會改變歷史。
- 參考向量（同時給 Rust 與前端的單元測試使用，見 9.1）：
  - `equal` 1000 分給使用者 3、1、2 → 1：334、2：333、3：333
  - `equal` 1 分給 1、2、3 → `[1, 0, 0]`
  - `shares` 1000，權重 {1:1, 2:2} → `[333, 667]`
  - `shares` 10，權重 {1:3, 2:3, 3:1} → `[4, 4, 2]`（餘數 2/7、2/7、3/7，那 1 分給使用者 3）
  - `exact` 1200 = 700 + 500 通過；`amount` 1201 時 422

### 4.7 餘額（P0）

- 每位使用者在群組中的淨餘額（分）：

  `balance(u) = Σ_{u 付款／收款的紀錄} sign × amount − Σ_{u 的分帳} sign × share + Σ_{u 付出的轉帳} amount − Σ_{u 收到的轉帳} amount`

  正數代表別人欠你（應收），負數代表你欠別人（應付）。所有人加總**恆為 0**（分帳加總等於金額，每筆轉帳一進一出）。
- `GET /api/groups/{group_id}/balances` 回傳 `{ revision, members: [{ user, paid, owed, transfers, balance, is_member }] }`：列出所有目前成員，以及（理論上不會出現的）餘額不為 0 的非成員；依 `balance` 由大到小、`user_id` 由小到大排序。
- 實作：三個 `GROUP BY` 查詢（付款、分帳、轉帳），在 Rust 裡用純函式合併，純函式有單元測試，並在 debug build 中 `debug_assert!` 加總為 0。

### 4.8 結算（P0）

**演算法：最少轉帳筆數。**一般情形下求精確最小值是 NP-hard。非零餘額有 n 人時，最少筆數 = n − k，k 是「把這 n 人分成加總為 0 的不相交子集」最多能分成幾組：每組 m 人至少需要 m − 1 筆轉帳，而且一定做得到。

```text
plan(balances) -> Plan { transfers, optimal }
1. 去掉餘額為 0 的人，依 user_id 排序。
2. 抵銷相反數對：同樣金額的一個債權人與一個債務人直接配成一筆轉帳（多個候選時都取 user_id 最小的）。
   這一步不會破壞最佳性：若 a = −b，必有一個最佳分組把 {a, b} 單獨成組。
3. 剩下 n' 人：
   - n' ≤ EXACT_LIMIT (16)：bitmask DP 求最多的零和分組，optimal = true
       sum[m] = sum[m & (m−1)] + b[lowest bit of m]
       dp[m]  = max_{i∈m} dp[m ^ (1<<i)] + (sum[m] == 0 ? 1 : 0)
       還原：從 full 往下，每一步移除最小的 i，使 dp[m ^ (1<<i)] == dp[m] − (sum[m]==0)；
             移除後的 mask 加總為 0（含空集合）時，把這段期間移除的人結成一組。
       複雜度 O(2^n' · n')；n' = 16 時約 100 萬步，sum 陣列 512 KB。
   - n' > EXACT_LIMIT：整群當作一組，optimal = false（不保證最少，但仍保證 ≤ n' − 1 筆）。
4. 每一組內用貪婪法：最大的債務人付給最大的債權人 min(兩者)，相同時 user_id 小的優先。
   最佳分組中的每一組都無法再拆成更小的零和子集，所以剛好產生 m − 1 筆。
5. 輸出依 amount 由大到小、from 的 user_id、to 的 user_id 排序。同樣的餘額永遠得到同樣的方案。
```

- 位置：`settlement/plan.rs` 的純函式，不碰資料庫，只依賴 `(user_id, balance)`。
- 群組上限 50 人，所以 n' > 16 只在大群組出現；`optimal` 讓 UI 可以誠實地寫「近似最少筆數」。
- 參考向量：
  - `{1:+700, 2:+600, 3:−500, 4:−400, 5:−300, 6:−100}` → 4 筆：3→2 500、4→1 400、5→1 300、6→2 100。單純的貪婪法會產生 5 筆（零和分組是 {1,4,5} 與 {2,3,6}，而且沒有相反數對，所以只有 DP 找得到）。
  - `{1:+600, 2:+500, 3:−500, 4:−400, 5:−200}` → 3 筆（3→2 是相反數對）；單純貪婪法是 4 筆。

**流程。**

1. **預覽** `GET /api/groups/{group_id}/settlement-plan` → `{ revision, optimal, transfers: [{ from: UserRef, to: UserRef, amount }] }`。沒有欠款時 `transfers` 是空陣列。
2. **確認** `POST /api/groups/{group_id}/settlements { revision }`：
   - 伺服器在 DB transaction 內**重新計算**方案；client 不送轉帳內容，伺服器是唯一的真相來源。
   - transaction 的**第一個**語句是 `UPDATE groups SET revision = revision + 1 WHERE id = ? AND revision = ?`。影響 0 列時回 409（`the balances changed since the plan was made; review the new plan`）。先寫入可以一開始就取得 SQLite 的寫入鎖，避免 deferred transaction 先讀後寫時的 `SQLITE_BUSY`。
   - 重新計算後沒有任何欠款：409（`nothing to settle`）。
   - 新增一筆 `settlements`，以及每筆轉帳一列 `settlement_transfers`。
   - 201，`Location: /api/groups/{group_id}/settlements/{id}`，body 是 `Settlement { id, created_by, created_at, transfers }`。之後所有餘額都是 0。
   - 兩個人同時按確認：後到的拿到 409，重新整理後看到「沒有需要結算的款項」。
3. **歷史** `GET /api/groups/{group_id}/settlements`（新到舊）、`GET .../settlements/{id}`。
4. **復原** `DELETE /api/groups/{group_id}/settlements/{id}`：任何一次都可以（D3 沒有鎖定，復原只是拿掉那些轉帳）；只有建立者或 owner（否則 403）；任何一筆轉帳涉及已退出的成員時 409。刪除後欠款恢復，`revision` 遞增。

**`revision`**：群組上的整數。任何會影響餘額的寫入（收支的新增、修改、刪除，結算的新增、復原）都在同一個 transaction 裡、作為第一個語句遞增它。成員變動不影響餘額（離開時餘額必為 0），不需要遞增。

**部分結算／手動記錄一筆還款**：P1。設計方向：`POST /api/groups/{group_id}/repayments { from, to, amount }` 寫入同一張轉帳表（`kind = manual`），不鎖定任何紀錄。

### 4.9 報表與總覽（P0 / P1）

- P0：報表搬到 `/api/groups/{group_id}/reports/{summary,by-category,monthly}`，語意不變，只加上 `group_id` 條件（`report/service.rs:184-193` 的 `between` 加一個參數）。數字是**群組的總額**（這趟旅行總共花了多少）。結算轉帳存在獨立的表，不是收入或支出，自然不會進入報表。
- P0：群組總覽頁加上「我的餘額」卡片（應收／應付，連到結算頁）；群組列表顯示每個群組的 `my_balance`。
- P1：`?perspective=mine` 改用「我的分帳」加總，也就是我實際負擔的花費；以及跨群組的個人總覽。

## 5. API

### 5.1 端點

所有路徑都在 `/api` 之下。除了標示「公開」的之外，都需要登入。

| Method | 路徑 | 作用 | 成功 | 錯誤 |
|---|---|---|---|---|
| POST | `/auth/register` | 註冊並登入（公開） | 201 + `Location` + `Set-Cookie` | 409 名稱已被使用、422 |
| POST | `/auth/login` | 登入（公開） | 200 + `Set-Cookie` | 401、422 |
| POST | `/auth/logout` | 登出（公開、冪等） | 204 + 清除 cookie | — |
| GET | `/auth/me` | 目前使用者 | 200 | 401 |
| GET | `/groups` | 我的群組（附 `my_balance`） | 200 | 401 |
| POST | `/groups` | 建立群組 | 201 + `Location` | 422 |
| GET | `/groups/{group_id}` | 群組與成員 | 200 | 404 |
| PATCH | `/groups/{group_id}` | 改名（owner） | 200 | 403、404、422 |
| DELETE | `/groups/{group_id}` | 刪除（owner） | 204 | 403、404、409 尚有欠款 |
| GET | `/groups/{group_id}/members` | 成員 | 200 | 404 |
| GET | `/groups/{group_id}/invites` | 未過期的邀請 | 200 | 404 |
| POST | `/groups/{group_id}/invites` | 產生邀請（代碼只出現這一次） | 201 + `Location` | 404、422 |
| DELETE | `/groups/{group_id}/invites/{id}` | 撤銷邀請（建立者或 owner） | 204 | 403、404 |
| GET | `/invites/{code}` | 預覽邀請 | 200 | 404 無效或已過期 |
| POST | `/invites/{code}/accept` | 接受邀請，加入群組 | 201 + `Location` | 404 無效或已過期、409 已是成員／已滿 |
| DELETE | `/groups/{group_id}/members/{user_id}` | 退出（自己）或移除（owner） | 204 | 403、404、409 尚有欠款／owner 不能退出 |
| GET/POST | `/groups/{group_id}/categories` | 同目前的 `/categories` | 200 / 201 | 404、409、422 |
| GET/PATCH/DELETE | `/groups/{group_id}/categories/{id}` | 同目前 | 200 / 204 | 404、409、422 |
| GET/POST | `/groups/{group_id}/transactions` | 同目前，加上付款人與分帳 | 200 / 201 | 404、422 |
| GET/PATCH/DELETE | `/groups/{group_id}/transactions/{id}` | 同目前 | 200 / 204 | 403、404、409 有人已退出、422 |
| GET | `/groups/{group_id}/reports/{summary,by-category,monthly}` | 同目前 | 200 | 400、404、422 |
| GET | `/groups/{group_id}/balances` | 每人的淨餘額 | 200 | 404 |
| GET | `/groups/{group_id}/settlement-plan` | 最少轉帳方案 | 200 | 404 |
| POST | `/groups/{group_id}/settlements` | 確認結算 `{ revision }` | 201 + `Location` | 404、409 帳目已變動／沒有欠款、422 |
| GET | `/groups/{group_id}/settlements` | 結算歷史 | 200 | 404 |
| GET | `/groups/{group_id}/settlements/{id}` | 一次結算 | 200 | 404 |
| DELETE | `/groups/{group_id}/settlements/{id}` | 復原一次結算 | 204 | 403、404、409 涉及已退出成員 |

### 5.2 狀態碼政策

- **401**：沒有 cookie、token 不存在或已過期，所有非公開路由都一樣。
- **404**：群組不存在**或**呼叫者不是成員，兩種情況的回應完全相同（`group {id} not found`），不透露群組是否存在。資源存在但屬於別的群組，也是 404。
- **403**：呼叫者是成員，但沒有權限做這件事（owner 限定的操作、修改別人建立的紀錄、復原別人的結算）。成員本來就知道群組存在，所以 403 不會洩漏資訊。
- **409**：與目前狀態衝突（上表列出的各種情況）。
- **422**：驗證失敗，包含 body 引用了不存在或不屬於本群組的東西（`category_id`、非成員的 `payer_id` 或分帳對象），格式與既有的欄位錯誤相同。

### 5.3 OpenAPI

- 安全機制：`SessionGuard` 實作 `ApiSecurity`，scheme 名稱 `session`，`SecurityScheme::api_key_cookie("ledger_session")`（`hornero-openapi/src/security.rs:83-88`）；`required(route)` 在路由有 `#[meta(Public)]` 時回 false（`security.rs:32-35` 的文件就是這個用法）。公開的三個 auth 路由在文件中不會出現鎖頭。
- 401 的文件：`SessionGuard` 以 `?` 拋出 domain error `AuthError::Unauthenticated`，由全域的 `AppFilter<AuthErrorFilter>` 轉成 401；這個 filter 實作 `ApiErrors`，`responses(route)` 只對非公開路由列出 401。全域 filter 也算在路由的 filter 裡（`hornero-core/src/web/routes.rs:107-112`、`hornero-openapi/src/document.rs:569-588`），所以每個受保護的路由都會自動記錄 401。不需要另外用 `OpenApiConfig::modify`。
- 404／403 的文件：`AccessErrorFilter` 以 `AppFilter` 註冊，`ApiErrors::responses(route)` 對路徑含 `{group_id}` 的路由列出 404，對有 `#[meta(OwnerOnly)]` 的路由列出 403。注意：同一個狀態碼只保留第一個 filter 的說明，而 controller 的 filter 排在全域之前，所以 `TransactionErrorFilter` 的 404 說明要寫成涵蓋兩種情況（`No such transaction in this group, or no such group`）。
- 新增 tag：`Auth`、`Groups`、`Members`、`Settlements`（餘額、方案、結算）；`openapi.rs` 的 `DESCRIPTION` 補上登入方式與 Swagger UI 的使用說明。
- `document_location`（`openapi.rs:37-51`）會替每個 POST 的 201 補上 `Location`，所以每個回 201 的端點都必須真的送出 `Location`（register 送 `/api/auth/me`）。

## 6. 資料模型（SQLite）

| 表 | 欄位 | 約束 |
|---|---|---|
| `users` | `id`, `username`, `display_name`, `password_hash`, `created_at` | `username` unique（已轉小寫） |
| `tower_sessions` | `id`, `data`, `expiry_date` | 由 `tower-sessions-sqlx-store` 建立與管理，不是 SeaORM entity |
| `groups` | `id`, `name`, `revision`（預設 0）, `created_at`, `updated_at` | |
| `group_members` | `group_id`, `user_id`, `role`（`owner`/`member`）, `joined_at` | PK (`group_id`, `user_id`)；`group_id` FK cascade |
| `categories` | 既有欄位 + `group_id` | unique (`group_id`, `kind`, `name`)；`group_id` FK cascade |
| `transactions` | 既有欄位 + `group_id`, `payer_id`, `created_by`, `split_method` | `group_id` FK cascade、index (`group_id`, `date`)；`category_id` 維持 `NO ACTION`（`entity/transaction.rs:33-44` 的理由不變） |
| `transaction_shares` | `transaction_id`, `user_id`, `value`（可為 null）, `amount` | PK (`transaction_id`, `user_id`)；`transaction_id` FK cascade |
| `settlements` | `id`, `group_id`, `created_by`, `created_at` | `group_id` FK cascade |
| `group_invites` | `id`, `group_id`, `code_hash`, `created_by`, `created_at`, `expires_at` | `code_hash` unique；`group_id` FK cascade |
| `settlement_transfers` | `id`, `settlement_id`, `from_user_id`, `to_user_id`, `amount`（> 0） | `settlement_id` FK cascade |

- `users` 的 entity **不可以** derive `ToSchema` 後直接回傳：既有慣例是把 entity model 當成回應 schema（`entity/mod.rs:5-6`），但 users 的 model 含有 `password_hash`。回應一律使用 `User` / `UserRef` DTO。
- 分帳加總等於金額，這個條件無法用 SQLite 約束表達，由 service 保證，並用單元測試與整合測試驗證。

## 7. 後端整合點（已讀過的程式碼）

### 7.1 模組圖（無循環）

hornero 不支援循環 import（`docs/guide/03-modules.md:387`、`15-from-nestjs.md:23`），所以把共用的部分放在下層：

```text
AuthModule        users、Sessions + AppMiddleware<Sessions>（tower-sessions）、PasswordHasher、UserService(export)、
                  AuthController(/auth)、SessionGuard + AppGuard<SessionGuard>（全域）、
                  AppFilter<AuthErrorFilter>、CurrentUser（proof extractor）、Public（metadata）
AccessModule      GroupGuard(export)、Membership（proof extractor）、OwnerOnly（metadata）、
                  AppFilter<AccessErrorFilter>；只讀 group_members
LedgerCoreModule  BalanceService（餘額計算、revision 遞增；只依賴 Db）
CategoryModule    imports [AccessModule]；CategoryService 加上 seed_defaults(conn, group_id)
GroupModule       imports [AuthModule, AccessModule, CategoryModule, LedgerCoreModule]；
                  GroupController(/groups)、MemberController(/groups/{group_id}/members)
TransactionModule imports [AccessModule, CategoryModule, LedgerCoreModule]
ReportModule      imports [AccessModule, CategoryModule]
SettlementModule  imports [AccessModule, LedgerCoreModule]；plan.rs（純函式）、
                  BalanceController、SettlementController
```

`GroupModule` 需要 `CategoryService` 放入預設分類，而 `CategoryModule` 的 controller 需要 `GroupGuard`；把 guard 放在獨立的 `AccessModule`，就能避免兩者互相 import。

### 7.2 使用的框架功能

| 需求 | 做法 | 依據 |
|---|---|---|
| 全站要求登入 | `AuthModule` 的 `providers` 放 `AppGuard<SessionGuard>`，公開路由加 `#[meta(Public)]` | `docs/guide/14-recipes.md:154-173`、`05-request-pipeline.md:192-253` |
| handler 取得使用者 | guard 把 `CurrentUser` 寫進 extensions，`CurrentUser` 實作 `FromRequestParts` 讀取 | `05-request-pipeline.md:56-82`、`examples/todo/src/auth/mod.rs:37-47` |
| 群組成員檢查 | `GroupGuard` 讀 path 的 `group_id`，查 `group_members`；非成員時拋出 `AccessError::GroupNotFound` → 404；有 `OwnerOnly` 但不是 owner → 403；把 `Membership { group_id, user_id, role }` 寫進 extensions | guard 在路由比對之後、在 axum handler 內執行（`hornero-core/src/web/chain.rs:36-66`），所以 `axum::extract::Path::<GroupPath>::from_request_parts(ctx.parts, &())` 拿得到 path 參數；guard 拋出的錯誤一樣經過 filter（`chain.rs:111-116`） |
| 巢狀 controller | `#[controller("/groups/{group_id}/transactions")]` + controller 層的 `#[guards(GroupGuard)]` | 路徑是字串串接（`04-controllers.md:182-188`）；`GroupController` 的 `/groups` 與 `/groups/{group_id}` 混在一起，所以改用 handler 層的 `#[guards(GroupGuard)]` |
| 錯誤對應 | 每個模組自己的 domain error 加 exception filter；共用的 401／404／403 用 `AppFilter` | 既有寫法 `transaction/error.rs:43-70` |
| 原子寫入 | `self.db.begin()`，revision 遞增是第一個語句 | `docs/guide/12-database.md:87-96, 148` |
| 建表與版本檢查 | 各模組的 schema provider 依賴 `SchemaVersion` | `07-lifecycle.md:9, 102-105` |
| 設定 | `ConfigModule` 加 `.section::<AuthConfig>("auth")`；測試用 `override_value` 換成便宜的雜湊參數 | `app.rs:23-37`、`tests/api.rs:24-32` |

### 7.3 設定

```toml
[auth]
session_days = 30
cookie_secure = false   # 正式環境用 HTTPS 時設成 true，或 LEDGER_AUTH__COOKIE_SECURE=true

[auth.password]         # Argon2id；e2e 用 LEDGER_AUTH__PASSWORD__MEMORY_KIB 等環境變數調低
memory_kib = 19456
iterations = 2
parallelism = 1
```

### 7.4 框架缺口與需要繞過的地方（只標出，不改框架）

1. **沒有內建 cookie / session**：`Cookie` header 的解析和 `Set-Cookie` 要自己寫（大約二十行，有單元測試），或加入 `cookie` crate。`axum-extra` 與 `cookie` 都不在 `Cargo.lock` 中。
2. **`HttpError::unauthorized` 固定加上 `WWW-Authenticate: Bearer`**（`hornero-core/src/error.rs:54-59`）：對 cookie 驗證來說語意不對。`AuthErrorFilter` 改用 `HttpError::new(StatusCode::UNAUTHORIZED, ..)`。
3. **由 guard 處理的 path 參數，handler 仍然要 extract**：handler 解出的 path 參數數量與路徑不同時，OpenAPI 會產生警告（`hornero-openapi/src/document.rs:217-226`），`every_route_is_fully_documented` 就會失敗。handler 要寫 `Path((group_id, id)): Path<(i32, i32)>`，或使用 `#[derive(IntoParams)] #[into_params(parameter_in = Path)]` 的 `GroupItemPath { group_id, id }`。
4. **guard 讀 path 參數**：目前 repo 裡沒有任何 guard 這樣做，也沒有任何 controller 前綴帶參數。依 `chain.rs` 的結構應該可行，但要先寫一個整合測試確認（巢狀路由 + guard 讀取 + 非整數 `group_id` 回 400）。
5. **沒有 migration**：見 4.2，原本用 `PRAGMA user_version` 在啟動時直接失敗，後來改用 sea-orm-migration。
6. **單一連線的測試資料庫**（`tests/api.rs:17-22`，`max_connections: 1`）：開著 `db.begin()` 時，任何透過 `self.db.conn()` 的查詢（例如目前的 `CategoryService::find`，`category/service.rs:34-36`）都會等不到連線而卡住。transaction 內的讀取必須傳入 `&txn`（`impl ConnectionTrait`），或在 `begin()` 之前做完。
7. **`TestClient` 沒有 cookie jar**（`hornero-testing/src/lib.rs:189-200`）：測試輔助函式從 `Set-Cookie` 取出 token，再用 `client.with_header("cookie", ..)` 建立每個使用者自己的 client。
8. **Nuxt proxy 是否原樣轉送 `Set-Cookie` 與 `Cookie`**：尚未驗證。e2e 的登入測試本身就會驗證這件事。

## 8. 前端

- **路由**：`/login`、`/register`（`layouts/auth.vue`，公開）；`/` 群組列表（卡片：名稱、人數、我的餘額，加上「建立群組」）；`/groups/[groupId]`（總覽，由目前的 `pages/index.vue` 搬過來）；`/groups/[groupId]/transactions`、`/categories`、`/members`、`/settle`。舊網址 `/transactions`、`/categories` 導回 `/`。
- **登入狀態**：`useAuth()`（`useState` 存目前使用者；`login`、`register`、`logout`、`refresh` 呼叫 `GET /api/auth/me`）。`middleware/auth.global.ts`：第一次導覽時載入使用者；401 就 `navigateTo('/login?redirect=<原網址>')`；已登入時進入 `/login` 會導回 `/`。登入成功後回到 `redirect`（只接受站內路徑，避免 open redirect）。
- **session 過期**：`useApi` 的 `unwrap`（`composables/useApi.ts:52-68`）遇到非 auth 路由的 401 時，清除使用者、顯示「登入已過期，請重新登入」，並導向登入頁。
- **群組外殼**：`layouts/default.vue` 的側欄加上群組切換器（記住最後使用的群組）、以目前群組組出的導覽連結（總覽、收支紀錄、分類管理、成員、結算），以及使用者選單（顯示名稱、登出）。不是成員或群組不存在時（API 回 404），顯示「找不到這個群組」並提供回到群組列表的連結。
- **快取 key**：`useCategories` 目前用全域 key `'categories'`（`composables/useCategories.ts:9`），要改成 `` `categories:${groupId}` ``，否則切換群組時會顯示上一個群組的分類。
- **收支表單的分帳編輯器**（`TransactionFormModal.vue` 新增 `SplitEditor.vue`）：
  - 付款人下拉選單（支出顯示「付款人」，收入顯示「收款人」），預設是自己。
  - 分帳方式用 `SegmentedControl`：平均分攤／指定金額／依比例。對象是成員的勾選清單，預設全選。
  - 指定金額：每人一個金額輸入框，即時顯示「還差 $X」或「超過 $X」，不平衡時不能送出。`parseAmount` 目前不接受 0（`utils/money.ts:23-28`），這裡需要允許 0 的版本。
  - 依比例：每人一個整數權重，即時預覽每人應付金額。
  - 即時預覽使用 `utils/split.ts`，與 Rust 是同一個演算法，用同一份測試向量確保一致（9.1）；伺服器算出的 `shares` 才是權威。
  - 只有一個成員的群組隱藏整個分帳區塊。
  - API 回 422 時，`split.*` 的錯誤顯示在對應的列旁邊；409（有人已退出）顯示 toast 並重新載入。
- **收支列表**：每列顯示付款人、「你的份額 $X」；修改按鈕依權限停用，並附上說明。
- **成員頁**：成員清單與角色；產生邀請連結（複製按鈕；代碼只在產生時顯示一次）、未過期邀請的列表與撤銷；移除（owner）、退出群組。409 顯示「這位成員還有未結清的款項，請先結算」。
- **結算頁**：
  - 餘額清單：除了顏色，也用文字「應收／應付」與正負號表示，沿用既有的藍／橘色票與 `formatMoney(cents, 'auto')`。
  - 方案清單「A → B $X」，標題寫「共 N 筆轉帳（最少筆數）」；`optimal` 為 false 時改寫「近似最少」。
  - 「確認結算」走 `ConfirmDialog`，送出方案的 `revision`。409「帳目已變動」時 toast「帳目在你查看後有變動，已更新結算方案」並重新取得方案。
  - 結算歷史，每次旁邊有「復原」按鈕（建立者與 owner）。
- **邀請頁** `/invite/[code]`：未登入時先導向登入（`redirect` 帶回這一頁，註冊頁也支援）；顯示群組名稱、邀請人、人數與「加入群組」；已是成員時改成「前往群組」；404 時顯示「邀請無效或已過期」。群組列表頁另有「輸入邀請碼」欄位，貼上代碼或整個連結都可以。

## 9. 驗收條件與測試

### 9.1 後端單元測試（`cargo test -p ledger --lib`）

- 分帳：4.6 的所有向量；結果加總永遠等於金額；輸入順序打亂後結果不變；最大金額配上 50 人 × 權重 1000 不會溢位；`exact` 加總不符、重複對象、空對象都被拒絕。
- 共用向量檔 `examples/ledger/split-cases.json`：Rust 以 `include_str!` 讀取，前端 Vitest 讀同一份檔案。
- 餘額合併：收入的正負號（4.5）、轉帳的正負號、加總為 0。向量：Alice 付 1200 的支出，與 Bob 平均分攤；Bob 收到 300 的收入，平均分攤 → Alice +750、Bob −750 → 方案是 Bob→Alice 750。
- 結算方案：4.8 的兩個向量；空輸入與全為 0 時是空方案；對 n ≤ 8 的隨機輸入（測試內用簡單的 LCG，不新增依賴）與暴力枚舉所有分組的結果比對最少筆數；每個方案套用後所有人歸零、每筆 `amount > 0`、`from ≠ to`、筆數 ≤ n − 1；同一組輸入打亂順序結果相同；n' > 16 時 `optimal == false` 且仍然歸零。
- cookie 解析與 `Set-Cookie` 的組成；使用者名稱正規化；`AuthError`／`AccessError` 對應的狀態碼。

### 9.2 API 整合測試（`tests/api.rs`）

- 輔助函式：`register(&app, "alice") -> TestClient`（解析 `Set-Cookie`，用 `with_header("cookie", ..)`）。
- **預設安全**：迭代 `ledger::hornero().routes()`，每個沒有 `Public` 的路由在沒有 cookie 時回 401；每個路徑含 `{group_id}` 的路由，用已登入的非成員呼叫既有群組，回 404，而且 body 與不存在的群組相同。
- **Auth**：註冊回 201，並帶 `HttpOnly`、`SameSite=Lax`、`Path=/api` 的 cookie；任何回應都不含 `password_hash`；使用者名稱大小寫不同也算重複（409）；密碼錯誤與帳號不存在的 401 訊息相同；登出後舊 cookie 回 401；過期的 session（直接改資料庫）回 401；每次登入發不同的 token。
- **群組與成員**：建立者是 owner；新群組有預設分類，而且與其他群組互不影響；加入、重複加入（409）、不存在的名稱（422）；成員改名或刪除群組是 403；有欠款時退出或移除是 409，餘額為 0 時是 204；owner 不能退出；被移除的人之後拿到 404；刪除有收支、分類與結算的群組回 204。
- **收支與分帳**：三種方式存下的 `shares` 正確；422 的情況（加總不符、非成員付款人或對象、重複對象、別的群組的分類）；別的群組的紀錄 id 回 404；非建立者修改回 403；PATCH 金額時平均與依比例會重算，指定金額回 422；涉及已退出成員的紀錄修改回 409。
- **結算**：方案與 4.8 的向量相符（用 `exact` 分帳建立任意餘額）；過期的 `revision` 回 409；成功時回 201 與 `Location`，之後所有餘額為 0、方案為空；結算後修改舊紀錄會讓餘額重新出現；再確認一次回 409（沒有欠款）；復原會恢復餘額；復原別人的結算回 403。
- **報表**：A 群組的收支不會出現在 B 群組的報表中；結算轉帳不計入收入或支出。
- **OpenAPI**：有名為 `session` 的 cookie apiKey scheme；公開路由沒有 `security`；受保護的路由有 `security` 與 401；群組路由有 404；`every_route_is_fully_documented` 與 `the_committed_openapi_document_is_current`（`tests/api.rs:72-99`）照常通過。
- **舊資料庫**：對一個含有舊 `categories` 表、`user_version = 0` 的資料庫啟動，得到 boot error，訊息提到刪除 `ledger.db`。
- 既有的 `storage_failures_are_opaque_500s`（`tests/api.rs:503-536`）改為先登入再刪表（刪掉 `tower_sessions` 時 guard 的錯誤也必須是不透露細節的 500）。

### 9.3 前端 unit 與元件測試（`pnpm test`）

- unit：`split.ts` 跑共用向量；帶正負號的餘額格式；`redirect` 參數只接受站內路徑；`unwrap` 的 401 處理。
- 元件（`test/nuxt`，延伸 `api-mock.ts`）：
  - `TransactionFormModal`：預設平均分攤所有成員；指定金額不平衡時無法送出並顯示差額；依比例的預覽；`split.*` 的 422 顯示在對應欄位；只有一人時沒有分帳區塊；送出的 body 正確。
  - 登入表單：401 顯示「帳號或密碼錯誤」；註冊的 409 顯示在使用者名稱旁。
  - 結算元件：顯示方案、確認時送出 `revision`、409 時重新取得並顯示 toast、`optimal: false` 的文字。
  - 成員管理：產生邀請後顯示連結、撤銷、移除成員的 409 訊息。
  - 邀請頁：預覽、接受、已是成員、無效代碼。

### 9.4 e2e（Playwright，`pnpm test:e2e`）

- fixture 改成以使用者為單位：每個測試用帶 tag 的使用者名稱註冊自己的使用者，例如 `` `a_${tag}` ``（tag 最多 10 字元，總長在 32 以內）。透過 `page.context().request` 註冊，它和頁面共用 cookie，所以註冊完頁面就已登入。每個測試只使用自己的群組，所以不再需要用 `unusedMonth()` 來隔離資料。
- 多人流程：用 `browser.newContext()` 開兩個 context（Alice、Bob）：
  1. 未登入時進入受保護頁面，被導到登入頁；登入後回到原網址；登出。
  2. Alice 建立群組並產生邀請連結；Bob 打開連結、接受後看到這個群組；撤銷的連結對 Carol 顯示「邀請無效或已過期」。
  3. 兩人各用不同的分帳方式記帳；兩個 context 的結算頁顯示一致的餘額。
  4. Alice 打開方案後，Bob 再記一筆；Alice 確認時看到「帳目已變動」並取得新方案，再確認成功；Bob 看到餘額歸零、歷史中有這次結算。
  5. Carol（非成員）打開群組網址，看到「找不到這個群組」。
  6. `@mobile`：分帳編輯器在手機版面不會產生水平捲動。
- `playwright.config.ts:39` 的就緒檢查網址是 `/api/categories`，這個路由會消失，要改成公開的 `/api/docs/openapi.json`。webServer 的 env 設定便宜的 Argon2 參數。
- 既有的所有 e2e 與整合測試都要配合新路徑與登入改寫，這是工作量中相當大的一部分。

### 9.5 文件

- `examples/ledger/README.md`：API 表、慣例（登入、cookie、404 與 403 的政策、`revision`）、分帳進位規則、結算演算法、測試表。
- 根目錄 `README.md:95` 與 `docs/README.md:15` 對 ledger 的一句描述（「expense tracker」）視情況改成多人記帳。

## 10. 分期與建議的實作順序

| 優先度 | 項目 | 理由 |
|---|---|---|
| P0 | 帳號、session、舊資料庫啟動檢查 | 所有東西都依賴「目前是誰」；沒有啟動檢查，舊資料庫只會變成看不懂的 500 |
| P0 | 群組、成員、AccessModule（404／403 政策） | 存取控制錯了就是資料外洩，必須第一天就正確 |
| P0 | 分類、收支、報表改為群組範圍 | 沒有這一步，群組只是空殼 |
| P0 | 分帳（三種方式）與餘額 | 使用者指定的核心功能；進位錯一分錢就無法信任 |
| P0 | 結算方案、確認、歷史、復原 | 使用者指定的核心功能；復原是誤按時的安全網 |
| P0 | 前端與各層測試、README | 範例的價值在於前後端與文件一致 |
| P1 | 手動記錄還款／部分結算；轉帳「已付款」狀態（D4 替代方案）；轉移 owner；`perspective=mine` 與跨群組總覽；依付款人、對象、是否已結算篩選 | 真實使用很快會需要，但沒有它們功能仍然完整 |
| P2 | 指定對象或需審核的邀請；多位付款人；百分比模式；登入速率限制；session 管理；修改密碼、刪除帳號 | 範例不需要，或需要 email 等範圍外的基礎設施 |

建議順序：

1. `plan.rs` 與分帳的純函式和單元測試（風險最高，也最容易獨立驗證）。
2. AuthModule 與整合測試輔助函式。
3. AccessModule 與巢狀路由的可行性測試（7.4 第 3、4 點）。
4. GroupModule 與成員。
5. 把分類、收支、報表改為群組範圍。
6. 餘額與結算。
7. `LEDGER_UPDATE_OPENAPI=1 cargo test -p ledger` 與 `pnpm generate:api`。
8. 前端的登入與群組外殼。
9. 分帳編輯器。
10. 結算頁。
11. e2e。
12. README。

## 11. 需要變更性指令（本次沒有執行）

- 加入依賴（會修改 `Cargo.toml` 與 `Cargo.lock`）：`argon2` 需要網路下載，本機 registry 快取沒有它；`rand`（0.10.4）、`sha2`、`base64`／`hex` 已在 `Cargo.lock` 中，只是還不是 ledger 的直接依賴；`cookie` 為選用。
- 重新產生 `examples/ledger/openapi.json` 與 `apps/frontend/app/types/api.d.ts`。
- 刪除本機的 `examples/ledger/apps/backend/ledger.db`（被 `*.db` 忽略，未進版控）。
- （選用）debug build 的 Argon2 很慢（未量測），可在根目錄 `Cargo.toml` 加 `[profile.dev.package.argon2] opt-level = 3`，或只依賴 7.3 的設定調低參數。

## 12. 實作紀錄（2026-12-06）

功能依本規格完成。下面是實作時與規格不同的地方，以及第 7.4 節待驗證事項的結果。

### 12.1 與規格不同的地方

| 規格 | 實作 | 理由 |
|---|---|---|
| 4.2、7.2：各模組有自己的 schema provider，都依賴 `SchemaVersion` | 單一的 `Schema` provider（`schema.rs`，放在 `SchemaModule`），在 `on_module_init` 依序建立全部十張表，最後才寫入 `user_version` | 建表順序受 foreign key 限制，集中在一處最清楚；最後才寫版本，所以中途失敗的啟動會由下一次補完 |
| 7.1：`LedgerCoreModule` | 名為 `BalanceModule`（`balance/mod.rs`） | 名稱直接說出它提供什麼 |
| 7.1：`GroupModule` import `AuthModule` | 反過來：`AuthModule` import `GroupModule` | 註冊要在同一個資料庫交易裡呼叫 `GroupService::create_in` 建立「我的帳本」；群組模組本身只需要 `CurrentUser`，不需要 import 任何 auth 的 provider |
| 9.2：`tests/api.rs` | `tests/api/`：同一個測試執行檔，依主題拆成 `auth`、`groups`、`categories`、`transactions`、`reports`、`settlements`、`platform` 七個模組，共用 `support.rs` | 合在一起超過兩千行 |
| 5.1 | 多了 `GET /groups/{group_id}/members/{user_id}` | 接受邀請回 201 時，`Location` 指向這位成員，這個網址應該真的存在 |
| 5.3：`AccessErrorFilter` 的 `ApiErrors` 對 `OwnerOnly` 路由記錄 403 | owner 限定的路由各自用 `#[api_response(403, ..)]` 記錄 | `ApiErrors::responses()` 是一份固定的清單，套用到哪些路由都一樣，無法讓 404 套用到所有群組路由、403 只套用到 owner 限定的路由。後來 hornero 把它改成 `responses(route)`，`AccessErrorFilter` 現在自己記錄 403，handler 上的這兩個 `#[api_response(403, ..)]` 已經拿掉 |
| 6：`transactions` 的複合 index (`group_id`, `date`) | 單欄位 index | SeaORM entity 的 `indexed` 只產生單欄位 index；範例的資料量不需要複合 index |
| 4.5：不存在或別的群組的分類是另一種錯誤 | 併入 `TransactionError::Invalid`，以欄位錯誤（`category_id`）回 422 | 與 5.2 的 422 政策一致，前端用同一段程式顯示 |
| 4.3：`POST /groups/{group_id}/invites { expires_in_days? }` | body 必須存在，可以是 `{}` | `Json<T>` extractor 需要 body；欄位本身仍是選填，預設 7 天 |
| 8：側欄的群組切換器「記住最後使用的群組」 | 切換時留在同一頁（例如從甲群組的結算頁切到乙群組的結算頁）；`/` 是群組列表 | 群組列表本身就是入口，而且會顯示在每個群組的餘額 |
| 8：收支列表「修改按鈕依權限停用」 | 沒有權限的列不顯示刪除鈕；點開紀錄會顯示唯讀內容與原因（誰記的、或有人已退出） | 沒有權限的成員仍然應該看得到紀錄的完整內容 |
| 9.3：登入表單、結算、成員管理、邀請頁的元件測試 | 這些流程由 e2e 在真的瀏覽器與 API 上涵蓋（`app.spec.ts`、`groups.spec.ts`、`settle.spec.ts`）；元件測試集中在最複雜的收支表單與分帳編輯器 | 這些頁面的邏輯主要是呼叫 API 與顯示結果，用假的 API 測試價值不高 |

### 12.2 第 7.4 節的結果

- **第 3、4 點（guard 讀 path 參數、handler 仍要 extract）**：可行。`GroupGuard` 用 `Path::<GroupPath>::from_request_parts(ctx.parts, &())` 取得 `group_id`，不是數字時回 400（`platform::the_group_guard_reads_the_path`）。handler 一律 extract 所有 path 參數，例如 `Path((group_id, id)): Path<(i32, i32)>`。
- **第 8 點（Nuxt proxy 轉送 cookie）**：可以，e2e 的登入、登出與多人流程都經過代理。
- **新發現的缺口**：hornero 從回傳型別的**語法**推導 response body，所以 `type Created<T> = (StatusCode, [(HeaderName, String); 1], Json<T>)` 這種別名會讓 201 的 body 從文件中消失，而且 `hornero::openapi::warnings` 不會發出警告。做法是直接寫出完整的 tuple（README 的「OpenAPI 文件從哪裡來」有註明），並新增整合測試 `platform::every_success_but_204_documents_its_body`，以後再有人用別名就會失敗。後來 hornero 補上了這個 warning（回傳型別認不出來、使得成功回應沒有 body 時，`warnings` 會列出來），所以這條測試已經移除，由 `every_route_is_fully_documented` 涵蓋。
- **`RouteContext` 無法在框架外建立**：filter 的單元測試改為測試每個 error 的 `http()` 方法（filter 只是呼叫它）。

### 12.3 第 11 節的指令

- 已加入 `argon2`、`sha2`、`base64`、`getrandom` 依賴，並重新產生 `openapi.json` 與 `api.d.ts`。本機沒有 `ledger.db`，不需要刪除。
- 沒有加 `[profile.dev.package.argon2] opt-level = 3`：debug build 用預設參數（19 MiB、2 次迭代）雜湊一次約 0.4 秒，可以接受；整合測試與 e2e 本來就用最低的參數。
