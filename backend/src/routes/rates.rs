use axum::{Json, extract::State};
use serde::Deserialize;
use time::Date;
use utoipa::IntoParams;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, fx::RateView},
    domain::fx::CURRENCIES,
    error::{ErrorBody, InternalError},
    routes::ApiQuery,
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
