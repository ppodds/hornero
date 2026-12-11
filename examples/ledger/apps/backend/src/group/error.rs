use hornero::prelude::*;
use sea_orm::DbErr;

use crate::common::MAX_MEMBERS;

/// What can go wrong with groups, members and invites. Not being a member is the access
/// module's 404; these are the errors of members.
#[derive(Debug, thiserror::Error, ErrorStatus)]
pub enum GroupError {
    /// Deleting a group whose books are not settled.
    #[error("settle up first: some members still owe or are owed money")]
    #[status(409, description = "Some members still owe or are owed money")]
    Unsettled,
    /// Removing a member, or leaving, with money still owed either way.
    #[error("this member still owes or is owed money; settle up first")]
    #[status(409, description = "The member still owes or is owed money")]
    MemberUnsettled,
    #[error("the owner cannot leave the group; delete the group instead")]
    #[status(409, description = "The owner cannot leave the group")]
    OwnerCannotLeave,
    /// Only the owner removes other members.
    #[error("only the group's owner may remove other members")]
    #[status(403, description = "Only the owner may remove other members")]
    NotOwner,
    #[error("user {0} is not a member of this group")]
    #[status(404, description = "No such member in the group")]
    MemberNotFound(i32),
    #[error("invite {0} not found")]
    #[status(404, description = "No such invite in the group")]
    InviteNotFound(i32),
    /// Only its creator or the owner revokes an invite.
    #[error("only whoever made the invite, or the group's owner, may revoke it")]
    #[status(
        403,
        description = "Only the invite's creator or the owner may revoke it"
    )]
    NotInviteCreator,
    /// No such code, revoked or expired: the same answer for all three.
    #[error("this invite is invalid or has expired")]
    #[status(404, description = "The invite is invalid, revoked or expired")]
    InvalidInvite,
    #[error("you are already a member of this group")]
    #[status(409, description = "The caller is a member already")]
    AlreadyMember,
    #[error("the group is full: a group has at most {MAX_MEMBERS} members")]
    #[status(409, description = "The group is full")]
    GroupFull,
    #[error("group storage failed")]
    #[status(500)]
    Storage(#[from] DbErr),
}
