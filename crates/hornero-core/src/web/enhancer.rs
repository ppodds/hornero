//! Guards, interceptors, filters and middleware ("enhancers") are providers too.
//!
//! Using `AuthGuard` on a controller creates a *slot* node in the controller's module. The slot
//! depends on `AuthGuard` (resolved with normal visibility rules, or created implicitly in that
//! module like Nest does) and stores it as `Arc<dyn ErasedGuard>`. Tests can override the slot
//! with any other `Guard` implementation without touching `AuthGuard`'s dependencies.

use std::any::{TypeId, type_name};
use std::convert::Infallible;
use std::marker::PhantomData;
use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::response::IntoResponse;
use axum::routing::Route;
use tower::{Layer, Service};

use super::extractor::{ErasedExtractor, Extractor};
use super::filter::{ErasedFilter, ExceptionFilter};
use super::guard::{ErasedGuard, Guard, RequiredGuard, requirements};
use super::interceptor::{ErasedInterceptor, Interceptor};
use super::middleware::{ErasedMiddleware, Middleware};
use super::renderer::ErrorRenderer;
use super::route::{Metadata, RouteContext};
use super::routes::EnhancerInfo;
use crate::di::injectable::Injectable;
use crate::di::key::Key;
use crate::di::provider::ProviderDef;
use crate::util::short_type_name;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnhancerKind {
    Guard,
    Interceptor,
    Filter,
    Middleware,
    Extractor,
    Renderer,
    Layer,
}

impl EnhancerKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            EnhancerKind::Guard => "guard",
            EnhancerKind::Interceptor => "interceptor",
            EnhancerKind::Filter => "filter",
            EnhancerKind::Middleware => "middleware",
            EnhancerKind::Extractor => "extractor",
            EnhancerKind::Renderer => "error renderer",
            EnhancerKind::Layer => "layer",
        }
    }
}

/// Registers the guard `G` for every route of the application, from inside a module: Nest's
/// `{ provide: APP_GUARD, useClass: G }`.
///
/// ```ignore
/// #[module(providers = [TokenStore, AppGuard<AuthGuard>])]
/// pub struct AuthModule;
/// ```
///
/// `G` is resolved in the declaring module, so it may depend on that module's private providers.
/// Module-declared global guards run after the ones registered with
/// [`Hornero::guard`](crate::Hornero::guard), imported modules before the modules importing them.
pub struct AppGuard<G>(PhantomData<fn() -> G>);

/// Registers the interceptor `I` around every route of the application, from inside a module:
/// Nest's `{ provide: APP_INTERCEPTOR, useClass: I }`. See [`AppGuard`] for resolution and order.
pub struct AppInterceptor<I>(PhantomData<fn() -> I>);

/// Registers the exception filter `F` for every route of the application, from inside a module:
/// Nest's `{ provide: APP_FILTER, useClass: F }`. Tried after route, controller and
/// [`Hornero::filter`](crate::Hornero::filter) filters. See [`AppGuard`] for resolution and order.
pub struct AppFilter<F>(PhantomData<fn() -> F>);

/// Registers the middleware `M` around the whole application, from inside a module, as
/// [`Hornero::middleware`](crate::Hornero::middleware) does from the builder: Nest's
/// `consumer.apply(M).forRoutes('*')` in a module's `configure`. It wraps every route and the 404
/// fallback, unlike [`ModuleDef::middleware`](crate::ModuleDef::middleware), which wraps the
/// declaring module's routes only.
///
/// `M` is resolved in the declaring module, so it may depend on that module's private providers.
/// Middleware registered on `Hornero` is outermost; module-declared middleware follows, imported
/// modules outside the modules importing them.
pub struct AppMiddleware<M>(PhantomData<fn() -> M>);

/// Registers the tower layer `P` builds around the whole application, from inside a module, for
/// a layer that needs providers: a session layer over a store that needs the connection pool, say.
///
/// ```ignore
/// impl LayerProvider for Sessions {
///     type Layer = SessionManagerLayer<SqliteStore>;
///
///     fn layer(&self) -> Self::Layer {
///         SessionManagerLayer::new(self.store.clone())
///     }
/// }
///
/// #[module(providers = [Sessions, AppLayer<Sessions>])]
/// pub struct AuthModule;
/// ```
///
/// `P` is resolved in the declaring module, like [`AppMiddleware`], and its layer is built once,
/// when the application is assembled. These layers are tower layers like
/// [`Hornero::layer`](crate::Hornero::layer)'s and sit just inside them, imported modules' outside
/// the modules importing them; DI middleware sits outside both.
pub struct AppLayer<P>(PhantomData<fn() -> P>);

/// A provider that builds a tower layer once its dependencies exist, registered with
/// [`AppLayer<P>`].
///
/// The bounds on [`Layer`](Self::Layer) are the ones axum's `Router::layer` has. A layer whose
/// service fails, or answers a bare error status, has the error rendered by the application's
/// renderer.
pub trait LayerProvider: Send + Sync + 'static {
    /// The layer.
    type Layer: Layer<
            Route,
            Service: Service<
                Request,
                Response: IntoResponse + 'static,
                Error: Into<Infallible> + 'static,
                Future: Send + 'static,
            > + Clone
                         + Send
                         + Sync
                         + 'static,
        > + Clone
        + Send
        + Sync
        + 'static;

    /// Builds the layer; called once.
    fn layer(&self) -> Self::Layer;
}

/// A layer built by a [`LayerProvider`], ready to wrap the application.
pub(crate) trait ErasedLayer: Send + Sync {
    fn apply(&self, router: Router) -> Router;
}

/// The slot of `AppLayer<P>`: `P`, whose layer is built when assembly applies it.
struct LayerOf<P>(Arc<P>);

impl<P: LayerProvider> ErasedLayer for LayerOf<P> {
    fn apply(&self, router: Router) -> Router {
        router.layer(self.0.layer())
    }
}

pub(crate) struct GuardSlot<G>(PhantomData<fn() -> G>);
pub(crate) struct InterceptorSlot<I>(PhantomData<fn() -> I>);
pub(crate) struct FilterSlot<F>(PhantomData<fn() -> F>);
pub(crate) struct MiddlewareSlot<M>(PhantomData<fn() -> M>);
pub(crate) struct ExtractorSlot<E>(PhantomData<fn() -> E>);
pub(crate) struct RendererSlot<R>(PhantomData<fn() -> R>);
pub(crate) struct LayerSlot<P>(PhantomData<fn() -> P>);

/// The key of the slot `S` for the enhancer `E`, named after `E` in diagnostics (an unused
/// `override_guard::<E>()` reports `E`, not the slot type).
fn slot_key<S: 'static, E: 'static>() -> Key {
    Key::of::<S>().displayed_as::<E>()
}

pub(crate) fn extractor_slot_key<E: 'static>() -> Key {
    slot_key::<ExtractorSlot<E>, E>()
}

fn every_route(_: &RouteContext) -> bool {
    true
}

/// A reference to an enhancer type, resolved into a slot node during bootstrap.
#[derive(Clone)]
pub(crate) struct EnhancerRef {
    pub(crate) kind: EnhancerKind,
    pub(crate) name: String,
    /// The module-level registration token (`AppGuard`), for diagnostics.
    token: &'static str,
    pub(crate) slot_key: Key,
    pub(crate) target_key: Key,
    pub(crate) make_slot: fn() -> ProviderDef,
    pub(crate) make_target: fn() -> ProviderDef,
    /// The enhancer type's [`Injectable::describe`], for the route table.
    describe: fn(&mut Metadata),
    /// [`Guard::applies`]; every route for the other kinds.
    pub(crate) applies: fn(&RouteContext) -> bool,
    /// [`Guard::requires`]; nothing for the other kinds.
    pub(crate) requires: fn() -> Vec<RequiredGuard>,
    /// The error type of an exception filter.
    error_type: Option<TypeId>,
}

impl EnhancerRef {
    /// How the module-level registration is spelled, for diagnostics: `AppGuard<AuthGuard>`.
    pub(crate) fn token_name(&self) -> String {
        format!("{}<{}>", self.token, self.name)
    }

    /// The enhancer as the route table lists it.
    pub(crate) fn info(&self) -> EnhancerInfo {
        let mut meta = Metadata::default();
        (self.describe)(&mut meta);
        EnhancerInfo {
            name: self.name.clone(),
            type_id: self.target_key.type_id(),
            error_type: self.error_type,
            meta,
        }
    }

    pub(crate) fn guard<G: Guard + Injectable>() -> Self {
        Self {
            kind: EnhancerKind::Guard,
            name: short_type_name(type_name::<G>()),
            token: "AppGuard",
            slot_key: slot_key::<GuardSlot<G>, G>(),
            target_key: Key::of::<G>(),
            make_slot: || {
                ProviderDef::from_fn::<dyn ErasedGuard, _, _>(vec![Key::of::<G>()], |r| {
                    let guard = r.get::<G>();
                    async move { Ok(guard? as Arc<dyn ErasedGuard>) }
                })
                .with_key(slot_key::<GuardSlot<G>, G>())
            },
            make_target: ProviderDef::injectable::<G>,
            describe: <G as Injectable>::describe,
            applies: <G as Guard>::applies,
            requires: requirements::<G>,
            error_type: None,
        }
    }

    pub(crate) fn interceptor<I: Interceptor + Injectable>() -> Self {
        Self {
            kind: EnhancerKind::Interceptor,
            name: short_type_name(type_name::<I>()),
            token: "AppInterceptor",
            slot_key: slot_key::<InterceptorSlot<I>, I>(),
            target_key: Key::of::<I>(),
            make_slot: || {
                ProviderDef::from_fn::<dyn ErasedInterceptor, _, _>(vec![Key::of::<I>()], |r| {
                    let interceptor = r.get::<I>();
                    async move { Ok(interceptor? as Arc<dyn ErasedInterceptor>) }
                })
                .with_key(slot_key::<InterceptorSlot<I>, I>())
            },
            make_target: ProviderDef::injectable::<I>,
            describe: <I as Injectable>::describe,
            applies: every_route,
            requires: Vec::new,
            error_type: None,
        }
    }

    pub(crate) fn filter<F: ExceptionFilter + Injectable>() -> Self {
        Self {
            kind: EnhancerKind::Filter,
            name: short_type_name(type_name::<F>()),
            token: "AppFilter",
            slot_key: slot_key::<FilterSlot<F>, F>(),
            target_key: Key::of::<F>(),
            make_slot: || {
                ProviderDef::from_fn::<dyn ErasedFilter, _, _>(vec![Key::of::<F>()], |r| {
                    let filter = r.get::<F>();
                    async move { Ok(filter? as Arc<dyn ErasedFilter>) }
                })
                .with_key(slot_key::<FilterSlot<F>, F>())
            },
            make_target: ProviderDef::injectable::<F>,
            describe: <F as Injectable>::describe,
            applies: every_route,
            requires: Vec::new,
            error_type: Some(TypeId::of::<F::Error>()),
        }
    }

    pub(crate) fn middleware<M: Middleware + Injectable>() -> Self {
        Self {
            kind: EnhancerKind::Middleware,
            name: short_type_name(type_name::<M>()),
            token: "AppMiddleware",
            slot_key: slot_key::<MiddlewareSlot<M>, M>(),
            target_key: Key::of::<M>(),
            make_slot: || {
                ProviderDef::from_fn::<dyn ErasedMiddleware, _, _>(vec![Key::of::<M>()], |r| {
                    let middleware = r.get::<M>();
                    async move { Ok(middleware? as Arc<dyn ErasedMiddleware>) }
                })
                .with_key(slot_key::<MiddlewareSlot<M>, M>())
            },
            make_target: ProviderDef::injectable::<M>,
            describe: <M as Injectable>::describe,
            applies: every_route,
            requires: Vec::new,
            error_type: None,
        }
    }

    pub(crate) fn extractor<E: Extractor + Injectable>() -> Self {
        Self {
            kind: EnhancerKind::Extractor,
            name: short_type_name(type_name::<E>()),
            token: "Extractor",
            slot_key: extractor_slot_key::<E>(),
            target_key: Key::of::<E>(),
            make_slot: || {
                ProviderDef::from_fn::<dyn ErasedExtractor<E::Output>, _, _>(
                    vec![Key::of::<E>()],
                    |r| {
                        let extractor = r.get::<E>();
                        async move { Ok(extractor? as Arc<dyn ErasedExtractor<E::Output>>) }
                    },
                )
                .with_key(extractor_slot_key::<E>())
            },
            make_target: ProviderDef::injectable::<E>,
            describe: <E as Injectable>::describe,
            applies: every_route,
            requires: Vec::new,
            error_type: None,
        }
    }

    pub(crate) fn renderer<R: ErrorRenderer + Injectable>() -> Self {
        Self {
            kind: EnhancerKind::Renderer,
            name: short_type_name(type_name::<R>()),
            token: "ErrorRenderer",
            slot_key: slot_key::<RendererSlot<R>, R>(),
            target_key: Key::of::<R>(),
            make_slot: || {
                ProviderDef::from_fn::<dyn ErrorRenderer, _, _>(vec![Key::of::<R>()], |r| {
                    let renderer = r.get::<R>();
                    async move { Ok(renderer? as Arc<dyn ErrorRenderer>) }
                })
                .with_key(slot_key::<RendererSlot<R>, R>())
            },
            make_target: ProviderDef::injectable::<R>,
            describe: <R as Injectable>::describe,
            applies: every_route,
            requires: Vec::new,
            error_type: None,
        }
    }
}

impl EnhancerRef {
    pub(crate) fn layer<P: LayerProvider + Injectable>() -> Self {
        Self {
            kind: EnhancerKind::Layer,
            name: short_type_name(type_name::<P>()),
            token: "AppLayer",
            slot_key: slot_key::<LayerSlot<P>, P>(),
            target_key: Key::of::<P>(),
            make_slot: || {
                ProviderDef::from_fn::<dyn ErasedLayer, _, _>(vec![Key::of::<P>()], |r| {
                    let provider = r.get::<P>();
                    async move { Ok(Arc::new(LayerOf(provider?)) as Arc<dyn ErasedLayer>) }
                })
                .with_key(slot_key::<LayerSlot<P>, P>())
            },
            make_target: ProviderDef::injectable::<P>,
            describe: <P as Injectable>::describe,
            applies: every_route,
            requires: Vec::new,
            error_type: None,
        }
    }
}

/// A replacement for an enhancer slot, registered through `Hornero::override_guard` and friends.
pub(crate) fn guard_override<G: 'static>(guard: impl Guard) -> (Key, ProviderDef) {
    let key = slot_key::<GuardSlot<G>, G>();
    let erased: Arc<dyn ErasedGuard> = Arc::new(guard);
    (key, ProviderDef::from_arc(erased).with_key(key))
}

pub(crate) fn interceptor_override<I: 'static>(
    interceptor: impl Interceptor,
) -> (Key, ProviderDef) {
    let key = slot_key::<InterceptorSlot<I>, I>();
    let erased: Arc<dyn ErasedInterceptor> = Arc::new(interceptor);
    (key, ProviderDef::from_arc(erased).with_key(key))
}

pub(crate) fn filter_override<F: 'static>(filter: impl ExceptionFilter) -> (Key, ProviderDef) {
    let key = slot_key::<FilterSlot<F>, F>();
    let erased: Arc<dyn ErasedFilter> = Arc::new(filter);
    (key, ProviderDef::from_arc(erased).with_key(key))
}

pub(crate) fn middleware_override<M: 'static>(middleware: impl Middleware) -> (Key, ProviderDef) {
    let key = slot_key::<MiddlewareSlot<M>, M>();
    let erased: Arc<dyn ErasedMiddleware> = Arc::new(middleware);
    (key, ProviderDef::from_arc(erased).with_key(key))
}

pub(crate) fn renderer_override<R: 'static>(renderer: impl ErrorRenderer) -> (Key, ProviderDef) {
    let key = slot_key::<RendererSlot<R>, R>();
    let erased: Arc<dyn ErrorRenderer> = Arc::new(renderer);
    (key, ProviderDef::from_arc(erased).with_key(key))
}

pub(crate) fn extractor_override<E: Extractor>(
    extractor: impl Extractor<Output = E::Output>,
) -> (Key, ProviderDef) {
    let key = extractor_slot_key::<E>();
    let erased: Arc<dyn ErasedExtractor<E::Output>> = Arc::new(extractor);
    (key, ProviderDef::from_arc(erased).with_key(key))
}
