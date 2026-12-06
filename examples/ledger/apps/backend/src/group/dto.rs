use chrono::{DateTime, Utc};
use garde::Validate;
use hornero::openapi::ToSchema;
use serde::{Deserialize, Serialize};

use crate::auth::dto::UserRef;
use crate::common::{not_blank, not_blank_if_present};
use crate::entity::Role;

/// A new group. The caller becomes its owner.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateGroup {
    /// 1 to 50 characters, trimmed; need not be unique.
    #[garde(length(chars, min = 1, max = 50), custom(not_blank))]
    #[schema(example = "東京五日遊", min_length = 1, max_length = 50)]
    pub name: String,
}

/// Changes to a group; absent fields stay as they are.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateGroup {
    /// 1 to 50 characters, trimmed.
    #[garde(inner(length(chars, min = 1, max = 50)), custom(not_blank_if_present))]
    #[schema(nullable = false, min_length = 1, max_length = 50)]
    pub name: Option<String>,
}

/// One of the caller's groups, as the group list shows it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct GroupSummary {
    pub id: i32,
    pub name: String,
    pub my_role: Role,
    pub member_count: u64,
    /// The caller's balance in the group, in cents: positive when others owe them.
    pub my_balance: i64,
    pub created_at: DateTime<Utc>,
}

/// A group and its members.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Group {
    pub id: i32,
    pub name: String,
    pub my_role: Role,
    pub created_at: DateTime<Utc>,
    /// The owner first, then by when they joined.
    pub members: Vec<Member>,
}

/// Someone in a group.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Member {
    pub user: UserRef,
    pub role: Role,
    pub joined_at: DateTime<Utc>,
}

fn default_days() -> u32 {
    7
}

/// A new invite.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInvite {
    /// How long the invite works, 1 to 30 days; 7 when absent.
    #[serde(default = "default_days")]
    #[garde(range(min = 1, max = 30))]
    #[schema(minimum = 1, maximum = 30, default = 7)]
    pub expires_in_days: u32,
}

/// An invite as the group's members see it: the code is not kept, so it is not here.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Invite {
    pub id: i32,
    pub created_by: UserRef,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// A new invite, with its code: the only time the code is shown. Anyone logged in who has it
/// can join the group until it expires, through `/invite/{code}` in the front end.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreatedInvite {
    pub id: i32,
    #[schema(example = "q3K9wJ0bTzQm1x7d2Zr8aA")]
    pub code: String,
    pub created_by: UserRef,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// What an invite leads to, shown before accepting it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InvitePreview {
    pub group: InvitedGroup,
    pub invited_by: UserRef,
    pub expires_at: DateTime<Utc>,
    /// The caller is in the group already: accepting would be a 409.
    pub already_member: bool,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InvitedGroup {
    pub id: i32,
    pub name: String,
    pub member_count: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::common::invalid_fields;

    #[test]
    fn group_names_are_short_and_not_blank() {
        let create = |name: &str| -> CreateGroup {
            serde_json::from_value(json!({ "name": name })).unwrap()
        };
        assert!(invalid_fields(&create("東京五日遊")).is_empty());
        assert!(invalid_fields(&create(&"字".repeat(50))).is_empty());
        assert_eq!(invalid_fields(&create(&"字".repeat(51))), ["name"]);
        assert_eq!(invalid_fields(&create(" \u{3000}")), ["name"]);
        let update: UpdateGroup = serde_json::from_value(json!({})).unwrap();
        assert!(invalid_fields(&update).is_empty());
    }

    #[test]
    fn invites_last_a_week_unless_told_otherwise() {
        let invite: CreateInvite = serde_json::from_value(json!({})).unwrap();
        assert_eq!(invite.expires_in_days, 7);
        for (days, valid) in [(1, true), (30, true), (0, false), (31, false)] {
            let invite: CreateInvite =
                serde_json::from_value(json!({ "expires_in_days": days })).unwrap();
            assert_eq!(invalid_fields(&invite).is_empty(), valid, "{days} days");
        }
    }
}
