use chrono::{DateTime, Utc};
use garde::Validate;
use hornero::openapi::ToSchema;
use hornero_validation::ValidationDoc;
use serde::{Deserialize, Serialize};

use crate::auth::dto::UserRef;

/// Everyone's balance in a group.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Balances {
    /// The group's revision these balances were read at.
    pub revision: i64,
    /// Every member, and anyone else with a balance (there should never be one); largest
    /// balance first, then by user id.
    pub members: Vec<MemberBalance>,
}

/// One user's balance, in cents, and what it is made of: `balance = paid - owed + transfers`.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MemberBalance {
    pub user: UserRef,
    /// What they paid, less what they received, for the group.
    pub paid: i64,
    /// Their shares of expenses, less their shares of incomes.
    pub owed: i64,
    /// What they paid in settlements, less what they were paid.
    pub transfers: i64,
    /// Positive: the others owe them. Negative: they owe the others.
    pub balance: i64,
    pub is_member: bool,
}

/// The fewest transfers that settle the group, at the revision it was made.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SettlementPlan {
    /// Send it back to confirm the plan: if anything changed since, the confirmation is a 409.
    pub revision: i64,
    /// Whether the plan is certainly the fewest transfers. With more than 16 people owing or
    /// owed after pairing opposites, the search is cut short: the plan still settles everyone,
    /// in at most one transfer fewer than there are such people.
    pub optimal: bool,
    /// Largest first. Empty when nobody owes anybody.
    pub transfers: Vec<Transfer>,
}

/// `from` pays `to`.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Transfer {
    pub from: UserRef,
    pub to: UserRef,
    /// In cents, always positive.
    pub amount: i64,
}

/// Confirms the plan made at `revision`.
#[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
#[serde(deny_unknown_fields)]
pub struct ConfirmSettlement {
    #[garde(range(min = 0))]
    pub revision: i64,
}

/// A confirmed settlement: the transfers recorded to even out the balances.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Settlement {
    pub id: i32,
    pub created_by: UserRef,
    pub created_at: DateTime<Utc>,
    /// Largest first.
    pub transfers: Vec<Transfer>,
}
