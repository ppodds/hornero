use chrono::{DateTime, NaiveDate, Utc};
use sea_orm::entity::prelude::*;

use super::{Kind, SplitMethod};

/// One income or expense of a group. Its shares are in `transaction_shares`; the API answers
/// with the `Transaction` DTO, which carries them.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "transactions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(indexed)]
    pub group_id: i32,
    #[sea_orm(indexed)]
    pub category_id: i32,
    /// The kind of the category, copied so filters and reports need no join.
    pub kind: Kind,
    /// In minor units (cents), always positive: `kind` says which way the money went.
    pub amount: i64,
    /// The day the money moved.
    #[sea_orm(indexed)]
    pub date: NaiveDate,
    /// Free text; empty when there is none.
    pub note: String,
    /// Who paid an expense, or received an income.
    pub payer_id: i32,
    /// Who recorded it: they and the group's owner may change it.
    pub created_by: i32,
    pub split_method: SplitMethod,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    /// The database refuses to orphan transactions, so deleting a used category needs no racy
    /// "count, then delete". `NoAction`, not `Restrict`: for an immediate constraint they behave
    /// the same, but SQLite reports a `Restrict` violation with a code (1811) that
    /// `DbErr::sql_err` does not recognize as a foreign key violation. `NoAction` is checked at
    /// the end of the statement, so deleting a group, which cascades to both its categories and
    /// its transactions, passes.
    #[sea_orm(
        belongs_to = "super::category::Entity",
        from = "Column::CategoryId",
        to = "super::category::Column::Id",
        on_update = "Cascade",
        on_delete = "NoAction"
    )]
    Category,
    #[sea_orm(
        belongs_to = "super::group::Entity",
        from = "Column::GroupId",
        to = "super::group::Column::Id",
        on_delete = "Cascade"
    )]
    Group,
    #[sea_orm(has_many = "super::share::Entity")]
    Shares,
}

impl Related<super::category::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Category.def()
    }
}

impl Related<super::share::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Shares.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
