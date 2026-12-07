//! Who may touch a group. Every route under `/groups/{group_id}` runs [`GroupGuard`]: the group
//! must exist and the caller must be a member, or the answer is a 404, the same for both, so
//! nobody learns which groups exist. A member may still be refused a particular action (403),
//! which tells them nothing they do not know.
//!
//! The guard lives in a module of its own, below the feature modules: categories need it, and
//! the group module needs categories, so neither could import the other for it.

use std::collections::BTreeSet;
use std::fmt;

use hornero::RouteInfo;
use hornero::axum::extract::{FromRequestParts, Path};
use hornero::axum::http::request::Parts;
use hornero::openapi::ApiErrors;
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use serde::Deserialize;

use crate::auth::CurrentUser;
use crate::auth::dto::User;
use crate::auth::error::AuthError;
use crate::entity::{Role, member};

/// Route metadata: `#[meta(OwnerOnly)]` routes refuse members who are not the owner.
pub struct OwnerOnly;

/// The caller's membership of the group in the path. Taking it as a handler argument is proof
/// the caller is a member: only [`GroupGuard`] puts one in the request.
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

impl<S: Send + Sync> FromRequestParts<S> for Membership {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, HttpError> {
        parts
            .extensions
            .get::<Membership>()
            .cloned()
            .ok_or_else(|| HttpError::internal("the route does not run GroupGuard"))
    }
}

#[derive(Debug)]
pub enum AccessError {
    /// No such group, or the caller is not a member: the same answer for both.
    GroupNotFound(i32),
    NotOwner,
    Storage(DbErr),
}

impl fmt::Display for AccessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccessError::GroupNotFound(id) => write!(f, "group {id} not found"),
            AccessError::NotOwner => f.write_str("only the group's owner may do this"),
            AccessError::Storage(_) => f.write_str("membership storage failed"),
        }
    }
}

impl std::error::Error for AccessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AccessError::Storage(err) => Some(err),
            _ => None,
        }
    }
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

#[derive(Deserialize)]
struct GroupPath {
    group_id: i32,
}

/// Checks the caller belongs to the group in the path, and is its owner on `OwnerOnly` routes.
/// Guards run after routing, so the path parameters are there to extract; a `group_id` that is
/// not a number is a 400, as it would be in the handler.
#[derive(Injectable)]
pub struct GroupGuard {
    db: Arc<Db>,
}

impl Guard for GroupGuard {
    async fn can_activate(&self, ctx: &mut GuardContext<'_>) -> Result<(), HttpError> {
        let Path(GroupPath { group_id }) =
            Path::<GroupPath>::from_request_parts(ctx.parts, &()).await?;
        // The session guard ran first: it is global.
        let user = ctx
            .parts
            .extensions
            .get::<CurrentUser>()
            .cloned()
            .ok_or(AuthError::Unauthenticated)?;
        let membership = member::Entity::find_by_id((group_id, user.id))
            .one(self.db.conn())
            .await
            .map_err(AccessError::Storage)?
            .ok_or(AccessError::GroupNotFound(group_id))?;
        if ctx.route.meta::<OwnerOnly>().is_some() && membership.role != Role::Owner {
            return Err(AccessError::NotOwner.into());
        }
        ctx.parts.extensions.insert(Membership {
            group_id,
            user: user.0,
            role: membership.role,
        });
        Ok(())
    }
}

/// Maps `AccessError` for every route. Registered with `AppFilter`: guards raise it, before any
/// controller's filters could.
#[derive(Injectable)]
pub struct AccessErrorFilter;

impl ExceptionFilter for AccessErrorFilter {
    type Error = AccessError;

    async fn catch(&self, err: &AccessError, _: &RouteContext) -> HttpError {
        match err {
            AccessError::GroupNotFound(_) => HttpError::not_found(err.to_string()),
            AccessError::NotOwner => HttpError::forbidden(err.to_string()),
            AccessError::Storage(_) => HttpError::internal("internal server error"),
        }
    }
}

/// Every route in a group documents its 404, and the owner-only ones their 403.
impl ApiErrors for AccessErrorFilter {
    fn responses(route: &RouteInfo) -> Vec<(u16, &'static str)> {
        let mut responses = Vec::new();
        if route.path().contains("{group_id}") {
            responses.push((404, "No such group, or you are not a member of it"));
        }
        if route.meta::<OwnerOnly>().is_some() {
            responses.push((403, "Only the group's owner may do this"));
        }
        responses
    }
}

#[module(
    providers = [GroupGuard, AccessErrorFilter, AppFilter<AccessErrorFilter>],
    exports = [GroupGuard],
)]
pub struct AccessModule;

#[cfg(test)]
mod tests {
    use hornero::axum::http::{Method, StatusCode};

    use super::*;

    /// What the filter answers `err` with, on any route.
    async fn answer(err: &AccessError) -> HttpError {
        AccessErrorFilter
            .catch(err, &RouteContext::new(Method::GET, "/"))
            .await
    }

    #[tokio::test]
    async fn non_members_are_told_the_group_does_not_exist() {
        let missing = answer(&AccessError::GroupNotFound(7)).await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert_eq!(missing.message(), "group 7 not found");
        assert_eq!(
            answer(&AccessError::NotOwner).await.status(),
            StatusCode::FORBIDDEN
        );
    }
}
