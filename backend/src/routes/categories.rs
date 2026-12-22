use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    auth::session::CurrentUser,
    domain::categories::DEFAULT_CATEGORIES,
    error::{ErrorBody, InternalError},
};

#[derive(Serialize, ToSchema)]
pub struct Category {
    key: &'static str,
    kind: &'static str,
    parent_key: Option<&'static str>,
}

#[utoipa::path(
    get,
    operation_id = "list_categories",
    path = "/api/v1/categories",
    responses(
        (status = 200, description = "The default categories", body = Vec<Category>),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(_user: CurrentUser) -> Json<Vec<Category>> {
    Json(
        DEFAULT_CATEGORIES
            .iter()
            .map(|c| Category {
                key: c.key,
                kind: c.kind.as_str(),
                parent_key: c.parent,
            })
            .collect(),
    )
}
