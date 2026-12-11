use std::collections::HashMap;

use chrono::{DateTime, Utc};
use garde::Validate;
use hornero::openapi::ToSchema;
use hornero_validation::ValidationDoc;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};

use crate::common::not_blank;
use crate::entity::user;

/// A new account.
#[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
#[serde(deny_unknown_fields)]
pub struct Register {
    /// 3 to 32 letters, digits or underscores; trimmed and lowercased, so `Alice` and `alice`
    /// are the same account.
    #[garde(custom(valid_username))]
    #[schema(
        example = "alice",
        min_length = 3,
        max_length = 32,
        pattern = "^[A-Za-z0-9_]+$"
    )]
    pub username: String,
    /// What other members see: 1 to 50 characters, trimmed.
    #[garde(length(chars, min = 1, max = 50), custom(not_blank))]
    #[schema(example = "Alice")]
    pub display_name: String,
    /// 8 to 128 characters, used as given.
    #[garde(length(chars, min = 8, max = 128))]
    #[schema(format = Password)]
    pub password: String,
}

/// Credentials.
#[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
#[serde(deny_unknown_fields)]
pub struct Login {
    /// Any case.
    #[garde(length(chars, min = 1, max = 64))]
    #[schema(example = "alice")]
    pub username: String,
    #[garde(length(chars, min = 1, max = 128))]
    #[schema(format = Password)]
    pub password: String,
}

/// The logged-in user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct User {
    pub id: i32,
    /// Lowercase.
    #[schema(example = "alice")]
    pub username: String,
    #[schema(example = "Alice")]
    pub display_name: String,
    pub created_at: DateTime<Utc>,
}

impl From<user::Model> for User {
    fn from(model: user::Model) -> Self {
        Self {
            id: model.id,
            username: model.username,
            display_name: model.display_name,
            created_at: model.created_at,
        }
    }
}

/// Another user, as the records they appear in name them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub struct UserRef {
    pub id: i32,
    #[schema(example = "bob")]
    pub username: String,
    #[schema(example = "Bob")]
    pub display_name: String,
}

impl From<&User> for UserRef {
    fn from(user: &User) -> Self {
        Self {
            id: user.id,
            username: user.username.clone(),
            display_name: user.display_name.clone(),
        }
    }
}

/// The people a response names, loaded in one query.
pub struct People(HashMap<i32, UserRef>);

impl People {
    pub async fn load(
        conn: &impl ConnectionTrait,
        ids: impl IntoIterator<Item = i32>,
    ) -> Result<Self, DbErr> {
        let mut ids: Vec<i32> = ids.into_iter().collect();
        ids.sort_unstable();
        ids.dedup();
        let users = user::Entity::find()
            .filter(user::Column::Id.is_in(ids))
            .all(conn)
            .await?;
        Ok(Self(
            users
                .into_iter()
                .map(|u| {
                    let person = UserRef {
                        id: u.id,
                        username: u.username,
                        display_name: u.display_name,
                    };
                    (u.id, person)
                })
                .collect(),
        ))
    }

    /// Accounts are never deleted, so every id is found; a placeholder keeps a response whole
    /// if one ever were not.
    pub fn get(&self, id: i32) -> UserRef {
        self.0.get(&id).cloned().unwrap_or_else(|| UserRef {
            id,
            username: String::new(),
            display_name: format!("#{id}"),
        })
    }
}

/// How usernames are stored and compared.
pub fn normalize(username: &str) -> String {
    username.trim().to_ascii_lowercase()
}

fn valid_username(value: &str, _: &()) -> garde::Result {
    let name = normalize(value);
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    if !(3..=32).contains(&name.len()) || !name.bytes().all(allowed) {
        return Err(garde::Error::new(
            "must be 3 to 32 letters, digits or underscores",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::common::invalid_fields;

    fn register(changes: Value) -> Register {
        let mut body =
            json!({ "username": "alice", "display_name": "Alice", "password": "correct horse" });
        body.as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn usernames_are_trimmed_and_lowercased() {
        assert_eq!(normalize("  Alice_01 "), "alice_01");
        assert!(invalid_fields(&register(json!({ "username": " Alice_01 " }))).is_empty());
    }

    #[test]
    fn usernames_are_short_plain_ascii() {
        for bad in [
            "al",
            &"a".repeat(33),
            "alice smith",
            "alice-b",
            "愛麗絲",
            "",
            "   ",
        ] {
            assert_eq!(
                invalid_fields(&register(json!({ "username": bad }))),
                ["username"],
                "{bad:?}"
            );
        }
        for good in ["abc", &"a".repeat(32), "a_1", "ABC"] {
            assert!(
                invalid_fields(&register(json!({ "username": good }))).is_empty(),
                "{good:?}"
            );
        }
    }

    #[test]
    fn passwords_are_8_to_128_characters() {
        let fields = |password: &str| invalid_fields(&register(json!({ "password": password })));
        assert_eq!(fields("1234567"), ["password"]);
        assert!(fields("12345678").is_empty());
        assert!(
            fields("        ").is_empty(),
            "not trimmed: spaces are characters"
        );
        assert!(
            fields(&"密".repeat(128)).is_empty(),
            "counted in characters"
        );
        assert_eq!(fields(&"a".repeat(129)), ["password"]);
    }

    #[test]
    fn display_names_are_not_blank() {
        assert_eq!(
            invalid_fields(&register(json!({ "display_name": "  " }))),
            ["display_name"]
        );
        assert_eq!(
            invalid_fields(&register(json!({ "display_name": "a".repeat(51) }))),
            ["display_name"]
        );
    }
}
