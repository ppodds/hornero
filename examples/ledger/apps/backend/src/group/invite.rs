use chrono::{Duration, Utc};
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, SqlErr, TransactionTrait,
};

use super::dto::{CreateInvite, CreatedInvite, Invite, InvitePreview, InvitedGroup, Member};
use super::error::GroupError;
use crate::access::Membership;
use crate::auth::dto::{People, UserRef};
use crate::common::MAX_MEMBERS;
use crate::entity::{Role, group, invite, member};
use crate::secret;

/// Invites into groups (decision D2): any member makes one, anyone logged in who has the code
/// joins. A code works for as many people as get it, until it expires or is revoked.
#[derive(Injectable)]
pub struct InviteService {
    db: Arc<Db>,
}

impl InviteService {
    /// 16 random bytes: a code is guessable by nobody, and short enough to paste.
    pub async fn create(
        &self,
        me: &Membership,
        input: CreateInvite,
    ) -> Result<CreatedInvite, GroupError> {
        let code = secret::token(16);
        let now = Utc::now();
        let invite = invite::ActiveModel {
            id: ActiveValue::NotSet,
            group_id: ActiveValue::Set(me.group_id),
            code_hash: ActiveValue::Set(secret::digest(&code)),
            created_by: ActiveValue::Set(me.user_id()),
            created_at: ActiveValue::Set(now),
            expires_at: ActiveValue::Set(now + Duration::days(i64::from(input.expires_in_days))),
        }
        .insert(self.db.conn())
        .await?;
        Ok(CreatedInvite {
            id: invite.id,
            code,
            created_by: UserRef::from(&me.user),
            created_at: invite.created_at,
            expires_at: invite.expires_at,
        })
    }

    /// The group's unexpired invites, newest first.
    pub async fn list(&self, group_id: i32) -> Result<Vec<Invite>, GroupError> {
        let conn = self.db.conn();
        let invites = invite::Entity::find()
            .filter(invite::Column::GroupId.eq(group_id))
            .filter(invite::Column::ExpiresAt.gt(Utc::now()))
            .order_by_desc(invite::Column::Id)
            .all(conn)
            .await?;
        let people = People::load(conn, invites.iter().map(|i| i.created_by)).await?;
        Ok(invites
            .into_iter()
            .map(|i| Invite {
                id: i.id,
                created_by: people.get(i.created_by),
                created_at: i.created_at,
                expires_at: i.expires_at,
            })
            .collect())
    }

    pub async fn revoke(&self, me: &Membership, id: i32) -> Result<(), GroupError> {
        let invite = invite::Entity::find_by_id(id)
            .filter(invite::Column::GroupId.eq(me.group_id))
            .one(self.db.conn())
            .await?
            .ok_or(GroupError::InviteNotFound(id))?;
        if invite.created_by != me.user_id() && !me.is_owner() {
            return Err(GroupError::NotInviteCreator);
        }
        invite::Entity::delete_by_id(id)
            .exec(self.db.conn())
            .await?;
        Ok(())
    }

    pub async fn preview(&self, code: &str, user_id: i32) -> Result<InvitePreview, GroupError> {
        let conn = self.db.conn();
        let invite = self.valid(conn, code).await?;
        let group = group::Entity::find_by_id(invite.group_id)
            .one(conn)
            .await?
            .ok_or(GroupError::InvalidInvite)?;
        let members = member::Entity::find()
            .filter(member::Column::GroupId.eq(group.id))
            .all(conn)
            .await?;
        let people = People::load(conn, [invite.created_by]).await?;
        Ok(InvitePreview {
            group: InvitedGroup {
                id: group.id,
                name: group.name,
                member_count: members.len() as u64,
            },
            invited_by: people.get(invite.created_by),
            expires_at: invite.expires_at,
            already_member: members.iter().any(|m| m.user_id == user_id),
        })
    }

    /// Joins the caller to the invite's group. Returns the group's id and the new member.
    pub async fn accept(&self, code: &str, user_id: i32) -> Result<(i32, Member), GroupError> {
        let invite = self.valid(self.db.conn(), code).await?;
        let txn = self.db.begin().await?;
        // Insert, then count: the insert takes the write lock, so two people joining the last
        // seat cannot both see room.
        let joined = member::ActiveModel {
            group_id: ActiveValue::Set(invite.group_id),
            user_id: ActiveValue::Set(user_id),
            role: ActiveValue::Set(Role::Member),
            joined_at: ActiveValue::Set(Utc::now()),
        }
        .insert(&txn)
        .await
        .map_err(|err| match err.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => GroupError::AlreadyMember,
            _ => GroupError::Storage(err),
        })?;
        let count = member::Entity::find()
            .filter(member::Column::GroupId.eq(invite.group_id))
            .count(&txn)
            .await?;
        if count > MAX_MEMBERS as u64 {
            return Err(GroupError::GroupFull);
        }
        let people = People::load(&txn, [user_id]).await?;
        txn.commit().await?;
        Ok((
            invite.group_id,
            Member {
                user: people.get(user_id),
                role: joined.role,
                joined_at: joined.joined_at,
            },
        ))
    }

    /// The unexpired invite with this code.
    async fn valid(
        &self,
        conn: &impl ConnectionTrait,
        code: &str,
    ) -> Result<invite::Model, GroupError> {
        invite::Entity::find()
            .filter(invite::Column::CodeHash.eq(secret::digest(code)))
            .filter(invite::Column::ExpiresAt.gt(Utc::now()))
            .one(conn)
            .await?
            .ok_or(GroupError::InvalidInvite)
    }
}
