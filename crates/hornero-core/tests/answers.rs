//! `Created` answers, tower layers built from providers, and the bare errors layers answer with.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::post as axum_post;
use common::{get, send};
use hornero_core::{
    AppLayer, BoxError, BoxFuture, CallHandler, Controller, ControllerDef, Created, Hornero,
    HttpError, Injectable, Interceptor, Key, LayerProvider, Module, ModuleDef, Resolver,
    RouteContext,
};
use serde::Serialize;
use tower::{Layer, Service};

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

async fn post(router: &Router, uri: &str) -> common::TestResponse {
    send(router, Request::post(uri).body(Body::empty()).unwrap()).await
}

// --- `Created` -----------------------------------------------------------------------------

#[derive(Serialize)]
struct Item {
    id: u32,
}

/// Copies the `Location` the handler's answer ends up with into `x-seen`.
struct SeeLocation;

impl Injectable for SeeLocation {
    fn dependencies() -> Vec<Key> {
        Vec::new()
    }
    async fn construct(_: &Resolver) -> Result<Self, BoxError> {
        Ok(SeeLocation)
    }
}

impl Interceptor for SeeLocation {
    async fn intercept(
        &self,
        _: &RouteContext,
        req: Request,
        next: CallHandler,
    ) -> Result<Response, HttpError> {
        let mut response = next.handle(req).await?;
        if let Some(location) = response.headers().get(header::LOCATION).cloned() {
            response.headers_mut().insert("x-seen", location);
        }
        Ok(response)
    }
}

unit_injectable!(ItemController);

impl Controller for ItemController {
    fn routes(c: &mut ControllerDef<Self>) {
        c.prefix("/groups/{group_id}/items");
        c.post(
            "/",
            "create",
            |_: Arc<Self>, Path(_group): Path<u32>| async move {
                Created::child("4 2", Item { id: 42 })
            },
        )
        .interceptor::<SeeLocation>();
        c.post("/me", "me", |_: Arc<Self>| async {
            Created::at("/users/me", Item { id: 1 })
        });
        c.post("/elsewhere", "elsewhere", |_: Arc<Self>| async {
            Created::new("https://cdn.example.com/items/9", Item { id: 9 })
        });
        c.post("/missing", "missing", |_: Arc<Self>| async {
            Err::<Created<Item>, _>(HttpError::not_found("no such group"))
        });
    }
}

struct ItemModule;

impl Module for ItemModule {
    fn define(&self, m: &mut ModuleDef) {
        m.controller::<ItemController>().mount_router(
            "/raw",
            Router::new().route(
                "/",
                axum_post(|| async { Created::child(5, Item { id: 5 }) }),
            ),
        );
    }
}

#[tokio::test]
async fn created_answers_201_with_the_location_under_the_request_path() {
    let app = Hornero::new(ItemModule)
        .global_prefix("/api")
        .build()
        .await
        .unwrap();
    let response = post(&app.router(), "/api/groups/7/items").await;
    assert_eq!(response.status, StatusCode::CREATED);
    assert_eq!(response.body, r#"{"id":42}"#);
    assert_eq!(
        response.headers[header::LOCATION],
        "/api/groups/7/items/4%202"
    );
    // Interceptors see the final header.
    assert_eq!(response.headers["x-seen"], "/api/groups/7/items/4%202");
}

#[tokio::test]
async fn created_at_resolves_under_the_global_prefix() {
    let app = Hornero::new(ItemModule)
        .global_prefix("/api/")
        .build()
        .await
        .unwrap();
    let response = post(&app.router(), "/api/groups/7/items/me").await;
    assert_eq!(response.headers[header::LOCATION], "/api/users/me");

    let app = Hornero::new(ItemModule).build().await.unwrap();
    let response = post(&app.router(), "/groups/7/items/me").await;
    assert_eq!(response.headers[header::LOCATION], "/users/me");
}

#[tokio::test]
async fn created_locations_keep_the_router_the_app_is_nested_in() {
    let app = Hornero::new(ItemModule)
        .global_prefix("/api")
        .build()
        .await
        .unwrap();
    let outer = Router::new().nest("/v1", app.router());

    let response = post(&outer, "/v1/api/groups/7/items").await;
    assert_eq!(
        response.headers[header::LOCATION],
        "/v1/api/groups/7/items/4%202"
    );
    let response = post(&outer, "/v1/api/groups/7/items/me").await;
    assert_eq!(response.headers[header::LOCATION], "/v1/api/users/me");
}

#[tokio::test]
async fn created_new_keeps_the_location_as_given() {
    let app = Hornero::new(ItemModule).build().await.unwrap();
    let response = post(&app.router(), "/groups/7/items/elsewhere").await;
    assert_eq!(response.status, StatusCode::CREATED);
    assert_eq!(
        response.headers[header::LOCATION],
        "https://cdn.example.com/items/9"
    );
}

#[tokio::test]
async fn a_failed_created_handler_answers_its_error() {
    let app = Hornero::new(ItemModule).build().await.unwrap();
    let response = post(&app.router(), "/groups/7/items/missing").await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert!(response.headers.get(header::LOCATION).is_none());
}

#[tokio::test]
async fn a_relative_created_outside_a_controller_has_no_location() {
    let app = Hornero::new(ItemModule).build().await.unwrap();
    let response = post(&app.router(), "/raw").await;
    assert_eq!(response.status, StatusCode::CREATED);
    assert!(response.headers.get(header::LOCATION).is_none());
}

// --- `AppLayer` ----------------------------------------------------------------------------

/// A tower layer adding `x-tag` to every response.
#[derive(Clone)]
struct Tag(HeaderValue);

impl<S> Layer<S> for Tag {
    type Service = Tagged<S>;

    fn layer(&self, inner: S) -> Tagged<S> {
        Tagged(inner, self.0.clone())
    }
}

#[derive(Clone)]
struct Tagged<S>(S, HeaderValue);

impl<S> Service<Request> for Tagged<S>
where
    S: Service<Request, Response = Response>,
    S::Future: Send + 'static,
{
    type Response = Response;
    type Error = S::Error;
    type Future = BoxFuture<'static, Result<Response, S::Error>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), S::Error>> {
        self.0.poll_ready(cx)
    }

    fn call(&mut self, req: Request) -> Self::Future {
        let response = self.0.call(req);
        let tag = self.1.clone();
        Box::pin(async move {
            let mut response = response.await?;
            response.headers_mut().insert("x-tag", tag);
            Ok(response)
        })
    }
}

/// Configuration the layer needs, from DI.
struct TagName(&'static str);

/// Builds `Tag` from `TagName`, counting how often.
struct Tagging {
    name: Arc<TagName>,
    built: Arc<AtomicUsize>,
}

impl Injectable for Tagging {
    fn dependencies() -> Vec<Key> {
        vec![Key::of::<TagName>()]
    }
    async fn construct(r: &Resolver) -> Result<Self, BoxError> {
        Ok(Tagging {
            name: r.get()?,
            built: Arc::new(AtomicUsize::new(0)),
        })
    }
}

impl LayerProvider for Tagging {
    type Layer = Tag;

    fn layer(&self) -> Tag {
        self.built.fetch_add(1, Ordering::SeqCst);
        Tag(HeaderValue::from_static(self.name.0))
    }
}

unit_injectable!(PingController);

impl Controller for PingController {
    fn routes(c: &mut ControllerDef<Self>) {
        c.get("/ping", "ping", |_: Arc<Self>| async { "pong" });
        c.get("/conflict", "conflict", |_: Arc<Self>| async {
            StatusCode::CONFLICT
        });
    }
}

struct TaggedModule;

impl Module for TaggedModule {
    fn define(&self, m: &mut ModuleDef) {
        m.provide_value(TagName("from-di"))
            .provide::<Tagging>()
            .provide::<AppLayer<Tagging>>()
            .controller::<PingController>();
    }
}

#[tokio::test]
async fn app_layers_are_built_once_from_their_providers() {
    let app = Hornero::new(TaggedModule).build().await.unwrap();
    let router = app.router();
    for uri in ["/ping", "/ping", "/nowhere"] {
        let response = get(&router, uri).await;
        assert_eq!(response.headers["x-tag"], "from-di", "{uri}");
    }
    let tagging = app
        .get::<Tagging>()
        .expect("the layer's provider is a singleton");
    assert_eq!(tagging.built.load(Ordering::SeqCst), 1);
}

#[test]
fn app_layers_need_their_providers_dependencies() {
    struct Bare;
    impl Module for Bare {
        fn define(&self, m: &mut ModuleDef) {
            m.provide::<AppLayer<Tagging>>()
                .controller::<PingController>();
        }
    }
    let err = Hornero::new(Bare).validate().unwrap_err();
    assert!(err.to_string().contains("TagName"), "{err}");
}

// --- bare errors -----------------------------------------------------------------------------

/// A layer answering `/slow` with a bare 408, as a timeout layer would.
fn timeout(req: Request, next: Next) -> BoxFuture<'static, Response> {
    Box::pin(async move {
        if req.uri().path() == "/slow" {
            let mut response = StatusCode::REQUEST_TIMEOUT.into_response();
            response
                .headers_mut()
                .insert("retry-after", HeaderValue::from_static("1"));
            return response;
        }
        next.run(req).await
    })
}

#[tokio::test]
async fn bare_errors_from_layers_are_rendered_with_their_headers() {
    let app = Hornero::new(TaggedModule)
        .layer(from_fn(timeout))
        .build()
        .await
        .unwrap();
    let response = get(&app.router(), "/slow").await;
    assert_eq!(response.status, StatusCode::REQUEST_TIMEOUT);
    assert_eq!(
        response.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    assert_eq!(response.headers["retry-after"], "1");
    assert_eq!(response.json()["detail"], "request timeout");
}

#[tokio::test]
async fn bare_statuses_handlers_answer_with_stay_bare() {
    let app = Hornero::new(TaggedModule).build().await.unwrap();
    let response = get(&app.router(), "/conflict").await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    assert!(response.body.is_empty());
    assert!(response.headers.get(header::CONTENT_TYPE).is_none());
}
