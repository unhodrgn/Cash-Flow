use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use time::{Date, Month};
use utoipa::ToSchema;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        accounts::{AccountView, NewAccount},
        entries::NewEntry,
    },
    domain::{Account, Kind, MAX_AMOUNT_MINOR, Money, categories, events},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, auth::check_name},
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAccount {
    name: String,
    kind: String,
    currency: String,
    /// Defaults to true for bank, cash and wallet.
    is_cash: Option<bool>,
    opened_on: Date,
    /// The shown amount: for a card or loan, what is owed.
    opening_balance: Money,
}

/// Why nothing can be dated `date`, if so.
pub(crate) fn date_problem(date: Date, today: Date) -> Option<&'static str> {
    let earliest = Date::from_calendar_date(1900, Month::January, 1).expect("a valid date");
    if date < earliest {
        Some("invalid")
    } else {
        (date > today).then_some("in_future")
    }
}

#[utoipa::path(
    post,
    operation_id = "create_account",
    path = "/api/v1/accounts",
    request_body = CreateAccount,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 201, description = "The new account", body = AccountView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 409, description = "name_in_use", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<CreateAccount>,
) -> Result<(StatusCode, Json<AccountView>), ApiError> {
    let name = req.name.trim();
    let kind = Kind::parse(&req.kind).filter(|k| k.is_own());
    let cash_kind = matches!(kind, Some(Kind::Bank | Kind::Cash | Kind::Wallet));
    let balance = req.opening_balance;

    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let mut fields = BTreeMap::new();
    check_name(&mut fields, "name", name);
    if kind.is_none() {
        fields.insert("kind", "invalid");
    }
    if req.currency.contains('\0') || !db::users::currency_exists(&mut tx, &req.currency).await? {
        fields.insert("currency", "invalid");
    }
    if req.is_cash == Some(true) && !cash_kind {
        fields.insert("is_cash", "invalid");
    }
    let today = db::users::today(&mut tx, user.id).await?;
    if let Some(reason) = date_problem(req.opened_on, today) {
        fields.insert("opened_on", reason);
    }
    // The domain checks both again, but it never sees a zero balance.
    if balance.currency != req.currency {
        fields.insert("opening_balance", "currency_mismatch");
    } else if balance.amount_minor.unsigned_abs() > MAX_AMOUNT_MINOR.unsigned_abs() {
        fields.insert("opening_balance", "too_large");
    }
    let Some(kind) = kind.filter(|_| fields.is_empty()) else {
        return Err(ApiError::validation(fields));
    };

    let new = NewAccount {
        name,
        kind,
        currency: &req.currency,
        is_cash: req.is_cash.unwrap_or(cash_kind),
        opened_on: req.opened_on,
    };
    let id = db::accounts::insert(&mut tx, user.id, &new)
        .await
        .map_err(|e| match e.as_database_error() {
            Some(d) if d.constraint() == Some("accounts_name_key") => {
                ApiError::conflict("name_in_use")
            }
            _ => e.into(),
        })?;
    if balance.amount_minor != 0 {
        let account = Account {
            id,
            kind,
            currency: req.currency.clone(),
        };
        let equity =
            db::accounts::equity(&mut tx, user.id, categories::OPENING_BALANCE, &req.currency)
                .await?;
        let entry = events::opening_balance(&account, &equity, &balance)?;
        let new = NewEntry {
            occurred_on: req.opened_on,
            description: "",
            to_confirm: false,
            refund_of: None,
            idempotency: None,
        };
        db::entries::insert(&mut tx, user.id, &new, &entry).await?;
    }
    tx.commit().await?;
    let is_cash = new.is_cash;
    Ok((
        StatusCode::CREATED,
        Json(AccountView {
            id,
            name: name.into(),
            kind: kind.as_str().into(),
            currency: req.currency,
            is_cash,
            opened_on: req.opened_on,
            balance,
        }),
    ))
}

#[utoipa::path(
    get,
    operation_id = "list_accounts",
    path = "/api/v1/accounts",
    responses(
        (status = 200, description = "Own accounts that are not archived, oldest first", body = Vec<AccountView>),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<AccountView>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::accounts::list(&mut tx).await?))
}
