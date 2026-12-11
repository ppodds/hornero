//! Guards that apply to some routes only, and guards whose proofs handlers take.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{get, send};
use hornero_core::{
    AppGuard, BoxError, Controller, ControllerDef, Guard, GuardContext, Guarded, Hornero,
    HttpError, Injectable, Key, Module, ModuleDef, Problem, ProofGuard, RequiredGuards, Resolver,
    RouteContext,
};

/// Declares a unit struct with a trivial `Injectable` impl.
macro_rules! unit_injectable {
    ($($name:ident),+) => {$(
        struct $name;
        impl Injectable for $name {
            fn dependencies() -> Vec<Key> { Vec::new() }
            async fn construct(_: &Resolver) -> Result<Self, BoxError> { Ok($name) }
        }
    )+};
}

struct Public;

// --- `Guard::applies` ----------------------------------------------------------------------

/// Rejects every request it runs on, except on `#[meta(Public)]` routes, which it skips.
struct LoginRequired;

impl Injectable for LoginRequired {
    fn dependencies() -> Vec<Key> {
        Vec::new()
    }
    async fn construct(_: &Resolver) -> Result<Self, BoxError> {
        Ok(LoginRequired)
    }
}

impl Guard for LoginRequired {
    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
        Err(HttpError::unauthorized("log in first"))
    }
}

unit_injectable!(PageController);

impl Controller for PageController {
    fn routes(c: &mut ControllerDef<Self>) {
        c.get("/private", "private", |_: Arc<Self>| async { "private" });
        c.get("/public", "public", |_: Arc<Self>| async { "public" })
            .meta(Public);
    }
}

struct PageModule;

impl Module for PageModule {
    fn define(&self, m: &mut ModuleDef) {
        m.provide::<AppGuard<LoginRequired>>()
            .controller::<PageController>();
    }
}

#[tokio::test]
async fn a_guard_runs_only_on_the_routes_it_applies_to() {
    let app = Hornero::new(PageModule).build().await.unwrap();
    let router = app.router();
    assert_eq!(
        get(&router, "/private").await.status,
        StatusCode::UNAUTHORIZED
    );
    let public = get(&router, "/public").await;
    assert_eq!(public.status, StatusCode::OK);
    assert_eq!(public.body, "public");
}

#[test]
fn the_route_table_leaves_out_guards_that_do_not_apply() {
    let routes = Hornero::new(PageModule).routes().unwrap();
    let guards = |handler: &str| -> Vec<String> {
        let route = routes.iter().find(|r| r.handler() == handler).unwrap();
        route.guards().iter().map(|g| g.name().to_owned()).collect()
    };
    assert_eq!(guards("private"), ["LoginRequired"]);
    assert!(guards("public").is_empty());
}

#[tokio::test]
async fn an_overridden_guard_keeps_the_routes_of_the_guard_it_replaces() {
    struct Count(Arc<AtomicUsize>);
    impl Guard for Count {
        async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Hornero::new(PageModule)
        .override_guard::<LoginRequired>(Count(calls.clone()))
        .build()
        .await
        .unwrap();
    let router = app.router();
    assert_eq!(get(&router, "/private").await.status, StatusCode::OK);
    assert_eq!(get(&router, "/public").await.status, StatusCode::OK);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

// --- proofs --------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct User(String);

/// Proves the user named by the `x-user` header.
struct Session;

impl Injectable for Session {
    fn dependencies() -> Vec<Key> {
        Vec::new()
    }
    async fn construct(_: &Resolver) -> Result<Self, BoxError> {
        Ok(Session)
    }
}

impl ProofGuard for Session {
    type Proof = User;

    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<User, HttpError> {
        let name = ctx
            .parts
            .headers
            .get("x-user")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| HttpError::unauthorized("who are you?"))?;
        Ok(User(name.to_owned()))
    }
}

/// Lets admins only, reading the user `Session` proved.
struct AdminOnly;

impl Injectable for AdminOnly {
    fn dependencies() -> Vec<Key> {
        Vec::new()
    }
    async fn construct(_: &Resolver) -> Result<Self, BoxError> {
        Ok(AdminOnly)
    }
}

impl ProofGuard for AdminOnly {
    type Proof = usize;

    fn requires(guards: &mut RequiredGuards) {
        guards.proof::<Session>();
    }

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<usize, HttpError> {
        let User(name) = ctx.proof::<Session>()?;
        match name.strip_prefix("admin-") {
            Some(level) => Ok(level.parse().unwrap_or(1)),
            None => Err(HttpError::forbidden("admins only")),
        }
    }
}

unit_injectable!(AccountController);

impl Controller for AccountController {
    fn routes(c: &mut ControllerDef<Self>) {
        c.get(
            "/me",
            "me",
            |_: Arc<Self>, user: Guarded<Session>| async move { user.0.0.clone() },
        );
        c.get(
            "/admin",
            "admin",
            |_: Arc<Self>, user: Guarded<Session>, level: Guarded<AdminOnly>| async move {
                format!("{} at level {}", user.into_inner().0, *level)
            },
        )
        .guard::<AdminOnly>();
    }
}

struct AccountModule;

impl Module for AccountModule {
    fn define(&self, m: &mut ModuleDef) {
        m.provide::<AppGuard<Session>>()
            .controller::<AccountController>();
    }
}

async fn as_user(router: &axum::Router, uri: &str, user: &str) -> common::TestResponse {
    let request = Request::get(uri)
        .header("x-user", user)
        .body(Body::empty())
        .unwrap();
    send(router, request).await
}

#[tokio::test]
async fn handlers_take_what_guards_prove() {
    let app = Hornero::new(AccountModule).build().await.unwrap();
    let router = app.router();

    let me = as_user(&router, "/me", "ada").await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body, "ada");
    assert_eq!(get(&router, "/me").await.status, StatusCode::UNAUTHORIZED);

    let admin = as_user(&router, "/admin", "admin-3").await;
    assert_eq!(admin.body, "admin-3 at level 3");
    assert_eq!(
        as_user(&router, "/admin", "ada").await.status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn override_proof_lets_every_request_through_with_the_proof() {
    let app = Hornero::new(AccountModule)
        .override_proof::<Session>(User("test".into()))
        .build()
        .await
        .unwrap();
    let me = get(&app.router(), "/me").await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body, "test");
}

#[tokio::test]
async fn a_proof_overridden_by_a_plain_guard_is_a_500() {
    struct Allow;
    impl Guard for Allow {
        async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
            Ok(())
        }
    }
    let app = Hornero::new(AccountModule)
        .override_guard::<Session>(Allow)
        .build()
        .await
        .unwrap();
    let me = get(&app.router(), "/me").await;
    assert_eq!(me.status, StatusCode::INTERNAL_SERVER_ERROR);
}

/// The `MissingGuard` problems of `err`, as tuples.
fn missing_guards(err: hornero_core::BootError) -> Vec<(String, String, String, String)> {
    err.problems()
        .iter()
        .map(|problem| match problem {
            Problem::MissingGuard {
                handler,
                guard,
                required_by,
                hint,
            } => (
                handler.clone(),
                guard.clone(),
                required_by.clone(),
                hint.clone(),
            ),
            other => panic!("unexpected problem: {other:?}"),
        })
        .collect()
}

#[test]
fn taking_the_proof_of_a_guard_that_does_not_run_is_a_bootstrap_error() {
    unit_injectable!(Unguarded);
    impl Controller for Unguarded {
        fn routes(c: &mut ControllerDef<Self>) {
            c.get(
                "/me",
                "me",
                |_: Arc<Self>, user: Guarded<Session>| async move { user.0.0.clone() },
            );
        }
    }
    struct App;
    impl Module for App {
        fn define(&self, m: &mut ModuleDef) {
            m.controller::<Unguarded>();
        }
    }

    let err = Hornero::new(App).validate().unwrap_err();
    let [(handler, guard, required_by, hint)] = &missing_guards(err)[..] else {
        panic!("one problem expected");
    };
    assert_eq!(handler, "Unguarded::me");
    assert_eq!(guard, "Session");
    assert_eq!(required_by, "its parameter `Guarded<Session>`");
    assert!(hint.contains("#[guards(Session)]"), "{hint}");

    // Listing the routes finds it too, as it constructs nothing either.
    assert!(Hornero::new(App).routes().is_err());
    // A global guard counts.
    Hornero::new(App).guard::<Session>().validate().unwrap();
}

#[test]
fn taking_a_proof_where_the_guard_does_not_apply_is_a_bootstrap_error() {
    unit_injectable!(PublicMe);
    impl Controller for PublicMe {
        fn routes(c: &mut ControllerDef<Self>) {
            c.get(
                "/me",
                "me",
                |_: Arc<Self>, user: Guarded<Session>| async move { user.0.0.clone() },
            )
            .meta(Public);
        }
    }
    struct App;
    impl Module for App {
        fn define(&self, m: &mut ModuleDef) {
            m.provide::<AppGuard<Session>>().controller::<PublicMe>();
        }
    }

    let err = Hornero::new(App).validate().unwrap_err();
    let [(_, guard, _, hint)] = &missing_guards(err)[..] else {
        panic!("one problem expected");
    };
    assert_eq!(guard, "Session");
    assert!(hint.contains("`applies` leaves the route out"), "{hint}");
}

#[test]
fn a_guard_must_run_after_the_guards_whose_proofs_it_reads() {
    unit_injectable!(Admin);
    impl Controller for Admin {
        fn routes(c: &mut ControllerDef<Self>) {
            c.get("/admin", "admin", |_: Arc<Self>| async { "" })
                .guard::<AdminOnly>()
                .guard::<Session>();
        }
    }
    struct App;
    impl Module for App {
        fn define(&self, m: &mut ModuleDef) {
            m.controller::<Admin>();
        }
    }

    let err = Hornero::new(App).validate().unwrap_err();
    let [(handler, guard, required_by, hint)] = &missing_guards(err)[..] else {
        panic!("one problem expected");
    };
    assert_eq!(handler, "Admin::admin");
    assert_eq!(guard, "Session");
    assert_eq!(required_by, "the guard `AdminOnly`");
    assert!(hint.contains("runs after"), "{hint}");

    let message = Hornero::new(App).validate().unwrap_err().to_string();
    assert!(
        message.contains("does not run before it on this route"),
        "{message}"
    );
}
