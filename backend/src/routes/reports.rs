use axum::{Json, extract::State};
use serde::Deserialize;
use time::Date;
use utoipa::IntoParams;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, reports::CashFlow},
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
