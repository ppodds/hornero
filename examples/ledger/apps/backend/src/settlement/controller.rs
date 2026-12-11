use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{Balances, ConfirmSettlement, Settlement, SettlementPlan};
use super::error::SettlementError;
use super::service::SettlementService;
use crate::access::{GroupGuard, GroupMember};

/// Who owes whom in a group, and settling up.
#[controller("/groups/{group_id}")]
#[guards(GroupGuard)]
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
    async fn balances(&self, me: GroupMember) -> Result<Json<Balances>, HttpError> {
        Ok(Json(self.settlements.balances(me.group_id).await?))
    }

    /// The fewest transfers that settle the group.
    ///
    /// Opposite balances pair up first; up to 16 people left, an exhaustive search over subsets
    /// that add up to zero finds the fewest transfers. Confirm the plan with its `revision`.
    #[get("/settlement-plan")]
    async fn plan(&self, me: GroupMember) -> Result<Json<SettlementPlan>, HttpError> {
        Ok(Json(self.settlements.plan(me.group_id).await?))
    }

    /// Settles up: records the plan's transfers, and every balance is zero.
    ///
    /// The server makes the plan again, from the balances at `revision`; if anything changed
    /// since, nothing is recorded. Any member may settle. The money itself moves outside the
    /// app.
    #[post("/settlements")]
    #[api_response(201, description = "The settlement")]
    #[raises(SettlementError::Stale, SettlementError::NothingToSettle)]
    async fn confirm(
        &self,
        me: GroupMember,
        Valid(Json(input)): Valid<Json<ConfirmSettlement>>,
    ) -> Result<Created<Settlement>, HttpError> {
        let settlement = self.settlements.confirm(&me, input.revision).await?;
        Ok(Created::child(settlement.id, settlement))
    }

    /// The group's settlements, newest first.
    #[get("/settlements")]
    async fn list(&self, me: GroupMember) -> Result<Json<Vec<Settlement>>, HttpError> {
        Ok(Json(self.settlements.list(me.group_id).await?))
    }

    /// Finds one settlement.
    #[get("/settlements/{id}")]
    #[raises(SettlementError::NotFound)]
    async fn find_one(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
    ) -> Result<Json<Settlement>, HttpError> {
        Ok(Json(self.settlements.get(me.group_id, id).await?))
    }

    /// Undoes a settlement: what it paid is owed again.
    ///
    /// Whoever confirmed it and the group's owner may, for any settlement.
    #[delete("/settlements/{id}")]
    #[api_response(204, description = "Undone")]
    #[raises(
        SettlementError::NotFound,
        SettlementError::NotAllowed,
        SettlementError::FormerMember
    )]
    async fn undo(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
    ) -> Result<StatusCode, HttpError> {
        self.settlements.undo(&me, id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}
