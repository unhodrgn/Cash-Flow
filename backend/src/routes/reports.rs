use axum::{Json, extract::State};
use serde::Deserialize;
use time::Date;
use utoipa::IntoParams;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        reports::{BalanceSheet, CashFlow, Consumption},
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
        (status = 200, description = "Per currency with managed cash, the base currency first", body = Vec<CashFlow>),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn cash_flow(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(period): ApiQuery<Period>,
) -> Result<Json<Vec<CashFlow>>, ApiError> {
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
        (status = 200, description = "Per currency spent in, the base currency first", body = Vec<Consumption>),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn consumption(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(period): ApiQuery<Period>,
) -> Result<Json<Vec<Consumption>>, ApiError> {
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
        (status = 200, description = "Per currency with a balance, the base currency first", body = Vec<BalanceSheet>),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn balance_sheet(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(date): ApiQuery<BalanceDate>,
) -> Result<Json<Vec<BalanceSheet>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(
        db::reports::balance_sheet(&mut tx, user.id, date.on).await?,
    ))
}
