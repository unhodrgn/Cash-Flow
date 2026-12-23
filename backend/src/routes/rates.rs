use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use time::Date;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        fx::{OwnRate, RateView},
    },
    domain::{
        Money,
        fx::{CURRENCIES, convert as convert_money, parse_rate},
    },
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, ApiQuery, accounts::date_problem},
};

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct RateDate {
    /// The rates are those that hold on this day.
    on: Date,
}

#[utoipa::path(
    get,
    operation_id = "rates",
    path = "/api/v1/rates",
    params(RateDate),
    responses(
        (status = 200, description = "Between the base currency and each other currency that has a rate", body = Vec<RateView>),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(date): ApiQuery<RateDate>,
) -> Result<Json<Vec<RateView>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let base = db::users::me(&mut tx, user.id).await?.base_currency;
    let mut rates = Vec::new();
    for (code, _) in CURRENCIES {
        if code != base
            && let Some(rate) = db::fx::rate_on(&mut tx, code, &base, date.on).await?
        {
            rates.push(rate.shown());
        }
    }
    Ok(Json(rates))
}

#[utoipa::path(
    get,
    operation_id = "own_rates",
    path = "/api/v1/rates/own",
    responses(
        (status = 200, description = "The user's own rates, newest first", body = Vec<OwnRate>),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list_own(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<OwnRate>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::fx::list_own(&mut tx).await?))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveOwnRate {
    date: Date,
    from: String,
    to: String,
    /// 1 `from` = `rate` `to`, as a plain decimal string.
    #[schema(example = "190.5")]
    rate: String,
}

#[utoipa::path(
    put,
    operation_id = "save_own_rate",
    path = "/api/v1/rates/own",
    request_body = SaveOwnRate,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The saved rate", body = OwnRate),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn save_own(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<SaveOwnRate>,
) -> Result<Json<OwnRate>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let mut fields = BTreeMap::new();
    let today = db::users::today(&mut tx, user.id).await?;
    if let Some(reason) = date_problem(req.date, today) {
        fields.insert("date", reason);
    }
    if req.from.contains('\0') || !db::users::currency_exists(&mut tx, &req.from).await? {
        fields.insert("from", "invalid");
    }
    if req.to.contains('\0') || !db::users::currency_exists(&mut tx, &req.to).await? {
        fields.insert("to", "invalid");
    }
    if !fields.contains_key("from") && !fields.contains_key("to") && req.from == req.to {
        fields.insert("to", "same_currency");
    }
    let rate = match parse_rate(&req.rate) {
        Ok(rate) => Some(rate),
        Err(reason) => {
            fields.insert("rate", reason);
            None
        }
    };
    let Some(rate) = rate.filter(|_| fields.is_empty()) else {
        return Err(ApiError::validation(fields));
    };
    let saved = db::fx::save_own(&mut tx, user.id, req.date, &req.from, &req.to, rate).await?;
    tx.commit().await?;
    Ok(Json(saved))
}

#[utoipa::path(
    delete,
    operation_id = "delete_own_rate",
    path = "/api/v1/rates/own/{id}",
    params(("id" = Uuid, Path)),
    responses(
        InternalError,
        (status = 204, description = "Deleted"),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
    )
)]
pub async fn delete_own(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    if !db::fx::delete_own(&mut tx, id).await? {
        return Err(ApiError::not_found());
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ConvertQuery {
    amount_minor: i64,
    from: String,
    to: String,
    on: Date,
}

#[derive(Serialize, ToSchema)]
pub struct ConvertResponse {
    pub amount: Option<Money>,
    pub rate: Option<RateView>,
}

#[utoipa::path(
    get,
    operation_id = "convert",
    path = "/api/v1/rates/convert",
    params(ConvertQuery),
    responses(
        (status = 200, description = "Converted amount and the rate used, both null without a rate", body = ConvertResponse),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn convert(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(q): ApiQuery<ConvertQuery>,
) -> Result<Json<ConvertResponse>, ApiError> {
    if q.amount_minor <= 0 || q.from == q.to || q.from.contains('\0') || q.to.contains('\0') {
        return Err(ApiError::bad_request("invalid_query"));
    }
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    if !db::users::currency_exists(&mut tx, &q.from).await?
        || !db::users::currency_exists(&mut tx, &q.to).await?
    {
        return Err(ApiError::bad_request("invalid_query"));
    }
    let empty = ConvertResponse {
        amount: None,
        rate: None,
    };
    let Some(rate) = db::fx::rate_on(&mut tx, &q.from, &q.to, q.on).await? else {
        return Ok(Json(empty));
    };
    let money = Money {
        amount_minor: q.amount_minor,
        currency: q.from,
    };
    let Some(amount) = convert_money(&money, &q.to, rate.rate) else {
        return Ok(Json(empty));
    };
    Ok(Json(ConvertResponse {
        amount: Some(amount),
        rate: Some(rate.shown()),
    }))
}
