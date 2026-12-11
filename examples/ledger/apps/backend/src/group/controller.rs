use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{
    CreateGroup, CreateInvite, CreatedInvite, Group, GroupSummary, Invite, InvitePreview, Member,
    UpdateGroup,
};
use super::error::GroupError;
use super::invite::InviteService;
use super::service::GroupService;
use crate::access::{GroupGuard, GroupMember, OwnerOnly};
use crate::auth::CurrentUser;

/// `/groups`: the caller's groups. The routes of one group run `GroupGuard` each, as the
/// collection routes have no group to guard.
#[controller("/groups")]
#[api_tags("Groups")]
pub struct GroupController {
    groups: Arc<GroupService>,
}

#[routes]
impl GroupController {
    /// Lists the caller's groups.
    ///
    /// Oldest first, each with the caller's role and balance in it. Every account has at least
    /// its personal group.
    #[get("/")]
    async fn list(&self, me: CurrentUser) -> Result<Json<Vec<GroupSummary>>, HttpError> {
        Ok(Json(self.groups.list(me.id).await?))
    }

    /// Creates a group.
    ///
    /// The caller becomes its owner, and the group starts with the default categories.
    #[post("/")]
    #[api_response(201, description = "The created group")]
    async fn create(
        &self,
        me: CurrentUser,
        Valid(Json(input)): Valid<Json<CreateGroup>>,
    ) -> Result<Created<Group>, HttpError> {
        let group = self.groups.create(me.id, input).await?;
        Ok(Created::child(group.id, group))
    }

    /// Finds one group, with its members.
    #[get("/{group_id}")]
    #[guards(GroupGuard)]
    async fn find_one(&self, me: GroupMember) -> Result<Json<Group>, HttpError> {
        Ok(Json(self.groups.get(me.group_id, me.user_id()).await?))
    }

    /// Renames a group.
    #[patch("/{group_id}")]
    #[guards(GroupGuard)]
    #[meta(OwnerOnly)]
    async fn update(
        &self,
        me: GroupMember,
        Valid(Json(input)): Valid<Json<UpdateGroup>>,
    ) -> Result<Json<Group>, HttpError> {
        Ok(Json(self.groups.rename(&me, input).await?))
    }

    /// Deletes a group, with everything in it.
    ///
    /// Only once nobody owes anybody: settle up first.
    #[delete("/{group_id}")]
    #[guards(GroupGuard)]
    #[meta(OwnerOnly)]
    #[api_response(204, description = "Deleted")]
    #[raises(GroupError::Unsettled)]
    async fn remove(&self, me: GroupMember) -> Result<StatusCode, HttpError> {
        self.groups.delete(me.group_id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}

/// `/groups/{group_id}/members`.
#[controller("/groups/{group_id}/members")]
#[guards(GroupGuard)]
#[api_tags("Members")]
pub struct MemberController {
    groups: Arc<GroupService>,
}

#[routes]
impl MemberController {
    /// Lists the members of a group.
    ///
    /// The owner first, then by when they joined.
    #[get("/")]
    async fn list(&self, me: GroupMember) -> Result<Json<Vec<Member>>, HttpError> {
        Ok(Json(self.groups.members(me.group_id).await?))
    }

    /// Finds one member.
    #[get("/{user_id}")]
    #[raises(GroupError::MemberNotFound)]
    async fn find_one(
        &self,
        me: GroupMember,
        Path((_, user_id)): Path<(i32, i32)>,
    ) -> Result<Json<Member>, HttpError> {
        Ok(Json(self.groups.member(me.group_id, user_id).await?))
    }

    /// Leaves a group, or removes a member from it.
    ///
    /// Members leave with their own id; only the owner removes others, and the owner cannot
    /// leave. Either way, the member must be even: settle up first. Their past transactions and
    /// settlements stay.
    #[delete("/{user_id}")]
    #[api_response(204, description = "Left, or removed")]
    #[raises(
        GroupError::NotOwner,
        GroupError::MemberNotFound,
        GroupError::MemberUnsettled,
        GroupError::OwnerCannotLeave
    )]
    async fn remove(
        &self,
        me: GroupMember,
        Path((_, user_id)): Path<(i32, i32)>,
    ) -> Result<StatusCode, HttpError> {
        self.groups.remove_member(&me, user_id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}

/// `/groups/{group_id}/invites`: the invites members make.
#[controller("/groups/{group_id}/invites")]
#[guards(GroupGuard)]
#[api_tags("Members")]
pub struct InviteController {
    invites: Arc<InviteService>,
}

#[routes]
impl InviteController {
    /// Lists the group's unexpired invites.
    ///
    /// Newest first. Codes are not stored, so they are not here.
    #[get("/")]
    async fn list(&self, me: GroupMember) -> Result<Json<Vec<Invite>>, HttpError> {
        Ok(Json(self.invites.list(me.group_id).await?))
    }

    /// Makes an invite.
    ///
    /// Any member may. The response has the code, and is the only one that does: share
    /// `/invite/{code}` with whoever should join.
    #[post("/")]
    #[api_response(201, description = "The invite, with its code")]
    async fn create(
        &self,
        me: GroupMember,
        Valid(Json(input)): Valid<Json<CreateInvite>>,
    ) -> Result<Created<CreatedInvite>, HttpError> {
        let invite = self.invites.create(&me, input).await?;
        Ok(Created::child(invite.id, invite))
    }

    /// Revokes an invite.
    ///
    /// Its creator or the group's owner may. The code stops working at once.
    #[delete("/{id}")]
    #[api_response(204, description = "Revoked")]
    #[raises(GroupError::NotInviteCreator, GroupError::InviteNotFound)]
    async fn remove(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
    ) -> Result<StatusCode, HttpError> {
        self.invites.revoke(&me, id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}

/// `/invites/{code}`: what someone with an invite sees. Any logged-in user may look.
#[controller("/invites")]
#[api_tags("Members")]
pub struct InvitationController {
    invites: Arc<InviteService>,
}

#[routes]
impl InvitationController {
    /// Shows where an invite leads.
    #[get("/{code}")]
    #[raises(GroupError::InvalidInvite)]
    async fn preview(
        &self,
        Path(code): Path<String>,
        me: CurrentUser,
    ) -> Result<Json<InvitePreview>, HttpError> {
        Ok(Json(self.invites.preview(&code, me.id).await?))
    }

    /// Accepts an invite: the caller joins the group.
    #[post("/{code}/accept")]
    #[api_response(
        201,
        description = "The caller, now a member; `Location` is their URL in the group"
    )]
    #[raises(
        GroupError::InvalidInvite,
        GroupError::AlreadyMember,
        GroupError::GroupFull
    )]
    async fn accept(
        &self,
        Path(code): Path<String>,
        me: CurrentUser,
    ) -> Result<Created<Member>, HttpError> {
        let (group_id, member) = self.invites.accept(&code, me.id).await?;
        let location = format!("/groups/{group_id}/members/{}", me.id);
        Ok(Created::at(location, member))
    }
}
