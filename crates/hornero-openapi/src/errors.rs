use hornero_core::{Metadata, RouteInfo};

/// A guard, extractor or exception filter whose answers are documented as error responses: the
/// statuses it rejects requests with, or a domain error turns into, written once on it instead of
/// an `#[api_response]` on every handler.
///
/// Every route the enhancer runs on (globally, module-wide through `AppGuard` or `AppFilter`, on
/// the controller or on the handler) documents the [`responses`](ApiErrors::responses) it gives
/// for that route; a guard whose [`applies`](hornero_core::Guard::applies) leaves a route out
/// documents nothing there. The body is hornero's `ProblemDetails` (`ValidationProblem` for a
/// 422), as for any 4xx or 5xx `#[api_response]`.
///
/// Descriptions of one status from several places are merged into a list: the route's own
/// `#[api_response]` (the handler's, then the controller's), `#[raises(..)]`, `Valid<..>`, then
/// the guards, extractors and filters in the order they run or are tried. A route's
/// `#[api_response(.., replace)]` keeps its own description only.
///
/// ```rust,ignore
/// impl ApiErrors for SessionGuard {
///     fn responses(_route: &RouteInfo) -> Vec<(u16, &'static str)> {
///         vec![(401, "Not logged in, or the session has expired")]
///     }
/// }
/// ```
///
/// ```rust,ignore
/// impl ApiErrors for TodoErrorFilter {
///     fn responses(_route: &RouteInfo) -> Vec<(u16, &'static str)> {
///         vec![(404, "No todo has this id"), (409, "The todo was changed meanwhile")]
///     }
/// }
/// ```
///
/// hornero cannot tell which routes raise a filter's error, so it asks for every route the filter
/// is tried on; a domain error documented per route is better declared with `#[raises(..)]` (see
/// `ErrorStatus`). An enhancer whose statuses differ by route answers from the route's metadata:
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
    /// The responses the enhancer answers with on `route`, which it runs or is tried on: status
    /// code and description. Empty when it cannot answer with an error there.
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)>;
}

/// What [`describe_errors`] stores in an enhancer's metadata.
#[derive(Clone, Copy)]
pub(crate) struct ErrorsDoc {
    pub(crate) responses: fn(&RouteInfo) -> Vec<(u16, &'static str)>,
}

/// Records `F`'s [`ApiErrors`] responses in the metadata an enhancer describes itself with, for a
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
