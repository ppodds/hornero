use chrono::{DateTime, Utc};
use sea_orm::entity::prelude::*;

/// An account. Not serializable on purpose: the row holds the password hash, so responses go
/// through the `User` and `UserRef` DTOs.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "users")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    /// Lowercase, so the unique index makes names unique regardless of case.
    #[sea_orm(unique)]
    pub username: String,
    pub display_name: String,
    /// An Argon2id PHC string.
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
