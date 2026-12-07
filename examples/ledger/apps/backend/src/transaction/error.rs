use std::fmt;

use hornero::RouteInfo;
use hornero::openapi::ApiErrors;
use hornero::prelude::*;
use sea_orm::DbErr;

use crate::common::{FieldError, unprocessable};

/// What can go wrong with transactions. The service raises it without knowing about HTTP.
#[derive(Debug)]
pub enum TransactionError {
    NotFound(i32),
    /// Fields that name what they may not: a category of another group, a payer or participant
    /// who is not a member, a split that does not add up. Shaped like a validation failure, so
    /// clients show each next to its field.
    Invalid(Vec<FieldError>),
    /// Only whoever recorded it, or the owner, changes a transaction (decision D5).
    NotAllowed,
    /// Someone it involves has left the group: changing it would give a non-member a balance.
    FormerMember,
    Storage(DbErr),
}

impl fmt::Display for TransactionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransactionError::NotFound(id) => write!(f, "transaction {id} not found"),
            TransactionError::Invalid(_) => f.write_str("validation failed"),
            TransactionError::NotAllowed => f.write_str(
                "only whoever recorded the transaction, or the group's owner, may change it",
            ),
            TransactionError::FormerMember => f.write_str(
                "a member involved has left the group, so the transaction can no longer change",
            ),
            TransactionError::Storage(_) => f.write_str("transaction storage failed"),
        }
    }
}

impl std::error::Error for TransactionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TransactionError::Storage(err) => Some(err),
            _ => None,
        }
    }
}

impl From<DbErr> for TransactionError {
    fn from(err: DbErr) -> Self {
        TransactionError::Storage(err)
    }
}

/// Maps `TransactionError` to a status.
#[derive(Injectable)]
pub struct TransactionErrorFilter;

impl ExceptionFilter for TransactionErrorFilter {
    type Error = TransactionError;

    async fn catch(&self, err: &TransactionError, _: &RouteContext) -> HttpError {
        match err {
            TransactionError::NotFound(_) => HttpError::not_found(err.to_string()),
            TransactionError::Invalid(errors) => unprocessable(errors.clone()),
            TransactionError::NotAllowed => HttpError::forbidden(err.to_string()),
            TransactionError::FormerMember => HttpError::conflict(err.to_string()),
            TransactionError::Storage(_) => HttpError::internal("internal server error"),
        }
    }
}

/// The 404 of the routes that look a transaction up by id. It replaces the group guard's 404 on
/// those routes, so it covers both. The handlers describe their 403, 409 and 422.
impl ApiErrors for TransactionErrorFilter {
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
        if !route.path().ends_with("/{id}") {
            return Vec::new();
        }
        vec![(
            404,
            "No such transaction in the group, or no such group for you",
        )]
    }
}

#[cfg(test)]
mod tests {
    use hornero::axum::http::{Method, StatusCode};
    use serde_json::json;

    use super::*;

    /// What the filter answers `err` with, on any route.
    async fn answer(err: &TransactionError) -> HttpError {
        TransactionErrorFilter
            .catch(err, &RouteContext::new(Method::GET, "/"))
            .await
    }

    #[tokio::test]
    async fn invalid_fields_are_a_422_listing_them() {
        let err = TransactionError::Invalid(vec![
            FieldError::new("payer_id", "is not a member of this group"),
            FieldError::new("split", "the amounts add up to 1, not 2"),
        ]);
        let mapped = answer(&err).await;
        assert_eq!(mapped.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            mapped.details(),
            Some(&json!([
                { "path": "payer_id", "message": "is not a member of this group" },
                { "path": "split", "message": "the amounts add up to 1, not 2" },
            ]))
        );
    }

    #[tokio::test]
    async fn errors_map_to_their_statuses() {
        for (err, status) in [
            (TransactionError::NotFound(1), StatusCode::NOT_FOUND),
            (TransactionError::NotAllowed, StatusCode::FORBIDDEN),
            (TransactionError::FormerMember, StatusCode::CONFLICT),
        ] {
            assert_eq!(answer(&err).await.status(), status, "{err:?}");
        }
    }
}
