# ADR-0009：錯誤 renderer 是 provider，渲染 hornero 回應的每一個錯誤

- 狀態：已採納，修改 [ADR-0008](0008-route-pipeline.md)（renderer 的形式與範圍）
- 日期：2026-12-05

## 背景

ADR-0008 讓應用的錯誤格式只寫一次：`Hornero::error_renderer` 設定一個 `fn(&HttpError, &RouteContext) -> Response`。實際使用後有兩個缺口：

- **renderer 不能有依賴。** 它是函式指標，不能注入 provider，也不能 capture 設定。依環境決定要不要顯示細節、依設定選擇格式，都只能靠全域變數。其他 enhancer 都是 provider，只有它不是。
- **不經過路由的錯誤維持 problem+json。** 404 fallback、405、panic 與關機逾時的 503 沒有 `RouteContext`，所以不套用 renderer。設了自訂格式的應用，client 一定會收到兩種格式，「錯誤格式只寫一次」並不成立；唯一的補救是在全域 middleware 用 `HttpError::in_response` 重新渲染。

討論時考慮過的做法：

1. **只擴大範圍**：簽名改成 `Option<&RouteContext>`，404、405、panic、503 也套用。仍然不能注入。
2. **只改成可注入的 trait**：範圍不變，兩種格式的問題還在。
3. **兩者都做**。

## 決策

採用方案 3。

- **`ErrorRenderer` 是 trait**：`fn render(&self, err: &HttpError, route: Option<&RouteContext>) -> Response`。`Hornero::error_renderer::<R>()` 註冊（`R: ErrorRenderer + Injectable`），和 `Hornero::guard` 一樣在根模組解析：根模組看得到 `R` 就用那個實例，否則在根模組建立私有的隱式實例。依賴看不到是 `BootError`；測試用 `override_error_renderer::<R>(..)` 替換。沒有註冊時用 `ProblemJson`（problem+json），自訂的 renderer 也可以把它不處理的錯誤交給它。
- **同步**：renderer 也渲染 panic 的 500，而 `CatchPanicLayer` 的 callback 是同步的。renderer 需要的資料在建構時注入，渲染本身不做 I/O。
- **範圍**：路由上的錯誤（`route` 是 `Some`），以及 hornero 自己產生、不屬於任何路由的錯誤（`route` 是 `None`）：404 fallback、405、panic 的 500、關機逾時的 503。503 有兩個出口（全域 layer 內側的 `answer_cancelled`，以及 `serve` 每個連線的 service），都用同一個 renderer。
- hornero 仍在 renderer 之後加上錯誤攜帶的 header（axum 為 405 設定的 `Allow` 也保留），並把錯誤放進回應的 extensions，給 middleware 與 5xx log。
- **不套用的**：middleware 自己產生的回應。middleware 回傳的是 `Response`，裡面的 `HttpError` 已經由 `IntoResponse` 渲染過；hornero 不重新渲染別人做好的回應，理由和 ADR-0008 不在 response 層猜測錯誤相同。掛在 `/` 的 router 自己的 fallback（例如 SPA 的 `index.html`）也照舊，只有 axum 空的 404 才交給 renderer。
- **一個應用一個 renderer**：再呼叫一次 `error_renderer` 會取代前一個。不提供模組層級的 token（沒有 `AppErrorRenderer`）：格式屬於整個應用，兩個模組各自宣告時無從選擇。

## 理由

- 與其他 enhancer 一致：是 provider、在啟動時驗證、測試可以替換。
- `Option<&RouteContext>` 讓型別說出「這個錯誤可能不屬於任何路由」。renderer 不會拿到假的 `RouteContext`，依路由變化的格式必須自己處理 `None`。
- 404、405、panic 與 503 都是 hornero 產生的 `HttpError`，由 hornero 用應用的格式渲染，才符合 ADR-0008「錯誤只渲染一次」。

## 後果

- 破壞性變更：`ErrorRenderer` 從 `fn` 型別別名改成 trait，`Hornero::error_renderer` 從接受函式改成型別參數。原本的函式要包成實作 `ErrorRenderer` 的型別（通常是 `#[derive(Injectable)]` 的 unit struct），參數 `&RouteContext` 改成 `Option<&RouteContext>`。
- renderer 不能 panic：它也在 panic 處理裡執行，自己 panic 時連線會中斷。
- 讀 `HttpError::in_response` 自行重新渲染 404、405、panic 的 middleware 不再需要。
- OpenAPI 文件仍以 problem+json 描述錯誤回應（[ADR-0006](0006-openapi-inference.md)）；換掉格式時用 `OpenApiConfig::modify` 改寫。
