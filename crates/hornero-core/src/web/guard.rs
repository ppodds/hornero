use std::any::{TypeId, type_name};
use std::future::Future;
use std::marker::PhantomData;
use std::ops::Deref;

use axum::http::request::Parts;

use super::controller::RouteDef;
use super::extractor::RouteExtractors;
use super::handler::{HandlerParam, Rejection, ViaGuard};
use super::route::RouteContext;
use crate::error::HttpError;
use crate::util::{BoxFuture, short_type_name};

/// Everything a guard can see: the route and the request head.
///
/// Guards may write to `parts.extensions` (an authenticated user, say) for later guards,
/// interceptors and extractors to read. A guard whose decision produces a value the handler needs
/// is better written as a [`ProofGuard`], whose value a handler takes as
/// [`Guarded<G>`](crate::Guarded).
pub struct GuardContext<'a> {
    /// The route being handled, with its metadata.
    pub route: &'a RouteContext,
    /// The request head. Data stored in `parts.extensions` is visible to everything that runs later.
    pub parts: &'a mut Parts,
}

impl GuardContext<'_> {
    /// The proof of the [`ProofGuard`] `G`, which ran earlier on this route. Declare the dependency
    /// in [`Guard::requires`] (or [`ProofGuard::requires`]), and the bootstrap checks that `G` runs
    /// before this guard on every route this guard runs on.
    ///
    /// A 500 naming `G` when `G` did not run, which only a test that overrides `G` with a guard
    /// that is not a [`ProofGuard`] can cause; see [`Hornero::override_proof`](crate::Hornero::override_proof).
    pub fn proof<G: ProofGuard>(&self) -> Result<&G::Proof, HttpError> {
        proof_of::<G>(self.parts)
    }
}

/// Decides whether a request may reach its handler. Runs after middleware, before interceptors.
///
/// Returns `Result` rather than `bool`, so a guard picks the status (401 vs 403) and message.
/// When the handler needs what the guard found out (the authenticated user, say), implement
/// [`ProofGuard`] instead, and the handler takes it as [`Guarded<G>`](crate::Guarded).
pub trait Guard: Send + Sync + 'static {
    /// `Ok(())` lets the request through; `Err` responds with that error instead.
    fn can_activate(
        &self,
        ctx: &mut GuardContext<'_>,
    ) -> impl Future<Output = Result<(), HttpError>> + Send;

    /// Whether the guard runs on `route` at all, decided once per route when the application is
    /// assembled, from the route alone: its method, path, controller, handler and metadata. A guard
    /// that does not apply is left out of the route's pipeline and of
    /// [`RouteInfo::guards`](crate::RouteInfo::guards), so documentation generators do not list its
    /// security scheme or errors there. Every route by default.
    ///
    /// ```ignore
    /// fn applies(route: &RouteContext) -> bool {
    ///     route.meta::<Public>().is_none()
    /// }
    /// ```
    fn applies(route: &RouteContext) -> bool {
        let _ = route;
        true
    }

    /// The [`ProofGuard`]s whose proofs this guard reads with [`GuardContext::proof`]. Wherever
    /// this guard runs, each of them must run before it, or the bootstrap fails. None by default.
    fn requires(guards: &mut RequiredGuards) {
        let _ = guards;
    }
}

/// A guard whose decision produces a value, its *proof*: the authenticated user, the membership
/// it checked. A handler takes it as [`Guarded<G>`](crate::Guarded), and the bootstrap checks that
/// `G` runs on every route whose handler does.
///
/// Every `ProofGuard` is a [`Guard`]: it is registered, ordered and overridden like any other.
///
/// ```ignore
/// impl ProofGuard for SessionGuard {
///     type Proof = User;
///
///     async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<User, HttpError> {
///         let token = ctx.parts.headers.get("x-token").ok_or_else(|| HttpError::unauthorized("no token"))?;
///         self.users.by_token(token).await
///     }
/// }
///
/// #[get("/me")]
/// async fn me(&self, user: Guarded<SessionGuard>) -> Json<User> {
///     Json(user.into_inner())
/// }
/// ```
pub trait ProofGuard: Send + Sync + 'static {
    /// What the guard proves, handed to the handler as [`Guarded<Self>`](crate::Guarded) and to
    /// later guards through [`GuardContext::proof`].
    type Proof: Clone + Send + Sync + 'static;

    /// Checks the request and returns the proof; `Err` responds with that error instead.
    fn check(
        &self,
        ctx: &mut GuardContext<'_>,
    ) -> impl Future<Output = Result<Self::Proof, HttpError>> + Send;

    /// See [`Guard::applies`].
    fn applies(route: &RouteContext) -> bool {
        let _ = route;
        true
    }

    /// See [`Guard::requires`].
    fn requires(guards: &mut RequiredGuards) {
        let _ = guards;
    }
}

impl<G: ProofGuard> Guard for G {
    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        let proof = self.check(ctx).await?;
        ctx.parts.extensions.insert(ProofOf::<G>(proof));
        Ok(())
    }

    fn applies(route: &RouteContext) -> bool {
        <G as ProofGuard>::applies(route)
    }

    fn requires(guards: &mut RequiredGuards) {
        <G as ProofGuard>::requires(guards);
    }
}

/// The proof of `G`, in the request's extensions: keyed by the guard, so two guards proving values
/// of one type do not overwrite each other.
pub(crate) struct ProofOf<G: ProofGuard>(pub(crate) G::Proof);

impl<G: ProofGuard> Clone for ProofOf<G> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

pub(crate) fn proof_of<G: ProofGuard>(parts: &Parts) -> Result<&G::Proof, HttpError> {
    parts
        .extensions
        .get::<ProofOf<G>>()
        .map(|ProofOf(proof)| proof)
        .ok_or_else(|| {
            HttpError::internal(format!(
                "the guard `{}` did not run, so there is no proof of it",
                short_type_name(type_name::<G>())
            ))
        })
}

/// A guard another guard or a handler needs to have run, with its proof.
#[derive(Clone, Debug)]
pub(crate) struct RequiredGuard {
    pub(crate) type_id: TypeId,
    pub(crate) name: String,
}

impl RequiredGuard {
    pub(crate) fn of<G: ProofGuard>() -> Self {
        Self {
            type_id: TypeId::of::<G>(),
            name: short_type_name(type_name::<G>()),
        }
    }
}

/// The guards a guard reads the proofs of, declared in [`Guard::requires`].
#[derive(Default)]
pub struct RequiredGuards(pub(crate) Vec<RequiredGuard>);

impl RequiredGuards {
    /// `G` must run before the declaring guard.
    pub fn proof<G: ProofGuard>(&mut self) -> &mut Self {
        self.0.push(RequiredGuard::of::<G>());
        self
    }
}

/// The proof of the [`ProofGuard`] `G`, as a handler parameter. The parameter is the declaration:
/// a route whose handler takes it must run `G` (registered globally, on the controller or on the
/// handler, and applying to the route), or the bootstrap fails.
///
/// Unlike an axum extractor it only works in controller handlers, whose routes run guards. It
/// dereferences to the proof, so `type CurrentUser = Guarded<SessionGuard>` reads like the user.
pub struct Guarded<G: ProofGuard>(pub G::Proof);

impl<G: ProofGuard> Guarded<G> {
    /// The proof.
    pub fn into_inner(self) -> G::Proof {
        self.0
    }
}

impl<G: ProofGuard> Deref for Guarded<G> {
    type Target = G::Proof;

    fn deref(&self) -> &G::Proof {
        &self.0
    }
}

impl<G: ProofGuard> HandlerParam<ViaGuard> for Guarded<G> {
    type Slot = ();

    fn declare(route: &mut RouteDef) {
        let guard = RequiredGuard::of::<G>();
        if !route.proofs.iter().any(|g| g.type_id == guard.type_id) {
            route.proofs.push(guard);
        }
    }

    fn slot(_: &RouteExtractors) {}

    async fn extract(parts: &mut Parts, _: &()) -> Result<Self, Rejection> {
        Ok(Self(proof_of::<G>(parts)?.clone()))
    }
}

/// The guards `G` requires, as [`Guard::requires`] lists them.
pub(crate) fn requirements<G: Guard>() -> Vec<RequiredGuard> {
    let mut guards = RequiredGuards::default();
    G::requires(&mut guards);
    guards.0
}

/// The guard [`Hornero::override_proof`](crate::Hornero::override_proof) puts in place of `G`: it
/// lets every request through with the same proof.
pub(crate) struct FixedProof<G: ProofGuard>(pub(crate) G::Proof, PhantomData<fn() -> G>);

impl<G: ProofGuard> FixedProof<G> {
    pub(crate) fn new(proof: G::Proof) -> Self {
        Self(proof, PhantomData)
    }
}

impl<G: ProofGuard> Guard for FixedProof<G> {
    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        ctx.parts.extensions.insert(ProofOf::<G>(self.0.clone()));
        Ok(())
    }
}

#[doc(hidden)]
pub trait ErasedGuard: Send + Sync {
    fn can_activate<'a>(
        &'a self,
        ctx: &'a mut GuardContext<'_>,
    ) -> BoxFuture<'a, Result<(), HttpError>>;
}

impl<G: Guard> ErasedGuard for G {
    fn can_activate<'a>(
        &'a self,
        ctx: &'a mut GuardContext<'_>,
    ) -> BoxFuture<'a, Result<(), HttpError>> {
        Box::pin(Guard::can_activate(self, ctx))
    }
}
