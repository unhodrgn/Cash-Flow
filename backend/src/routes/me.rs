use std::collections::BTreeMap;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    ApiError, AppState,
    auth::{
        password,
        session::{self, CurrentUser},
    },
    db::{self, users::Me},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{
        ApiJson,
        auth::{Peer, blocking, check_delete_rate_limit, validate_profile},
    },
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
    daily_reminder_enabled: Option<bool>,
    daily_reminder_hour: Option<i16>,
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
    if let Some(hour) = req.daily_reminder_hour
        && !(0..=23).contains(&hour)
    {
        fields.insert("daily_reminder_hour", "invalid");
    }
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
        req.daily_reminder_enabled,
        req.daily_reminder_hour,
    )
    .await?;
    let me = db::users::me(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(Json(me))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteMe {
    password: Option<String>,
    confirm: Option<String>,
}

#[utoipa::path(
    delete,
    path = "/api/v1/me",
    request_body = DeleteMe,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 204, description = "Account and all data permanently deleted; cookie cleared"),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 403, description = "csrf_header_missing or wrong_password", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
        (status = 429, description = "rate_limited", body = ErrorBody),
    )
)]
pub async fn delete_me(
    State(state): State<AppState>,
    user: CurrentUser,
    peer: Peer,
    headers: HeaderMap,
    ApiJson(req): ApiJson<DeleteMe>,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1]), ApiError> {
    let user_key = check_delete_rate_limit(&state, &headers, peer, user.id)?;

    // Short transaction ended before argon2 so no DB connection is held during hashing.
    let mut tx = db::app_tx(&state.pool).await?;
    let stored = db::users::password_hash(&mut tx, user.id).await?;
    tx.commit().await?;

    let Some(stored_hash) = stored else {
        return Err(ApiError::unauthenticated());
    };

    match stored_hash {
        Some(hash) => {
            let Some(pw) = req.password.filter(|p| !p.is_empty()) else {
                return Err(ApiError::validation([("password", "required")].into()));
            };
            let ok = blocking(&state, move || password::verify(&pw, &hash)).await?;
            if !ok {
                return Err(ApiError::forbidden("wrong_password"));
            }
        }
        None => match req.confirm.as_deref().map(str::trim) {
            None | Some("") => {
                return Err(ApiError::validation([("confirm", "required")].into()));
            }
            Some("DELETE") => {}
            Some(_) => {
                return Err(ApiError::validation([("confirm", "invalid")].into()));
            }
        },
    }

    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::delete_account(&mut tx, user.id).await?;
    tx.commit().await?;
    state.rate_limiter.reset(&user_key);

    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session::clear_cookie())],
    ))
}
