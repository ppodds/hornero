# `hornero-core` API 參考

`hornero-core` 是 hornero 的核心：DI 容器、模組系統、HTTP pipeline、生命週期與錯誤型別。應用程式通常不直接依賴它，而是透過 [`hornero`](hornero.md) facade 使用，所有項目都以 `hornero::` 開頭 re-export。

唯一的 feature 是 `multipart`（`hornero` 的同名 feature 會開啟它）：開啟 axum 的 `multipart` feature，讀取 `Multipart` 的錯誤經 `?` 轉換時保留 axum 的狀態碼，見 [`HttpError`](#httperror) 的 `From<E>`。

| 分類 | 項目 |
|---|---|
| [應用程式](#應用程式) | `Hornero`、`App` |
| [模組](#模組) | `Module`、`ModuleDef`、`Provide`、`Identity`、`ModuleKey` |
| [Provider](#provider) | `Injectable`、`Scope`、`hooks`、`LifecycleFn`、`ProviderDef`、`FactoryFn`、`bind!`、`Key`、`Dependency`、`Qualified`、`Resolver` |
| [HTTP](#http) | `Controller`、`ControllerAttrs`、`ControllerDef`、`RouteDef`、`RouteHandler`、`Extractor`、`Extracted`、`Guard`、`GuardContext`、`Interceptor`、`CallHandler`、`ExceptionFilter`、`ErrorRenderer`、`ProblemJson`、`AppGuard`、`AppInterceptor`、`AppFilter`、`AppMiddleware`、`Middleware`、`RouteContext`、`Metadata`、`Routes`、`RouteInfo`、`EnhancerInfo` |
| [錯誤](#錯誤) | `HttpError`、`BootError`、`ShutdownError`、`Problem` |
| [生命週期](#生命週期) | `Lifecycle`、`Hook`、`Shutdown` |
| [工具型別](#工具型別) | `BoxError`、`BoxFuture` |

---

## 應用程式

### `Hornero`

```rust,ignore
pub struct Hornero { /* ... */ }
```

應用程式的 builder：根模組，加上全域 enhancer、layer 與 override。所有設定方法都取得並回傳 `self`。

| 方法 | 說明 |
|---|---|
| `fn new(root: impl Module) -> Hornero` | 以根模組建立 builder |
| `fn global_prefix(self, prefix: impl Into<String>) -> Self` | 所有 controller 路由與 mount 的路徑前綴，例如 `/api` |
| `fn shutdown_timeout(self, timeout: Duration) -> Self` | `serve`（與 `listen`）在關機開始後等待進行中 request 的上限，預設 10 秒；逾時或收到第二次 SIGINT/SIGTERM 就取消仍在執行的 request（client 收到 503，或串流 body 被切斷），仍會執行關閉 hook。`Duration::MAX` 表示無限等待 |
| `fn guard<G: Guard + Injectable>(self) -> Self` | 全域 guard，在根模組解析；在模組宣告的 [`AppGuard`](#appguardappinterceptorappfilterappmiddleware) 以及 controller、handler 的 guard 之前執行 |
| `fn interceptor<I: Interceptor + Injectable>(self) -> Self` | 全域 interceptor，包住模組宣告的 `AppInterceptor` 以及 controller、handler 的 interceptor |
| `fn filter<F: ExceptionFilter + Injectable>(self) -> Self` | 全域 exception filter；在 handler 與 controller 層級都沒有處理該錯誤型別的 filter 時才比對，比模組宣告的 `AppFilter` 先比對 |
| `fn error_renderer<R: ErrorRenderer + Injectable>(self) -> Self` | 應用的錯誤格式（見 [`ErrorRenderer`](#errorrenderer)），在根模組解析；渲染 hornero 回應的每一個錯誤，包括 404、405、panic 與關機的 503；預設 problem+json。再呼叫一次會取代前一個 |
| `fn middleware<M: Middleware + Injectable>(self) -> Self` | 全域 DI middleware，在根模組解析，包住所有路由與 404 fallback；在模組宣告的 [`AppMiddleware`](#appguardappinterceptorappfilterappmiddleware) 外層，先註冊的在外層 |
| `fn layer<L>(self, layer: L) -> Self` | 包住整個應用的 tower layer；先加的在外層 |
| `fn override_provider<T: ?Sized>(self, value: Arc<T>) -> Self` | 以 `value` 取代所有 `T` 的 provider；原本的依賴不再需要 |
| `fn override_value<T>(self, value: T) -> Self` | 同上，傳值 |
| `fn override_with(self, def: ProviderDef) -> Self` | 以任意 `ProviderDef` 取代所有 `def.key()` 的 provider；取代帶 qualifier 的 provider 也用它：`override_with(ProviderDef::value(fake).qualified::<Primary>())`。同一個 key 註冊多次時，最後註冊的生效，被取代的不會回報為 `UnusedOverride` |
| `fn override_guard<G>(self, guard: impl Guard) -> Self` | 以任意 `Guard` 取代所有用到 guard `G` 的地方；`G` 的 `applies` 仍決定它在哪些路由上執行。替換品不產生 `G` 的 proof：要替換 [`ProofGuard`](#trait-proofguard-與-guardedg) 請用 `override_proof` |
| `fn override_proof<G: ProofGuard>(self, proof: G::Proof) -> Self` | 以一個每次都放行、proof 固定是 `proof` 的 guard 取代 `G`：`Guarded<G>` 拿到 `proof`，`requires` 它的 guard 也讀得到 |
| `fn override_interceptor<I>(self, interceptor: impl Interceptor) -> Self` | 同上，interceptor |
| `fn override_filter<F>(self, filter: impl ExceptionFilter) -> Self` | 同上，exception filter |
| `fn override_middleware<M>(self, middleware: impl Middleware) -> Self` | 同上，DI middleware：`Hornero::middleware`、模組的 `middleware` 與 `AppMiddleware<M>` 註冊的都會被替換，原本 middleware 的依賴不再需要 |
| `fn override_error_renderer<R>(self, renderer: impl ErrorRenderer) -> Self` | 以任意 `ErrorRenderer` 取代 `error_renderer::<R>()` 註冊的 renderer；沒有註冊 `R` 時是 `UnusedOverride` |
| `fn override_extractor<E: Extractor>(self, extractor: impl Extractor<Output = E::Output>) -> Self` | 以 `Output` 相同的任意 `Extractor` 取代所有 `Extracted<E>` 參數 |
| `fn routes(&self) -> Result<Routes, BootError>` | 列出所有 controller 路由（見 [`Routes`](#routesrouteinfo-與-enhancerinfo)），和 `validate` 一樣驗證依賴圖與路由、不建構任何東西；產生 API 文件用 |
| `fn validate(&self) -> Result<(), BootError>` | 只驗證依賴圖與路由，不建構任何東西。路由衝突用 dry-run 組裝 router 來檢查（controller 路由用佔位 handler，`mount_router` 用真正的 router），所以 axum 自己會拒絕的衝突（例如 mount 與 controller 路由重疊）在這裡就會找到；需要 DI 的 `mount(..)` factory 只有 `build` 檢查得到 |
| `async fn build(self) -> Result<App, BootError>` | 驗證、建構所有 singleton、組出 router，再執行 `on_module_init` 與 `on_application_bootstrap`。建構之後任何一步失敗，都會觸發 `Shutdown` 並對已建構的有 hook 的 singleton 執行 `on_module_destroy` 與 `on_application_shutdown`（反向依賴順序），清理失敗接在原本的問題之後 |
| `async fn listen(self, addr: impl ToSocketAddrs) -> Result<(), BoxError>` | `build` 之後呼叫 [`App::listen`](#app)：綁定 `addr`、serve 到收到 SIGINT / SIGTERM 或 `Shutdown::trigger`，最後執行關閉 hook；位址無法綁定時先執行關閉 hook 再回傳錯誤。位址要從設定讀取時（build 之後才知道），改成自己 `build` 再呼叫 `App::listen` |

`layer` 的完整 bound 與 axum 的 `Router::layer` 相同：`L: Layer<Route> + Clone + Send + Sync + 'static`，且 `L::Service` 是回應為 `IntoResponse`、錯誤為 `Infallible` 的 `Service<Request>`。

```rust
use hornero::prelude::*;
use tower_http::trace::TraceLayer;

#[derive(Injectable)]
struct AllowAll;

impl Guard for AllowAll {
    async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
        Ok(())
    }
}

#[module]
struct AppModule;

let hornero = Hornero::new(AppModule)
    .global_prefix("/api")
    .guard::<AllowAll>()
    .layer(TraceLayer::new_for_http());

hornero.validate().unwrap();
```

### `App`

```rust,ignore
pub struct App { /* ... */ }
```

已啟動的應用：所有 singleton 都已建構，`on_module_init` 與 `on_application_bootstrap` 都已執行。標了 `#[must_use]`：請 `listen`、`serve` 或 `close` 它，直接 drop 不會執行關閉 hook。

| 方法 | 說明 |
|---|---|
| `fn router(&self) -> Router` | 組好的 axum `Router`（clone 成本很低） |
| `fn routes(&self) -> &Routes` | 所有 controller 路由，與 `Hornero::routes` 相同 |
| `fn shutdown_handle(&self) -> Shutdown` | 應用的 `Shutdown`；呼叫 `trigger()` 會停止 `serve` |
| `fn get<T: ?Sized>(&self) -> Option<Arc<T>>` | 依型別取得 singleton：根模組看得到的那個，或整個應用唯一的那個。service locator，只用於測試與啟動程式碼（例如讀取要綁定的位址）；handler 與 provider 一律宣告依賴 |
| `fn get_qualified<T: ?Sized, Q>(&self) -> Option<Arc<T>>` | 同上，取得以 qualifier `Q` 註冊的 `T` |
| `async fn listen(self, addr: impl ToSocketAddrs) -> Result<(), BoxError>` | 綁定 `addr`、記錄位址，再 `serve`。位址無法綁定時，先 `close`（執行關閉 hook，init hook 啟動的東西不會遺留）再回傳錯誤：一個與綁定錯誤同 `ErrorKind` 的 `io::Error`，關閉 hook 也失敗時它的 `source()` 是 `ShutdownError`。給 build 之後才知道位址的應用用，例如從設定讀取（`app.get::<ServerConfig>()`）。先 build 再綁定是刻意的：port 一開就會通過 TCP health check，應用卻還沒啟動完 |
| `async fn serve(self, listener: TcpListener) -> Result<(), BoxError>` | 在 `listener` 上 serve，處理 graceful shutdown，最後執行關閉 hook；handler 可以使用 `ConnectInfo<SocketAddr>`；等待進行中 request 的時間受 `Hornero::shutdown_timeout` 限制 |
| `async fn close(self) -> Result<(), ShutdownError>` | 觸發 `Shutdown`，再依反向依賴順序執行 `on_module_destroy` 與 `on_application_shutdown`；即使有 hook 失敗也會全部執行 |

---

## 模組

### `trait Module`

```rust,ignore
pub trait Module: Any + Send + Sync {
    fn define(&self, m: &mut ModuleDef);
    fn identity(&self) -> Identity { Identity::Auto }
    fn name(&self) -> String { /* 型別名稱 */ }
}
```

封裝的單位。`#[module]` 會產生這個 impl。

| 方法 | 說明 |
|---|---|
| `define` | 用 `ModuleDef` 描述模組內容。可能被呼叫多次（`validate` 與 `build`），所以不要做 I/O |
| `identity` | 同一型別的多次 import 是否為同一個模組，見 [`Identity`](#identity)。預設 `Identity::Auto` |
| `name` | 錯誤訊息與路由表中的名稱，預設是不含路徑的型別名稱 |

見 [模組](../guide/03-modules.md)。

### `ModuleDef`

```rust,ignore
pub struct ModuleDef { /* ... */ }
```

傳給 `Module::define` 的 builder。每個方法都回傳 `&mut Self`，可以串接。

| 方法 | 說明 |
|---|---|
| `fn global(&mut self)` | 讓本模組的 exports 對所有模組可見 |
| `fn import(&mut self, module: impl Module)` | import 一個模組 |
| `fn provide<T: Provide>(&mut self)` | 註冊 class provider（任何 `Injectable` 型別；`Qualified<T, Q>` 以 qualifier `Q` 註冊 `T`），或全域 enhancer token，例如 `AppGuard<G>`、`AppMiddleware<M>`；見 [`Provide`](#trait-provide) |
| `fn provide_value<T>(&mut self, value: T)` | 註冊固定值（`useValue`） |
| `fn provide_arc<T: ?Sized>(&mut self, value: Arc<T>)` | 註冊固定的 `Arc`，可以是 `Arc<dyn Trait>` |
| `fn factory<Args, F: FactoryFn<Args>>(&mut self, f: F)` | 註冊 async factory，參數是注入的 [`Dependency`](#trait-dependency)（`Arc<T>`、`Qualified<T, Q>` 或它們的 `Option`） |
| `fn provider(&mut self, def: ProviderDef)` | 註冊任意 `ProviderDef`（例如 `bind!` 的結果） |
| `fn controller<C: Controller>(&mut self)` | 註冊 controller |
| `fn export<T: ?Sized>(&mut self)` | export 一個 provider：本模組提供的，或 import 進來的（轉出） |
| `fn export_qualified<T: ?Sized, Q>(&mut self)` | 同上，export 以 qualifier `Q` 註冊的 `T` |
| `fn export_module<M: Module>(&mut self)` | 轉出型別為 `M` 的 import 的所有 exports，不論是哪個值（`for_root(..)` 也可以）；與自己 export 的 local provider 同型別時 local 優先，幾個轉出來源（包括同一模組型別的幾個實例）指向不同 provider 時是 `AmbiguousReexport` 啟動錯誤 |
| `fn middleware<M: Middleware + Injectable>(&mut self)` | 只包住本模組 controller 與 mount 的路由的 DI middleware，包括 mount 在非 `/` 前綴的 router 自己的 fallback；交給應用 fallback 的 request（包括掛在 `/` 的 router 的 fallback）不經過它。要從模組包住整個應用，用 `provide::<AppMiddleware<M>>()` |
| `fn layer<L>(&mut self, layer: L)` | 只包住本模組 controller 與 mount 的路由的 tower layer；fallback 的範圍同上 |
| `fn mount_router(&mut self, path: impl Into<String>, router: Router)` | 掛進一個 axum `Router`（L0） |
| `fn mount<Args, F>(&mut self, path: impl Into<String>, f: F)` | 掛進一個由 factory 產生的 `Router`；`F: FactoryFn<Args, Output = Router>` |

```rust
use hornero::prelude::*;

#[derive(Injectable)]
struct UserService;

struct UsersModule;

impl Module for UsersModule {
    fn define(&self, m: &mut ModuleDef) {
        m.provide::<UserService>()
            .provide_value(42_u32)
            .export::<UserService>();
    }
}

Hornero::new(UsersModule).validate().unwrap();
```

### `trait Provide`

```rust,ignore
pub trait Provide: 'static {
    fn register(m: &mut ModuleDef);
}

impl<T: Injectable> Provide for T { /* m.provider(ProviderDef::injectable::<T>()) */ }
impl<T: Injectable, Q> Provide for Qualified<T, Q> { /* m.provider(ProviderDef::injectable::<T>().qualified::<Q>()) */ }
impl<G: Guard + Injectable> Provide for AppGuard<G> { /* ... */ }
impl<I: Interceptor + Injectable> Provide for AppInterceptor<I> { /* ... */ }
impl<F: ExceptionFilter + Injectable> Provide for AppFilter<F> { /* ... */ }
impl<M: Middleware + Injectable> Provide for AppMiddleware<M> { /* ... */ }
```

`ModuleDef::provide::<T>()` 與 `#[module(providers = [T])]` 接受的型別。一般的 `Injectable` 型別註冊成 class provider；[`Qualified<T, Q>`](#qualified) 把 `T` 註冊在 qualifier `Q` 之下；[`AppGuard<G>`、`AppInterceptor<I>`、`AppFilter<F>`、`AppMiddleware<M>`](#appguardappinterceptorappfilterappmiddleware) 則註冊全域 enhancer。型別沒有實作 `Injectable` 時，編譯錯誤是「`` `T` is not injectable ``」。

### `Identity`

```rust,ignore
pub enum Identity {
    Auto,
    Type,
    Instance,
    Key(ModuleKey),
}
```

`Module::identity` 的回傳值：同一型別的多次 import 中，哪些是同一個模組（只定義一次）。

| 變體 | 說明 |
|---|---|
| `Auto` | 預設。零大小的模組（沒有欄位，或只有 `PhantomData`）以型別為身分；帶資料的模組只能 import 一次，第二次是 `Problem::UndeclaredModuleIdentity` |
| `Type` | 同型別的 import 都是同一個模組，以第一個為準 |
| `Instance` | 每次 import 都是獨立的模組，同 Nest 的 `forRoot()`。不能直接或間接再 import 自己的型別（回報為 `CircularImport`） |
| `Key(ModuleKey)` | 同型別、key 相等的 import 是同一個模組，以第一個為準。以 `Identity::key` 建立 |

| 方法 | 說明 |
|---|---|
| `fn key<K: Eq + Send + Sync + 'static>(key: K) -> Identity` | `Identity::Key`：以 `==` 比較 key。key 要涵蓋所有會讓兩次 import 不同的欄位 |

`ModuleKey` 是型別抹除後的 key，實作了 `PartialEq`。

---

## Provider

### `trait Injectable`

```rust,ignore
pub trait Injectable: Send + Sync + Sized + 'static {
    const SCOPE: Scope = Scope::Singleton;
    const LIFECYCLE: Option<LifecycleFn<Self>> = None;

    fn dependencies() -> Vec<Key>;
    fn construct(resolver: &Resolver) -> impl Future<Output = Result<Self, BoxError>> + Send;
    fn describe(_meta: &mut Metadata) {}
}
```

容器知道如何建構的型別。通常由 `#[derive(Injectable)]` 或 `#[injectable]` 產生。

| 項目 | 說明 |
|---|---|
| `SCOPE` | 這個 provider 的 scope |
| `LIFECYCLE` | 生命週期 hook，用 `hornero::hooks::<Self>()` 啟用 |
| `dependencies()` | 依賴的 `Key`，順序與 `construct` 取用的順序一致；帶 qualifier 的依賴寫 `Key::of::<T>().qualified::<Q>()`，可選的依賴加上 `.optional()` |
| `construct(resolver)` | 從 `resolver` 取得依賴並建構實例；可以用 `async fn` 實作 |
| `describe(meta)` | 型別當作 guard、interceptor、filter 或 middleware 使用時描述自己的 metadata，從路由表的 [`EnhancerInfo::meta`](#routesrouteinfo-與-enhancerinfo) 讀回；預設什麼都不放。開啟 `hornero` 的 `openapi` feature 時，`#[derive(Injectable)]` 會替實作 `ApiSecurity` 的 guard 填入 security scheme、替實作 `ApiErrors` 的 filter 填入錯誤回應；手寫的 impl 呼叫 `hornero_openapi::describe_security::<Self>(meta)` 或 `describe_errors::<Self>(meta)` |

```rust
use hornero::{BoxError, Injectable, Key, Resolver};
use hornero::prelude::*;

struct Clock;

struct Greeter {
    clock: Arc<Clock>,
}

impl Injectable for Greeter {
    fn dependencies() -> Vec<Key> {
        vec![Key::of::<Clock>()]
    }

    async fn construct(resolver: &Resolver) -> Result<Self, BoxError> {
        Ok(Greeter { clock: resolver.get()? })
    }
}
```

### `enum Scope`

```rust,ignore
pub enum Scope { Singleton, Transient }
```

| 變體 | 說明 |
|---|---|
| `Singleton` | 整個應用一個。預設值 |
| `Transient` | 每個依賴它的元件各一個 |

所有實例都在啟動時建構。實作了 `Clone`、`Copy`、`Debug`、`PartialEq`、`Eq`、`Hash`。見 [Scope](../guide/06-scopes.md)。

### `hooks` 與 `LifecycleFn`

```rust,ignore
pub const fn hooks<T: Lifecycle>() -> Option<LifecycleFn<T>>;
pub type LifecycleFn<T> = fn(&Arc<T>) -> Arc<dyn ErasedLifecycle>;
```

手寫 `Injectable` 時啟用生命週期 hook：`const LIFECYCLE: Option<LifecycleFn<Self>> = hornero::hooks::<Self>();`。`#[inject(hooks)]` 會產生這一行。

### `ProviderDef`

```rust,ignore
pub struct ProviderDef { /* ... */ }
```

type-erased 的 provider 註冊：滿足哪個 key、依賴什麼、如何建構。每種註冊寫法最後都會產生一個 `ProviderDef`。實作了 `Clone`。

| 建構方式 | 說明 |
|---|---|
| `fn injectable<T: Injectable>() -> ProviderDef` | class provider |
| `fn bind<D: ?Sized, I: Injectable>(coerce: fn(Arc<I>) -> Arc<D>) -> ProviderDef` | 建構 `I`，以 `Arc<D>` 提供；`bind!` 會寫好 `coerce` |
| `fn value<T>(value: T) -> ProviderDef` | 固定值。只有這一個實例，不能是 `Scope::Transient` |
| `fn from_arc<T: ?Sized>(value: Arc<T>) -> ProviderDef` | 固定的 `Arc`，可以是 `Arc<dyn Trait>`；和 `value` 一樣不能是 transient |
| `fn factory<Args, F: FactoryFn<Args>>(f: F) -> ProviderDef` | async factory，參數是注入的 [`Dependency`](#trait-dependency) |
| `fn from_fn<T: ?Sized, F, Fut>(deps: Vec<Key>, f: F) -> ProviderDef` | 最底層：明確列出依賴，`f: Fn(Resolver) -> Fut`，`Fut: Future<Output = Result<Arc<T>, BoxError>>` |

| Builder 與存取 | 說明 |
|---|---|
| `fn scope(self, scope: Scope) -> Self` | 設定 scope。`value` 或 `from_arc` 的 provider 最後是 `Scope::Transient` 時，啟動時回報 `Problem::InvalidProvider`：每個使用者會共用那一個實例 |
| `fn qualified<Q: 'static>(self) -> Self` | 以 qualifier `Q` 註冊，讓同一個模組可以有多個同型別的 provider；使用方以 `#[inject(qualifier = Q)]` 或 [`Qualified<T, Q>`](#qualified) 指定 |
| `fn with_hooks<T: Lifecycle>(self) -> Self` | 為型別為 `T` 的 factory 或 value provider 啟用 hook；`T` 必須是這個 provider 的型別（qualifier 不影響），否則啟動時回報 `Problem::InvalidProvider` |
| `fn key(&self) -> Key` | 這個 provider 滿足的 key |
| `fn dependencies(&self) -> &[Key]` | 依賴的 key |

```rust
use hornero::{Key, ProviderDef};
use hornero::prelude::*;

struct Config(&'static str);
struct Client(String);

let def = ProviderDef::factory(|config: Arc<Config>| async move {
    Ok::<_, BoxError>(Client(config.0.to_owned()))
})
.scope(Scope::Transient);

assert_eq!(def.key(), Key::of::<Client>());
assert_eq!(def.dependencies(), [Key::of::<Config>()]);

struct Primary;
let primary = ProviderDef::value(Config("primary")).qualified::<Primary>();
assert_eq!(primary.key(), Key::of::<Config>().qualified::<Primary>());
```

### `trait FactoryFn`

```rust,ignore
pub trait FactoryFn<Args>: Send + Sync + 'static {
    type Output: Send + Sync + 'static;
    fn dependencies() -> Vec<Key>;
    fn call(&self, resolver: &Resolver) -> BoxFuture<'static, Result<Self::Output, BoxError>>;
}
```

可以當 factory 的 closure：`Fn(A1, ..., An) -> impl Future<Output = Result<T, E>>`，`n` 為 0 到 8，`E: Into<BoxError>`。每個 `Ai` 都是一個 [`Dependency`](#trait-dependency)（`Arc<T>`、`Qualified<T, Q>` 或它們的 `Option`），`Output` 是 `T`。整合 crate 用它實作 `for_root_with` 這類 API（見 [自製整合 crate](../guide/13-without-macros.md#自製整合-crate)）。

| 項目 | 說明 |
|---|---|
| `Output` | factory 產生的型別 |
| `dependencies()` | 每個參數的 `Dependency::key()` |
| `call(resolver)` | 從 `resolver` 取出參數並啟動 factory |

### `bind!`

```rust,ignore
bind!(dyn Trait => Implementation)
```

產生 `ProviderDef::bind::<dyn Trait, Implementation>(...)`：建構 `Implementation`，以 `Arc<dyn Trait>` 提供。在 `#[module(providers = [...])]` 中可以直接使用。

```rust
use hornero::prelude::*;

trait Clock: Send + Sync {}

#[derive(Injectable)]
struct SystemClock;

impl Clock for SystemClock {}

let def = hornero::bind!(dyn Clock => SystemClock);
assert_eq!(def.key(), hornero::Key::of::<dyn Clock>());
```

### `Key`

```rust,ignore
pub struct Key { /* ... */ }
```

以型別識別 provider，可以再加上一個 qualifier 型別。hornero 沒有字串 token：qualifier 是任意的 marker 型別。`T` 可以是 unsized，所以 `Key::of::<dyn Repo>()` 是合法的 key。

| 方法 | 說明 |
|---|---|
| `fn of<T: ?Sized + 'static>() -> Key` | 型別 `T` 的 key |
| `fn qualified<Q: 'static>(self) -> Key` | 同一個型別，加上 qualifier `Q` |
| `fn optional(self) -> Key` | 標記為可選的依賴：沒有任何 provider 時，使用方拿到 `None`，而不是驗證失敗 |
| `fn is_optional(&self) -> bool` | 是否為可選的依賴 |
| `fn type_id(&self) -> TypeId` | 型別的 `TypeId` |
| `fn type_name(&self) -> &'static str` | 完整的 `std::any::type_name` |
| `fn short_name(&self) -> String` | 去掉模組路徑的型別名稱，用於錯誤訊息；有 qualifier 時是 `Pool@Primary` |

以型別與 qualifier 的 `TypeId` 比較相等與雜湊；`optional` 只描述依賴怎麼被要求，不影響比較。`Display` 輸出 `short_name`，`Debug` 輸出完整名稱。

```rust
use hornero::Key;

struct Pool;
struct Primary;
struct Replica;

let primary = Key::of::<Pool>().qualified::<Primary>();
assert_ne!(primary, Key::of::<Pool>());
assert_ne!(primary, Key::of::<Pool>().qualified::<Replica>());
assert_eq!(primary.to_string(), "Pool@Primary");
assert_eq!(Key::of::<Pool>().optional(), Key::of::<Pool>());
```

### `trait Dependency`

```rust,ignore
pub trait Dependency: Sized + 'static {
    fn key() -> Key;
    fn resolve(resolver: &Resolver) -> Result<Self, BoxError>;
}
```

要求一個 provider 的方式：factory 的參數型別，以及 `Resolver::resolve` 接受的型別。

| 型別 | `key()` | 取得 |
|---|---|---|
| `Arc<T>` | `Key::of::<T>()` | `T` 的 provider |
| `Qualified<T, Q>` | `Key::of::<T>().qualified::<Q>()` | 以 qualifier `Q` 註冊的 `T` |
| `Option<D>` | `D::key().optional()` | 沒有任何 provider 時是 `None` |

可選的依賴只在「看不到任何 provider」時是 `None`。有多個來源（歧義）仍然是 bootstrap 錯誤。

### `Qualified`

```rust,ignore
pub struct Qualified<T: ?Sized, Q> { /* Arc<T> */ }
```

以 qualifier `Q` 註冊的 `T`，Nest 的 `@Inject(TOKEN)`。qualifier 是 marker 型別，所以打錯字是編譯錯誤，而不是找不到 provider。實作了 `Deref<Target = T>`、`Clone`，`Debug`（`T: Debug` 時），以及 `From<Qualified<T, Q>> for Arc<T>`。

| 方法 | 說明 |
|---|---|
| `fn new(value: Arc<T>) -> Qualified<T, Q>` | 包裝一個實例 |
| `fn into_inner(self) -> Arc<T>` | 取出共用的實例 |

`Qualified<T, Q>` 出現在三個地方：factory 參數（取得依賴）、`ModuleDef::provide` 與 `#[module(providers = [..])]`（以 qualifier 註冊 class provider），以及 `#[module(exports = [..])]`（export 帶 qualifier 的 provider）。`#[derive(Injectable)]` 的欄位與建構函式參數則維持 `Arc<T>`，改用 `#[inject(qualifier = Q)]`。見 [同一個型別要多個實例](../guide/02-providers.md#同一個型別要多個實例)。

```rust
use hornero::prelude::*;
use hornero::ProviderDef;

struct Url(&'static str);
struct Primary;
struct Replica;
struct Urls(String);

struct AppModule;

impl Module for AppModule {
    fn define(&self, m: &mut ModuleDef) {
        m.provider(ProviderDef::value(Url("primary")).qualified::<Primary>())
            .provider(ProviderDef::value(Url("replica")).qualified::<Replica>())
            .factory(|primary: Qualified<Url, Primary>, replica: Option<Qualified<Url, Replica>>| async move {
                let replica = replica.map_or("none", |url| url.0);
                Ok::<_, BoxError>(Urls(format!("{} {replica}", primary.0)))
            });
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = Hornero::new(AppModule).build().await.unwrap();
assert_eq!(app.get::<Urls>().unwrap().0, "primary replica");
assert_eq!(app.get_qualified::<Url, Replica>().unwrap().0, "replica");
# }
```

### `Resolver`

```rust,ignore
pub struct Resolver { /* ... */ }
```

把已建構好的依賴交給正在建構的 provider。它只裝著 provider 宣告過的依賴。

| 方法 | 說明 |
|---|---|
| `fn get<T: ?Sized>(&self) -> Result<Arc<T>, BoxError>` | 取得依賴；`T` 沒有宣告在 `dependencies()` 裡時回傳錯誤 |
| `fn resolve<D: Dependency>(&self) -> Result<D, BoxError>` | 取得任何 [`Dependency`](#trait-dependency)：`resolve::<Qualified<T, Q>>()`、`resolve::<Option<Arc<T>>>()`；同樣只能取得宣告過的依賴 |
| `fn owner(&self) -> &str` | 正在建構的 provider 名稱 |

宣告為可選、但沒有任何 provider 的依賴，用 `get` 取得會回傳錯誤，要用 `resolve::<Option<_>>()`。

---

## HTTP

### `trait Controller` 與 `trait ControllerAttrs`

```rust,ignore
pub trait Controller: Injectable {
    fn routes(c: &mut ControllerDef<Self>);
}

pub trait ControllerAttrs: Sized {
    fn configure(c: &mut ControllerDef<Self>);
}
```

`Controller` 是一組由可注入 struct 支撐的路由，由 `#[routes]` 產生，或手寫。`ControllerAttrs` 是 `#[controller(...)]` 產生的 controller 層級設定（前綴、enhancer、metadata），`#[routes]` 產生的 `routes` 會先呼叫它。手寫 controller 不需要實作 `ControllerAttrs`。

### `ControllerDef<C>`

```rust,ignore
pub struct ControllerDef<C> { /* ... */ }
```

傳給 `Controller::routes` 的 builder。

| 方法 | 說明 |
|---|---|
| `fn prefix(&mut self, prefix: impl Into<String>) -> &mut Self` | 所有路由共用的路徑前綴 |
| `fn guard<G: Guard + Injectable>(&mut self) -> &mut Self` | controller 層級的 guard |
| `fn interceptor<I: Interceptor + Injectable>(&mut self) -> &mut Self` | controller 層級的 interceptor |
| `fn filter<F: ExceptionFilter + Injectable>(&mut self) -> &mut Self` | controller 層級的 exception filter |
| `fn meta<T: Send + Sync + 'static>(&mut self, value: T) -> &mut Self` | controller 層級的 metadata；handler 層級的同型別值優先 |
| `fn route<H, Args>(&mut self, method: Method, path: impl Into<String>, name: &'static str, handler: H) -> &mut RouteDef` | 註冊路由；`H: RouteHandler<C, Args>` |
| `fn get` / `post` / `put` / `patch` / `delete` / `head` / `options(&mut self, path, name, handler) -> &mut RouteDef` | `route` 的簡寫，對應 `#[get]`、`#[post]`、`#[put]`、`#[patch]`、`#[delete]`、`#[head]`、`#[options]` |

### `RouteDef`

```rust,ignore
pub struct RouteDef { /* ... */ }
```

一條已註冊的路由，用來加上 handler 層級的 enhancer 與 metadata。

| 方法 | 說明 |
|---|---|
| `fn guard<G: Guard + Injectable>(&mut self) -> &mut Self` | handler 層級的 guard，在 controller 的 guard 之後執行 |
| `fn interceptor<I: Interceptor + Injectable>(&mut self) -> &mut Self` | handler 層級的 interceptor，最內層 |
| `fn filter<F: ExceptionFilter + Injectable>(&mut self) -> &mut Self` | handler 層級的 filter，優先於 controller 與全域的 |
| `fn meta<T: Send + Sync + 'static>(&mut self, value: T) -> &mut Self` | handler 層級的 metadata |

### `trait RouteHandler`

```rust,ignore
pub trait RouteHandler<C, Args>: Clone + Send + Sync + 'static { /* 只有 hornero 內部使用的方法 */ }
```

可以當 handler 的 closure：`Fn(Arc<C>, T1, ..., Tn) -> impl Future<Output: IntoResponse>`，`n` 為 0 到 12，`T1..Tn-1` 實作 `FromRequestParts<()>` 或是 `Extracted<E>`，`Tn` 還可以實作 `FromRequest<()>`（可以讀取 body）。controller 在啟動時建構，每個 request 拿到的是它的 `Arc` clone。

### `trait Extractor` 與 `Extracted`

```rust,ignore
pub trait Extractor: Send + Sync + 'static {
    type Output: Send + 'static;

    fn extract(
        &self,
        parts: &mut Parts,
    ) -> impl Future<Output = Result<Self::Output, HttpError>> + Send;
}

pub struct Extracted<E: Extractor>(pub E::Output);
```

需要 provider 的 extractor。`Extracted<E>` 是 handler 參數，內容是 `E::Output`，並且 `Deref` 到它。

| 項目 | 說明 |
|---|---|
| 解析 | 路由從 handler 的簽名得知 `E`，在 controller 的模組裡解析：看得到 provider 就用那個實例，否則建立私有的，和 guard 相同。依賴缺少是 `BootError`，手寫路由與 type alias 也一樣 |
| 執行 | 在 guard 與 interceptor 之後，依參數順序，每個參數一次；沒有這個參數的 handler 不會執行它 |
| 錯誤 | `Err` 就是回應，會經過 exception filter |
| body | 不會讀取，後面的參數仍然可以是 `Json<T>` |
| 限制 | `Extracted<E>` 沒有實作 `FromRequestParts`，只能用在 controller handler，也不能包在 `Option` 裡 |
| 替換 | `override_extractor::<E>` 替換 `Extracted<E>` 參數，不影響注入 `E` 的 provider |

見 [需要 provider 的 extractor](../guide/06-scopes.md#需要-provider-的-extractor)。

### `trait Guard` 與 `GuardContext`

```rust,ignore
pub trait Guard: Send + Sync + 'static {
    fn can_activate(&self, ctx: &mut GuardContext<'_>) -> impl Future<Output = Result<(), HttpError>> + Send;
    fn applies(route: &RouteContext) -> bool { true }
    fn requires(guards: &mut RequiredGuards) {}
}

pub struct GuardContext<'a> {
    pub route: &'a RouteContext,
    pub parts: &'a mut Parts,
}
```

決定 request 能否到達 handler。在 middleware 之後、interceptor 之前執行；回傳 `Err` 時中止 request。

| 項目 | 說明 |
|---|---|
| `can_activate` | 回傳 `Ok(())` 放行；`Err(HttpError)` 以該錯誤回應（通常是 401 或 403） |
| `applies` | 這個 guard 在 `route` 上會不會執行，在組裝路由時決定，只看靜態資訊（method、路徑、metadata）。回傳 `false` 的路由不執行它，[`RouteInfo::guards`](#routesrouteinfo-與-enhancerinfo) 也不列出它，所以 OpenAPI 文件不會在那裡列出它的安全性方案與錯誤。`override_guard` 的替換品沿用原本 guard 的 `applies` |
| `requires` | 它讀取哪些 guard 的 proof：呼叫 `guards.proof::<G>()`。這些 guard 必須在同一條路由上、在它之前執行，否則是啟動錯誤 [`MissingGuard`](#enum-problem) |
| `GuardContext::route` | 路由資訊與 metadata |
| `GuardContext::parts` | request head；可以把資料寫進 `parts.extensions` 給後續元件使用 |
| `fn GuardContext::proof<G: ProofGuard>(&self) -> Result<&G::Proof, HttpError>` | 在它之前執行的 `ProofGuard` `G` 的 proof。`G` 沒有執行時是 500，訊息指出缺少哪個 guard；在 `requires` 宣告 `G`，啟動時就會檢查 |

### `trait ProofGuard` 與 `Guarded<G>`

```rust,ignore
pub trait ProofGuard: Send + Sync + 'static {
    type Proof: Clone + Send + Sync + 'static;
    fn check(&self, ctx: &mut GuardContext<'_>) -> impl Future<Output = Result<Self::Proof, HttpError>> + Send;
    fn applies(route: &RouteContext) -> bool { true }
    fn requires(guards: &mut RequiredGuards) {}
}

impl<G: ProofGuard> Guard for G { /* ... */ }

pub struct Guarded<G: ProofGuard>(pub G::Proof);
```

會找到某個東西的 guard：驗證身分的 guard 找到使用者，成員檢查找到呼叫者在群組裡的身分。`check` 通過時回傳 proof，hornero 把它存在 request 裡。每個 `ProofGuard` 都是 `Guard`，註冊方式相同（`#[guards]`、`AppGuard<G>`、`Hornero::guard`）。

| 項目 | 說明 |
|---|---|
| `type Proof` | guard 證明的東西 |
| `check` | `Ok(proof)` 放行；`Err` 以該錯誤回應 |
| `applies`、`requires` | 同 `Guard` |
| `Guarded<G>` | handler 參數：`G` 的 proof。實作了 `Deref<Target = G::Proof>`；`fn into_inner(self) -> G::Proof` 取出。handler 拿它時，啟動會檢查 `G` 在那條路由上執行（`applies` 也算），否則是 [`MissingGuard`](#enum-problem) |

常見做法是替 `Guarded<G>` 取別名，例如 `type CurrentUser = Guarded<SessionGuard>;`。見 [Request pipeline](../guide/05-request-pipeline.md#proofguard-證明的事)。

### `RequiredGuards`

```rust,ignore
pub struct RequiredGuards { /* ... */ }

impl RequiredGuards {
    pub fn proof<G: ProofGuard>(&mut self) -> &mut Self;
}
```

`Guard::requires` 收到的清單。`proof::<G>()` 宣告這個 guard 讀取 `G` 的 proof，所以 `G` 必須在它之前執行。

### `trait Interceptor` 與 `CallHandler`

```rust,ignore
pub trait Interceptor: Send + Sync + 'static {
    fn intercept(&self, ctx: &RouteContext, req: Request, next: CallHandler)
        -> impl Future<Output = Result<Response, HttpError>> + Send;
}

pub struct CallHandler { /* ... */ }

impl CallHandler {
    pub fn handle(self, req: Request) -> impl Future<Output = Result<Response, HttpError>> + Send;
    pub fn from_fn<F, Fut>(inner: F) -> Self
    where
        F: FnOnce(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Response, HttpError>> + Send + 'static;
}
```

包住 handler。`next.handle(req).await` 執行內層的 interceptor、extractor 與 handler（Nest 的 `CallHandler`），回傳 `Result`：`Err` 是錯誤本身，已經過 exception filter 轉換，原始錯誤仍是 source。`?` 把錯誤原樣往外傳，`map_err` 換掉它；不呼叫 `next` 就能直接回應或拒絕。在 guard 之後執行；全域包住 controller，controller 包住 handler。

`CallHandler::from_fn(inner)` 讓 interceptor 不靠應用就能寫單元測試：`handle(req)` 改為呼叫 `inner`，由它回傳 handler 會給的結果。hornero 執行 interceptor 時自己建立 `CallHandler`，應用程式碼不需要用到它。

錯誤到 [renderer](#errorrenderer) 才變成回應，所以只修改 `Ok` 回應的 interceptor 不會影響錯誤回應；要讓錯誤也帶上 header，用 `err.with_header(..)`。

### `trait ExceptionFilter`

```rust,ignore
pub trait ExceptionFilter: Send + Sync + 'static {
    type Error: std::error::Error + Send + Sync + 'static;
    fn catch(&self, err: &Self::Error, ctx: &RouteContext) -> impl Future<Output = HttpError> + Send;
}
```

把一種 domain error 轉成 `HttpError`，相當於 Nest 的 `@Catch(TodoError)`。domain error 由 guard、interceptor、extractor 或 handler 用 `?`（或 `HttpError::from`）拋出；用狀態碼建構的 `HttpError` 與 axum extractor 的 rejection 已經是回答，filter 看不到。filter 執行時 request 已經被消耗，只看得到錯誤與路由；要依 request 呈現錯誤，見 [`HttpError::in_response`](#httperror)。

| 項目 | 說明 |
|---|---|
| `type Error` | 這個 filter 處理的錯誤型別。hornero 以 `downcast_ref` 比對 `?` 轉換的那個錯誤本身，不往 source chain 裡找 |
| `catch` | 回傳 HTTP 錯誤：狀態碼、訊息、細節與 header。原始錯誤成為它的 source（取代回傳值自己設的 source），所以之後 `err.is::<Self::Error>()` 一定成立、5xx 的 log 寫出原因；filter 自己的失敗（例如查詢失敗）請在 filter 裡記錄。回傳值就是最終的回答，即使用 `HttpError::from` 建構，也不會再交給其他 filter。拋出的錯誤外面加的 header（tuple 或 `with_header`）保留到回傳值上，同名時以外面的為準。格式交給 renderer |

**選擇規則**：錯誤離開 handler、extractor 或 interceptor 時（guard 的錯誤在渲染前），依序查看 handler、controller、全域的 filter（先 `Hornero::filter`，再模組宣告的 `AppFilter`），同一層依註冊順序，第一個 `Error` 型別相符的 filter 處理錯誤，其他 filter 不會執行。每個錯誤最多轉換一次。沒有任何 filter 相符時，錯誤是不透露細節的 500，log 寫出它的型別與 `add an ExceptionFilter for it to choose the status`。

```rust
use hornero::prelude::*;

#[derive(Debug)]
struct OutOfStock(u32);

impl std::fmt::Display for OutOfStock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "item {} is out of stock", self.0)
    }
}

impl std::error::Error for OutOfStock {}

#[derive(Injectable)]
struct OutOfStockFilter;

impl ExceptionFilter for OutOfStockFilter {
    type Error = OutOfStock;

    async fn catch(&self, err: &OutOfStock, _ctx: &RouteContext) -> HttpError {
        HttpError::conflict(err.to_string())
    }
}

#[controller("/cart")]
struct CartController;

#[routes]
impl CartController {
    #[post("/{item}")]
    fn add(&self, Path(item): Path<u32>) -> Result<StatusCode, HttpError> {
        let reserved: Result<(), OutOfStock> = Err(OutOfStock(item));
        reserved?; // 拋出 OutOfStock，由 filter 轉成 409
        Ok(StatusCode::NO_CONTENT)
    }
}

#[module(controllers = [CartController])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let hornero = Hornero::new(AppModule).filter::<OutOfStockFilter>();
let app = hornero_testing::TestApp::from_hornero(hornero).build().await.unwrap();
let res = app.client().post("/cart/3").await;
assert_eq!(res.status(), StatusCode::CONFLICT);
assert_eq!(res.json::<serde_json::Value>()["detail"], "item 3 is out of stock");
# }
```

### `trait ErrorStatus`、`StatusFilter` 與 `VariantStatus`

```rust,ignore
pub trait ErrorStatus: std::error::Error + Send + Sync + 'static {
    fn answer(&self) -> HttpError;
    fn statuses() -> &'static [VariantStatus];
}

pub struct StatusFilter<E>(/* ... */);

pub struct VariantStatus {
    pub variant: &'static str,
    pub status: u16,
    pub description: Option<&'static str>,
}
```

狀態碼宣告在錯誤型別上的 domain error。通常用 `#[derive(ErrorStatus)]` 實作：每個 variant 加上 `#[status(code, description = "..", details)]`（struct 加在型別上），見 [錯誤處理](../guide/08-errors.md#errorstatus狀態碼寫在錯誤型別上)。

| 項目 | 說明 |
|---|---|
| `answer` | 這個錯誤的回答。derive 產生的：4xx 的訊息是 `Display`，5xx 是 `internal server error`；有 `details` 的 variant 把唯一的欄位當成 `with_details` 的值（422 的必須是 `Vec<FieldError>`，5xx 不接受 `details`） |
| `statuses` | 每個 variant 的狀態碼與文件說明，給 `#[raises]` 與 OpenAPI 文件使用 |
| `VariantStatus::variant` | variant 名稱；struct 是型別名稱 |
| `VariantStatus::status` | 狀態碼 |
| `VariantStatus::description` | `#[status(.., description = "..")]`，文件裡這個狀態碼的說明 |
| `VariantStatus::details` | 是否有 `details`：回答把欄位放在 `errors`。422 有它時，文件記成 `ValidationProblem` |
| `StatusFilter<E>` | 以 `E::answer` 轉換 `E` 的 exception filter。以 `AppFilter<StatusFilter<E>>` 註冊，或在 controller 寫 `#[filters(StatusFilter<E>)]` |

`#[raises(E::Variant, ..)]`（hornero-macros）在 handler 或 controller 上宣告這條路由會拋出的錯誤，給 OpenAPI 文件使用；variant 寫錯是編譯錯誤。

### `ErrorRenderer`

```rust,ignore
pub trait ErrorRenderer: Send + Sync + 'static {
    fn render(&self, err: &HttpError, route: Option<&RouteContext>) -> Response;
}

pub struct ProblemJson;
impl ErrorRenderer for ProblemJson { /* err.render() */ }
```

應用的錯誤格式，用 [`Hornero::error_renderer::<R>()`](#hornero) 註冊（`R: ErrorRenderer + Injectable`），和 `Hornero::guard` 一樣在根模組解析，所以可以注入 provider；沒有註冊時是 `ProblemJson`，也就是 `HttpError::render`（problem+json）。設計見 [ADR-0009](../adr/0009-injectable-error-renderer.md)。

| 項目 | 說明 |
|---|---|
| `fn render(&self, err, route) -> Response` | 收到 filter 轉換之後的錯誤。`route` 是回應它的路由；不屬於任何路由的 404 fallback、405、panic 的 500 與關機逾時的 503 是 `None` |
| 範圍 | guard、interceptor、extractor 與 handler 的錯誤、axum extractor 的 rejection，以及上面四種；middleware 自己產生的回應不經過 renderer |
| 之後 | hornero 把 `err.headers()` 加到回應上，並把錯誤放進回應的 extensions（`HttpError::in_response`、5xx log）。405 的 `Allow` 由 axum 在渲染之後加上，在回應上、不在 `err.headers()` 裡 |
| 同步、不能 panic | 它也在 panic 處理裡執行；需要的資料在建構時注入 |
| `ProblemJson` | 預設格式；自訂 renderer 可以把不處理的錯誤交給 `ProblemJson.render(err, route)` |
| 替換 | `Hornero::override_error_renderer::<R>(..)`、`TestAppBuilder::override_error_renderer::<R>(..)` |

### `AppGuard`、`AppInterceptor`、`AppFilter`、`AppMiddleware`

```rust,ignore
pub struct AppGuard<G>(/* ... */);
pub struct AppInterceptor<I>(/* ... */);
pub struct AppFilter<F>(/* ... */);
pub struct AppMiddleware<M>(/* ... */);
pub struct AppLayer<P>(/* ... */);
```

`AppLayer<P>` 見 [`trait LayerProvider`](#trait-layerprovider-與-applayer)。

在模組裡註冊套用到整個應用的 guard、interceptor、exception filter 與 middleware，相當於 Nest 的 `{ provide: APP_GUARD, useClass: G }`、`APP_INTERCEPTOR`、`APP_FILTER`，以及模組 `configure` 裡的 `consumer.apply(M).forRoutes('*')`。它們是 token 型別，不會被建構，放進 `providers` 或傳給 `ModuleDef::provide` 即可。

`AppMiddleware<M>` 和 `Hornero::middleware::<M>()` 一樣包住整個應用，包括 404 fallback；`ModuleDef::middleware` 則只包住宣告它的模組的路由。

| 規則 | 說明 |
|---|---|
| 解析 | `G` 在宣告它的模組裡解析，可以依賴該模組沒有 export 的 provider；依賴看不到時，啟動時報 `MissingDependency` |
| 順序 | 先執行 `Hornero::guard` 等 builder 上註冊的，再執行模組宣告的；被 import 的模組先於 import 它的模組，同一模組依宣告順序。middleware 也一樣：`Hornero::middleware` 在最外層，接著是被 import 的模組宣告的，再來是 import 它的模組宣告的 |
| 重複 | 同一模組宣告兩次 `AppGuard<G>` 是 `DuplicateEnhancer`；不同模組型別各自宣告會各執行一次；同一模組型別的多個實例（`Identity::Instance` 或不同 key）宣告同一個是 `DuplicateGlobalEnhancer` |
| 替換 | `override_guard::<G>`（`override_interceptor`、`override_filter`、`override_middleware` 同理）同樣會替換這些全域 enhancer |

Rust 沒有 Nest 的 multi-provider，同一個 key 只能註冊一次。每個 `AppGuard<X>` 都是不同的型別，所以一個模組可以註冊任意多個全域 guard。

```rust
use hornero::prelude::*;

/// 只在 AuthModule 內可見。
#[derive(Injectable)]
struct TokenStore;

impl TokenStore {
    fn accepts(&self, token: &str) -> bool {
        token == "secret"
    }
}

#[derive(Injectable)]
struct AuthGuard {
    tokens: Arc<TokenStore>,
}

impl Guard for AuthGuard {
    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        let token = ctx.parts.headers.get("authorization").and_then(|v| v.to_str().ok());
        match token.and_then(|v| v.strip_prefix("Bearer ")) {
            Some(token) if self.tokens.accepts(token) => Ok(()),
            _ => Err(HttpError::unauthorized("missing token")),
        }
    }
}

#[module(providers = [TokenStore, AppGuard<AuthGuard>])]
struct AuthModule;

#[controller("/notes")]
struct NoteController;

#[routes]
impl NoteController {
    #[get("/")]
    fn list(&self) -> &'static str {
        "[]"
    }
}

/// 不知道 AuthModule 的存在，路由仍然受保護。
#[module(controllers = [NoteController])]
struct NotesModule;

#[module(imports = [AuthModule, NotesModule])]
struct AppModule;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let app = hornero_testing::TestApp::new(AppModule).build().await.unwrap();
assert_eq!(app.client().get("/notes").await.status(), StatusCode::UNAUTHORIZED);
assert_eq!(app.client().with_bearer("secret").get("/notes").await.status(), StatusCode::OK);
# }
```

### `trait LayerProvider` 與 `AppLayer`

```rust,ignore
pub trait LayerProvider: Send + Sync + 'static {
    type Layer: Layer<Route> + Clone + Send + Sync + 'static;
    fn layer(&self) -> Self::Layer;
}
```

建立 tower layer 的 provider，給需要依賴的 layer 使用（例如 session store 需要資料庫連線池）。在模組的 `providers` 寫 `AppLayer<P>`：建立應用時，hornero 在宣告它的模組解析 `P`，呼叫一次 `layer()`，把結果套在整個應用外面。

| 項目 | 說明 |
|---|---|
| `type Layer` | bound 與 `Hornero::layer` 相同：`L::Service` 是回應為 `IntoResponse`、錯誤為 `Infallible` 的 `Service<Request>` |
| 位置 | 在 `Hornero::layer` 與全域 middleware 裡面，`CatchPanicLayer` 外面；多個 `AppLayer` 依 `AppGuard` 的順序，先的在外層 |
| 依賴 | `P` 的依賴在宣告的模組裡必須可見，否則是 `MissingDependency` |
| layer 的錯誤 | layer 回的空白錯誤（沒有 body、沒有 `Content-Type` 的 4xx、5xx）在最外層交給 renderer 重新渲染，保留 header。mount 的 axum router 回的空白錯誤也一樣，因為 hornero 分不出它來自 handler 還是 router 裡的 layer；要原樣送出，回應加上 body 或 `Content-Type` |

見 [Request pipeline](../guide/05-request-pipeline.md#需要依賴的-tower-layer)。

### `trait Middleware`

```rust,ignore
pub trait Middleware: Send + Sync + 'static {
    fn handle(&self, req: Request, next: Next) -> impl Future<Output = Response> + Send;
}
```

需要依賴、但與路由無關的 middleware。在 guard 之前執行，不知道是哪條路由。不需要依賴的 middleware 請直接用 tower layer。

| 註冊 | 範圍 |
|---|---|
| `Hornero::middleware::<M>()` | 整個應用（含 404 fallback），在根模組解析 |
| 模組 `providers` 裡的 [`AppMiddleware<M>`](#appguardappinterceptorappfilterappmiddleware) | 整個應用（含 404 fallback），在宣告的模組解析 |
| `ModuleDef::middleware::<M>()`、`#[module(middlewares = [M])]` | 只包住該模組的路由與 mount |

測試時用 `Hornero::override_middleware::<M>(..)` 替換。

### `RouteContext`

```rust,ignore
pub struct RouteContext { /* ... */ }
```

正在處理的路由的靜態資訊，guard、interceptor 與 filter 都看得到。hornero 從路由表建立它；單元測試直接呼叫 guard、interceptor 或 filter 時，用 `new` 與 `with_*` 自己建立（見[測試指南](../guide/09-testing.md#不透過容器的單元測試)）。

| 方法 | 說明 |
|---|---|
| `fn new(method: Method, path: impl Into<String>) -> Self` | 給單元測試用的路由：controller 與 handler 名稱是空字串，沒有 metadata |
| `fn with_controller(self, controller: impl Into<String>) -> Self` | 設定 controller 名稱 |
| `fn with_handler(self, handler: &'static str) -> Self` | 設定 handler 名稱 |
| `fn with_meta<T: Send + Sync + 'static>(self, value: T) -> Self` | 加上 metadata，相當於 `#[meta(..)]`；同型別的值會取代前一個 |
| `fn controller(&self) -> &str` | controller 名稱（不含路徑的型別名稱） |
| `fn handler(&self) -> &'static str` | handler 名稱 |
| `fn method(&self) -> &Method` | HTTP method |
| `fn path(&self) -> &str` | 完整的路徑模式，例如 `/api/todos/{id}` |
| `fn meta<T: Send + Sync + 'static>(&self) -> Option<&T>` | 型別為 `T` 的 metadata；handler 層級優先於 controller 層級 |

### `Metadata`

```rust,ignore
pub struct Metadata { /* ... */ }
```

以型別為 key 的 route metadata 容器，取代 Nest 的 `SetMetadata` 與 `Reflector`。實作了 `Clone` 與 `Default`。

| 方法 | 說明 |
|---|---|
| `fn insert<T: Send + Sync + 'static>(&mut self, value: T)` | 設定型別為 `T` 的值（同型別會被取代） |
| `fn get<T: Send + Sync + 'static>(&self) -> Option<&T>` | 取得型別為 `T` 的值 |

```rust
use hornero::Metadata;

struct Roles(&'static [&'static str]);

let mut meta = Metadata::default();
meta.insert(Roles(&["admin"]));
assert_eq!(meta.get::<Roles>().unwrap().0, ["admin"]);
assert!(meta.get::<String>().is_none());
```

### `Routes`、`RouteInfo` 與 `EnhancerInfo`

```rust,ignore
pub struct Routes { /* ... */ }
pub struct RouteInfo { /* ... */ }
pub struct EnhancerInfo { /* ... */ }
```

應用的所有 controller 路由，模組依 import 順序、路由依註冊順序排列；相當於 Nest 的 Swagger 模組從 metadata 收集的路由清單。清單只由模組圖算出，不建構任何東西：`Hornero::routes()` 在啟動前取得，`App::routes()` 在啟動後取得，provider 與 `mount` factory 也能以內建的 `Arc<Routes>` 注入。[`hornero-openapi`](hornero-openapi.md) 用它產生文件。`mount_router` 與 `mount` 掛上的 axum router 不在清單裡，hornero 不知道它們的路由。三者都實作了 `Clone`。

| `Routes` 的方法 | 說明 |
|---|---|
| `fn prefix(&self) -> &str` | `Hornero::global_prefix` 設定的前綴（已正規化，例如 `/api`），沒有設定時是 `""`；每個 `RouteInfo::path` 都已經包含它 |
| `fn iter(&self) -> std::slice::Iter<'_, RouteInfo>` | 所有路由；`&Routes` 也實作了 `IntoIterator` |
| `fn len(&self) -> usize` | 路由數量 |
| `fn is_empty(&self) -> bool` | 是否沒有任何 controller 路由 |

| `RouteInfo` 的方法 | 說明 |
|---|---|
| `fn method(&self) -> &Method` | HTTP method |
| `fn path(&self) -> &str` | 完整路徑模式，包含 global prefix 與 controller prefix，例如 `/api/todos/{id}` |
| `fn controller(&self) -> &str` | controller 名稱（不含路徑的型別名稱） |
| `fn handler(&self) -> &'static str` | handler 名稱 |
| `fn module(&self) -> &str` | 註冊這個 controller 的模組名稱 |
| `fn meta<T: Send + Sync + 'static>(&self) -> Option<&T>` | 型別為 `T` 的 metadata，與 guard 在 `RouteContext::meta` 看到的相同：handler 層級優先於 controller 層級 |
| `fn guards(&self) -> &[EnhancerInfo]` | 這條路由會執行的 guard，依執行順序：全域的（先 `Hornero::guard`，再模組宣告的 `AppGuard`）、controller 的、handler 的。`applies` 排除這條路由的 guard 不在裡面 |
| `fn filters(&self) -> &[EnhancerInfo]` | 可能轉換這條路由拋出的錯誤的 exception filter，依比對順序（第一個符合錯誤型別的處理）：handler 的、controller 的、全域的（先 `Hornero::filter`，再模組宣告的 `AppFilter`） |
| `fn extractors(&self) -> &[EnhancerInfo]` | handler 要求的 `Extractor`，依參數順序，重複的只列一次 |

| `EnhancerInfo` 的方法 | 說明 |
|---|---|
| `fn name(&self) -> &str` | enhancer 名稱（不含路徑的型別名稱） |
| `fn type_id(&self) -> TypeId` | enhancer 型別的 `TypeId` |
| `fn is<T: 'static>(&self) -> bool` | enhancer 是否為 `T` |
| `fn error_type(&self) -> Option<TypeId>` | exception filter 處理的錯誤型別（`ExceptionFilter::Error`）；其他 enhancer 是 `None` |
| `fn meta<T: Send + Sync + 'static>(&self) -> Option<&T>` | enhancer 用 [`Injectable::describe`](#trait-injectable) 描述自己的 metadata，例如 `hornero-openapi` 從實作 `ApiSecurity` 的 guard 或 extractor 取得的 security scheme，或從實作 `ApiErrors` 的 filter 取得的錯誤回應 |

```rust
use hornero::prelude::*;

#[derive(Injectable)]
struct AuthGuard;

impl Guard for AuthGuard {
    async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
        Ok(())
    }
}

#[controller("/todos")]
#[guards(AuthGuard)]
struct TodoController;

#[routes]
impl TodoController {
    #[get("/{id}")]
    async fn find_one(&self, Path(id): Path<u32>) -> String {
        id.to_string()
    }
}

#[module(controllers = [TodoController])]
struct AppModule;

let routes = Hornero::new(AppModule).global_prefix("/api").routes().unwrap();
let route = routes.iter().next().unwrap();
assert_eq!(route.path(), "/api/todos/{id}");
assert_eq!((route.controller(), route.handler()), ("TodoController", "find_one"));
assert!(route.guards()[0].is::<AuthGuard>());
```

---

## 錯誤

### `HttpError`

```rust,ignore
pub struct HttpError { /* ... */ }
```

會變成 HTTP 回應的錯誤，相當於 Nest 的 `HttpException`。用狀態碼建構的是**回答**，原樣渲染；`?`（`From<E>`）轉換的是**拋出**的 domain error，由處理它型別的 [exception filter](#trait-exceptionfilter) 轉換，沒有就是 500。

在路由裡錯誤以值往外傳，最後渲染一次：[renderer](#errorrenderer)，預設 RFC 9457 `application/problem+json`。回應會帶上錯誤的 header，並在 extensions 保留錯誤本身（`in_response`）。最終回應仍是 5xx 的錯誤由 hornero 的 router 寫進 log（含 source chain），每個錯誤一次。

| 建構方式 | 說明 |
|---|---|
| `fn new(status: StatusCode, message: impl Into<Cow<'static, str>>) -> Self` | 任意狀態碼 |
| `fn bad_request(message) -> Self` | 400 |
| `fn unauthorized(message) -> Self` | 401；預設帶有 `WWW-Authenticate: Bearer`（可用 `with_header` 取代）。沒有 challenge 可給的驗證方式（例如 session cookie）用 `new(StatusCode::UNAUTHORIZED, ..)`，它不加 header |
| `fn forbidden(message) -> Self` | 403 |
| `fn not_found(message) -> Self` | 404 |
| `fn conflict(message) -> Self` | 409 |
| `fn unprocessable(message) -> Self` | 422 |
| `fn validation(errors: Vec<FieldError>) -> Self` | 422 `validation failed`，`errors` 是每個欄位的 [`FieldError`](#fielderror)：和 hornero-validation 的 `Valid` 回應相同的形狀 |
| `fn internal(message) -> Self` | 500 |
| `fn from_boxed(source: BoxError) -> Self` | 500 `internal server error`，`source` 成為內部原因。是回答：exception filter 看不到 |
| `impl<E: std::error::Error + Send + Sync + 'static> From<E>` | `?` 做的轉換：拋出 `err`，交給 `Error = E` 的 exception filter；沒有 filter 時是 500 `internal server error`，log 寫出 `E` 的型別。axum 預設 feature 裡的 rejection（`JsonRejection`、`QueryRejection`、`PathRejection` 等，以及組成它們的 `JsonSyntaxError`、`FailedToDeserializeQueryString` 等變體；開啟 `multipart` feature 時也包括讀取 `Multipart` 的錯誤；`ws` 的型別不在內，需要 filter）保留原本的狀態碼與訊息，是回答，filter 看不到，與 handler 參數的 rejection 相同 |
| `fn raise<E: Into<BoxError>>(err: E) -> Self` | 和 `?` 相同的**拋出**，給 `?` 轉換不了的錯誤：`BoxError` 等任何能轉成 `BoxError` 的值，寫成 `.map_err(HttpError::raise)?`。filter 比對的是 box 裡面的具體型別；box 裡的 axum rejection 一樣保留狀態碼、是回答。沒有 filter 時是 500，log 把 `BoxError` 寫成 `boxed error`（box 看不出內層型別），其他型別寫出型別名稱。`anyhow::Error` 轉成 box 後裡面是 anyhow 的包裝型別，filter 比對不到，要先 `downcast` 成具體型別。和 `from_boxed` 的差別：`from_boxed` 是回答，filter 看不到 |
| `async fn from_rejection(response: Response) -> Result<HttpError, Response>` | 讀取 axum extractor 轉成回應的 rejection，和 hornero 讀取 handler 參數的 rejection 相同：回應帶有 `HttpError` 時取回它（含回應加上的 header 與狀態碼）；其他 4xx / 5xx 取狀態碼、body 文字與 header（不保留 `Content-Type`、`Content-Length`、`Content-Encoding`，有 `Content-Encoding` 的 body 不當成文字讀）；不是錯誤狀態的回應（例如 `Redirect`）以 `Err(response)` 原樣交回。給包住其他 extractor 的 extractor 使用，例如 `hornero-validation` 的 `Valid` |

| Builder | 說明 |
|---|---|
| `fn with_details(self, details: impl Serialize) -> Self` | 結構化細節，渲染在 `errors` 欄位；序列化失敗時 `details` 維持 `None`，並以 `tracing::warn!` 記錄 |
| `fn with_source(self, source: impl Into<BoxError>) -> Self` | 內部原因：寫進 log，不會送給 client |
| `fn with_header(self, name: HeaderName, value: HeaderValue) -> Self` | 設定回應 header（同名會取代）；不論回應由 renderer 或 `render()` 產生都會帶上 |

| 存取與渲染 | 說明 |
|---|---|
| `fn status(&self) -> StatusCode` | 狀態碼 |
| `fn message(&self) -> &str` | 給 client 的訊息（problem 的 `detail`） |
| `fn details(&self) -> Option<&Value>` | 結構化細節 |
| `fn headers(&self) -> &HeaderMap` | 隨錯誤攜帶的回應 header（401 預設含 `WWW-Authenticate: Bearer`） |
| `fn source(&self) -> Option<&(dyn Error + Send + Sync + 'static)>` | 內部原因 |
| `fn downcast_ref<E: Error + 'static>(&self) -> Option<&E>` | 內部原因是 `E` 時取得它：`?` 轉換的錯誤、`raise` 的 box 裡的錯誤，或傳給 `from_boxed` / `with_source` 的錯誤。不會往 source chain 裡找 |
| `fn is<E: Error + 'static>(&self) -> bool` | 內部原因是否為 `E`。filter 轉換之後仍成立，interceptor 與 renderer 可以用它分辨原始的 domain error |
| `fn in_response(response: &Response) -> Option<&HttpError>` | `response` 背後的 `HttpError`（filter 轉換之後的）。給只看得到回應的 middleware 與 tower layer 使用；interceptor 直接收到錯誤。見 [依 request 資料呈現錯誤](../guide/06-scopes.md#依-request-資料呈現錯誤) |
| `fn to_problem(&self) -> Value` | problem document：`type`、`title`、`status`、`detail`，以及選用的 `errors` |
| `fn render(&self) -> Response` | 預設的 problem+json 回應，不消耗 `self`、不寫 log、不附加 extension |

實作了 `IntoResponse`、`Debug` 與 `Display`（`"404 Not Found: todo 7 not found"`）。

```rust
use hornero::prelude::*;

let err = HttpError::not_found("todo 7 not found").with_source("row missing");
assert_eq!(err.status(), StatusCode::NOT_FOUND);
assert_eq!(err.message(), "todo 7 not found");
assert_eq!(err.to_string(), "404 Not Found: todo 7 not found");
assert_eq!(err.source().unwrap().to_string(), "row missing");
assert_eq!(err.to_problem()["title"], "Not Found");

let err = HttpError::from(std::io::Error::other("disk full")); // `?` 做的轉換
assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR); // 沒有 filter 處理時
assert!(err.is::<std::io::Error>());
assert_eq!(err.downcast_ref::<std::io::Error>().unwrap().to_string(), "disk full");

let response = err.render();
assert_eq!(response.headers()["content-type"], "application/problem+json");

// `?` 轉換不了 `BoxError`：`raise` 一樣拋出，filter 看得到 box 裡的 `io::Error`
let boxed: BoxError = Box::new(std::io::Error::other("disk full"));
let err = HttpError::raise(boxed);
assert!(err.is::<std::io::Error>());
```

### `FieldError`

```rust,ignore
pub struct FieldError { /* path, message */ }
```

一個欄位的錯誤：驗證失敗的 422 在 `errors` 列出它們。實作了 `Serialize`、`Deserialize`、`Clone`、`Debug`、`PartialEq`、`Eq`，序列化成 `{ "path": .., "message": .. }`。

| 方法 | 說明 |
|---|---|
| `fn new(path: impl Into<String>, message: impl Into<String>) -> Self` | `path` 是欄位的位置，例如 `split.participants[1].value`；空字串是整個輸入 |
| `fn within(self, parent: &str) -> Self` | 放到 `parent` 底下：`value` 變成 `parent.value`，`[1]` 變成 `parent[1]`，空字串變成 `parent` |
| `fn path(&self) -> &str` | 欄位的位置 |
| `fn message(&self) -> &str` | 原因 |

### `Created<T>`

```rust,ignore
pub struct Created<T> { /* ... */ }
```

201 Created：`body` 以 JSON 回應，新資源的 URL 在 `Location`。OpenAPI 文件從回傳型別推導 201、body 與 `Location` header。

| 建構方式 | `Location` |
|---|---|
| `fn child(id: impl Display, body: T) -> Self` | request 的路徑加上 `/{id}`：`POST /api/groups/1/transactions` 回 `/api/groups/1/transactions/42`。`id` 以一個路徑片段做 percent-encoding |
| `fn at(path: impl Into<String>, body: T) -> Self` | global prefix 底下的 `path`：prefix 是 `/api` 時，`Created::at("/auth/me", user)` 回 `/api/auth/me`。應用被 nest 在其他 router 底下時，和 `child` 一樣加上那段路徑 |
| `fn new(location: impl Into<String>, body: T) -> Self` | 照原樣：完整的 URL，或已經包含 prefix 的路徑 |

`child` 與 `at` 由路由算出位置，只能當 controller handler 的回應；掛載的 axum router 裡用 `new`，否則回應沒有 `Location`，並以 `tracing::warn!` 記錄。`T` 需要 `Serialize`，序列化失敗時回應是那個錯誤。

### `BootError`

```rust,ignore
pub struct BootError { /* ... */ }
```

啟動期間所有問題的集合。`Display` 輸出完整的報告（每個問題一段，附上提示）；`Debug` 與 `Display` 相同，所以 `unwrap()` 失敗時會印出可讀的報告。實作了 `std::error::Error`。

| 方法 | 說明 |
|---|---|
| `fn problems(&self) -> &[Problem]` | 所有問題 |

### `ShutdownError`

```rust,ignore
pub struct ShutdownError { /* ... */ }
```

關閉時 `on_module_destroy` 或 `on_application_shutdown` 失敗的集合，由 `App::close()` 回傳（每個 hook 仍然都會執行）。`Display` 以 `failed to shut down application` 開頭，每個問題的呈現方式與 `BootError` 相同；`Debug` 與 `Display` 相同。實作了 `std::error::Error`。

| 方法 | 說明 |
|---|---|
| `fn problems(&self) -> &[Problem]` | 所有 hook 失敗 |

### `enum Problem`

`#[non_exhaustive]`，`match` 時請保留 `_` 分支。

| 變體 | 欄位 | 意義 |
|---|---|---|
| `MissingDependency` | `consumer`、`dependency`、`hint` | 依賴在該模組不可見 |
| `AmbiguousDependency` | `consumer`、`dependency`、`candidates`、`hint` | 依賴在同一層有多個來源；guard、interceptor、filter 的目標，以及 `export::<T>()` 轉出的型別也適用 |
| `AmbiguousReexport` | `module`、`dependency`、`candidates`、`hint` | `export_module` 轉出的幾個模組（或同一模組型別的幾個實例）export 了同一型別的不同 provider |
| `DuplicateProvider` | `provider`、`module` | 同一模組重複註冊同一型別 |
| `DuplicateEnhancer` | `enhancer`、`list` | 同一份清單列了兩次同一個 enhancer：`Hornero` 上的同種 enhancer、一個 controller 或一個 handler 的 guard / interceptor / filter、一個模組的 middleware，或一個模組 `providers` 裡的 `AppGuard<G>` 等 token。不同層級的清單可以重複，每一層都會執行 |
| `CircularDependency` | `path` | provider 之間的循環依賴 |
| `CircularImport` | `path` | 模組之間的循環 import |
| `InvalidExport` | `module`、`export` | export 了既沒提供、也沒 import 的型別 |
| `InvalidModuleExport` | `module`、`export` | `export_module` 了沒有 import 的模組 |
| `UndeclaredModuleIdentity` | `module`、`imported_by` | 帶資料、沒有宣告 `Identity` 的模組被 import 了不只一次 |
| `DuplicateGlobalEnhancer` | `enhancer`、`module`、`instances` | 同一模組型別的多個實例宣告了同一個全域 enhancer |
| `ScopeViolation` | `item`、`reason` | 有 hook 的 provider 或 controller 宣告成 transient |
| `UnusedOverride` | `provider` | override 了沒有任何模組提供的型別 |
| `InvalidProvider` | `provider`、`reason`、`hint` | provider 的註冊本身有誤，例如 `with_hooks::<T>()` 的 `T` 不是這個 provider 的型別，或固定的值（`value`、`from_arc`）宣告成 `Scope::Transient`；`hint` 依原因給出修正方式 |
| `InvalidRoute` | `handler`、`reason` | 舊路徑語法、不支援的 method、axum 拒絕的路由 |
| `MissingGuard` | `handler`、`guard`、`required_by`、`hint` | handler 的 `Guarded<G>` 參數，或某個 guard 的 `requires`，要 `G` 的 proof，但 `G` 沒有在那條路由上、在它之前執行；`hint` 說明是沒有註冊、`applies` 排除了這條路由，還是執行順序在後面 |
| `DuplicateRoute` | `method`、`path`、`first`、`second` | 兩個 handler 處理同一個 method 與路徑 |
| `Construction` | `item`、`source` | provider 建構失敗 |
| `Hook` | `item`、`hook`、`source` | 生命週期 hook 失敗 |

見 [錯誤處理](../guide/08-errors.md#bootstrap-錯誤)。

---

## 生命週期

### `trait Lifecycle`

```rust,ignore
pub trait Lifecycle: Send + Sync + 'static {
    fn on_module_init(&self) -> impl Future<Output = Result<(), BoxError>> + Send { async { Ok(()) } }
    fn on_application_bootstrap(&self) -> impl Future<Output = Result<(), BoxError>> + Send { async { Ok(()) } }
    fn on_module_destroy(&self) -> impl Future<Output = Result<(), BoxError>> + Send { async { Ok(()) } }
    fn on_application_shutdown(&self) -> impl Future<Output = Result<(), BoxError>> + Send { async { Ok(()) } }
}
```

| Hook | 時機與順序 |
|---|---|
| `on_module_init` | 所有 singleton 建構完成後，依依賴順序 |
| `on_application_bootstrap` | 所有 `on_module_init` 完成後、開始接受 request 前，依依賴順序 |
| `on_module_destroy` | 關閉時、server 停止接受 request 後，依反向依賴順序 |
| `on_application_shutdown` | 所有 `on_module_destroy` 完成後，依反向依賴順序 |

必須以 `#[inject(hooks)]`、`#[injectable(hooks)]`、`const LIFECYCLE = hornero::hooks::<Self>()` 或 `ProviderDef::with_hooks` 啟用。只支援 singleton。見 [生命週期](../guide/07-lifecycle.md)。

### `enum Hook`

```rust,ignore
pub enum Hook { ModuleInit, ApplicationBootstrap, ModuleDestroy, ApplicationShutdown }
```

用於診斷訊息（`Problem::Hook`）。`Display` 輸出對應的方法名稱，例如 `on_module_init`。

### `Shutdown`

```rust,ignore
pub struct Shutdown { /* ... */ }
```

內建的 singleton，以 `Arc<Shutdown>` 注入。實作了 `Clone`、`Debug`、`Default`。

| 方法 | 說明 |
|---|---|
| `fn new() -> Shutdown` | 建立新的 `Shutdown`（應用會自己建立，通常不需要呼叫） |
| `fn trigger(&self)` | 開始關閉：server 停止接受 request，接著執行關閉 hook |
| `fn is_triggered(&self) -> bool` | 是否已經開始關閉 |
| `fn cancelled(&self) -> WaitForCancellationFuture<'_>` | 開始關閉時完成的 future |
| `fn token(&self) -> CancellationToken` | 會跟著應用一起取消的 child token（`tokio_util`） |

```rust
use hornero::Shutdown;

let shutdown = Shutdown::new();
let token = shutdown.token();
assert!(!shutdown.is_triggered());

shutdown.trigger();
assert!(shutdown.is_triggered());
assert!(token.is_cancelled());
```

---

## 工具型別

```rust,ignore
pub type BoxError = Box<dyn std::error::Error + Send + Sync + 'static>;
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
```

| 型別 | 用途 |
|---|---|
| `BoxError` | factory、建構函式與生命週期 hook 的錯誤型別；任何 `std::error::Error`、`String`、`&str` 都能用 `?` 或 `.into()` 轉成它 |
| `BoxFuture` | 需要把 async 工作放在 `dyn` 後面時使用，例如 `Arc<dyn Trait>` 的 async 方法 |
