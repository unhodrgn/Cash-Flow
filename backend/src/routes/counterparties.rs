use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, counterparties::Counterparty},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, auth::check_name},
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
    let id = db::counterparties::insert(&mut tx, user.id, name).await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(Counterparty {
            id,
            name: name.into(),
        }),
    ))
}

#[utoipa::path(
    get,
    operation_id = "list_counterparties",
    path = "/api/v1/counterparties",
    responses(
        (status = 200, description = "The user's people, by name", body = Vec<Counterparty>),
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
