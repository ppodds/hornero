use hornero::axum::http::header::{HeaderName, LOCATION};
use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{
    CreateTransaction, Transaction, TransactionPage, TransactionQuery, UpdateTransaction,
};
use super::error::TransactionErrorFilter;
use super::service::TransactionService;
use crate::access::{GroupGuard, Membership};

/// `/groups/{group_id}/transactions`: a paginated, filterable collection resource. Every member
/// sees every transaction of the group.
#[controller("/groups/{group_id}/transactions")]
#[guards(GroupGuard)]
#[filters(TransactionErrorFilter)]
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
        Path(group_id): Path<i32>,
        Valid(Query(query)): Valid<Query<TransactionQuery>>,
    ) -> Result<Json<TransactionPage>, HttpError> {
        Ok(Json(self.transactions.list(group_id, query).await?))
    }

    /// Finds one transaction.
    #[get("/{id}")]
    async fn find_one(
        &self,
        Path((group_id, id)): Path<(i32, i32)>,
    ) -> Result<Json<Transaction>, HttpError> {
        Ok(Json(self.transactions.get(group_id, id).await?))
    }

    /// Records a transaction.
    ///
    /// Its kind comes from the category: filing it under "Salary" makes it an income. The caller
    /// paid it and every member shares it equally, unless `payer_id` and `split` say otherwise.
    #[post("/")]
    #[api_response(201, description = "The recorded transaction; `Location` is its URL")]
    #[api_response(
        422,
        description = "A field is invalid; `category_id`, `payer_id` or a participant is not in \
                       the group; or the split does not add up"
    )]
    async fn create(
        &self,
        Path(group_id): Path<i32>,
        me: Membership,
        Valid(Json(input)): Valid<Json<CreateTransaction>>,
    ) -> Result<(StatusCode, [(HeaderName, String); 1], Json<Transaction>), HttpError> {
        let transaction = self.transactions.create(&me, input).await?;
        let location = crate::location(&format!("groups/{group_id}/transactions"), transaction.id);
        Ok((
            StatusCode::CREATED,
            [(LOCATION, location)],
            Json(transaction),
        ))
    }

    /// Changes a transaction.
    ///
    /// Whoever recorded it and the group's owner may. Absent fields stay as they are;
    /// `updated_at` moves only when something changed. Settled transactions can change too: the
    /// difference shows up in the balances, for the next settlement.
    #[patch("/{id}")]
    #[api_response(
        403,
        description = "Only whoever recorded it, or the owner, may change it"
    )]
    #[api_response(409, description = "Its payer or a participant has left the group")]
    #[api_response(
        422,
        description = "A field is invalid; `category_id`, `payer_id` or a participant is not in \
                       the group; or the split does not add up"
    )]
    async fn update(
        &self,
        Path((_group_id, id)): Path<(i32, i32)>,
        me: Membership,
        Valid(Json(input)): Valid<Json<UpdateTransaction>>,
    ) -> Result<Json<Transaction>, HttpError> {
        Ok(Json(self.transactions.update(&me, id, input).await?))
    }

    /// Deletes a transaction.
    ///
    /// Whoever recorded it and the group's owner may.
    #[delete("/{id}")]
    #[api_response(204, description = "Deleted")]
    #[api_response(
        403,
        description = "Only whoever recorded it, or the owner, may delete it"
    )]
    #[api_response(409, description = "Its payer or a participant has left the group")]
    async fn remove(
        &self,
        Path((_group_id, id)): Path<(i32, i32)>,
        me: Membership,
    ) -> Result<StatusCode, HttpError> {
        self.transactions.delete(&me, id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}
