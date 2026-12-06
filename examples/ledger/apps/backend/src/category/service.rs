use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    QueryOrder,
};

use super::dto::{CreateCategory, UpdateCategory};
use super::error::CategoryError;
use crate::entity::Kind;
use crate::entity::category::{self, Category};

/// The categories a new group starts with: name, kind, color, icon.
const DEFAULTS: &[(&str, Kind, &str, &str)] = &[
    ("餐飲", Kind::Expense, "#f97316", "🍜"),
    ("交通", Kind::Expense, "#0ea5e9", "🚌"),
    ("購物", Kind::Expense, "#ec4899", "🛍️"),
    ("居住", Kind::Expense, "#8b5cf6", "🏠"),
    ("娛樂", Kind::Expense, "#eab308", "🎮"),
    ("醫療", Kind::Expense, "#ef4444", "💊"),
    ("教育", Kind::Expense, "#14b8a6", "📚"),
    ("其他支出", Kind::Expense, "#64748b", "📦"),
    ("薪資", Kind::Income, "#22c55e", "💼"),
    ("獎金", Kind::Income, "#10b981", "🎁"),
    ("投資", Kind::Income, "#06b6d4", "📈"),
    ("其他收入", Kind::Income, "#84cc16", "💰"),
];

/// Category business logic, always within one group. Exported: transactions are filed under
/// these, and a new group gets the defaults.
#[derive(Injectable)]
pub struct CategoryService {
    db: Arc<Db>,
}

impl CategoryService {
    /// Only storage can fail here, so the error is a plain `DbErr`; raised from a handler, it is
    /// an opaque 500 like `CategoryError::Storage`.
    pub async fn list(&self, group_id: i32, kind: Option<Kind>) -> Result<Vec<Category>, DbErr> {
        let mut query = category::Entity::find()
            .filter(category::Column::GroupId.eq(group_id))
            .order_by_asc(category::Column::Id);
        if let Some(kind) = kind {
            query = query.filter(category::Column::Kind.eq(kind));
        }
        query.all(self.db.conn()).await
    }

    pub async fn get(&self, group_id: i32, id: i32) -> Result<Category, CategoryError> {
        self.find(self.db.conn(), group_id, id)
            .await?
            .ok_or(CategoryError::NotFound(id))
    }

    /// For other modules, which decide themselves what a missing category means. Another
    /// group's category is missing too. Takes the connection, so a caller inside a database
    /// transaction can look one up.
    pub async fn find(
        &self,
        conn: &impl ConnectionTrait,
        group_id: i32,
        id: i32,
    ) -> Result<Option<Category>, DbErr> {
        category::Entity::find_by_id(id)
            .filter(category::Column::GroupId.eq(group_id))
            .one(conn)
            .await
    }

    /// Files the default categories into a new group, inside the transaction creating it.
    pub async fn seed_defaults(
        &self,
        conn: &impl ConnectionTrait,
        group_id: i32,
    ) -> Result<(), DbErr> {
        let defaults = DEFAULTS
            .iter()
            .map(|&(name, kind, color, icon)| category::ActiveModel {
                id: ActiveValue::NotSet,
                group_id: ActiveValue::Set(group_id),
                name: ActiveValue::Set(name.into()),
                kind: ActiveValue::Set(kind),
                color: ActiveValue::Set(color.into()),
                icon: ActiveValue::Set(icon.into()),
            });
        category::Entity::insert_many(defaults).exec(conn).await?;
        Ok(())
    }

    pub async fn create(
        &self,
        group_id: i32,
        input: CreateCategory,
    ) -> Result<Category, CategoryError> {
        let name = input.name.trim().to_owned();
        category::ActiveModel {
            id: ActiveValue::NotSet,
            group_id: ActiveValue::Set(group_id),
            name: ActiveValue::Set(name.clone()),
            kind: ActiveValue::Set(input.kind),
            color: ActiveValue::Set(input.color.to_ascii_lowercase()),
            icon: ActiveValue::Set(input.icon),
        }
        .insert(self.db.conn())
        .await
        .map_err(|err| CategoryError::from_write(err, &name))
    }

    pub async fn update(
        &self,
        group_id: i32,
        id: i32,
        input: UpdateCategory,
    ) -> Result<Category, CategoryError> {
        let existing = self.get(group_id, id).await?;
        let name = input
            .name
            .map_or_else(|| existing.name.clone(), |name| name.trim().to_owned());
        // `set_if_not_equals` leaves equal values unchanged: a PATCH that changes nothing writes
        // nothing.
        let mut model: category::ActiveModel = existing.clone().into();
        model.name.set_if_not_equals(name.clone());
        if let Some(color) = input.color {
            model.color.set_if_not_equals(color.to_ascii_lowercase());
        }
        if let Some(icon) = input.icon {
            model.icon.set_if_not_equals(icon);
        }
        if !model.is_changed() {
            return Ok(existing);
        }
        model
            .update(self.db.conn())
            .await
            .map_err(|err| CategoryError::from_write(err, &name))
    }

    pub async fn delete(&self, group_id: i32, id: i32) -> Result<(), CategoryError> {
        let result = category::Entity::delete_many()
            .filter(category::Column::Id.eq(id))
            .filter(category::Column::GroupId.eq(group_id))
            .exec(self.db.conn())
            .await
            .map_err(|err| CategoryError::from_delete(err, id))?;
        if result.rows_affected == 0 {
            return Err(CategoryError::NotFound(id));
        }
        Ok(())
    }
}
