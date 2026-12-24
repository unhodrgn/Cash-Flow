use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        budgets::{BudgetItem, BudgetsReport},
    },
    domain::{Kind, MAX_AMOUNT_MINOR, budgets::parse_month, categories::is_system},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiQuery},
};

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct BudgetMonthQuery {
    /// `YYYY-MM`.
    month: String,
}

#[utoipa::path(
    get,
    operation_id = "get_budgets",
    path = "/api/v1/budgets",
    params(BudgetMonthQuery),
    responses(
        (status = 200, description = "Monthly budget-vs-actual grouped by currency", body = BudgetsReport),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn get(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(query): ApiQuery<BudgetMonthQuery>,
) -> Result<Json<BudgetsReport>, ApiError> {
    let month_start =
        parse_month(&query.month).ok_or_else(|| ApiError::bad_request("invalid_query"))?;
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(
        db::budgets::report(&mut tx, user.id, month_start).await?,
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpsertBudget {
    category_key: String,
    currency: String,
    /// `YYYY-MM`.
    month: String,
    amount_minor: i64,
}

#[utoipa::path(
    put,
    operation_id = "upsert_budget",
    path = "/api/v1/budgets",
    request_body = UpsertBudget,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The evaluated budget item for the target month", body = BudgetItem),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn upsert(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<UpsertBudget>,
) -> Result<Json<BudgetItem>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;

    let mut fields = BTreeMap::new();
    let month_start = parse_month(&req.month);
    if month_start.is_none() {
        fields.insert("month", "invalid");
    }
    if req.currency.contains('\0') || !db::users::currency_exists(&mut tx, &req.currency).await? {
        fields.insert("currency", "invalid");
    }
    if req.amount_minor <= 0 {
        fields.insert("amount_minor", "not_positive");
    } else if req.amount_minor > MAX_AMOUNT_MINOR {
        fields.insert("amount_minor", "too_large");
    }
    if req.category_key.contains('\0') || is_system(&req.category_key) {
        fields.insert("category_key", "invalid");
    } else {
        match db::categories::find(&mut tx, Kind::Expense, &req.category_key).await? {
            Some(cat) if cat.parent_key.is_none() => {
                if cat.archived {
                    fields.insert("category_key", "archived");
                }
            }
            _ => {
                fields.insert("category_key", "invalid");
            }
        }
    }
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }

    let month_start = month_start.expect("validated");
    db::budgets::upsert(
        &mut tx,
        user.id,
        &req.category_key,
        &req.currency,
        month_start,
        req.amount_minor,
    )
    .await?;
    db::notifications::sync_budgets_for_month(&mut tx, user.id, month_start).await?;
    let report = db::budgets::report(&mut tx, user.id, month_start).await?;
    tx.commit().await?;

    let item = report
        .currencies
        .into_iter()
        .find(|c| c.currency == req.currency)
        .and_then(|c| {
            c.items
                .into_iter()
                .find(|i| i.category_key == req.category_key)
        })
        .ok_or_else(ApiError::internal)?;
    Ok(Json(item))
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct DeleteBudgetQuery {
    category_key: String,
    currency: String,
    /// `YYYY-MM`.
    month: String,
}

#[utoipa::path(
    delete,
    operation_id = "delete_budget",
    path = "/api/v1/budgets",
    params(DeleteBudgetQuery),
    responses(
        (status = 204, description = "Budget cleared from this month forward"),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 403, description = "csrf_header_missing", body = ErrorBody),
        InternalError,
    )
)]
pub async fn delete(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(query): ApiQuery<DeleteBudgetQuery>,
) -> Result<StatusCode, ApiError> {
    let month_start =
        parse_month(&query.month).ok_or_else(|| ApiError::bad_request("invalid_query"))?;
    if query.category_key.is_empty()
        || query.category_key.contains('\0')
        || query.currency.is_empty()
        || query.currency.contains('\0')
    {
        return Err(ApiError::bad_request("invalid_query"));
    }

    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    db::budgets::clear(
        &mut tx,
        user.id,
        &query.category_key,
        &query.currency,
        month_start,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
