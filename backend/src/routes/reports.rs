use axum::{Json, extract::State};
use serde::Deserialize;
use time::Date;
use utoipa::IntoParams;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        forecast::ForecastReport,
        reports::{BalanceSheetReport, CashFlowReport, ConsumptionReport},
    },
    error::{ErrorBody, InternalError},
    routes::ApiQuery,
};

/// Both days are part of the period.
#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct Period {
    from: Date,
    to: Date,
}

impl Period {
    fn checked(self) -> Result<(Date, Date), ApiError> {
        if self.from > self.to {
            return Err(ApiError::bad_request("invalid_query"));
        }
        Ok((self.from, self.to))
    }
}

#[utoipa::path(
    get,
    operation_id = "cash_flow",
    path = "/api/v1/reports/cash-flow",
    params(Period),
    responses(
        (status = 200, description = "Per currency with managed cash, the base currency first, plus a converted summary", body = CashFlowReport),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn cash_flow(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(period): ApiQuery<Period>,
) -> Result<Json<CashFlowReport>, ApiError> {
    let (from, to) = period.checked()?;
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(
        db::reports::cash_flow(&mut tx, user.id, from, to).await?,
    ))
}

#[utoipa::path(
    get,
    operation_id = "consumption",
    path = "/api/v1/reports/consumption",
    params(Period),
    responses(
        (status = 200, description = "Per currency spent in, the base currency first, plus a converted total", body = ConsumptionReport),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn consumption(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(period): ApiQuery<Period>,
) -> Result<Json<ConsumptionReport>, ApiError> {
    let (from, to) = period.checked()?;
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(
        db::reports::consumption(&mut tx, user.id, from, to).await?,
    ))
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct BalanceDate {
    /// The balances are those at the end of this day.
    on: Date,
}

#[utoipa::path(
    get,
    operation_id = "balance_sheet",
    path = "/api/v1/reports/balance-sheet",
    params(BalanceDate),
    responses(
        (status = 200, description = "Per currency with a balance, the base currency first, plus a converted summary", body = BalanceSheetReport),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn balance_sheet(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(date): ApiQuery<BalanceDate>,
) -> Result<Json<BalanceSheetReport>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(
        db::reports::balance_sheet(&mut tx, user.id, date.on).await?,
    ))
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ForecastQuery {
    /// Forecast horizon in days (1..=365, default 30).
    days: Option<u16>,
}

#[utoipa::path(
    get,
    operation_id = "forecast",
    path = "/api/v1/reports/forecast",
    params(ForecastQuery),
    responses(
        (status = 200, description = "Forward-looking cash forecast per currency plus optional converted summary", body = ForecastReport),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn forecast(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(query): ApiQuery<ForecastQuery>,
) -> Result<Json<ForecastReport>, ApiError> {
    let days = query.days.unwrap_or(30);
    if !(1..=365).contains(&days) {
        return Err(ApiError::bad_request("invalid_query"));
    }
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::forecast::forecast(&mut tx, user.id, days).await?))
}
