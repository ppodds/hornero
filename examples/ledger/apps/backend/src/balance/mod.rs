//! What everyone in a group is owed or owes, and the group's `revision`. Shared by the group,
//! transaction and settlement modules, below all of them: it only reads the tables.
//!
//! A member's balance, in cents (positive: others owe them):
//!
//! ```text
//! paid       Σ sign × amount   over the transactions they paid (or received, for an income)
//! − owed     Σ sign × share    over their shares
//! + transfers Σ sent − Σ received, over settlement transfers
//! ```
//!
//! `sign` is +1 for an expense and −1 for an income: an income is an expense in reverse, money
//! one member holds for everyone. Shares add up to their transaction's amount and a transfer
//! leaves one balance as it enters another, so a group's balances always add up to zero.

use std::collections::BTreeMap;

use hornero::prelude::*;
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};

use crate::entity::{Kind, group, settlement, share, transaction, transfer};

/// One user's part of a group's books, in cents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub paid: i64,
    pub owed: i64,
    pub transfers: i64,
}

impl Tally {
    pub fn balance(&self) -> i64 {
        self.paid - self.owed + self.transfers
    }
}

/// Reads balances and moves revisions. Every method takes the connection to use, so callers
/// inside a database transaction pass it: the tests' database has a single connection, which a
/// transaction holds until it ends.
#[derive(Injectable)]
pub struct BalanceService;

impl BalanceService {
    /// Everyone who appears in the group's books, by user id.
    pub async fn tallies(
        &self,
        conn: &impl ConnectionTrait,
        group_id: i32,
    ) -> Result<BTreeMap<i32, Tally>, DbErr> {
        let paid: Vec<(i32, Kind, i64)> = transaction::Entity::find()
            .filter(transaction::Column::GroupId.eq(group_id))
            .select_only()
            .column(transaction::Column::PayerId)
            .column(transaction::Column::Kind)
            .column_as(
                Expr::col((transaction::Entity, transaction::Column::Amount)).sum(),
                "total",
            )
            .group_by(transaction::Column::PayerId)
            .group_by(transaction::Column::Kind)
            .into_tuple()
            .all(conn)
            .await?;
        let owed: Vec<(i32, Kind, i64)> = share::Entity::find()
            .inner_join(transaction::Entity)
            .filter(transaction::Column::GroupId.eq(group_id))
            .select_only()
            .column(share::Column::UserId)
            .column(transaction::Column::Kind)
            .column_as(
                Expr::col((share::Entity, share::Column::Amount)).sum(),
                "total",
            )
            .group_by(share::Column::UserId)
            .group_by(transaction::Column::Kind)
            .into_tuple()
            .all(conn)
            .await?;
        let transfers = |side: transfer::Column| {
            transfer::Entity::find()
                .inner_join(settlement::Entity)
                .filter(settlement::Column::GroupId.eq(group_id))
                .select_only()
                .column(side)
                .column_as(
                    Expr::col((transfer::Entity, transfer::Column::Amount)).sum(),
                    "total",
                )
                .group_by(side)
                .into_tuple::<(i32, i64)>()
        };
        let sent = transfers(transfer::Column::FromUserId).all(conn).await?;
        let received = transfers(transfer::Column::ToUserId).all(conn).await?;
        Ok(tally(paid, owed, sent, received))
    }

    /// `(user id, balance)` for everyone in the group's books, zeros included.
    pub async fn balances(
        &self,
        conn: &impl ConnectionTrait,
        group_id: i32,
    ) -> Result<Vec<(i32, i64)>, DbErr> {
        Ok(self
            .tallies(conn, group_id)
            .await?
            .into_iter()
            .map(|(user, tally)| (user, tally.balance()))
            .collect())
    }

    pub async fn balance_of(
        &self,
        conn: &impl ConnectionTrait,
        group_id: i32,
        user_id: i32,
    ) -> Result<i64, DbErr> {
        Ok(self
            .tallies(conn, group_id)
            .await?
            .get(&user_id)
            .map_or(0, Tally::balance))
    }

    /// Moves the group's revision on, if it is still `expected` (any revision when `None`).
    /// Whether it moved.
    ///
    /// Every write that changes a balance does this first in its database transaction: SQLite
    /// then takes its write lock at the start, instead of failing to upgrade a read lock
    /// halfway, and two such writes to a group run one after the other.
    pub async fn bump(
        &self,
        conn: &impl ConnectionTrait,
        group_id: i32,
        expected: Option<i64>,
    ) -> Result<bool, DbErr> {
        let mut update = group::Entity::update_many()
            .col_expr(
                group::Column::Revision,
                Expr::col(group::Column::Revision).add(1),
            )
            .filter(group::Column::Id.eq(group_id));
        if let Some(expected) = expected {
            update = update.filter(group::Column::Revision.eq(expected));
        }
        Ok(update.exec(conn).await?.rows_affected == 1)
    }
}

#[module(providers = [BalanceService], exports = [BalanceService])]
pub struct BalanceModule;

fn sign(kind: Kind) -> i64 {
    match kind {
        Kind::Expense => 1,
        Kind::Income => -1,
    }
}

/// Folds the sums the queries return into one tally per user.
fn tally(
    paid: impl IntoIterator<Item = (i32, Kind, i64)>,
    owed: impl IntoIterator<Item = (i32, Kind, i64)>,
    sent: impl IntoIterator<Item = (i32, i64)>,
    received: impl IntoIterator<Item = (i32, i64)>,
) -> BTreeMap<i32, Tally> {
    let mut tallies: BTreeMap<i32, Tally> = BTreeMap::new();
    for (user, kind, total) in paid {
        tallies.entry(user).or_default().paid += sign(kind) * total;
    }
    for (user, kind, total) in owed {
        tallies.entry(user).or_default().owed += sign(kind) * total;
    }
    for (user, total) in sent {
        tallies.entry(user).or_default().transfers += total;
    }
    for (user, total) in received {
        tallies.entry(user).or_default().transfers -= total;
    }
    debug_assert_eq!(
        tallies
            .values()
            .map(|t| i128::from(t.balance()))
            .sum::<i128>(),
        0,
        "a group's balances add up to zero"
    );
    tallies
}

#[cfg(test)]
mod tests {
    use super::*;

    fn balances(tallies: &BTreeMap<i32, Tally>) -> Vec<(i32, i64)> {
        tallies.iter().map(|(&u, t)| (u, t.balance())).collect()
    }

    const ALICE: i32 = 1;
    const BOB: i32 = 2;

    #[test]
    fn an_expense_is_owed_to_whoever_paid_it() {
        // Alice pays 1200 for both of them, split evenly.
        let tallies = tally(
            [(ALICE, Kind::Expense, 1200)],
            [(ALICE, Kind::Expense, 600), (BOB, Kind::Expense, 600)],
            [],
            [],
        );
        assert_eq!(balances(&tallies), [(ALICE, 600), (BOB, -600)]);
        assert_eq!(
            tallies[&ALICE],
            Tally {
                paid: 1200,
                owed: 600,
                transfers: 0
            }
        );
    }

    #[test]
    fn an_income_is_owed_by_whoever_received_it() {
        // Bob receives a 300 refund that belongs to both: he holds 150 of Alice's.
        let tallies = tally(
            [(BOB, Kind::Income, 300)],
            [(ALICE, Kind::Income, 150), (BOB, Kind::Income, 150)],
            [],
            [],
        );
        assert_eq!(balances(&tallies), [(ALICE, 150), (BOB, -150)]);
    }

    #[test]
    fn expenses_and_incomes_net_out() {
        // The spec's vector: Alice +600 from the dinner, +150 from the refund.
        let tallies = tally(
            [(ALICE, Kind::Expense, 1200), (BOB, Kind::Income, 300)],
            [
                (ALICE, Kind::Expense, 600),
                (BOB, Kind::Expense, 600),
                (ALICE, Kind::Income, 150),
                (BOB, Kind::Income, 150),
            ],
            [],
            [],
        );
        assert_eq!(balances(&tallies), [(ALICE, 750), (BOB, -750)]);
        let plan = crate::settlement::plan::plan(&balances(&tallies));
        assert_eq!(plan.transfers.len(), 1);
        assert_eq!(
            (
                plan.transfers[0].from,
                plan.transfers[0].to,
                plan.transfers[0].amount
            ),
            (BOB, ALICE, 750)
        );
    }

    #[test]
    fn a_transfer_evens_the_balances_out() {
        let tallies = tally(
            [(ALICE, Kind::Expense, 1200)],
            [(ALICE, Kind::Expense, 600), (BOB, Kind::Expense, 600)],
            [(BOB, 600)],
            [(ALICE, 600)],
        );
        assert_eq!(balances(&tallies), [(ALICE, 0), (BOB, 0)]);
        assert_eq!(tallies[&BOB].transfers, 600);
        assert_eq!(tallies[&ALICE].transfers, -600);
    }

    #[test]
    fn nobody_in_the_books_is_no_tallies() {
        assert!(tally([], [], [], []).is_empty());
    }
}
