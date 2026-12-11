use hornero::prelude::*;
use sea_orm::DbErr;

/// What can go wrong with transactions. The service raises it without knowing about HTTP.
#[derive(Debug, thiserror::Error, ErrorStatus)]
pub enum TransactionError {
    #[error("transaction {0} not found")]
    #[status(404, description = "No such transaction in the group")]
    NotFound(i32),
    /// Fields that name what they may not: a category of another group, a payer or participant
    /// who is not a member, a split that does not add up. Shaped like a validation failure, so
    /// clients show each next to its field.
    #[error("validation failed")]
    #[status(
        422,
        description = "`category_id`, `payer_id` or a participant is not in the group, or the \
                       split does not add up",
        details
    )]
    Invalid(Vec<FieldError>),
    /// Only whoever recorded it, or the owner, changes a transaction (decision D5).
    #[error("only whoever recorded the transaction, or the group's owner, may change it")]
    #[status(
        403,
        description = "Only whoever recorded it, or the owner, may change or delete it"
    )]
    NotAllowed,
    /// Someone it involves has left the group: changing it would give a non-member a balance.
    #[error("a member involved has left the group, so the transaction can no longer change")]
    #[status(409, description = "Its payer or a participant has left the group")]
    FormerMember,
    #[error("transaction storage failed")]
    #[status(500)]
    Storage(#[from] DbErr),
}

#[cfg(test)]
mod tests {
    use hornero::axum::http::StatusCode;
    use serde_json::json;

    use super::*;

    #[test]
    fn invalid_fields_are_a_422_listing_them() {
        let err = TransactionError::Invalid(vec![
            FieldError::new("payer_id", "is not a member of this group"),
            FieldError::new("split", "the amounts add up to 1, not 2"),
        ]);
        let mapped = err.answer();
        assert_eq!(mapped.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            mapped.details(),
            Some(&json!([
                { "path": "payer_id", "message": "is not a member of this group" },
                { "path": "split", "message": "the amounts add up to 1, not 2" },
            ]))
        );
    }
}
