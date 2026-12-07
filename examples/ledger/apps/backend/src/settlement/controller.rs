use hornero::axum::http::header::{HeaderName, LOCATION};
use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{Balances, ConfirmSettlement, Settlement, SettlementPlan};
use super::error::SettlementErrorFilter;
use super::service::SettlementService;
use crate::access::{GroupGuard, Membership};

/// Who owes whom in a group, and settling up.
#[controller("/groups/{group_id}")]
#[guards(GroupGuard)]
#[filters(SettlementErrorFilter)]
#[api_tags("Settlements")]
pub struct SettlementController {
    settlements: Arc<SettlementService>,
}

#[routes]
impl SettlementController {
    /// Everyone's balance in the group.
    ///
    /// Positive: the others owe them; negative: they owe the others. The balances add up to
    /// zero.
    #[get("/balances")]
    async fn balances(&self, Path(group_id): Path<i32>) -> Result<Json<Balances>, HttpError> {
        Ok(Json(self.settlements.balances(group_id).await?))
    }

    /// The fewest transfers that settle the group.
    ///
    /// Opposite balances pair up first; up to 16 people left, an exhaustive search over subsets
    /// that add up to zero finds the fewest transfers. Confirm the plan with its `revision`.
    #[get("/settlement-plan")]
    async fn plan(&self, Path(group_id): Path<i32>) -> Result<Json<SettlementPlan>, HttpError> {
        Ok(Json(self.settlements.plan(group_id).await?))
    }

    /// Settles up: records the plan's transfers, and every balance is zero.
    ///
    /// The server makes the plan again, from the balances at `revision`; if anything changed
    /// since, nothing is recorded. Any member may settle. The money itself moves outside the
    /// app.
    #[post("/settlements")]
    #[api_response(201, description = "The settlement; `Location` is its URL")]
    #[api_response(
        409,
        description = "The balances changed since `revision`, or nobody owes anybody"
    )]
    async fn confirm(
        &self,
        Path(group_id): Path<i32>,
        me: Membership,
        Valid(Json(input)): Valid<Json<ConfirmSettlement>>,
    ) -> Result<(StatusCode, [(HeaderName, String); 1], Json<Settlement>), HttpError> {
        let settlement = self.settlements.confirm(&me, input.revision).await?;
        let location = crate::location(&format!("groups/{group_id}/settlements"), settlement.id);
        Ok((
            StatusCode::CREATED,
            [(LOCATION, location)],
            Json(settlement),
        ))
    }

    /// The group's settlements, newest first.
    #[get("/settlements")]
    async fn list(&self, Path(group_id): Path<i32>) -> Result<Json<Vec<Settlement>>, HttpError> {
        Ok(Json(self.settlements.list(group_id).await?))
    }

    /// Finds one settlement.
    #[get("/settlements/{id}")]
    async fn find_one(
        &self,
        Path((group_id, id)): Path<(i32, i32)>,
    ) -> Result<Json<Settlement>, HttpError> {
        Ok(Json(self.settlements.get(group_id, id).await?))
    }

    /// Undoes a settlement: what it paid is owed again.
    ///
    /// Whoever confirmed it and the group's owner may, for any settlement.
    #[delete("/settlements/{id}")]
    #[api_response(204, description = "Undone")]
    #[api_response(
        403,
        description = "Only whoever confirmed it, or the owner, may undo it"
    )]
    #[api_response(409, description = "A member it involves has left the group")]
    async fn undo(
        &self,
        Path((_group_id, id)): Path<(i32, i32)>,
        me: Membership,
    ) -> Result<StatusCode, HttpError> {
        self.settlements.undo(&me, id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}
