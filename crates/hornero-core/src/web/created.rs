//! `201 Created` with the new resource's URL in `Location`.

use axum::Json;
use axum::extract::{OriginalUri, Request};
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::app::join_paths;

/// 201 Created: the URL of what was created in `Location`, and `body` as JSON.
///
/// ```ignore
/// #[post("/")]
/// async fn create(&self, Json(input): Json<CreateTodo>) -> Result<Created<Todo>, HttpError> {
///     let todo = self.todos.create(input).await?;
///     Ok(Created::child(todo.id, todo)) // POST /api/todos → Location: /api/todos/42
/// }
/// ```
///
/// `#[routes]` documents the 201, its body and the `Location` header from the return type, so the
/// handler needs no `#[api_response(201)]`.
///
/// [`child`](Self::child) and [`at`](Self::at) give a path the route resolves, from the request's
/// path and the global prefix, so they only work as the answer of a controller handler. A handler
/// of a mounted axum router uses [`new`](Self::new), which works anywhere.
pub struct Created<T> {
    location: Location,
    body: T,
}

#[derive(Clone)]
enum Location {
    /// Under the request's path.
    Child(String),
    /// Under the global prefix.
    App(String),
    /// As given.
    Exact(String),
}

impl<T> Created<T> {
    /// `Location` is the request's path followed by `/{id}`: `POST /api/groups/1/transactions`
    /// answers `Location: /api/groups/1/transactions/42`. `id` is percent-encoded as one path
    /// segment.
    pub fn child(id: impl std::fmt::Display, body: T) -> Self {
        Self {
            location: Location::Child(encode_segment(&id.to_string())),
            body,
        }
    }

    /// `Location` is `path` under the global prefix: with the prefix `/api`,
    /// `Created::at("/auth/me", user)` answers `Location: /api/auth/me`. When the application is
    /// nested in another router, the path it is nested under comes first, as for
    /// [`child`](Self::child).
    pub fn at(path: impl Into<String>, body: T) -> Self {
        Self {
            location: Location::App(path.into()),
            body,
        }
    }

    /// `Location` is `location` as given: an absolute URL, or a path that already has the global
    /// prefix.
    pub fn new(location: impl Into<String>, body: T) -> Self {
        Self {
            location: Location::Exact(location.into()),
            body,
        }
    }
}

/// A `Location` the route resolves, from [`Created::child`] or [`Created::at`].
#[derive(Clone)]
pub(crate) struct PendingLocation(Location);

impl<T: Serialize> IntoResponse for Created<T> {
    fn into_response(self) -> Response {
        let mut response = (StatusCode::CREATED, Json(self.body)).into_response();
        if response.status() != StatusCode::CREATED {
            // The body failed to serialize; that answer stands.
            return response;
        }
        match self.location {
            Location::Exact(location) => set_location(&mut response, &location),
            pending => {
                response.extensions_mut().insert(PendingLocation(pending));
            }
        }
        response
    }
}

/// Where a request was sent, for [`resolve_location`].
pub(crate) struct RequestPath {
    /// The path the client asked for, even when the application is nested in another router.
    full: Uri,
    /// The part of it outside the application: the path an outer `Router::nest` put it under,
    /// empty when the application is not nested.
    outer: String,
}

pub(crate) fn request_path(req: &Request) -> RequestPath {
    match req.extensions().get::<OriginalUri>() {
        Some(OriginalUri(uri)) => RequestPath {
            outer: uri
                .path()
                .strip_suffix(req.uri().path())
                .unwrap_or_default()
                .to_owned(),
            full: uri.clone(),
        },
        None => RequestPath {
            full: req.uri().clone(),
            outer: String::new(),
        },
    }
}

/// Turns the pending location of a [`Created`] answer into its `Location` header.
pub(crate) fn resolve_location(response: &mut Response, request: &RequestPath, prefix: &str) {
    let Some(PendingLocation(location)) = response.extensions_mut().remove::<PendingLocation>()
    else {
        return;
    };
    let location = match location {
        Location::Child(id) => format!("{}/{id}", request.full.path().trim_end_matches('/')),
        Location::App(path) => join_paths(&[&request.outer, prefix, &path]),
        Location::Exact(location) => location,
    };
    set_location(response, &location);
}

/// Whether `response` is a [`Created`] whose location nothing resolved, because it was not the
/// answer of a controller handler. Removes the pending location.
pub(crate) fn take_unresolved(response: &mut Response) -> bool {
    response
        .extensions_mut()
        .remove::<PendingLocation>()
        .is_some()
}

fn set_location(response: &mut Response, location: &str) {
    match HeaderValue::try_from(location) {
        Ok(value) => {
            response.headers_mut().insert(header::LOCATION, value);
        }
        Err(_) => {
            tracing::warn!(
                location,
                "a `Created` location is not a valid header value and was dropped"
            );
        }
    }
}

/// Percent-encodes everything a path segment cannot hold as is (RFC 3986 `pchar`).
fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'!'
            | b'$'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'='
            | b':'
            | b'@' => encoded.push(byte as char),
            byte => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::encode_segment;

    #[test]
    fn ids_are_encoded_as_one_path_segment() {
        assert_eq!(encode_segment("42"), "42");
        assert_eq!(encode_segment("a b/c"), "a%20b%2Fc");
        assert_eq!(encode_segment("café"), "caf%C3%A9");
        assert_eq!(encode_segment("user@host:1"), "user@host:1");
    }
}
