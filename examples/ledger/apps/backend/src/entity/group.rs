use chrono::{DateTime, Utc};
use sea_orm::entity::prelude::*;

/// A shared ledger. Deleting it deletes everything in it: the foreign keys of its members,
/// invites, categories, transactions and settlements cascade.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "groups")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub name: String,
    /// Moves on every write that changes a balance. A settlement is confirmed against the
    /// revision its plan was made at, so it never settles balances nobody has seen.
    pub revision: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
