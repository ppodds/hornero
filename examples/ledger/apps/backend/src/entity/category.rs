use hornero::openapi::ToSchema;
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

use super::Kind;

/// A category that transactions are filed under, such as "Food" or "Salary". Every group has
/// its own: renaming one changes nothing for other groups.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, ToSchema)]
#[sea_orm(table_name = "categories")]
#[schema(as = Category)]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(unique_key = "group_kind_name")]
    pub group_id: i32,
    /// Unique among the group's categories of the same kind.
    #[sea_orm(unique_key = "group_kind_name")]
    pub name: String,
    /// Fixed at creation: every transaction of the category has this kind.
    #[sea_orm(unique_key = "group_kind_name")]
    pub kind: Kind,
    /// A `#RRGGBB` color for charts and badges.
    #[schema(example = "#f97316")]
    pub color: String,
    /// A short symbol, usually one emoji.
    #[schema(example = "🍜")]
    pub icon: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::group::Entity",
        from = "Column::GroupId",
        to = "super::group::Column::Id",
        on_delete = "Cascade"
    )]
    Group,
    #[sea_orm(has_many = "super::transaction::Entity")]
    Transactions,
}

impl Related<super::transaction::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Transactions.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

pub type Category = Model;
