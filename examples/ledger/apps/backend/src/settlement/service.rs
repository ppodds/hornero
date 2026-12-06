use std::collections::HashMap;

use chrono::Utc;
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};

use super::dto::{Balances, MemberBalance, Settlement, SettlementPlan, Transfer};
use super::error::SettlementError;
use super::plan;
use crate::access::{Membership, member_ids};
use crate::auth::dto::People;
use crate::balance::BalanceService;
use crate::entity::{group, settlement, transfer};

/// Balances, plans and settlements of a group.
#[derive(Injectable)]
pub struct SettlementService {
    db: Arc<Db>,
    balances: Arc<BalanceService>,
}

impl SettlementService {
    pub async fn balances(&self, group_id: i32) -> Result<Balances, SettlementError> {
        let conn = self.db.conn();
        // The revision before the balances: a write in between makes the revision older than
        // the balances, never newer, so a plan is never confirmed against books nobody saw.
        let revision = revision(conn, group_id).await?;
        let mut tallies = self.balances.tallies(conn, group_id).await?;
        let members = member_ids(conn, group_id).await?;
        for &member in &members {
            tallies.entry(member).or_default();
        }
        tallies.retain(|user, tally| members.contains(user) || tally.balance() != 0);
        let people = People::load(conn, tallies.keys().copied()).await?;

        let mut rows: Vec<MemberBalance> = tallies
            .into_iter()
            .map(|(user, tally)| MemberBalance {
                user: people.get(user),
                paid: tally.paid,
                owed: tally.owed,
                transfers: tally.transfers,
                balance: tally.balance(),
                is_member: members.contains(&user),
            })
            .collect();
        rows.sort_by_key(|row| (std::cmp::Reverse(row.balance), row.user.id));
        Ok(Balances {
            revision,
            members: rows,
        })
    }

    pub async fn plan(&self, group_id: i32) -> Result<SettlementPlan, SettlementError> {
        let conn = self.db.conn();
        let revision = revision(conn, group_id).await?;
        let plan = plan::plan(&self.balances.balances(conn, group_id).await?);
        let people = People::load(conn, plan.transfers.iter().flat_map(|t| [t.from, t.to])).await?;
        Ok(SettlementPlan {
            revision,
            optimal: plan.optimal,
            transfers: plan
                .transfers
                .iter()
                .map(|t| Transfer {
                    from: people.get(t.from),
                    to: people.get(t.to),
                    amount: t.amount,
                })
                .collect(),
        })
    }

    /// Records the plan of the balances at `revision`. The server makes the plan again rather
    /// than take transfers from the client: it is the only source of truth.
    pub async fn confirm(
        &self,
        me: &Membership,
        revision: i64,
    ) -> Result<Settlement, SettlementError> {
        let txn = self.db.begin().await?;
        if !self
            .balances
            .bump(&txn, me.group_id, Some(revision))
            .await?
        {
            return Err(SettlementError::Stale);
        }
        let plan = plan::plan(&self.balances.balances(&txn, me.group_id).await?);
        if plan.transfers.is_empty() {
            return Err(SettlementError::NothingToSettle);
        }
        let settlement = settlement::ActiveModel {
            id: ActiveValue::NotSet,
            group_id: ActiveValue::Set(me.group_id),
            created_by: ActiveValue::Set(me.user_id()),
            created_at: ActiveValue::Set(Utc::now()),
        }
        .insert(&txn)
        .await?;
        let rows = plan.transfers.iter().map(|t| transfer::ActiveModel {
            id: ActiveValue::NotSet,
            settlement_id: ActiveValue::Set(settlement.id),
            from_user_id: ActiveValue::Set(t.from),
            to_user_id: ActiveValue::Set(t.to),
            amount: ActiveValue::Set(t.amount),
        });
        transfer::Entity::insert_many(rows).exec(&txn).await?;
        let settled = responses(&txn, vec![settlement]).await?.remove(0);
        txn.commit().await?;
        Ok(settled)
    }

    /// Newest first.
    pub async fn list(&self, group_id: i32) -> Result<Vec<Settlement>, SettlementError> {
        let conn = self.db.conn();
        let settlements = settlement::Entity::find()
            .filter(settlement::Column::GroupId.eq(group_id))
            .order_by_desc(settlement::Column::Id)
            .all(conn)
            .await?;
        Ok(responses(conn, settlements).await?)
    }

    pub async fn get(&self, group_id: i32, id: i32) -> Result<Settlement, SettlementError> {
        let conn = self.db.conn();
        let settlement = find(conn, group_id, id).await?;
        Ok(responses(conn, vec![settlement]).await?.remove(0))
    }

    /// Takes a settlement's transfers back: the debts it paid are owed again. Any settlement,
    /// not just the latest: transactions are never locked (decision D3), so nothing else
    /// depends on it.
    pub async fn undo(&self, me: &Membership, id: i32) -> Result<(), SettlementError> {
        let settlement = find(self.db.conn(), me.group_id, id).await?;
        if settlement.created_by != me.user_id() && !me.is_owner() {
            return Err(SettlementError::NotAllowed);
        }
        let txn = self.db.begin().await?;
        self.balances.bump(&txn, me.group_id, None).await?;
        let members = member_ids(&txn, me.group_id).await?;
        let transfers = transfer::Entity::find()
            .filter(transfer::Column::SettlementId.eq(id))
            .all(&txn)
            .await?;
        let involved = transfers
            .iter()
            .flat_map(|t| [t.from_user_id, t.to_user_id]);
        if involved.into_iter().any(|user| !members.contains(&user)) {
            return Err(SettlementError::FormerMember);
        }
        // The transfers go with it: their foreign key cascades.
        settlement::Entity::delete_by_id(id).exec(&txn).await?;
        txn.commit().await?;
        Ok(())
    }
}

async fn revision(conn: &impl ConnectionTrait, group_id: i32) -> Result<i64, DbErr> {
    group::Entity::find_by_id(group_id)
        .one(conn)
        .await?
        .map(|group| group.revision)
        .ok_or_else(|| DbErr::RecordNotFound(format!("group {group_id}")))
}

async fn find(
    conn: &impl ConnectionTrait,
    group_id: i32,
    id: i32,
) -> Result<settlement::Model, SettlementError> {
    settlement::Entity::find_by_id(id)
        .filter(settlement::Column::GroupId.eq(group_id))
        .one(conn)
        .await?
        .ok_or(SettlementError::NotFound(id))
}

/// The responses of some settlements, in their order.
async fn responses(
    conn: &impl ConnectionTrait,
    settlements: Vec<settlement::Model>,
) -> Result<Vec<Settlement>, DbErr> {
    let ids: Vec<i32> = settlements.iter().map(|s| s.id).collect();
    let mut transfers: HashMap<i32, Vec<transfer::Model>> = HashMap::new();
    for row in transfer::Entity::find()
        .filter(transfer::Column::SettlementId.is_in(ids))
        .order_by_desc(transfer::Column::Amount)
        .order_by_asc(transfer::Column::Id)
        .all(conn)
        .await?
    {
        transfers.entry(row.settlement_id).or_default().push(row);
    }
    let people = People::load(
        conn,
        settlements.iter().map(|s| s.created_by).chain(
            transfers
                .values()
                .flatten()
                .flat_map(|t| [t.from_user_id, t.to_user_id]),
        ),
    )
    .await?;
    Ok(settlements
        .into_iter()
        .map(|s| Settlement {
            transfers: transfers
                .remove(&s.id)
                .unwrap_or_default()
                .into_iter()
                .map(|t| Transfer {
                    from: people.get(t.from_user_id),
                    to: people.get(t.to_user_id),
                    amount: t.amount,
                })
                .collect(),
            id: s.id,
            created_by: people.get(s.created_by),
            created_at: s.created_at,
        })
        .collect())
}
