use hornero_core::Metadata;
use utoipa::IntoParams;
use utoipa::openapi::path::{Parameter, ParameterIn};

/// A guard or extractor that reads request parameters, documented on every route it runs on: a
/// `GroupGuard` reading `{group_id}` documents it as an integer, so handlers need not extract a
/// parameter they do not use just for the document.
///
/// ```rust,ignore
/// #[derive(Deserialize, IntoParams)]
/// #[into_params(parameter_in = Path)]
/// struct GroupPath {
///     /// The group's id.
///     group_id: i32,
/// }
///
/// impl ApiParams for GroupGuard {
///     type Params = GroupPath;
/// }
/// ```
///
/// A handler's own `Path<..>` and `Query<..>` take precedence for the parameters they describe.
/// Parameters without a location in `#[into_params(parameter_in = ..)]` are path parameters.
///
/// With hornero's `openapi` feature, `#[derive(Injectable)]` (and `#[injectable]`) record the
/// parameters on their own. A hand-written `Injectable` impl calls [`describe_params`] from
/// [`Injectable::describe`](hornero_core::Injectable::describe).
pub trait ApiParams {
    /// The parameters, as utoipa describes them.
    type Params: IntoParams;
}

/// What [`describe_params`] stores in an enhancer's metadata.
#[derive(Clone, Copy)]
pub(crate) struct ParamsDescription {
    pub(crate) params: fn() -> Vec<Parameter>,
}

/// Records `T`'s [`ApiParams`] in the metadata an enhancer describes itself with, for a
/// hand-written [`Injectable::describe`](hornero_core::Injectable::describe).
pub fn describe_params<T: ApiParams>(meta: &mut Metadata) {
    meta.insert(ParamsDescription {
        params: || T::Params::into_params(|| Some(ParameterIn::Path)),
    });
}
