use std::collections::BTreeMap;

use axum::{Json, extract::State};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, users::Me},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, auth::validate_profile},
};

#[utoipa::path(
    get,
    path = "/api/v1/me",
    responses(
        (status = 200, description = "The signed-in user", body = Me),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn get_me(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Me>, ApiError> {
    let mut tx = db::app_tx(&state.pool).await?;
    Ok(Json(db::users::me(&mut tx, user.id).await?))
}

/// A missing field and `null` both leave the value unchanged.
#[derive(Deserialize, ToSchema)]
pub struct UpdateMe {
    display_name: Option<String>,
    locale: Option<String>,
    base_currency: Option<String>,
    timezone: Option<String>,
}

#[utoipa::path(
    patch,
    path = "/api/v1/me",
    request_body = UpdateMe,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The updated user", body = Me),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn patch_me(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<UpdateMe>,
) -> Result<Json<Me>, ApiError> {
    let display_name = req.display_name.as_deref().map(str::trim);
    let mut tx = db::app_tx(&state.pool).await?;
    let mut fields = BTreeMap::new();
    validate_profile(
        &mut tx,
        &mut fields,
        display_name,
        req.locale.as_deref(),
        req.base_currency.as_deref(),
        req.timezone.as_deref(),
    )
    .await?;
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }
    db::users::update_profile(
        &mut tx,
        user.id,
        display_name,
        req.locale.as_deref(),
        req.base_currency.as_deref(),
        req.timezone.as_deref(),
    )
    .await?;
    let me = db::users::me(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(Json(me))
}
