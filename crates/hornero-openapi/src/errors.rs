use hornero_core::{Metadata, RouteInfo};

/// An exception filter whose answers are documented as error responses: the statuses a domain
/// error turns into, written once on the filter instead of an `#[api_response]` on every handler
/// that raises it.
///
/// Every route the filter is tried on (global, module-wide through `AppFilter`, controller or
/// handler) documents the [`responses`](ApiErrors::responses) the filter gives for it. The body
/// is hornero's `ProblemDetails`, as for any 4xx or 5xx `#[api_response]`, and the route's own
/// `#[api_response]` (the handler's or the controller's) wins for the same status. When several
/// filters of one route document a status, the one tried first wins.
///
/// ```rust,ignore
/// impl ApiErrors for TodoErrorFilter {
///     fn responses(_route: &RouteInfo) -> Vec<(u16, &'static str)> {
///         vec![(404, "No todo has this id"), (409, "The todo was changed meanwhile")]
///     }
/// }
/// ```
///
/// hornero cannot tell which routes raise the filter's error, so it asks for every route the
/// filter is tried on. A global filter, or one whose statuses differ by route, answers from the
/// route's path or metadata:
///
/// ```rust,ignore
/// impl ApiErrors for GroupErrorFilter {
///     fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
///         let mut responses = vec![(404, "No such group")];
///         if route.meta::<OwnerOnly>().is_some() {
///             responses.push((403, "Only the owner may do this"));
///         }
///         responses
///     }
/// }
/// ```
///
/// With hornero's `openapi` feature, `#[derive(Injectable)]` (and `#[injectable]`) record the
/// responses on their own. A hand-written `Injectable` impl calls [`describe_errors`] from
/// [`Injectable::describe`](hornero_core::Injectable::describe).
pub trait ApiErrors {
    /// The responses the filter answers with on `route`, which it is tried on: status code and
    /// description. Empty when the route cannot raise the filter's error.
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)>;
}

/// What [`describe_errors`] stores in a filter's metadata.
#[derive(Clone, Copy)]
pub(crate) struct ErrorsDoc {
    pub(crate) responses: fn(&RouteInfo) -> Vec<(u16, &'static str)>,
}

/// Records `F`'s [`ApiErrors`] responses in the metadata a filter describes itself with, for a
/// hand-written [`Injectable::describe`](hornero_core::Injectable::describe):
///
/// ```rust,ignore
/// impl Injectable for TodoErrorFilter {
///     // dependencies, construct ...
///     fn describe(meta: &mut Metadata) {
///         hornero::openapi::describe_errors::<Self>(meta);
///     }
/// }
/// ```
pub fn describe_errors<F: ApiErrors>(meta: &mut Metadata) {
    meta.insert(ErrorsDoc {
        responses: F::responses,
    });
}
