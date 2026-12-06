use hornero::axum::http::header::{HeaderName, LOCATION};
use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{CategoryQuery, CreateCategory, UpdateCategory};
use super::error::CategoryErrorFilter;
use super::service::CategoryService;
use crate::access::GroupGuard;
use crate::entity::category::Category;

/// `/groups/{group_id}/categories`: a collection resource with the usual verbs, inside a group.
/// `GroupGuard` turns away non-members before any handler runs; handlers raise `CategoryError`
/// with `?` and `CategoryErrorFilter` picks the status; the document infers the rest from the
/// signatures.
#[controller("/groups/{group_id}/categories")]
#[guards(GroupGuard)]
#[filters(CategoryErrorFilter)]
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
        Path(group_id): Path<i32>,
        Valid(Query(query)): Valid<Query<CategoryQuery>>,
    ) -> Result<Json<Vec<Category>>, HttpError> {
        Ok(Json(self.categories.list(group_id, query.kind).await?))
    }

    /// Finds one category.
    #[get("/{id}")]
    async fn find_one(
        &self,
        Path((group_id, id)): Path<(i32, i32)>,
    ) -> Result<Json<Category>, HttpError> {
        Ok(Json(self.categories.get(group_id, id).await?))
    }

    /// Creates a category.
    ///
    /// The name is trimmed, and the color stored in lowercase.
    #[post("/")]
    #[api_response(201, description = "The created category; `Location` is its URL")]
    #[api_response(409, description = "A category of this kind already has this name")]
    async fn create(
        &self,
        Path(group_id): Path<i32>,
        Valid(Json(input)): Valid<Json<CreateCategory>>,
    ) -> Result<(StatusCode, [(HeaderName, String); 1], Json<Category>), HttpError> {
        let category = self.categories.create(group_id, input).await?;
        let location = crate::location(&format!("groups/{group_id}/categories"), category.id);
        Ok((StatusCode::CREATED, [(LOCATION, location)], Json(category)))
    }

    /// Renames or restyles a category.
    ///
    /// Absent fields stay as they are. `kind` is not accepted: it is fixed at creation.
    #[patch("/{id}")]
    #[api_response(409, description = "A category of this kind already has this name")]
    async fn update(
        &self,
        Path((group_id, id)): Path<(i32, i32)>,
        Valid(Json(input)): Valid<Json<UpdateCategory>>,
    ) -> Result<Json<Category>, HttpError> {
        Ok(Json(self.categories.update(group_id, id, input).await?))
    }

    /// Deletes a category.
    ///
    /// Only an unused category can go: move or delete its transactions first. Any member may
    /// manage the group's categories.
    #[delete("/{id}")]
    #[api_response(204, description = "Deleted")]
    #[api_response(409, description = "Transactions are still filed under the category")]
    async fn remove(
        &self,
        Path((group_id, id)): Path<(i32, i32)>,
    ) -> Result<StatusCode, HttpError> {
        self.categories.delete(group_id, id).await?;
        Ok(StatusCode::NO_CONTENT)
    }
}
