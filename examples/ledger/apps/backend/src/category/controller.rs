use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{CategoryQuery, CreateCategory, UpdateCategory};
use super::error::CategoryError;
use super::service::CategoryService;
use crate::access::{GroupGuard, GroupMember};
use crate::entity::category::Category;

/// `/groups/{group_id}/categories`: a collection resource with the usual verbs, inside a group.
/// `GroupGuard` turns away non-members before any handler runs; handlers raise `CategoryError`
/// with `?`, its `#[status]` attributes pick the status, and `#[raises]` lists the ones a route
/// documents; the document infers the rest from the signatures.
#[controller("/groups/{group_id}/categories")]
#[guards(GroupGuard)]
#[api_tags("Categories")]
pub struct CategoryController {
    categories: Arc<CategoryService>,
}

#[routes]
impl CategoryController {
    /// Lists the group's categories.
    ///
    /// Ordered by id, oldest first. Every group starts with a set of common categories.
    #[get("/")]
    async fn list(
        &self,
        me: GroupMember,
        Valid(Query(query)): Valid<Query<CategoryQuery>>,
    ) -> Result<Json<Vec<Category>>, HttpError> {
        Ok(Json(self.categories.list(me.group_id, query.kind).await?))
    }

    /// Finds one category.
    #[get("/{id}")]
    #[raises(CategoryError::NotFound)]
    async fn find_one(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
    ) -> Result<Json<Category>, HttpError> {
        Ok(Json(self.categories.get(me.group_id, id).await?))
    }

    /// Creates a category.
    ///
    /// The name is trimmed, and the color stored in lowercase.
    #[post("/")]
    #[api_response(201, description = "The created category")]
    #[raises(CategoryError::Duplicate)]
    async fn create(
        &self,
        me: GroupMember,
        Valid(Json(input)): Valid<Json<CreateCategory>>,
    ) -> Result<Created<Category>, HttpError> {
        let category = self.categories.create(me.group_id, input).await?;
        Ok(Created::child(category.id, category))
    }

    /// Renames or restyles a category.
    ///
    /// Absent fields stay as they are. `kind` is not accepted: it is fixed at creation.
    #[patch("/{id}")]
    #[raises(CategoryError::NotFound, CategoryError::Duplicate)]
    async fn update(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
        Valid(Json(input)): Valid<Json<UpdateCategory>>,
    ) -> Result<Json<Category>, HttpError> {
        Ok(Json(self.categories.update(me.group_id, id, input).await?))
    }

    /// Deletes a category.
    ///
    /// Only an unused category can go: move or delete its transactions first. Any member may
    /// manage the group's categories.
    #[delete("/{id}")]
    #[api_response(204, description = "Deleted")]
    #[raises(CategoryError::NotFound, CategoryError::InUse)]
    async fn remove(
        &self,
        me: GroupMember,
        Path((_, id)): Path<(i32, i32)>,
    ) -> Result<StatusCode, HttpError> {
        self.categories.delete(me.group_id, id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}
