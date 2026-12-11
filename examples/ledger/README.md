# ledger：多人記帳 app

一個完整的 hornero 應用：多人共用的帳本，可以分帳，也可以結算。後端是遵守 REST 慣例的 API，附有完整的 OpenAPI 文件（Swagger UI）；前端用 Nuxt 4 與 Tailwind CSS 4 撰寫，API 型別從 OpenAPI 文件產生，所以文件、後端與前端不會各說各話。

- **帳號**：註冊、登入、登出。登入狀態放在 HttpOnly cookie，密碼以 Argon2id 雜湊。註冊時會自動建立一個「我的帳本」。
- **群組**：每個人都可以建立群組，成為擁有者。產生邀請連結（或邀請碼）分享出去，對方登入後打開就能加入。
- **收支與分帳**：群組裡每個成員都能記帳，並選擇付款人與分攤方式：平均分攤、指定金額或依比例。
- **結算**：依照所有紀錄算出每個人的餘額，以**最少的轉帳次數**讓大家結清。轉帳在 app 外完成後，確認結算會新增一筆結算紀錄（「a 付給 b 多少錢」），讓餘額歸零。結算可以復原。

兩個 app 平行放在 `apps/` 下：`apps/backend` 是 Rust crate，`apps/frontend` 是 Nuxt 專案。兩者之間的合約 `openapi.json` 放在範例的根目錄。功能的完整規格與設計決定在 [`docs/spec-group-ledger.md`](docs/spec-group-ledger.md)。

## 執行

需要 Rust 1.88 以上、Node.js 20 以上與 pnpm。

```sh
# 終端機 1：API，聽 127.0.0.1:8000。第一次啟動會建立 ledger.db
cd examples/ledger/apps/backend && cargo run

# 終端機 2：前端，http://localhost:3000。/api 會代理到 API，瀏覽器只看到一個來源，不需要 CORS
cd examples/ledger/apps/frontend && pnpm install && pnpm dev
```

打開 <http://localhost:3000> 註冊一個帳號。想試多人功能，可以用另一個瀏覽器（或無痕視窗）再註冊一個，然後在「成員」頁產生邀請連結給它。

- Swagger UI：<http://localhost:3000/api/docs/>（經由前端代理），或直接開 <http://127.0.0.1:8000/api/docs/>。文件本身在 `/api/docs/openapi.json`。在 Swagger UI 裡先執行 `POST /api/auth/login`，瀏覽器會存下 session cookie，之後的請求都會帶著它。
- API 的設定在 `apps/backend/config.toml`，每個值都能用 `LEDGER_` 開頭的環境變數覆寫，例如 `LEDGER_DATABASE__URL=sqlite::memory:`。正式環境走 HTTPS 時要設定 `LEDGER_AUTH__COOKIE_SECURE=true`。
- API 不在 `127.0.0.1:8000` 時，用 `LEDGER_API_URL` 告訴前端：`LEDGER_API_URL=http://localhost:9000 pnpm dev`。
- **舊的 `ledger.db`**：schema 由 [sea-orm-migration](https://www.sea-ql.org/SeaORM/docs/migration/setting-up-migration/) 管理，API 啟動時套用還沒套用的 migration。改用 migration 之前建立的資料庫（單人版，以及早期的群組版）無法升級：API 發現資料庫裡有 ledger 的表、卻沒有 migration 紀錄（`seaql_migrations`）時會拒絕啟動，並提示刪除 `ledger.db`。

repo 根目錄也可以用 `just ledger-backend` 與 `just ledger-frontend` 啟動兩者。

## API

所有路由都在 `/api` 之下（`Hornero::global_prefix`）。除了註冊、登入、登出之外都需要登入，沒有登入時回 401。

| Method | 路徑 | 作用 | 成功 | 錯誤 |
|---|---|---|---|---|
| `POST` | `/api/auth/register` | 註冊並登入，同時建立「我的帳本」 | 201 + `Set-Cookie` | 409 使用者名稱已被使用、422 |
| `POST` | `/api/auth/login` | 登入 | 200 + `Set-Cookie` | 401、422 |
| `POST` | `/api/auth/logout` | 登出 | 204 | |
| `GET` | `/api/auth/me` | 目前登入的使用者 | 200 | 401 |
| `GET` | `/api/groups` | 我的群組，以及我在每個群組的餘額 | 200 | |
| `POST` | `/api/groups` | 建立群組，自己成為擁有者 | 201 + `Location` | 422 |
| `GET` | `/api/groups/{group_id}` | 群組與成員 | 200 | 404 |
| `PATCH` | `/api/groups/{group_id}` | 改名（擁有者） | 200 | 403、404、422 |
| `DELETE` | `/api/groups/{group_id}` | 刪除群組與其中的一切（擁有者，所有人都已結清） | 204 | 403、404、409 |
| `GET` | `/api/groups/{group_id}/members` | 成員列表 | 200 | 404 |
| `GET` | `/api/groups/{group_id}/members/{user_id}` | 一位成員 | 200 | 404 |
| `DELETE` | `/api/groups/{group_id}/members/{user_id}` | 退出群組，或由擁有者移除成員（該成員已結清） | 204 | 403、404、409 |
| `GET` | `/api/groups/{group_id}/invites` | 未過期的邀請 | 200 | 404 |
| `POST` | `/api/groups/{group_id}/invites` | 產生邀請；回應裡的 `code` 只會出現這一次 | 201 + `Location` | 404、422 |
| `DELETE` | `/api/groups/{group_id}/invites/{id}` | 撤銷邀請（建立者或擁有者） | 204 | 403、404 |
| `GET` | `/api/invites/{code}` | 邀請的預覽：群組名稱、人數、邀請人 | 200 | 404 無效或過期 |
| `POST` | `/api/invites/{code}/accept` | 接受邀請，加入群組 | 201 + `Location` | 404、409 已是成員或群組已滿 |
| `GET` | `/api/groups/{group_id}/categories?kind=` | 群組的分類 | 200 | 404、422 |
| `POST` | `/api/groups/{group_id}/categories` | 新增分類 | 201 + `Location` | 404、409 同類型已有同名分類、422 |
| `GET` · `PATCH` · `DELETE` | `/api/groups/{group_id}/categories/{id}` | 取得、修改、刪除（沒有紀錄的）分類 | 200 / 204 | 404、409、422 |
| `GET` | `/api/groups/{group_id}/transactions` | 分頁列表，可依 `from`、`to`、`kind`、`category_id`、`q` 篩選，`sort` 排序 | 200 | 400、404、422 |
| `POST` | `/api/groups/{group_id}/transactions` | 記一筆收支，含付款人與分攤方式 | 201 + `Location` | 404、422 |
| `GET` | `/api/groups/{group_id}/transactions/{id}` | 一筆收支與每個人的份額 | 200 | 404 |
| `PATCH` | `/api/groups/{group_id}/transactions/{id}` | 修改（記錄者或擁有者） | 200 | 403、404、409、422 |
| `DELETE` | `/api/groups/{group_id}/transactions/{id}` | 刪除（記錄者或擁有者） | 204 | 403、404、409 |
| `GET` | `/api/groups/{group_id}/reports/summary` · `by-category` · `monthly` | 群組的收支報表 | 200 | 400、404、422 |
| `GET` | `/api/groups/{group_id}/balances` | 每個人已付、應分攤、結算轉帳與餘額 | 200 | 404 |
| `GET` | `/api/groups/{group_id}/settlement-plan` | 讓所有人結清的最少轉帳 | 200 | 404 |
| `POST` | `/api/groups/{group_id}/settlements` | 確認結算：記錄方案中的轉帳 | 201 + `Location` | 404、409 帳目已變動或沒有欠款、422 |
| `GET` | `/api/groups/{group_id}/settlements` | 結算紀錄，新的在前 | 200 | 404 |
| `GET` | `/api/groups/{group_id}/settlements/{id}` | 一次結算 | 200 | 404 |
| `DELETE` | `/api/groups/{group_id}/settlements/{id}` | 復原結算（確認者或擁有者） | 204 | 403、404、409 |

API 的慣例（Swagger UI 的首頁也有寫）：

- **登入**用 cookie `ledger_session`（`HttpOnly`、`SameSite=Lax`、`Path=/api`），30 天後到期，不會因為使用而延長。帳號不存在與密碼錯誤的回應完全相同。
- **404 與 403**：不是群組成員時，群組裡的任何東西都回 404，跟群組不存在時一字不差，所以沒有人能藉此得知哪些群組存在。成員做了沒有權限的事（例如修改別人記的紀錄）才回 403。
- **金額**是以最小單位（分）表示的正整數：`12050` 是 120.50。收入或支出由 `kind` 決定，而一筆紀錄的 `kind` 來自它的分類。
- **分帳**（`split`）：`equal` 平均分攤；`exact` 指定每人的金額，加總必須等於總額；`shares` 依整數權重（1 到 1000）分配。省略 `split` 時由全體成員平均分攤，省略 `payer_id` 時付款人是自己。除不盡的分數用**最大餘數法**分配：每人先拿無條件捨去後的金額，剩下的每一分錢依序給餘數最大的人，同樣大時給 user id 小的人。所以每個人的份額加總一定剛好等於總額。修改金額時，平均分攤與依比例會自動重算；指定金額必須連同 `split` 一起送。
- **餘額** = 已付 − 應分攤 + 結算轉帳（付出的減去收到的）。正數代表別人欠你。收入反過來算：收款的人替大家保管了這筆錢。一個群組裡所有人的餘額加總永遠是 0。
- **revision**：群組的每一次帳目變動（新增、修改、刪除收支，以及結算與復原）都會讓 `revision` 加一。結算方案附有當時的 `revision`，確認時要送回來；帳目在這之間變動過就回 409，避免照著過期的方案結算。
- **錯誤**一律是 [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) 的 `application/problem+json`。query 無法解析（型別不對）是 400；解析成功但規則不通過是 422，`errors` 列出每個欄位的 `{ path, message }`，分帳的錯誤路徑像是 `split.participants[1].value`。
- **201** 的 `Location` header 是新資源的網址。**PATCH** 只改送出的欄位，送出不認識的欄位是 422。
- **列表**的回應是 `{ items, total, page, per_page, total_pages }`；`page` 從 1 開始，`per_page` 是 1 到 100。

## 最少轉帳次數的結算

結算的問題是：給定每個人的餘額（加總為 0），找出最少筆數的轉帳讓所有人歸零。

- 有 n 個人的餘額不為 0 時，n − 1 筆一定夠：每次讓一個人歸零即可。
- 如果這些人能分成 k 組，每組各自加總為 0，每組各自結算就只需要 n − k 筆。所以**最少筆數等於 n 減去「最多能分成幾個加總為 0 的組」**。
- `apps/backend/src/settlement/plan.rs` 依序這樣做：
  1. 先把恰好相反的一對（+500 與 −500）配成一組，這一定是最佳選擇。
  2. 剩下的人用 bitmask 動態規劃找出最多的零和分組：對每個子集合，記下它能分成幾個零和組。剩下的人數不超過 16 時執行，最多約 2¹⁶ × 16 步，一瞬間就完成。
  3. 每組內用貪婪法，讓欠最多的人付給被欠最多的人，直到該組歸零。
- 剩下的人超過 16 時，改把所有人當成一組用貪婪法，並在回應中標示 `optimal: false`（仍然一定能結清，只是筆數不保證最少）。

例如規格裡的六人例子：餘額 ann +700、ben +600、cat −500、dan −400、eve −300、fay −100，沒有恰好相反的一對。貪婪法需要 5 筆，而 {ann, dan, eve} 與 {ben, cat, fay} 各自加總為 0，所以最少是 6 − 2 = 4 筆。單元測試對 8 人以下的隨機餘額，把結果與暴力枚舉所有分組的答案比對。

## OpenAPI 文件從哪裡來

文件幾乎都是 hornero 從程式碼推導的，沒有另外維護一份：

| 文件中的內容 | 來源 |
|---|---|
| 路徑、path / query 參數、request body、200 回應 | handler 簽名：`Path<(i32, i32)>`、`Valid<Query<TransactionQuery>>`、`Valid<Json<CreateTransaction>>`、`Json<T>` |
| summary 與 description | handler 的 doc comment |
| schema 與欄位說明、限制 | DTO 與 entity 上的 `#[derive(ToSchema)]`、`IntoParams`、doc comment 與 `#[schema(...)]` |
| 422 與 `ValidationProblem` schema | `Valid<..>` 參數 |
| 201、它的 body 與 `Location` header | 回傳型別 `Created<T>`；handler 用 `Created::child(id, body)` 回應，`Location` 由路由算出 |
| 401 與 `session` 安全性方案 | `SessionGuard` 實作的 `ApiSecurity` 與 `ApiErrors`；它的 `applies` 排除 `Public` 路由，所以公開的路由沒有鎖頭也沒有 401 |
| 群組路由的 `{group_id}`、404，與 owner 限定路由的 403 | `GroupGuard` 實作的 `ApiParams` 與 `ApiErrors`，跟著 guard 出現在它守的每個路由 |
| 各路由會回的 403、404、409、422 | handler 上的 `#[raises(GroupError::NotOwner, ..)]`：狀態碼與說明來自 error enum 上的 `#[status(..)]`，同一個狀態碼的多個原因會列在一起 |
| 204 與其他回應說明 | handler 上的 `#[api_response]` |
| tag 與 API 說明 | `apps/backend/src/openapi.rs` 的 `OpenApiConfig` |

`apps/backend/tests/api/platform.rs` 的 `every_route_is_fully_documented` 確認沒有推導不出來的地方，例如 `#[raises]` 列出的 error 沒有 filter 處理時，文件會產生 warning，這條測試就會失敗。

## 前端型別與文件保持同步

`openapi.json` 放在 repo 裡，前端用 [openapi-typescript](https://openapi-ts.dev/) 從它產生 `apps/frontend/app/types/api.d.ts`，再用 openapi-fetch 呼叫 API：路徑、參數與 body 都會被型別檢查。API 改了之後：

```sh
LEDGER_UPDATE_OPENAPI=1 cargo test -p ledger             # 重新產生 openapi.json
cd apps/frontend && pnpm generate:api && pnpm typecheck  # 重新產生型別，前端用錯的地方會編譯失敗
```

忘了重新產生時，`cargo test` 的 `the_committed_openapi_document_is_current` 會失敗。

分帳的算法前後端各有一份：後端的 `transaction/split.rs` 是權威，前端的 `utils/split.ts` 用來在輸入時即時預覽每個人的份額。兩邊的測試都讀同一份 `split-cases.json`，所以不會算出不同的結果。

## 程式結構

```text
examples/ledger
├── README.md
├── openapi.json                產生的 OpenAPI 文件：前後端的合約（測試會檢查它是最新的）
├── split-cases.json            分帳的測試向量，前後端共用
├── docs/spec-group-ledger.md   多人記帳的規格、決定與實作紀錄
└── apps
    ├── backend                 Rust crate `ledger`
    │   ├── config.toml
    │   ├── src
    │   │   ├── app.rs          根模組：設定、資料庫、OpenApiModule 與功能模組
    │   │   ├── migration/      sea-orm-migration 的 migration，啟動時套用
    │   │   ├── entity/         SeaORM entity：users、groups、成員、邀請、分類、收支、份額、結算、轉帳
    │   │   ├── auth/           /auth：密碼雜湊、session（tower-sessions）、全域的 SessionGuard 與它證明的 CurrentUser
    │   │   ├── access/         GroupGuard：成員檢查與 404／403 政策，以及它證明的 GroupMember
    │   │   ├── balance/        餘額計算與 revision，給群組、收支、結算共用
    │   │   ├── group/          /groups、成員、邀請
    │   │   ├── category/       /groups/{group_id}/categories
    │   │   ├── transaction/    /groups/{group_id}/transactions，以及分帳的純函式 split.rs
    │   │   ├── settlement/     餘額、結算方案、結算紀錄，以及最少轉帳的純函式 plan.rs
    │   │   ├── report/         /groups/{group_id}/reports，以及 YYYY-MM 的 Month 型別
    │   │   ├── secret.rs       隨機 token 與 SHA-256
    │   │   ├── common.rs       共用的驗證規則
    │   │   └── openapi.rs      文件的標題、說明與 tag
    │   └── tests/api/          API 整合測試，每個測試用自己的 in-memory SQLite
    └── frontend                Nuxt 4 前端
        ├── nuxt.config.ts      SPA 模式、Tailwind、/api 代理
        ├── app
        │   ├── pages/          登入、註冊、群組列表、邀請頁，以及 groups/[groupId]/ 下的總覽、收支、結算、成員、分類
        │   ├── layouts/        有側欄的 default，與登入頁用的 auth
        │   ├── middleware/     auth.global.ts：沒有登入就導向登入頁
        │   ├── components/     分帳編輯器、圖表、表單、清單、Modal…
        │   ├── composables/    useApi（型別化的 client）、useAuth、useGroups、useCategories、useToast
        │   ├── utils/          分帳、金額、日期與圖表幾何的純函式
        │   └── types/api.d.ts  從 openapi.json 產生
        ├── test/unit           純函式的 unit test（Vitest，Node.js）
        ├── test/nuxt           元件測試（Vitest，Nuxt 環境）
        └── e2e                 瀏覽器端對端測試（Playwright）
```

根目錄的 `Cargo.toml` 把 `examples/ledger/apps/backend` 明確列為 workspace member：`examples/*` 這種 glob 會碰到沒有 `Cargo.toml` 的 `examples/ledger` 而失敗。

## 值得一看的地方

- **預設需要登入。** `SessionGuard` 以 `AppGuard` 註冊成全域 guard，只有標了 `#[meta(Public)]` 的三個路由例外。整合測試會走過所有路由，確認公開的恰好是這三個。
- **guard 證明的事，handler 直接拿來用。** `SessionGuard` 與 `GroupGuard` 是 `ProofGuard`：檢查通過時回傳它證明的東西（登入的使用者、群組的成員資格），handler 以 `CurrentUser`（`Guarded<SessionGuard>`）與 `GroupMember`（`Guarded<GroupGuard>`）參數取得。啟動時會檢查每個拿這些參數的路由確實跑了對應的 guard，`GroupGuard` 也宣告它需要 `SessionGuard` 先跑，所以漏掛 guard 是啟動錯誤，不是執行時的 500。
- **guard 讀 path 參數。** guard 在路由比對之後才執行，所以 `GroupGuard` 拿得到 `{group_id}`，handler 從 `me.group_id` 取用，不必為了文件再抽一次。`AccessModule` 獨立成一個模組，因為分類需要這個 guard，而群組又需要分類，兩者不能互相 import。
- **沒有循環的模組圖。** 共用的部分放在下層：`AccessModule`（誰能碰群組）與 `BalanceModule`（餘額與 revision）。`AuthModule` import `GroupModule`，在註冊的同一個資料庫交易裡建立「我的帳本」。
- **revision 同時是鎖。** 每個會改變餘額的寫入，第一個語句都是 `UPDATE groups SET revision = revision + 1`。SQLite 因此一開始就取得寫入鎖，同一個群組的寫入會一個接一個執行。確認結算時加上 `WHERE revision = ?`，就是樂觀鎖。
- **退出、刪除與結算一致。** 有欠款的人不能退出或被移除，所以退出的人餘額一定是 0。牽涉到已退出成員的紀錄與結算不能再修改或復原，因為那會讓不在群組裡的人重新有餘額。
- **資料庫約束是唯一的真相。** 使用者名稱、同群組同類型的分類名稱是 unique key，刪除還有紀錄的分類會違反 foreign key。service 不先查再寫，而是把 `DbErr::sql_err()` 分類成 domain error。
- **domain error 與 HTTP 分開。** service 回傳各模組的 error（用 thiserror 寫），enum 上的 `#[derive(ErrorStatus)]` 與每個 variant 的 `#[status(..)]` 決定狀態碼，各模組以 `AppFilter<StatusFilter<..>>` 註冊。5xx 只回 "internal server error"，原因留在 log 裡；沒有 filter 的 `DbErr` 一律是不透露細節的 500。service 找到的欄位錯誤（例如付款人不是成員）用 hornero 的 `FieldError`，和 `garde` 的驗證錯誤是同一個形狀。
- **密碼與 session。** Argon2id 雜湊在 `spawn_blocking` 裡執行，不卡住 async runtime。帳號不存在時也會驗證一個假的雜湊，所以從回應時間看不出帳號是否存在。
- **session 直接用 axum 生態系的套件。** hornero 不包裝 axum，所以 session 用 [tower-sessions](https://docs.rs/tower-sessions)：它讀寫 cookie，把 `Session` 放進每個 request；資料由 tower-sessions-sqlx-store 存在同一個 SQLite 的 `tower_sessions` 表，和 SeaORM 共用連線池。
  - **掛載方式**：store 需要 DI 建立的連線池，所以 `auth/session.rs` 的 `Sessions` 是一個 provider，並實作 `LayerProvider`，以 `AppLayer<Sessions>` 註冊：應用建立時向它要 `SessionManagerLayer`，套在每個路由外面。layer 自己存檔失敗時的空白 500 也會被 hornero 轉成 problem document。
  - **用法**：handler 直接把 `tower_sessions::Session` 當參數，`SessionGuard` 也用同一個 extractor 讀它。
  - **取捨**：store 直接用 session id 當資料表的 key，所以資料庫外洩時，未過期的 session 可以直接拿來用。

前端的圖表是手寫的 SVG：收入（藍）與支出（橘）兩個顏色經過色覺辨識檢查，每張圖都有圖例、hover / 鍵盤 focus 的 tooltip，以及可以切換的表格檢視。餘額除了顏色，也一定用「應收／應付」的文字表示。

## 測試

在 repo 根目錄執行 `just ledger-test` 會依序跑完下面所有測試。各層測的東西不同：

| 層級 | 位置 | 測什麼 | 指令 |
|---|---|---|---|
| API unit test | `apps/backend/src/**` 的 `#[cfg(test)]` | 分帳的進位與共用向量、最少轉帳（與暴力枚舉比對）、餘額的正負號、驗證規則的邊界、錯誤的狀態碼 | `cargo test -p ledger --lib` |
| API 整合測試 | `apps/backend/tests/api/` | 經過路由、guard、驗證、filter 與真的 SQLite 的每個端點：登入與 session 過期、非成員一律 404、權限的 403、邀請、分帳、結算與 revision、群組之間互不影響、500 不洩漏 SQL、舊資料庫拒絕啟動、OpenAPI 文件完整且是最新的 | `cargo test -p ledger --test api` |
| 前端 unit test | `apps/frontend/test/unit` | 分帳（共用向量）、金額、日期、圖表刻度、API 錯誤與 401 的處理、登入後的導向只接受站內路徑 | `pnpm test` |
| 前端元件測試 | `apps/frontend/test/nuxt` | 收支表單：預設付款人與分攤、三種分帳的即時預覽、指定金額不平衡時不能送出、權限與已退出成員時唯讀；分類表單 | `pnpm test` |
| e2e | `apps/frontend/e2e` | 在真的瀏覽器裡操作整個 app：註冊、登入與登出、邀請連結（包含先註冊再加入）、多人分帳、結算與復原、帳目變動時拒絕過期的方案、篩選與分頁、總覽數字、手機版面 | `pnpm test:e2e` |

前端的指令在 `apps/frontend` 執行，`pnpm typecheck` 也會檢查所有測試檔。

- **整合測試**用 hornero-testing 的 `TestClient`。每個使用者一個 `with_cookies()` 的 client，像瀏覽器一樣保存 session cookie。密碼雜湊參數調到最低，測試才跑得快。
- **unit test** 跑在 Node.js，時區固定為 Asia/Taipei：日期一律用本地時間，比 UTC 快的時區才測得出「午夜過後日期少一天」的錯誤。
- **元件測試**用 [`@nuxt/test-utils`](https://nuxt.com/docs/getting-started/testing) 在 Nuxt 環境裡掛載元件，只把 `useApi` 換成假的，其他 composable 都是真的。
- **e2e** 用 [Playwright](https://playwright.dev/)。它會自己啟動一組 API（port 3101，每次都用全新的暫存 SQLite 檔，結束後刪除）和前端（port 3110，build 到 `.nuxt-e2e`），所以正在跑的 `cargo run`、`pnpm dev` 和 `ledger.db` 都不受影響。每個測試註冊自己的使用者，而群組只有成員看得到，所以測試之間互不干擾，可以平行執行。多人的情境用多個 browser context，每個 context 是一個登入中的人。第一次執行前要下載瀏覽器：`pnpm exec playwright install chromium`。失敗時的 trace 在 `test-results/`，用 `pnpm exec playwright show-trace <檔案>` 查看。
