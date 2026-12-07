use std::fmt;

use hornero::RouteInfo;
use hornero::openapi::ApiErrors;
use hornero::prelude::*;
use sea_orm::DbErr;

#[derive(Debug)]
pub enum SettlementError {
    NotFound(i32),
    /// The balances changed since the plan was made.
    Stale,
    NothingToSettle,
    /// Only whoever confirmed it, or the owner, undoes a settlement.
    NotAllowed,
    /// A transfer involves someone who left: undoing it would give them a balance.
    FormerMember,
    Storage(DbErr),
}

impl fmt::Display for SettlementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettlementError::NotFound(id) => write!(f, "settlement {id} not found"),
            SettlementError::Stale => f.write_str(
                "the balances changed since the plan was made; review the new plan",
            ),
            SettlementError::NothingToSettle => f.write_str("nothing to settle: nobody owes anybody"),
            SettlementError::NotAllowed => f.write_str(
                "only whoever confirmed the settlement, or the group's owner, may undo it",
            ),
            SettlementError::FormerMember => f.write_str(
                "a member it involves has left the group, so the settlement can no longer be undone",
            ),
            SettlementError::Storage(_) => f.write_str("settlement storage failed"),
        }
    }
}

impl std::error::Error for SettlementError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SettlementError::Storage(err) => Some(err),
            _ => None,
        }
    }
}

impl From<DbErr> for SettlementError {
    fn from(err: DbErr) -> Self {
        SettlementError::Storage(err)
    }
}

#[derive(Injectable)]
pub struct SettlementErrorFilter;

impl ExceptionFilter for SettlementErrorFilter {
    type Error = SettlementError;

    async fn catch(&self, err: &SettlementError, _: &RouteContext) -> HttpError {
        match err {
            SettlementError::NotFound(_) => HttpError::not_found(err.to_string()),
            SettlementError::NotAllowed => HttpError::forbidden(err.to_string()),
            SettlementError::Stale
            | SettlementError::NothingToSettle
            | SettlementError::FormerMember => HttpError::conflict(err.to_string()),
            SettlementError::Storage(_) => HttpError::internal("internal server error"),
        }
    }
}

/// The 404 of the routes that look a settlement up by id, covering the group guard's too.
impl ApiErrors for SettlementErrorFilter {
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
        if !route.path().ends_with("/{id}") {
            return Vec::new();
        }
        vec![(
            404,
            "No such settlement in the group, or no such group for you",
        )]
    }
}

#[cfg(test)]
mod tests {
    use hornero::axum::http::{Method, StatusCode};

    use super::*;

    /// What the filter answers `err` with, on any route.
    async fn answer(err: &SettlementError) -> HttpError {
        SettlementErrorFilter
            .catch(err, &RouteContext::new(Method::GET, "/"))
            .await
    }

    #[tokio::test]
    async fn errors_map_to_their_statuses() {
        for (err, status) in [
            (SettlementError::NotFound(1), StatusCode::NOT_FOUND),
            (SettlementError::Stale, StatusCode::CONFLICT),
            (SettlementError::NothingToSettle, StatusCode::CONFLICT),
            (SettlementError::FormerMember, StatusCode::CONFLICT),
            (SettlementError::NotAllowed, StatusCode::FORBIDDEN),
        ] {
            assert_eq!(answer(&err).await.status(), status, "{err:?}");
        }
    }
}
