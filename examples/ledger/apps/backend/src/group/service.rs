use std::collections::HashMap;

use chrono::Utc;
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, TransactionTrait,
};

use super::dto::{CreateGroup, Group, GroupSummary, Member, UpdateGroup};
use super::error::GroupError;
use crate::access::Membership;
use crate::auth::dto::People;
use crate::balance::BalanceService;
use crate::category::service::CategoryService;
use crate::entity::{Role, group, member};

/// Groups and their members. Exported: registering an account creates its personal group.
#[derive(Injectable)]
pub struct GroupService {
    db: Arc<Db>,
    categories: Arc<CategoryService>,
    balances: Arc<BalanceService>,
}

impl GroupService {
    /// Creates a group owned by `owner_id`, with the default categories, inside the caller's
    /// database transaction.
    pub async fn create_in(
        &self,
        conn: &impl ConnectionTrait,
        owner_id: i32,
        name: &str,
    ) -> Result<group::Model, DbErr> {
        let now = Utc::now();
        let group = group::ActiveModel {
            id: ActiveValue::NotSet,
            name: ActiveValue::Set(name.to_owned()),
            revision: ActiveValue::Set(0),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        }
        .insert(conn)
        .await?;
        member::ActiveModel {
            group_id: ActiveValue::Set(group.id),
            user_id: ActiveValue::Set(owner_id),
            role: ActiveValue::Set(Role::Owner),
            joined_at: ActiveValue::Set(now),
        }
        .insert(conn)
        .await?;
        self.categories.seed_defaults(conn, group.id).await?;
        Ok(group)
    }

    pub async fn create(&self, owner_id: i32, input: CreateGroup) -> Result<Group, GroupError> {
        let txn = self.db.begin().await?;
        let group = self.create_in(&txn, owner_id, input.name.trim()).await?;
        txn.commit().await?;
        self.get(group.id, owner_id).await
    }

    /// The caller's groups, oldest first, each with the caller's balance in it.
    pub async fn list(&self, user_id: i32) -> Result<Vec<GroupSummary>, DbErr> {
        let conn = self.db.conn();
        let roles: HashMap<i32, Role> = member::Entity::find()
            .filter(member::Column::UserId.eq(user_id))
            .all(conn)
            .await?
            .into_iter()
            .map(|m| (m.group_id, m.role))
            .collect();
        let ids: Vec<i32> = roles.keys().copied().collect();
        let counts: HashMap<i32, i64> = member::Entity::find()
            .filter(member::Column::GroupId.is_in(ids.clone()))
            .select_only()
            .column(member::Column::GroupId)
            .column_as(Expr::col(member::Column::UserId).count(), "count")
            .group_by(member::Column::GroupId)
            .into_tuple::<(i32, i64)>()
            .all(conn)
            .await?
            .into_iter()
            .collect();
        let groups = group::Entity::find()
            .filter(group::Column::Id.is_in(ids))
            .order_by_asc(group::Column::Id)
            .all(conn)
            .await?;

        let mut summaries = Vec::with_capacity(groups.len());
        for group in groups {
            summaries.push(GroupSummary {
                my_role: roles[&group.id],
                member_count: counts.get(&group.id).copied().unwrap_or(0) as u64,
                my_balance: self.balances.balance_of(conn, group.id, user_id).await?,
                id: group.id,
                name: group.name,
                created_at: group.created_at,
            });
        }
        Ok(summaries)
    }

    /// A group the caller is a member of; the guard checked that.
    pub async fn get(&self, group_id: i32, user_id: i32) -> Result<Group, GroupError> {
        let conn = self.db.conn();
        // The guard found the membership, and deleting a group deletes its memberships.
        let group = group::Entity::find_by_id(group_id)
            .one(conn)
            .await?
            .ok_or_else(|| DbErr::RecordNotFound(format!("group {group_id}")))?;
        let members = self.members_in(conn, group_id).await?;
        let my_role = members
            .iter()
            .find(|m| m.user.id == user_id)
            .map(|m| m.role)
            .ok_or(GroupError::MemberNotFound(user_id))?;
        Ok(Group {
            id: group.id,
            name: group.name,
            my_role,
            created_at: group.created_at,
            members,
        })
    }

    pub async fn rename(&self, me: &Membership, input: UpdateGroup) -> Result<Group, GroupError> {
        if let Some(name) = input.name {
            group::Entity::update_many()
                .col_expr(group::Column::Name, Expr::value(name.trim()))
                .col_expr(group::Column::UpdatedAt, Expr::value(Utc::now()))
                .filter(group::Column::Id.eq(me.group_id))
                .exec(self.db.conn())
                .await?;
        }
        self.get(me.group_id, me.user_id()).await
    }

    /// Deletes the group and everything in it, once nobody owes anybody.
    pub async fn delete(&self, group_id: i32) -> Result<(), GroupError> {
        let txn = self.db.begin().await?;
        // First, so no write to the group's books slips in between the check and the delete.
        self.balances.bump(&txn, group_id, None).await?;
        let balances = self.balances.balances(&txn, group_id).await?;
        if balances.iter().any(|&(_, balance)| balance != 0) {
            return Err(GroupError::Unsettled);
        }
        group::Entity::delete_by_id(group_id).exec(&txn).await?;
        txn.commit().await?;
        Ok(())
    }

    /// The owner first, then by when they joined.
    pub async fn members(&self, group_id: i32) -> Result<Vec<Member>, DbErr> {
        self.members_in(self.db.conn(), group_id).await
    }

    async fn members_in(
        &self,
        conn: &impl ConnectionTrait,
        group_id: i32,
    ) -> Result<Vec<Member>, DbErr> {
        let mut rows = member::Entity::find()
            .filter(member::Column::GroupId.eq(group_id))
            .order_by_asc(member::Column::JoinedAt)
            .order_by_asc(member::Column::UserId)
            .all(conn)
            .await?;
        rows.sort_by_key(|m| m.role != Role::Owner);
        let people = People::load(conn, rows.iter().map(|m| m.user_id)).await?;
        Ok(rows
            .into_iter()
            .map(|m| Member {
                user: people.get(m.user_id),
                role: m.role,
                joined_at: m.joined_at,
            })
            .collect())
    }

    pub async fn member(&self, group_id: i32, user_id: i32) -> Result<Member, GroupError> {
        self.members(group_id)
            .await?
            .into_iter()
            .find(|m| m.user.id == user_id)
            .ok_or(GroupError::MemberNotFound(user_id))
    }

    /// Leaving (`user_id` is the caller) or removing someone (the owner only). Either way the
    /// member must be even: non-members have no balance, which the rest of the books rely on.
    pub async fn remove_member(&self, me: &Membership, user_id: i32) -> Result<(), GroupError> {
        if user_id == me.user_id() {
            if me.is_owner() {
                return Err(GroupError::OwnerCannotLeave);
            }
        } else if !me.is_owner() {
            return Err(GroupError::NotOwner);
        }

        let txn = self.db.begin().await?;
        // The delete comes first, taking SQLite's write lock: no transaction involving the
        // member can be recorded between the balance check and the commit.
        let removed = member::Entity::delete_by_id((me.group_id, user_id))
            .exec(&txn)
            .await?;
        if removed.rows_affected == 0 {
            return Err(GroupError::MemberNotFound(user_id));
        }
        if self.balances.balance_of(&txn, me.group_id, user_id).await? != 0 {
            return Err(GroupError::MemberUnsettled);
        }
        txn.commit().await?;
        Ok(())
    }
}
