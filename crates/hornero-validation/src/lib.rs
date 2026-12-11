//! Request validation for hornero, the counterpart of Nest's `ValidationPipe`.
//!
//! Rust already parses requests into types; `Valid<E>` adds the rules serde cannot express:
//!
//! ```ignore
//! #[derive(Deserialize, Validate)]
//! struct CreateTodo {
//!     #[garde(length(min = 1, max = 200))]
//!     title: String,
//! }
//!
//! #[post("/")]
//! async fn create(&self, Valid(Json(input)): Valid<Json<CreateTodo>>) -> ... { }
//! ```
//!
//! Add `garde` (with the `derive` feature) to your own dependencies: its derive macro refers to
//! `::garde` paths.
//!
//! Failures become a 422 `HttpError` listing every field error ([`HttpError::validation`]); malformed input (bad JSON, a
//! missing query parameter) becomes an `HttpError` with the extractor's status, read with
//! [`HttpError::from_rejection`] as hornero reads any handler parameter's rejection. Both are
//! answers: they render through the application's error renderer (problem+json by default), and
//! exception filters do not see them. An inner extractor that rejects with an `HttpError` gives
//! that error as is, as it would as a handler parameter: a domain error it raised (with `?` or
//! `HttpError::raise`) still reaches the exception filter for its type.
//!
//! With the `openapi` feature, [`ValidationDoc`] puts the rules in the OpenAPI document too.

#![warn(missing_docs)]

use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::{Form, Json};
pub use garde;
use garde::Validate;
use hornero::{FieldError, HttpError};
/// Documents a struct's `#[garde(..)]` rules in the OpenAPI document, so the limits are written
/// once: derive it next to `Validate` and `ToSchema` (or `IntoParams`).
///
/// ```ignore
/// #[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
/// pub struct CreateTransaction {
///     #[garde(range(min = 1, max = MAX_AMOUNT))]
///     pub amount: i64, // minimum 1, maximum 100000000000
///     #[garde(length(chars, max = 200))]
///     pub note: String, // maxLength 200
///     #[garde(length(min = 1, max = MAX_MEMBERS), dive)]
///     pub participants: Vec<Participant>, // minItems 1, maxItems 50, and Participant's rules
/// }
/// ```
///
/// The document adds the rules of a handler's `Valid<Json<T>>` (and `Form`) body to `T`'s
/// schema, and those of `Valid<Query<T>>` to its parameters. The values are computed when the
/// document is built, so a rule may use a constant, which `#[schema(maximum = ..)]` cannot.
///
/// | `#[garde(..)]` | JSON Schema |
/// |---|---|
/// | `length(chars, min, max)` on a string | `minLength`, `maxLength` |
/// | `length(min, max)` on a collection | `minItems`, `maxItems` |
/// | `range(min, max)` on a number | `minimum`, `maximum` |
/// | `pattern(..)` | `pattern` |
/// | `email`, `url` | `format`: `email`, `uri` |
/// | `inner(..)` | the rules of an `Option`'s value, or an array's items |
/// | `dive` | the rules of the type dived into, which derives `ValidationDoc` too |
///
/// Other rules (`custom`, `ascii`, ...) are not documented. A string `length` that does not
/// count characters is a warning in [`warnings`](hornero::openapi::warnings): JSON Schema
/// counts characters, so `length(bytes, ..)` cannot be stated. So is a rule whose value differs
/// from one in `#[schema(..)]`; the document follows the rule.
#[cfg(feature = "openapi")]
pub use hornero_validation_macros::ValidationDoc;

/// Runs `garde` validation on the value extracted by `E`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Valid<E>(pub E);

/// Extractors whose payload can be validated.
pub trait Validated {
    /// The validated payload type.
    type Target: Validate;

    /// The payload to validate.
    fn target(&self) -> &Self::Target;
}

impl<T: Validate> Validated for Json<T> {
    type Target = T;
    fn target(&self) -> &T {
        &self.0
    }
}

impl<T: Validate> Validated for Query<T> {
    type Target = T;
    fn target(&self) -> &T {
        &self.0
    }
}

impl<T: Validate> Validated for Form<T> {
    type Target = T;
    fn target(&self) -> &T {
        &self.0
    }
}

impl<T: Validate> Validated for Path<T> {
    type Target = T;
    fn target(&self) -> &T {
        &self.0
    }
}

impl<S, E> FromRequest<S> for Valid<E>
where
    S: Send + Sync,
    E: FromRequest<S> + Validated,
    <E::Target as Validate>::Context: Default,
{
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        // Turn the rejection into a `Response` before awaiting: `E::Rejection` need not be `Send`.
        let rejection = match E::from_request(req, state).await {
            Ok(value) => {
                check(value.target()).map_err(IntoResponse::into_response)?;
                return Ok(Valid(value));
            }
            Err(rejection) => rejection.into_response(),
        };
        Err(reject(rejection).await)
    }
}

impl<S, E> FromRequestParts<S> for Valid<E>
where
    S: Send + Sync,
    E: FromRequestParts<S> + Validated,
    <E::Target as Validate>::Context: Default,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let rejection = match E::from_request_parts(parts, state).await {
            Ok(value) => {
                check(value.target()).map_err(IntoResponse::into_response)?;
                return Ok(Valid(value));
            }
            Err(rejection) => rejection.into_response(),
        };
        Err(reject(rejection).await)
    }
}

fn check<T: Validate>(value: &T) -> Result<(), HttpError>
where
    T::Context: Default,
{
    value
        .validate()
        .map_err(|report| HttpError::validation(field_errors(&report)))
}

/// The fields a garde report lists, as `Valid<E>` reports them: for running garde by hand and
/// answering with [`HttpError::validation`], as `Valid` does.
pub fn field_errors(report: &garde::Report) -> Vec<FieldError> {
    report
        .iter()
        .map(|(path, error)| FieldError::new(path.to_string(), error.message()))
        .collect()
}

/// Reads the inner extractor's rejection as hornero reads a handler parameter's: the `HttpError`
/// it carries, else its status, text and headers; a response that is not an error stays as is.
async fn reject(rejection: Response) -> Response {
    match HttpError::from_rejection(rejection).await {
        Ok(err) => err.into_response(),
        Err(answer) => answer,
    }
}
