# ADR-0010：guard 宣告套用範圍與它證明的東西

- 狀態：已採納，修改 [ADR-0006](0006-openapi-inference.md)（security 與錯誤回應只看執行的 guard）與 [ADR-0007](0007-no-request-scope.md)（guard 與 proof 的配對）
- 日期：2026-12-09

## 背景

[ledger 範例](../../examples/ledger) 用全域的 `SessionGuard` 驗證登入，`GroupGuard` 檢查群組成員資格。寫完後有三個問題，根源都是 guard 只是一個 `can_activate`：

- **套用範圍寫兩次。** 公開路由由 guard 自己在 `can_activate` 裡看 `#[meta(Public)]` 放行，文件再用 `ApiSecurity::required(route)` 說一次同樣的判斷。路由表仍然列出這個 guard，所以從 guard 推導的錯誤回應（401）也會出現在公開路由上，除非每個描述都再判斷一次。
- **guard 找到的東西沒有型別。** `SessionGuard` 找到使用者、`GroupGuard` 找到成員身分，兩者都寫進 extensions，再由手寫的 `FromRequestParts`（`CurrentUser`、`Membership`）讀出來。guard 與讀取它的 extractor 是兩個獨立的型別，配對不被驗證：在沒有掛 `GroupGuard` 的 controller 加一個 `Membership` 參數，編譯與 `validate()` 都通過，要到 request 才回 500。這是 ADR-0007 列出的後果。`GroupGuard` 讀 `SessionGuard` 的結果也有同樣的問題，而且 guard 的順序也只靠慣例。
- **guard 讀的參數不在文件裡。** `GroupGuard` 讀路徑上的 `group_id`，但 handler 不取它，所以文件只能把它記成字串。為了文件，handler 寫出 `Path((_group_id, id))`，或乾脆不描述。

討論時考慮過的做法：

1. **維持 `can_activate`，用 metadata 宣告範圍**（例如 `#[meta(SkipGuard<SessionGuard>)]`）。範圍和 guard 分開寫，仍然要記得兩邊一致。
2. **把 proof 做成 `Extractor`**：extractor 執行驗證並回傳使用者。可行，但 extractor 只在要求它的 handler 執行，全域的「每條路由都要登入」就沒有地方寫；而且其他 guard 讀不到 extractor 的結果。
3. **guard 自己宣告範圍、證明的東西與依賴**，hornero 在組裝路由時檢查。

## 決策

採用方案 3。

- **`Guard::applies(route: &RouteContext) -> bool`**，預設 `true`。在組裝路由時決定，只看靜態資訊（method、路徑、metadata）。回傳 `false` 的路由不執行這個 guard，`RouteInfo::guards` 也不列出它，所以文件不會在那裡列出它的 security 與錯誤回應。`override_guard` 的替換品沿用原 guard 的 `applies`：替換的是行為，不是範圍。參數用 `RouteContext`，和 `can_activate` 看到的路由資訊相同，不另開只有靜態資訊的型別。
- **`ProofGuard`**：`type Proof` 與 `check(&self, ctx) -> Result<Self::Proof, HttpError>`。每個 `ProofGuard` 透過 blanket impl 都是 `Guard`，註冊方式不變。proof 以 guard 型別為 key 存在 request 的 extensions，兩個 guard 證明同一型別的值也不會互相覆蓋。
- **`Guarded<G>` 是 handler 參數**，取得 `G` 的 proof。它和 `Extracted<E>` 一樣在型別層宣告來源，所以組裝路由時能檢查 `G` 在那條路由上、`applies` 為真，否則是啟動錯誤 `MissingGuard`。慣例是替它取別名（`type CurrentUser = Guarded<SessionGuard>`），handler 的參數仍然讀起來像使用者。
- **`Guard::requires(&mut RequiredGuards)`**：guard 宣告它讀哪些 guard 的 proof（`guards.proof::<SessionGuard>()`），`GuardContext::proof::<G>()` 讀取。組裝路由時檢查那些 guard 在同一條路由上、在它之前執行，否則是 `MissingGuard`，`hint` 指出是沒有註冊、`applies` 排除了，還是順序在後面。
- **測試以 `override_proof::<G>(proof)` 替換**：一個每次都放行、proof 固定的 guard。`override_guard` 的替換品不產生 proof，因為它的型別不知道 `G::Proof`。
- **guard 與 extractor 用 `ApiParams` 描述它們讀的參數**（hornero-openapi）：`type Params: IntoParams`，由 `#[derive(Injectable)]` 以 autoref specialization 記錄，和 `ApiSecurity`、`ApiErrors` 相同。文件先用 handler 自己描述的參數，再用 guard 與 extractor 的。最後仍是字串的路徑參數產生 warning。

## 理由

- 範圍、proof 與依賴都寫在 guard 上，執行、路由表與文件從同一處讀取，不會漂移。
- `Guarded<G>` 延續 ADR-0007 的原則：會影響執行結果的宣告走型別。依賴缺少是啟動錯誤，不是 request 期間的 500。
- proof 仍然放在 extensions，guard 的執行模型沒有改變；hornero 只是替它加上型別與檢查。

## 後果

- `applies` 只能依靠靜態資訊。需要依 request 決定放行的 guard 仍然在 `can_activate` 裡判斷，這時文件要用 `ApiSecurity::required` 說明。
- 自己讀 extensions 的 extractor 仍然不被驗證；要驗證就改用 `ProofGuard` 與 `Guarded<G>`。
- `Guarded<G>` 和 `Extracted<E>` 一樣不是 axum extractor，不能用在 mount 的 axum router，也不能包在 `Option` 裡。需要「登入時才有」的使用者時，guard 的 proof 本身寫成 `Option<User>`。
- `requires` 只檢查順序與存在，不檢查 proof 的內容；proof 的型別由 `G::Proof` 決定，所以讀錯型別是編譯錯誤。
