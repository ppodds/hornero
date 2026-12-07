use std::fmt;

use hornero::RouteInfo;
use hornero::openapi::ApiErrors;
use hornero::prelude::*;
use sea_orm::DbErr;

/// What can go wrong in the todo feature. The service raises it without knowing about HTTP.
#[derive(Debug)]
pub enum TodoError {
    NotFound(i32),
    Storage(DbErr),
}

impl fmt::Display for TodoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TodoError::NotFound(id) => write!(f, "todo {id} does not exist"),
            TodoError::Storage(_) => f.write_str("todo storage failed"),
        }
    }
}

impl std::error::Error for TodoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TodoError::Storage(err) => Some(err),
            TodoError::NotFound(_) => None,
        }
    }
}

impl From<DbErr> for TodoError {
    fn from(err: DbErr) -> Self {
        TodoError::Storage(err)
    }
}

/// Turns a `TodoError` that a handler raised with `?` into an HTTP error, Nest's
/// `@Catch(TodoError)`. Storage failures stay opaque 500s, logged with their cause.
#[derive(Injectable)]
pub struct TodoErrorFilter;

impl ExceptionFilter for TodoErrorFilter {
    type Error = TodoError;

    async fn catch(&self, err: &TodoError, _: &RouteContext) -> HttpError {
        match err {
            TodoError::NotFound(id) => HttpError::not_found(format!("todo {id} not found")),
            TodoError::Storage(_) => HttpError::internal("internal server error"),
        }
    }
}

/// The 404 in the OpenAPI document, on the routes that look a todo up by id: written once here
/// instead of on each handler. `#[derive(Injectable)]` records it for the routes the filter is on.
impl ApiErrors for TodoErrorFilter {
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
        if !route.path().ends_with("/{id}") {
            return Vec::new();
        }
        vec![(404, "No todo has this id")]
    }
}
