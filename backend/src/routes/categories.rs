use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, categories::Category},
    domain::{Kind, categories::is_system},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, auth::check_name, name_in_use},
};

#[utoipa::path(
    get,
    operation_id = "list_categories",
    path = "/api/v1/categories",
    responses(
        (status = 200, description = "The default categories, then the user's own, oldest first; also archived ones", body = Vec<Category>),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<Category>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::categories::list(&mut tx).await?))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCategory {
    /// `income` or `expense`.
    kind: String,
    name: String,
    /// An open top-level expense category, not `uncategorised` or `fees_interest`; only for an
    /// expense category.
    parent_key: Option<String>,
}

#[utoipa::path(
    post,
    operation_id = "create_category",
    path = "/api/v1/categories",
    request_body = CreateCategory,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 201, description = "The new category", body = Category),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 409, description = "name_in_use", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<CreateCategory>,
) -> Result<(StatusCode, Json<Category>), ApiError> {
    let name = req.name.trim();
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    // Before reading, so the parent is not archived under the check.
    db::users::lock(&mut tx, user.id).await?;
    let mut fields = BTreeMap::new();
    check_name(&mut fields, "name", name);
    if !matches!(req.kind.as_str(), "income" | "expense") {
        fields.insert("kind", "invalid");
    }
    if let Some(key) = &req.parent_key {
        let parent = db::categories::find(&mut tx, Kind::Expense, key).await?;
        let allowed = parent.is_some_and(|p| !p.archived && p.parent_key.is_none());
        if !allowed || is_system(key) || req.kind == "income" {
            fields.insert("parent_key", "invalid");
        }
    }
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }
    let category = Category {
        key: format!("c_{}", Uuid::new_v4()),
        kind: req.kind,
        parent_key: req.parent_key,
        name: Some(name.into()),
        archived: false,
    };
    db::categories::save(&mut tx, user.id, &category)
        .await
        .map_err(name_in_use)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(category)))
}

/// A missing field and `null` both leave the value unchanged.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateCategory {
    name: Option<String>,
    archived: Option<bool>,
}

#[utoipa::path(
    patch,
    operation_id = "update_category",
    path = "/api/v1/categories/{key}",
    params(("key" = String, Path)),
    request_body = UpdateCategory,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The category as it is now", body = Category),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "system_category, has_children, parent_archived, name_in_use", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(key): ApiPath<String>,
    ApiJson(req): ApiJson<UpdateCategory>,
) -> Result<Json<Category>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    // Before reading, so parent and children do not change under the checks.
    db::users::lock(&mut tx, user.id).await?;
    let mut all = db::categories::list(&mut tx).await?;
    let at = all
        .iter()
        .position(|c| c.key == key)
        .ok_or_else(ApiError::not_found)?;
    let mut category = all.swap_remove(at);
    if is_system(&key) {
        return Err(ApiError::conflict("system_category"));
    }
    if let Some(name) = req.name.as_deref().map(str::trim) {
        let mut fields = BTreeMap::new();
        check_name(&mut fields, "name", name);
        if !fields.is_empty() {
            return Err(ApiError::validation(fields));
        }
        category.name = Some(name.into());
    }
    category.archived = req.archived.unwrap_or(category.archived);
    // An archived parent has no open children.
    let mut others = all.iter();
    if category.archived {
        if others.any(|c| c.parent_key.as_ref() == Some(&key) && !c.archived) {
            return Err(ApiError::conflict("has_children"));
        }
    } else if others.any(|c| category.parent_key.as_ref() == Some(&c.key) && c.archived) {
        return Err(ApiError::conflict("parent_archived"));
    }
    db::categories::save(&mut tx, user.id, &category)
        .await
        .map_err(name_in_use)?;
    tx.commit().await?;
    Ok(Json(category))
}
