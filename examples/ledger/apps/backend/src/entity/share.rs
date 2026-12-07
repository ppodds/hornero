use sea_orm::entity::prelude::*;

/// One participant's part of a transaction. Both what the client sent (`value`) and what it
/// works out to (`amount`) are stored: the edit form shows the split as it was entered, a
/// balance is a plain `SUM`, and changing the rounding later would not rewrite history.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "transaction_shares")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub transaction_id: i32,
    #[sea_orm(primary_key, auto_increment = false)]
    pub user_id: i32,
    /// Cents for an `exact` split, a weight for `shares`, nothing for `equal`.
    pub value: Option<i64>,
    /// In cents. The shares of a transaction add up to its amount.
    pub amount: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::transaction::Entity",
        from = "Column::TransactionId",
        to = "super::transaction::Column::Id",
        on_delete = "Cascade"
    )]
    Transaction,
}

impl Related<super::transaction::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Transaction.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
