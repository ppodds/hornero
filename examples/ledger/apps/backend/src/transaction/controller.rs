use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{
    CreateTransaction, Transaction, TransactionPage, TransactionQuery, UpdateTransaction,
};
use super::error::TransactionError;
use super::service::TransactionService;
use crate::access::{GroupGuard, GroupMember};

/// `/groups/{group_id}/transactions`: a paginated, filterable collection resource. Every member
/// sees every transaction of the group.
#[controller("/groups/{group_id}/transactions")]
#[guards(GroupGuard)]
#[api_tags("Transactions")]
pub struct TransactionController {
    transactions: Arc<TransactionService>,
}

#[routes]
impl TransactionController {
    /// Lists the group's transactions, a page at a time.
    ///
    /// Newest first unless `sort` says otherwise. The filters combine: `from`, `to`, `kind`,
    /// `category_id` and `q` all have to match.
    #[get("/")]
    async fn list(
        &self,
        me: GroupMember,
        Valid(Query(query)): Valid<Query<TransactionQuery>>,
    ) -> Result<Json<TransactionPage>, HttpError> {
        Ok(Json(self.transactions.list(me.group_id, query).await?))
    }

    /// Finds one transaction.
    #[get("/{id}")]
    #[raises(TransactionError::NotFound)]
    async fn find_one(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
    ) -> Result<Json<Transaction>, HttpError> {
        Ok(Json(self.transactions.get(me.group_id, id).await?))
    }

    /// Records a transaction.
    ///
    /// Its kind comes from the category: filing it under "Salary" makes it an income. The caller
    /// paid it and every member shares it equally, unless `payer_id` and `split` say otherwise.
    #[post("/")]
    #[api_response(201, description = "The recorded transaction")]
    #[raises(TransactionError::Invalid)]
    async fn create(
        &self,
        me: GroupMember,
        Valid(Json(input)): Valid<Json<CreateTransaction>>,
    ) -> Result<Created<Transaction>, HttpError> {
        let transaction = self.transactions.create(&me, input).await?;
        Ok(Created::child(transaction.id, transaction))
    }

    /// Changes a transaction.
    ///
    /// Whoever recorded it and the group's owner may. Absent fields stay as they are;
    /// `updated_at` moves only when something changed. Settled transactions can change too: the
    /// difference shows up in the balances, for the next settlement.
    #[patch("/{id}")]
    #[raises(
        TransactionError::NotFound,
        TransactionError::NotAllowed,
        TransactionError::FormerMember,
        TransactionError::Invalid
    )]
    async fn update(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
        Valid(Json(input)): Valid<Json<UpdateTransaction>>,
    ) -> Result<Json<Transaction>, HttpError> {
        Ok(Json(self.transactions.update(&me, id, input).await?))
    }

    /// Deletes a transaction.
    ///
    /// Whoever recorded it and the group's owner may.
    #[delete("/{id}")]
    #[api_response(204, description = "Deleted")]
    #[raises(
        TransactionError::NotFound,
        TransactionError::NotAllowed,
        TransactionError::FormerMember
    )]
    async fn remove(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
    ) -> Result<StatusCode, HttpError> {
        self.transactions.delete(&me, id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}
