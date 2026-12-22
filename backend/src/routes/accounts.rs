use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use sqlx::PgConnection;
use time::{Date, Month};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        accounts::{AccountView, NewAccount},
        entries::NewEntry,
    },
    domain::{Kind, MAX_AMOUNT_MINOR, Money, categories, events},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, auth::check_name, entries, name_in_use},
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

/// Why `balance` cannot be an opening balance, if so. The domain checks both again, but it never
/// sees a zero balance.
fn balance_problem(balance: &Money, currency: &str) -> Option<&'static str> {
    if balance.currency != currency {
        Some("currency_mismatch")
    } else {
        (balance.amount_minor.unsigned_abs() > MAX_AMOUNT_MINOR.unsigned_abs())
            .then_some("too_large")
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
    db::users::lock(&mut tx, user.id).await?;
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
    if let Some(reason) = balance_problem(&balance, &req.currency) {
        fields.insert("opening_balance", reason);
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
        .map_err(name_in_use)?;
    set_opening(&mut tx, user.id, id, &balance).await?;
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
            archived: false,
            balance: balance.clone(),
            opening_balance: balance,
        }),
    ))
}

#[utoipa::path(
    get,
    operation_id = "list_accounts",
    path = "/api/v1/accounts",
    responses(
        (status = 200, description = "Own accounts, also archived ones, oldest first", body = Vec<AccountView>),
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

/// A missing field and `null` both leave the value unchanged.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateAccount {
    name: Option<String>,
    archived: Option<bool>,
    /// The shown amount: for a card or loan, what is owed. Its date stays `opened_on`.
    opening_balance: Option<Money>,
}

#[utoipa::path(
    patch,
    operation_id = "update_account",
    path = "/api/v1/accounts/{id}",
    params(("id" = Uuid, Path)),
    request_body = UpdateAccount,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The account as it is now", body = AccountView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "name_in_use, archived, balance_not_zero", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<UpdateAccount>,
) -> Result<Json<AccountView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    // Before reading, so no entry changes the balance under the check.
    db::users::lock(&mut tx, user.id).await?;
    let before = view(&mut tx, id).await?;
    let name = req.name.as_deref().map(str::trim);
    let mut fields = BTreeMap::new();
    if let Some(name) = name {
        check_name(&mut fields, "name", name);
    }
    if let Some(balance) = &req.opening_balance
        && let Some(reason) = balance_problem(balance, &before.currency)
    {
        fields.insert("opening_balance", reason);
    }
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }

    // Un-archived first and archived last, so the balance only changes while the account is open.
    let stays_archived = before.archived && req.archived != Some(false);
    db::accounts::update(&mut tx, id, name, stays_archived)
        .await
        .map_err(name_in_use)?;
    if let Some(balance) = &req.opening_balance {
        if stays_archived {
            return Err(ApiError::conflict("archived"));
        }
        if *balance != before.opening_balance {
            set_opening(&mut tx, user.id, id, balance).await?;
        }
    }
    let mut after = view(&mut tx, id).await?;
    if req.archived == Some(true) && !stays_archived {
        if after.balance.amount_minor != 0 {
            return Err(ApiError::conflict("balance_not_zero"));
        }
        db::accounts::update(&mut tx, id, None, true).await?;
        after.archived = true;
    }
    tx.commit().await?;
    Ok(Json(after))
}

/// The account; `404 not_found` if the user has none with this id.
async fn view(tx: &mut PgConnection, id: Uuid) -> Result<AccountView, ApiError> {
    db::accounts::get(tx, id)
        .await?
        .ok_or_else(ApiError::not_found)
}

/// Writes, rebuilds or voids the account's opening entry, which is dated `opened_on`.
async fn set_opening(
    tx: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    balance: &Money,
) -> Result<(), ApiError> {
    let own = db::accounts::own(tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let entry = if balance.amount_minor == 0 {
        None
    } else {
        let (key, currency) = (categories::OPENING_BALANCE, &own.account.currency);
        let equity = db::accounts::equity(tx, user_id, key, currency).await?;
        Some(events::opening_balance(&own.account, &equity, balance)?)
    };
    let new = NewEntry {
        occurred_on: own.opened_on,
        description: "",
        to_confirm: false,
        refund_of: None,
        idempotency: None,
    };
    let Some(old) = db::entries::account_opening(tx, id).await? else {
        if let Some(entry) = &entry {
            db::entries::insert(tx, user_id, &new, entry).await?;
        }
        return Ok(());
    };
    let action = match &entry {
        Some(entry) => {
            db::entries::replace(tx, user_id, old.id, &new, entry).await?;
            "edit"
        }
        None => {
            db::entries::void(tx, old.id).await?;
            "void"
        }
    };
    let after = entries::view(tx, old.id).await?;
    db::audit::insert(tx, user_id, old.id, action, &old, &after).await?;
    Ok(())
}
