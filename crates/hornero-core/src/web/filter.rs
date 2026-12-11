use std::error::Error;
use std::future::Future;
use std::marker::PhantomData;

use super::route::RouteContext;
use crate::di::injectable::Injectable;
use crate::di::key::Key;
use crate::di::resolver::Resolver;
use crate::error::HttpError;
use crate::util::{BoxError, BoxFuture};

/// Turns one domain error type into an [`HttpError`], Nest's `@Catch(TodoError)`.
///
/// A domain error enters the pipeline through `?` (or `HttpError::from`) in a guard, an
/// interceptor, an extractor or the handler. The most specific filter for its type (a
/// `Box<TodoError>` is a `TodoError` here) maps it: handler, then controller, then global
/// filters, each level in registration order. When none does, it stays a 500 whose source is the
/// original error. An `HttpError` built with a status (`HttpError::not_found`, say) is already an
/// answer, and no filter sees it.
///
/// ```ignore
/// impl ExceptionFilter for TodoErrorFilter {
///     type Error = TodoError;
///
///     async fn catch(&self, err: &TodoError, _: &RouteContext) -> HttpError {
///         match err {
///             TodoError::NotFound(id) => HttpError::not_found(format!("todo {id} not found")),
///             TodoError::Storage(_) => HttpError::internal("internal server error"),
///         }
///     }
/// }
/// ```
pub trait ExceptionFilter: Send + Sync + 'static {
    /// The error this filter handles.
    type Error: Error + Send + Sync + 'static;

    /// The HTTP answer for `err`. The original error becomes its source, for the log and for
    /// `is` / `downcast_ref` downstream, replacing any source the answer sets: a failure of the
    /// filter's own (a lookup it needed, say) is for the filter to log. The answer is final, even
    /// one built with `HttpError::from`: no filter maps it again. Headers added around `err` (a
    /// `(headers, err)` tuple, say) stay on it.
    fn catch(
        &self,
        err: &Self::Error,
        ctx: &RouteContext,
    ) -> impl Future<Output = HttpError> + Send;
}

/// A domain error whose answer depends on the error alone: the status of each variant is written
/// on the type, and [`StatusFilter<E>`] maps it, so neither a hand-written filter nor the
/// documentation repeats it. Usually derived:
///
/// ```ignore
/// #[derive(Debug, thiserror::Error, ErrorStatus)]
/// pub enum TodoError {
///     #[error("todo {0} not found")]
///     #[status(404, description = "No todo has this id")]
///     NotFound(u64),
///
///     #[error("todo storage failed")]
///     #[status(500)]
///     Storage(#[from] DbErr),
/// }
/// ```
///
/// A 4xx answers with the error's `Display` as its message; a 5xx with `internal server error`,
/// keeping the error as its (logged, never sent) source. `#[status(code, details)]` on a 4xx
/// variant with one field sends that field as the problem's `errors`; for a 422 the field must be a
/// `Vec<FieldError>`, as in the answer of [`HttpError::validation`](crate::HttpError::validation).
/// Handlers document what they raise with `#[raises(TodoError::NotFound)]`.
///
/// When the answer depends on the route or needs a provider, write an [`ExceptionFilter`] instead.
pub trait ErrorStatus: Error + Send + Sync + 'static {
    /// The answer for this error.
    fn answer(&self) -> HttpError;

    /// Every variant with the status it answers with, for documentation.
    fn statuses() -> &'static [VariantStatus];
}

/// One variant of an [`ErrorStatus`] type: what it answers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariantStatus {
    /// The variant's name; the type's name for a struct.
    pub variant: &'static str,
    /// The status code.
    pub status: u16,
    /// What the response means, for documentation; the status's reason phrase when `None`.
    pub description: Option<&'static str>,
    /// Whether the answer sends the variant's field as the problem's `errors`
    /// (`#[status(.., details)]`): for a 422, the `FieldError`s of `HttpError::validation`.
    pub details: bool,
}

/// The exception filter of an [`ErrorStatus`] type: answers each `E` with
/// [`ErrorStatus::answer`]. The answer does not depend on the route, so register it once for every
/// route, with `AppFilter<StatusFilter<E>>` in the module that owns `E`.
pub struct StatusFilter<E>(PhantomData<fn() -> E>);

#[diagnostic::do_not_recommend]
impl<E: ErrorStatus> Injectable for StatusFilter<E> {
    fn dependencies() -> Vec<Key> {
        Vec::new()
    }

    async fn construct(_: &Resolver) -> Result<Self, BoxError> {
        Ok(Self(PhantomData))
    }
}

impl<E: ErrorStatus> ExceptionFilter for StatusFilter<E> {
    type Error = E;

    async fn catch(&self, err: &E, _: &RouteContext) -> HttpError {
        err.answer()
    }
}

#[doc(hidden)]
pub trait ErasedFilter: Send + Sync {
    fn try_catch<'a>(
        &'a self,
        err: &'a (dyn Error + Send + Sync + 'static),
        ctx: &'a RouteContext,
    ) -> Option<BoxFuture<'a, HttpError>>;
}

impl<F: ExceptionFilter> ErasedFilter for F {
    fn try_catch<'a>(
        &'a self,
        err: &'a (dyn Error + Send + Sync + 'static),
        ctx: &'a RouteContext,
    ) -> Option<BoxFuture<'a, HttpError>> {
        let err = crate::error::unboxed::<F::Error>(err)?;
        Some(Box::pin(ExceptionFilter::catch(self, err, ctx)))
    }
}
