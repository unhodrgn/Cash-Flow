use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, counterparties::Counterparty},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, auth::check_name, name_in_use},
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCounterparty {
    name: String,
}

#[utoipa::path(
    post,
    operation_id = "create_counterparty",
    path = "/api/v1/counterparties",
    request_body = CreateCounterparty,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 201, description = "The new person", body = Counterparty),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 409, description = "name_in_use", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<CreateCounterparty>,
) -> Result<(StatusCode, Json<Counterparty>), ApiError> {
    let name = req.name.trim();
    let mut fields = BTreeMap::new();
    check_name(&mut fields, "name", name);
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let id = db::counterparties::insert(&mut tx, user.id, name)
        .await
        .map_err(name_in_use)?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(Counterparty {
            id,
            name: name.into(),
            archived: false,
            linked_display_name: None,
            balances: Vec::new(),
        }),
    ))
}

#[utoipa::path(
    get,
    operation_id = "list_counterparties",
    path = "/api/v1/counterparties",
    responses(
        (status = 200, description = "The user's people, also archived ones, by name", body = Vec<Counterparty>),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<Counterparty>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::counterparties::list(&mut tx).await?))
}

/// A missing field and `null` both leave the value unchanged.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateCounterparty {
    name: Option<String>,
    archived: Option<bool>,
}

#[utoipa::path(
    patch,
    operation_id = "update_counterparty",
    path = "/api/v1/counterparties/{id}",
    params(("id" = Uuid, Path)),
    request_body = UpdateCounterparty,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The person as they are now", body = Counterparty),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "name_in_use, balance_not_zero", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<UpdateCounterparty>,
) -> Result<Json<Counterparty>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    // Before reading, so no entry changes the balance under the check.
    db::users::lock(&mut tx, user.id).await?;
    let before = db::counterparties::archived(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let name = req.name.as_deref().map(str::trim);
    if let Some(name) = name {
        let mut fields = BTreeMap::new();
        check_name(&mut fields, "name", name);
        if !fields.is_empty() {
            return Err(ApiError::validation(fields));
        }
    }
    let archived = req.archived.unwrap_or(before);
    if archived && db::counterparties::has_open_debt(&mut tx, id).await? {
        return Err(ApiError::conflict("balance_not_zero"));
    }
    db::counterparties::update(&mut tx, id, name, archived)
        .await
        .map_err(name_in_use)?;
    if archived {
        db::splits::delete_link_for_counterparty(&mut tx, user.id, id).await?;
    }
    let person = db::counterparties::get(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(person))
}
