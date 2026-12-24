use std::collections::BTreeMap;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        bills::{BillPayResult, BillView, BillWrite, StoredBill},
        entries::NewEntry,
    },
    domain::{
        Kind, MAX_AMOUNT_MINOR, Money,
        bills::{BillFrequency, advance_due_date, validate_bill_date},
        input::EventInput,
    },
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, auth::check_name, entries},
};

fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
}

#[utoipa::path(
    get,
    operation_id = "list_bills",
    path = "/api/v1/bills",
    responses(
        (status = 200, description = "Recurring bills ordered by active status and next due date", body = Vec<BillView>),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<BillView>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let today = db::users::today(&mut tx, user.id).await?;
    Ok(Json(db::bills::list(&mut tx, today).await?))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBill {
    name: String,
    category_key: String,
    account_id: Option<Uuid>,
    amount_minor: i64,
    currency: String,
    frequency: BillFrequency,
    due_day: Option<i16>,
    next_due_on: Date,
    remind_days_before: Option<i16>,
    note: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateBill {
    name: String,
    category_key: String,
    account_id: Option<Uuid>,
    amount_minor: i64,
    currency: String,
    frequency: BillFrequency,
    due_day: Option<i16>,
    next_due_on: Date,
    remind_days_before: Option<i16>,
    active: bool,
    note: Option<String>,
}

struct BillDraft<'a> {
    name: &'a str,
    category_key: &'a str,
    account_id: Option<Uuid>,
    amount_minor: i64,
    currency: &'a str,
    frequency: BillFrequency,
    due_day: i16,
    next_due_on: Date,
    remind_days_before: i16,
    active: bool,
    note: Option<&'a str>,
}

async fn validate_bill(
    tx: &mut PgConnection,
    draft: &BillDraft<'_>,
    existing: Option<&StoredBill>,
) -> Result<(), ApiError> {
    let mut fields = BTreeMap::new();
    check_name(&mut fields, "name", draft.name);

    if draft.amount_minor <= 0 {
        fields.insert("amount_minor", "not_positive");
    } else if draft.amount_minor > MAX_AMOUNT_MINOR {
        fields.insert("amount_minor", "too_large");
    }

    let currency_ok =
        !draft.currency.contains('\0') && db::users::currency_exists(tx, draft.currency).await?;
    if !currency_ok {
        fields.insert("currency", "invalid");
    }

    if draft.category_key.contains('\0') || draft.category_key == "uncategorised" {
        fields.insert("category_key", "invalid");
    } else {
        match db::categories::find(tx, Kind::Expense, draft.category_key).await? {
            Some(cat) => {
                let keep_archived = existing.is_some_and(|e| e.category_key == draft.category_key);
                if cat.archived && !keep_archived {
                    fields.insert("category_key", "archived");
                }
            }
            None => {
                fields.insert("category_key", "invalid");
            }
        }
    }

    if let Some(account_id) = draft.account_id {
        match db::accounts::own(tx, account_id).await? {
            None => {
                fields.insert("account_id", "not_found");
            }
            Some(own) => {
                let payable = matches!(
                    own.account.kind,
                    Kind::Bank | Kind::Cash | Kind::Wallet | Kind::CreditCard
                );
                let keep_archived = !draft.active
                    || existing.is_some_and(|e| e.active && e.account_id == draft.account_id);
                if !payable {
                    fields.insert("account_id", "wrong_kind");
                } else if currency_ok && own.account.currency != draft.currency {
                    fields.insert("account_id", "currency_mismatch");
                } else if own.archived && !keep_archived {
                    fields.insert("account_id", "archived");
                }
            }
        }
    }

    if !validate_bill_date(draft.next_due_on) {
        fields.insert("next_due_on", "invalid");
    }
    if !(1..=31).contains(&draft.due_day) {
        fields.insert("due_day", "invalid");
    }
    if !(0..=30).contains(&draft.remind_days_before) {
        fields.insert("remind_days_before", "invalid");
    }
    if let Some(note) = draft.note {
        if note.contains('\0') {
            fields.insert("note", "invalid");
        } else if note.chars().count() > 200 {
            fields.insert("note", "too_long");
        }
    }

    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }
    Ok(())
}

fn clean_note(note: Option<&str>) -> Option<&str> {
    note.map(str::trim).filter(|s| !s.is_empty())
}

#[utoipa::path(
    post,
    operation_id = "create_bill",
    path = "/api/v1/bills",
    request_body = CreateBill,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 201, description = "The new recurring bill", body = BillView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<CreateBill>,
) -> Result<(StatusCode, Json<BillView>), ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;

    let draft = BillDraft {
        name: req.name.trim(),
        category_key: &req.category_key,
        account_id: req.account_id,
        amount_minor: req.amount_minor,
        currency: &req.currency,
        frequency: req.frequency,
        due_day: req
            .due_day
            .unwrap_or_else(|| i16::from(req.next_due_on.day())),
        next_due_on: req.next_due_on,
        remind_days_before: req.remind_days_before.unwrap_or(3),
        active: true,
        note: clean_note(req.note.as_deref()),
    };
    validate_bill(&mut tx, &draft, None).await?;

    let id = db::bills::insert(
        &mut tx,
        user.id,
        &BillWrite {
            name: draft.name,
            category_key: draft.category_key,
            account_id: draft.account_id,
            amount_minor: draft.amount_minor,
            currency: draft.currency,
            frequency: draft.frequency,
            due_day: draft.due_day,
            next_due_on: draft.next_due_on,
            remind_days_before: draft.remind_days_before,
            active: draft.active,
            note: draft.note,
        },
    )
    .await?;
    let today = db::users::today(&mut tx, user.id).await?;
    let bill = db::bills::get(&mut tx, id, today)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(bill)))
}

#[utoipa::path(
    put,
    operation_id = "update_bill",
    path = "/api/v1/bills/{id}",
    params(("id" = Uuid, Path)),
    request_body = UpdateBill,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The updated recurring bill", body = BillView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<UpdateBill>,
) -> Result<Json<BillView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    let existing = db::bills::get_stored(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;

    let due_day = req.due_day.unwrap_or_else(|| {
        if req.next_due_on != existing.next_due_on {
            i16::from(req.next_due_on.day())
        } else {
            existing.due_day
        }
    });
    let draft = BillDraft {
        name: req.name.trim(),
        category_key: &req.category_key,
        account_id: req.account_id,
        amount_minor: req.amount_minor,
        currency: &req.currency,
        frequency: req.frequency,
        due_day,
        next_due_on: req.next_due_on,
        remind_days_before: req
            .remind_days_before
            .unwrap_or(existing.remind_days_before),
        active: req.active,
        note: clean_note(req.note.as_deref()),
    };
    validate_bill(&mut tx, &draft, Some(&existing)).await?;

    db::bills::update(
        &mut tx,
        id,
        &BillWrite {
            name: draft.name,
            category_key: draft.category_key,
            account_id: draft.account_id,
            amount_minor: draft.amount_minor,
            currency: draft.currency,
            frequency: draft.frequency,
            due_day: draft.due_day,
            next_due_on: draft.next_due_on,
            remind_days_before: draft.remind_days_before,
            active: draft.active,
            note: draft.note,
        },
    )
    .await?;
    if !draft.active || draft.next_due_on != existing.next_due_on {
        db::notifications::mark_bill_cycle_read(&mut tx, existing.id, existing.next_due_on).await?;
    }
    let today = db::users::today(&mut tx, user.id).await?;
    let bill = db::bills::get(&mut tx, id, today)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok(Json(bill))
}

#[utoipa::path(
    delete,
    operation_id = "delete_bill",
    path = "/api/v1/bills/{id}",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204, description = "Bill deleted; previously recorded entries are kept"),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 403, description = "csrf_header_missing", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        InternalError,
    )
)]
pub async fn delete(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    if !db::bills::delete(&mut tx, id).await? {
        return Err(ApiError::not_found());
    }
    db::notifications::mark_bill_read(&mut tx, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PayBill {
    occurred_on: Option<Date>,
    amount_minor: Option<i64>,
    account_id: Option<Uuid>,
    description: Option<String>,
}

fn remap_pay_error(mut err: ApiError) -> ApiError {
    if err.status == StatusCode::UNPROCESSABLE_ENTITY && !err.fields.is_empty() {
        err.fields = err
            .fields
            .into_iter()
            .map(|(k, v)| {
                let mapped = match k {
                    "from" => "account_id",
                    "amount" => "amount_minor",
                    other => other,
                };
                (mapped, v)
            })
            .collect();
    }
    err
}

#[utoipa::path(
    post,
    operation_id = "pay_bill",
    path = "/api/v1/bills/{id}/pay",
    params(
        ("id" = Uuid, Path),
        ("Idempotency-Key" = String, Header,
         description = "1–200 visible ASCII characters; replays return the recorded payment")
    ),
    request_body = PayBill,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "Already paid with this idempotency key", body = BillPayResult),
        (status = 201, description = "Bill paid and cycle advanced", body = BillPayResult),
        (status = 400, description = "invalid_body, idempotency_key_required", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "idempotency_key_reused, bill_inactive, bill_cycle_already_handled", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn pay(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
    headers: HeaderMap,
    ApiJson(req): ApiJson<PayBill>,
) -> Result<(StatusCode, Json<BillPayResult>), ApiError> {
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|k| (1..=200).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(|| ApiError::bad_request("idempotency_key_required"))?;
    let hash = Sha256::digest(serde_json::to_vec(&("bill_pay", id, &req)).expect("serializes"));

    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;

    if let Some((entry_id, saved_hash)) = db::entries::by_key(&mut tx, key).await? {
        if saved_hash != hash.as_slice() {
            return Err(ApiError::conflict("idempotency_key_reused"));
        }
        let today = db::users::today(&mut tx, user.id).await?;
        let bill = db::bills::get(&mut tx, id, today)
            .await?
            .ok_or_else(ApiError::not_found)?;
        let entry = entries::view(&mut tx, entry_id).await?;
        return Ok((StatusCode::OK, Json(BillPayResult { bill, entry })));
    }

    let stored = db::bills::get_stored(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !stored.active {
        return Err(ApiError::conflict("bill_inactive"));
    }

    let today = db::users::today(&mut tx, user.id).await?;
    let occurred_on = req.occurred_on.unwrap_or(today);
    let amount_minor = req.amount_minor.unwrap_or(stored.amount_minor);
    let Some(account_id) = req.account_id.or(stored.account_id) else {
        return Err(ApiError::validation([("account_id", "required")].into()));
    };
    let description = req
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&stored.name);

    let event = EventInput::Expense {
        from: Some(account_id),
        paid_by: None,
        forgiven: None,
        category: Some(stored.category_key.clone()),
        amount: Money {
            amount_minor,
            currency: stored.currency.clone(),
        },
    };
    let (new, entry) = entries::checked(&mut tx, user.id, None, occurred_on, description, &event)
        .await
        .map_err(remap_pay_error)?;
    let new = NewEntry {
        idempotency: Some((key, hash.as_slice())),
        ..new
    };
    let entry_id = db::entries::insert(&mut tx, user.id, &new, &entry).await?;
    db::bills::record_occurrence(
        &mut tx,
        user.id,
        stored.id,
        stored.next_due_on,
        "paid",
        Some(entry_id),
    )
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            ApiError::conflict("bill_cycle_already_handled")
        } else {
            e.into()
        }
    })?;
    let next_due = advance_due_date(stored.next_due_on, stored.frequency, stored.due_day);
    db::bills::set_next_due_on(&mut tx, stored.id, next_due).await?;
    db::notifications::mark_bill_cycle_read(&mut tx, stored.id, stored.next_due_on).await?;
    let month =
        Date::from_calendar_date(occurred_on.year(), occurred_on.month(), 1).expect("valid month");
    let _ = db::notifications::sync_budgets_for_month(&mut tx, user.id, month).await?;

    let bill = db::bills::get(&mut tx, stored.id, today)
        .await?
        .ok_or_else(ApiError::internal)?;
    let entry = entries::view(&mut tx, entry_id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(BillPayResult { bill, entry })))
}

#[utoipa::path(
    post,
    operation_id = "skip_bill",
    path = "/api/v1/bills/{id}/skip",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, description = "Cycle skipped and next due date advanced", body = BillView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 403, description = "csrf_header_missing", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "bill_inactive, bill_cycle_already_handled", body = ErrorBody),
        InternalError,
    )
)]
pub async fn skip(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<BillView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    let stored = db::bills::get_stored(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !stored.active {
        return Err(ApiError::conflict("bill_inactive"));
    }
    db::bills::record_occurrence(
        &mut tx,
        user.id,
        stored.id,
        stored.next_due_on,
        "skipped",
        None,
    )
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            ApiError::conflict("bill_cycle_already_handled")
        } else {
            e.into()
        }
    })?;
    let next_due = advance_due_date(stored.next_due_on, stored.frequency, stored.due_day);
    db::bills::set_next_due_on(&mut tx, stored.id, next_due).await?;
    db::notifications::mark_bill_cycle_read(&mut tx, stored.id, stored.next_due_on).await?;
    let today = db::users::today(&mut tx, user.id).await?;
    let bill = db::bills::get(&mut tx, stored.id, today)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok(Json(bill))
}
