use std::fmt;

use hornero::prelude::*;
use sea_orm::DbErr;

use crate::common::MAX_MEMBERS;

/// What can go wrong with groups, members and invites. Not being a member is the access
/// module's 404; these are the errors of members.
#[derive(Debug)]
pub enum GroupError {
    /// Deleting a group whose books are not settled.
    Unsettled,
    /// Removing a member, or leaving, with money still owed either way.
    MemberUnsettled,
    OwnerCannotLeave,
    /// Only the owner removes other members.
    NotOwner,
    MemberNotFound(i32),
    InviteNotFound(i32),
    /// Only its creator or the owner revokes an invite.
    NotInviteCreator,
    /// No such code, revoked or expired: the same answer for all three.
    InvalidInvite,
    AlreadyMember,
    GroupFull,
    Storage(DbErr),
}

impl fmt::Display for GroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GroupError::Unsettled => {
                f.write_str("settle up first: some members still owe or are owed money")
            }
            GroupError::MemberUnsettled => {
                f.write_str("this member still owes or is owed money; settle up first")
            }
            GroupError::OwnerCannotLeave => {
                f.write_str("the owner cannot leave the group; delete the group instead")
            }
            GroupError::NotOwner => f.write_str("only the group's owner may remove other members"),
            GroupError::MemberNotFound(id) => write!(f, "user {id} is not a member of this group"),
            GroupError::InviteNotFound(id) => write!(f, "invite {id} not found"),
            GroupError::NotInviteCreator => {
                f.write_str("only whoever made the invite, or the group's owner, may revoke it")
            }
            GroupError::InvalidInvite => f.write_str("this invite is invalid or has expired"),
            GroupError::AlreadyMember => f.write_str("you are already a member of this group"),
            GroupError::GroupFull => {
                write!(
                    f,
                    "the group is full: a group has at most {MAX_MEMBERS} members"
                )
            }
            GroupError::Storage(_) => f.write_str("group storage failed"),
        }
    }
}

impl std::error::Error for GroupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GroupError::Storage(err) => Some(err),
            _ => None,
        }
    }
}

impl From<DbErr> for GroupError {
    fn from(err: DbErr) -> Self {
        GroupError::Storage(err)
    }
}

/// Maps `GroupError` to a status. The routes document their own: each raises a few of these.
#[derive(Injectable)]
pub struct GroupErrorFilter;

impl ExceptionFilter for GroupErrorFilter {
    type Error = GroupError;

    async fn catch(&self, err: &GroupError, _: &RouteContext) -> HttpError {
        match err {
            GroupError::NotOwner | GroupError::NotInviteCreator => {
                HttpError::forbidden(err.to_string())
            }
            GroupError::MemberNotFound(_)
            | GroupError::InviteNotFound(_)
            | GroupError::InvalidInvite => HttpError::not_found(err.to_string()),
            GroupError::Unsettled
            | GroupError::MemberUnsettled
            | GroupError::OwnerCannotLeave
            | GroupError::AlreadyMember
            | GroupError::GroupFull => HttpError::conflict(err.to_string()),
            GroupError::Storage(_) => HttpError::internal("internal server error"),
        }
    }
}

#[cfg(test)]
mod tests {
    use hornero::axum::http::{Method, StatusCode};

    use super::*;

    /// What the filter answers `err` with, on any route.
    async fn answer(err: &GroupError) -> HttpError {
        GroupErrorFilter
            .catch(err, &RouteContext::new(Method::GET, "/"))
            .await
    }

    #[tokio::test]
    async fn errors_map_to_their_statuses() {
        for (err, status) in [
            (GroupError::Unsettled, StatusCode::CONFLICT),
            (GroupError::MemberUnsettled, StatusCode::CONFLICT),
            (GroupError::OwnerCannotLeave, StatusCode::CONFLICT),
            (GroupError::AlreadyMember, StatusCode::CONFLICT),
            (GroupError::GroupFull, StatusCode::CONFLICT),
            (GroupError::NotOwner, StatusCode::FORBIDDEN),
            (GroupError::NotInviteCreator, StatusCode::FORBIDDEN),
            (GroupError::MemberNotFound(3), StatusCode::NOT_FOUND),
            (GroupError::InviteNotFound(3), StatusCode::NOT_FOUND),
            (GroupError::InvalidInvite, StatusCode::NOT_FOUND),
        ] {
            assert_eq!(answer(&err).await.status(), status, "{err:?}");
        }
    }
}
