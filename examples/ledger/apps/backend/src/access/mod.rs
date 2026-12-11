//! Who may touch a group. Every route under `/groups/{group_id}` runs [`GroupGuard`]: the group
//! must exist and the caller must be a member, or the answer is a 404, the same for both, so
//! nobody learns which groups exist. A member may still be refused a particular action (403),
//! which tells them nothing they do not know.
//!
//! The guard lives in a module of its own, below the feature modules: categories need it, and
//! the group module needs categories, so neither could import the other for it.

use std::collections::BTreeSet;

use hornero::RouteInfo;
use hornero::axum::extract::{FromRequestParts, Path};
use hornero::openapi::{ApiErrors, ApiParams, IntoParams};
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use serde::Deserialize;

use crate::auth::dto::User;
use crate::auth::guard::SessionGuard;
use crate::entity::{Role, member};

/// Route metadata: `#[meta(OwnerOnly)]` routes refuse members who are not the owner.
pub struct OwnerOnly;

/// The caller's membership of the group in the path, which [`GroupGuard`] proves.
#[derive(Clone, Debug)]
pub struct Membership {
    pub group_id: i32,
    pub user: User,
    pub role: Role,
}

impl Membership {
    pub fn user_id(&self) -> i32 {
        self.user.id
    }

    pub fn is_owner(&self) -> bool {
        self.role == Role::Owner
    }
}

/// The caller's membership, as a handler takes it: a handler taking it runs only on routes that
/// run [`GroupGuard`], which the bootstrap checks.
pub type GroupMember = Guarded<GroupGuard>;

#[derive(Debug, thiserror::Error, ErrorStatus)]
pub enum AccessError {
    /// No such group, or the caller is not a member: the same answer for both.
    #[error("group {0} not found")]
    #[status(404)]
    GroupNotFound(i32),
    #[error("only the group's owner may do this")]
    #[status(403)]
    NotOwner,
    #[error("membership storage failed")]
    #[status(500)]
    Storage(#[from] DbErr),
}

/// The ids of the group's current members. Takes the connection, so writes can check
/// membership inside their database transaction.
pub async fn member_ids(
    conn: &impl ConnectionTrait,
    group_id: i32,
) -> Result<BTreeSet<i32>, DbErr> {
    let ids: Vec<i32> = member::Entity::find()
        .filter(member::Column::GroupId.eq(group_id))
        .select_only()
        .column(member::Column::UserId)
        .into_tuple()
        .all(conn)
        .await?;
    Ok(ids.into_iter().collect())
}

/// The group a route is about.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct GroupPath {
    /// The group's id.
    group_id: i32,
}

/// Checks the caller belongs to the group in the path, and is its owner on `OwnerOnly` routes.
/// Guards run after routing, so the path parameters are there to extract; a `group_id` that is
/// not a number is a 400, as it would be in the handler.
#[derive(Injectable)]
pub struct GroupGuard {
    db: Arc<Db>,
}

impl ProofGuard for GroupGuard {
    type Proof = Membership;

    /// It checks the session's user: the session guard runs first, as a global guard.
    fn requires(guards: &mut RequiredGuards) {
        guards.proof::<SessionGuard>();
    }

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<Membership, HttpError> {
        let Path(GroupPath { group_id }) =
            Path::<GroupPath>::from_request_parts(ctx.parts, &()).await?;
        let user = ctx.proof::<SessionGuard>()?.clone();
        let membership = member::Entity::find_by_id((group_id, user.id))
            .one(self.db.conn())
            .await
            .map_err(AccessError::Storage)?
            .ok_or(AccessError::GroupNotFound(group_id))?;
        if ctx.route.meta::<OwnerOnly>().is_some() && membership.role != Role::Owner {
            return Err(AccessError::NotOwner.into());
        }
        Ok(Membership {
            group_id,
            user,
            role: membership.role,
        })
    }
}

impl ApiParams for GroupGuard {
    type Params = GroupPath;
}

/// Every route in a group documents its 404, and the owner-only ones their 403.
impl ApiErrors for GroupGuard {
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
        let mut responses = vec![(404, "No such group, or you are not a member of it")];
        if route.meta::<OwnerOnly>().is_some() {
            responses.push((403, "Only the group's owner may do this"));
        }
        responses
    }
}

/// `GroupGuard` raises `AccessError` on the routes of every feature module, so its filter is
/// global rather than registered by each of them.
#[module(
    providers = [GroupGuard, AppFilter<StatusFilter<AccessError>>],
    exports = [GroupGuard],
)]
pub struct AccessModule;

#[cfg(test)]
mod tests {
    use hornero::axum::http::StatusCode;

    use super::*;

    #[test]
    fn non_members_are_told_the_group_does_not_exist() {
        let missing = AccessError::GroupNotFound(7).answer();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert_eq!(missing.message(), "group 7 not found");
        assert_eq!(
            AccessError::NotOwner.answer().status(),
            StatusCode::FORBIDDEN
        );
    }
}
