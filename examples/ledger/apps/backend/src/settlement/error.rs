use hornero::prelude::*;
use sea_orm::DbErr;

#[derive(Debug, thiserror::Error, ErrorStatus)]
pub enum SettlementError {
    #[error("settlement {0} not found")]
    #[status(404, description = "No such settlement in the group")]
    NotFound(i32),
    /// The balances changed since the plan was made.
    #[error("the balances changed since the plan was made; review the new plan")]
    #[status(409, description = "The balances changed since `revision`")]
    Stale,
    #[error("nothing to settle: nobody owes anybody")]
    #[status(409, description = "Nobody owes anybody")]
    NothingToSettle,
    /// Only whoever confirmed it, or the owner, undoes a settlement.
    #[error("only whoever confirmed the settlement, or the group's owner, may undo it")]
    #[status(
        403,
        description = "Only whoever confirmed it, or the owner, may undo it"
    )]
    NotAllowed,
    /// A transfer involves someone who left: undoing it would give them a balance.
    #[error("a member it involves has left the group, so the settlement can no longer be undone")]
    #[status(409, description = "A member it involves has left the group")]
    FormerMember,
    #[error("settlement storage failed")]
    #[status(500)]
    Storage(#[from] DbErr),
}
