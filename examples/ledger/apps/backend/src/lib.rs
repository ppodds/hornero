//! A shared expense tracker API: accounts, groups, transactions split among the members, and
//! settling up in as few transfers as possible. A RESTful design with a complete OpenAPI
//! document, consumed by the Nuxt front end in `../frontend`. Read it top-down:
//!
//! * [`app`] – the root module: configuration, database, documentation, feature modules.
//! * [`migration`] – the tables, as sea-orm-migration migrations applied at startup.
//! * [`entity`] – the SeaORM entities, shared by the feature modules that query them.
//! * [`auth`] – accounts, cookie sessions, and the global guard that requires one.
//! * [`access`] – the guard that keeps each group to its members.
//! * [`balance`] – who owes whom, shared by the modules below.
//! * [`group`], [`category`], [`transaction`], [`report`], [`settlement`] – one feature module
//!   per resource.
//! * [`openapi`] – the document's metadata, and what the signatures cannot say (`Location`).

pub mod access;
pub mod app;
pub mod auth;
pub mod balance;
pub mod category;
pub mod common;
pub mod entity;
pub mod group;
pub mod migration;
pub mod openapi;
pub mod report;
pub mod secret;
pub mod settlement;
pub mod transaction;

use hornero::Hornero;
use tower_http::trace::TraceLayer;

/// Every route, the documentation included, lives under this prefix. The front end proxies it,
/// so the browser sees one origin and needs no CORS.
pub const API_PREFIX: &str = "/api";

/// The application builder shared by `main` and the tests.
pub fn hornero() -> Hornero {
    Hornero::new(app::AppModule)
        .global_prefix(API_PREFIX)
        .layer(TraceLayer::new_for_http())
}

/// The URL of a created resource, for the `Location` header of a 201.
pub(crate) fn location(collection: &str, id: i32) -> String {
    format!("{API_PREFIX}/{collection}/{id}")
}
