use std::{collections::BTreeMap, mem::discriminant};

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use time::Date;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        entries::{EntryPage, EntryView, Filter, NewEntry, ToConfirmSummary},
        reports::CashRow,
    },
    domain::{
        Account, Entry, Kind, Money, RuleError, Share,
        categories::{BALANCE_ADJUSTMENT, FX_TRADING, OPENING_BALANCE},
        events,
        input::{Direction, EventInput, OtherShare},
    },
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, ApiQuery, accounts::date_problem},
};

/// Bounds the cost of the balance trigger, which sums the whole entry once per posting.
const MAX_OTHERS: usize = 50;

// `Serialize` is for the request hash.
#[derive(Serialize, Deserialize, ToSchema)]
pub struct NewEntryRequest {
    occurred_on: Date,
    /// For an adjustment, the reason, which is required.
    #[serde(default)]
    description: String,
    #[serde(flatten)]
    event: EventInput,
}

#[utoipa::path(
    post,
    operation_id = "create_entry",
    path = "/api/v1/entries",
    params((
        "Idempotency-Key" = String, Header,
        description = "1–200 visible ASCII characters; the same key and body give the same entry"
    )),
    request_body = NewEntryRequest,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "Already saved with this key", body = EntryView),
        (status = 201, description = "The new entry", body = EntryView),
        (status = 400, description = "invalid_body, idempotency_key_required", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 409, description = "idempotency_key_reused", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    ApiJson(req): ApiJson<NewEntryRequest>,
) -> Result<(StatusCode, Json<EntryView>), ApiError> {
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|k| (1..=200).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(|| ApiError::bad_request("idempotency_key_required"))?;
    let hash = Sha256::digest(serde_json::to_vec(&req).expect("a request serializes"));

    let mut tx = db::user_tx(&state.pool, user.id).await?;
    // Before the lookup, so of two saves at once the second finds the first's entry.
    db::users::lock(&mut tx, user.id).await?;
    // Before any rule, so a replay works even when the rules would now refuse the request.
    if let Some((id, saved)) = db::entries::by_key(&mut tx, key).await? {
        if saved != hash.as_slice() {
            return Err(ApiError::conflict("idempotency_key_reused"));
        }
        return Ok((StatusCode::OK, Json(view(&mut tx, id).await?)));
    }

    let (new, entry) = checked(
        &mut tx,
        user.id,
        None,
        req.occurred_on,
        &req.description,
        &req.event,
    )
    .await?;
    let new = NewEntry {
        idempotency: Some((key, hash.as_slice())),
        ..new
    };
    let id = db::entries::insert(&mut tx, user.id, &new, &entry).await?;
    db::splits::sync_after_save(
        &mut tx,
        user.id,
        id,
        req.occurred_on,
        &req.description,
        None,
        &req.event,
    )
    .await?;
    let month = Date::from_calendar_date(req.occurred_on.year(), req.occurred_on.month(), 1)
        .expect("valid month");
    let _ = db::notifications::sync_budgets_for_month(&mut tx, user.id, month).await?;
    let view = view(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(view)))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StatusFilter {
    ToConfirm,
}

/// All optional; an entry must match every one that is sent.
#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    #[param(inline)]
    status: Option<StatusFilter>,
    account_id: Option<Uuid>,
    counterparty_id: Option<Uuid>,
    /// The refunds of this purchase.
    refund_of: Option<Uuid>,
    /// This day and later.
    from: Option<Date>,
    /// This day and earlier.
    to: Option<Date>,
    /// The entry moves an amount in this currency.
    currency: Option<String>,
    /// The key of a category; its children count too. Needs `currency`.
    category: Option<String>,
    /// A row of the cash-flow report, with `category` only that part of it. Needs `currency`.
    cash_row: Option<CashRow>,
    /// `next` of the page before.
    cursor: Option<Uuid>,
    /// Case-insensitive substring match against entry description.
    q: Option<String>,
}

#[utoipa::path(
    get,
    operation_id = "list_entries",
    path = "/api/v1/entries",
    params(ListQuery),
    responses(
        (status = 200, description = "Up to 50 entries, newest first, without void ones", body = EntryPage),
        (status = 400, description = "invalid_query", body = ErrorBody),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> Result<Json<EntryPage>, ApiError> {
    let nul = |text: &Option<String>| text.as_ref().is_some_and(|t| t.contains('\0'));
    let counts = query.category.is_some() || query.cash_row.is_some();
    if (counts && query.currency.is_none())
        || matches!((query.from, query.to), (Some(from), Some(to)) if from > to)
        || nul(&query.currency)
        || nul(&query.category)
        || nul(&query.q)
    {
        return Err(ApiError::bad_request("invalid_query"));
    }
    let filter = Filter {
        id: None,
        to_confirm: matches!(query.status, Some(StatusFilter::ToConfirm)),
        account_id: query.account_id,
        counterparty_id: query.counterparty_id,
        refund_of: query.refund_of,
        from: query.from,
        to: query.to,
        currency: query.currency,
        category: query.category,
        cash_row: query.cash_row,
        cursor: query.cursor,
        q: query
            .q
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    };
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::entries::page(&mut tx, &filter).await?))
}

#[utoipa::path(
    get,
    operation_id = "to_confirm_summary",
    path = "/api/v1/entries/to-confirm",
    responses(
        (status = 200, description = "The entries that still need a category", body = ToConfirmSummary),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn to_confirm(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<ToConfirmSummary>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::entries::to_confirm(&mut tx).await?))
}

#[utoipa::path(
    get,
    operation_id = "get_entry",
    path = "/api/v1/entries/{id}",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, description = "The entry, also a void one", body = EntryView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        InternalError,
    )
)]
pub async fn get(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<EntryView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(view(&mut tx, id).await?))
}

#[utoipa::path(
    put,
    operation_id = "update_entry",
    path = "/api/v1/entries/{id}",
    params(("id" = Uuid, Path)),
    request_body = NewEntryRequest,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The entry as it is now", body = EntryView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "entry_void, account_opening, has_refunds, archived", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<NewEntryRequest>,
) -> Result<Json<EntryView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    // Before reading, so the entry cannot change under the checks.
    db::users::lock(&mut tx, user.id).await?;
    let (before, after) = update_checked(
        &mut tx,
        user.id,
        id,
        req.occurred_on,
        &req.description,
        &req.event,
    )
    .await?;
    if after == before {
        // Without a commit, so nothing is written.
        return Ok(Json(after));
    }
    db::splits::sync_after_save(
        &mut tx,
        user.id,
        id,
        after.occurred_on,
        &after.description,
        before.event.as_ref(),
        after.event.as_ref().expect("edited entry has event"),
    )
    .await?;
    let month = Date::from_calendar_date(after.occurred_on.year(), after.occurred_on.month(), 1)
        .expect("valid month");
    let _ = db::notifications::sync_budgets_for_month(&mut tx, user.id, month).await?;
    tx.commit().await?;
    Ok(Json(after))
}

/// Validates and updates `id` inside an existing locked user transaction, cascading category edits
/// to linked refunds (decision 0003, Q19). Returns `(before, after)`.
pub(crate) async fn update_checked(
    tx: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    occurred_on: Date,
    description: &str,
    event: &EventInput,
) -> Result<(EntryView, EntryView), ApiError> {
    let before = view(tx, id).await?;
    if before.status == "void" {
        return Err(ApiError::conflict("entry_void"));
    }
    let Some(old) = &before.event else {
        return Err(ApiError::conflict("account_opening"));
    };
    let opening = |e: &EventInput| matches!(e, EventInput::OpeningBalance { .. });
    if opening(old) != opening(event) {
        return Err(invalid("type", "not_allowed"));
    }
    let refunds = db::entries::refunds(tx, id).await?;
    if !refunds.is_empty() && discriminant(old) != discriminant(event) {
        return Err(ApiError::conflict("has_refunds"));
    }
    if refunds.iter().any(|r| occurred_on > r.occurred_on) {
        return Err(invalid("occurred_on", "after_refund"));
    }
    if matches!(event, EventInput::Refund { refund_of, .. } if *refund_of == Some(id)) {
        return Err(invalid("refund_of", "not_refundable"));
    }

    let after = edit(tx, user_id, &before, occurred_on, description, event).await?;
    if after == before {
        return Ok((before, after));
    }
    // A refund always has its purchase's category (decision 0003, Q19).
    if category(&after) != category(&before) {
        // One that is only the friends' has no category to move.
        let has_category = |r: &&EntryView| r.postings.iter().any(|p| p.category_key.is_some());
        for refund in refunds.iter().filter(has_category) {
            let refund_event = refund.event.as_ref().expect("a refund has an event");
            let (on, desc) = (refund.occurred_on, &refund.description);
            edit(tx, user_id, refund, on, desc, refund_event).await?;
        }
    }
    Ok((before, after))
}

#[utoipa::path(
    post,
    operation_id = "void_entry",
    path = "/api/v1/entries/{id}/void",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, description = "The entry, now void", body = EntryView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 403, description = "csrf_header_missing", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "account_opening, has_refunds, archived", body = ErrorBody),
        InternalError,
    )
)]
pub async fn void(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<EntryView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    let before = view(&mut tx, id).await?;
    let after = void_checked(&mut tx, user.id, id).await?;
    // Voiding again is not news for a friend who kept their entry.
    if before.status != "void"
        && let Some(event) = &before.event
    {
        db::splits::sync_after_void(&mut tx, user.id, id, event).await?;
    }
    tx.commit().await?;
    Ok(Json(after))
}

/// Validates and voids `id` inside an existing locked user transaction.
pub(crate) async fn void_checked(
    tx: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<EntryView, ApiError> {
    let before = view(tx, id).await?;
    if before.status == "void" {
        return Ok(before);
    }
    if before.event.is_none() {
        return Err(ApiError::conflict("account_opening"));
    }
    // The refund money did arrive, so its entries go first (decision 0003, Q18).
    if !db::entries::refunds(tx, id).await?.is_empty() {
        return Err(ApiError::conflict("has_refunds"));
    }
    check_open(tx, id).await?;
    db::entries::void(tx, id).await?;
    db::notifications::clear_cycle_paid_by(tx, id).await?;
    let after = view(tx, id).await?;
    db::audit::insert(tx, user_id, id, "void", &before, &after).await?;
    Ok(after)
}

/// The category a refund of this entry takes.
fn category(purchase: &EntryView) -> Option<&str> {
    match purchase.event.as_ref()? {
        EventInput::Expense { category, .. } | EventInput::SharedExpense { category, .. } => {
            category.as_deref()
        }
        _ => None,
    }
}

/// The entry; `404 not_found` if the user has none with this id.
pub(crate) async fn view(tx: &mut PgConnection, id: Uuid) -> Result<EntryView, ApiError> {
    db::entries::get(tx, id)
        .await?
        .ok_or_else(ApiError::not_found)
}

/// `409 archived` for an entry on an archived account or person: its balance stays 0 (decision
/// 0003, Q20).
async fn check_open(tx: &mut PgConnection, id: Uuid) -> Result<(), ApiError> {
    if db::entries::touches_archived(tx, id).await? {
        return Err(ApiError::conflict("archived"));
    }
    Ok(())
}

/// Replaces a saved entry and records it, unless nothing changed. Returns the new view.
pub(crate) async fn edit(
    tx: &mut PgConnection,
    user_id: Uuid,
    before: &EntryView,
    occurred_on: Date,
    description: &str,
    event: &EventInput,
) -> Result<EntryView, ApiError> {
    let id = before.id;
    check_open(tx, id).await?;
    let (new, entry) = checked(tx, user_id, Some(before), occurred_on, description, event).await?;
    db::entries::replace(tx, user_id, id, &new, &entry).await?;
    let after = view(tx, id).await?;
    if after != *before {
        db::audit::insert(tx, user_id, id, "edit", before, &after).await?;
    }
    Ok(after)
}

/// Checks a request and builds its entry. `before` is the entry it replaces.
pub(crate) async fn checked<'a>(
    tx: &mut PgConnection,
    user_id: Uuid,
    before: Option<&EntryView>,
    occurred_on: Date,
    description: &'a str,
    event: &EventInput,
) -> Result<(NewEntry<'a>, Entry), ApiError> {
    let adjustment = matches!(event, EventInput::Adjustment { .. });
    if description.contains('\0') {
        return Err(invalid("description", "invalid"));
    }
    if description.chars().count() > 500 {
        return Err(invalid("description", "too_long"));
    }
    if adjustment && description.trim().is_empty() {
        return Err(invalid("description", "required"));
    }
    // A date that stays was accepted before, perhaps in a time zone that is ahead.
    if before.is_none_or(|b| b.occurred_on != occurred_on) {
        let today = db::users::today(tx, user_id).await?;
        if let Some(reason) = date_problem(occurred_on, today) {
            return Err(invalid("occurred_on", reason));
        }
    }

    let mut book = Book {
        tx,
        user_id,
        opened_on: None,
        purchased_on: None,
        people: Vec::new(),
        uncategorised: None,
    };
    let (entry, refund_of) = book.entry(event).await?;
    if book.opened_on.is_some_and(|on| occurred_on < on) {
        return Err(invalid("occurred_on", "before_opening"));
    }
    if book.purchased_on.is_some_and(|on| occurred_on < on) {
        return Err(invalid("occurred_on", "before_purchase"));
    }
    let opening = matches!(event, EventInput::OpeningBalance { .. });
    let except = before.map(|b| b.id);
    book.check_people(opening, occurred_on, except).await?;
    let to_confirm = entry
        .postings()
        .iter()
        .any(|p| Some(p.account_id) == book.uncategorised);

    let new = NewEntry {
        occurred_on,
        description,
        to_confirm,
        refund_of,
        idempotency: None,
    };
    Ok((new, entry))
}

fn invalid(field: &'static str, reason: &'static str) -> ApiError {
    ApiError::validation(BTreeMap::from([(field, reason)]))
}

/// The domain's parameter names, as the request calls them.
fn rule(e: RuleError) -> ApiError {
    let field = match e.field {
        "debt" => "loan",
        "balance" => "amount",
        field => field,
    };
    invalid(field, e.reason)
}

/// Finds or creates the accounts of one entry inside its transaction.
struct Book<'a> {
    tx: &'a mut PgConnection,
    user_id: Uuid,
    /// The latest opening date of the user's own accounts in the entry.
    opened_on: Option<Date>,
    /// The date of the purchase a refund links to.
    purchased_on: Option<Date>,
    /// The people's accounts in the entry.
    people: Vec<Uuid>,
    uncategorised: Option<Uuid>,
}

impl Book<'_> {
    /// One of the user's own accounts; `field` names it in errors.
    async fn own(&mut self, field: &'static str, id: Uuid) -> Result<Account, ApiError> {
        let own = db::accounts::own(self.tx, id)
            .await?
            .ok_or_else(|| invalid(field, "not_found"))?;
        if own.archived {
            return Err(invalid(field, "archived"));
        }
        self.opened_on = self.opened_on.max(Some(own.opened_on));
        Ok(own.account)
    }

    async fn person(
        &mut self,
        field: &'static str,
        kind: Kind,
        id: Uuid,
        currency: &str,
    ) -> Result<Account, ApiError> {
        let archived = db::counterparties::archived(self.tx, id)
            .await?
            .ok_or_else(|| invalid(field, "not_found"))?;
        if archived {
            return Err(invalid(field, "archived"));
        }
        let account = db::accounts::person(self.tx, self.user_id, kind, id, currency).await?;
        self.people.push(account.id);
        Ok(account)
    }

    /// A person's opening balance already contains the earlier debts, so there is one of it and
    /// nothing is older (decision 0003, Q9, Q15, Q16).
    async fn check_people(
        &mut self,
        opening: bool,
        occurred_on: Date,
        except: Option<Uuid>,
    ) -> Result<(), ApiError> {
        for &id in &self.people {
            let opened = db::accounts::person_opening(self.tx, id, except).await?;
            if !opening {
                if opened.is_some_and(|on| occurred_on < on) {
                    return Err(invalid("occurred_on", "before_opening"));
                }
                continue;
            }
            if opened.is_some() {
                return Err(invalid("counterparty_id", "opening_exists"));
            }
            let first = db::accounts::first_entry(self.tx, id, except).await?;
            if first.is_some_and(|on| occurred_on > on) {
                return Err(invalid("occurred_on", "after_entries"));
            }
        }
        Ok(())
    }

    /// For events with no own account to take the currency from.
    async fn known_currency(&mut self, amount: &Money) -> Result<(), ApiError> {
        if amount.currency.contains('\0')
            || !db::users::currency_exists(self.tx, &amount.currency).await?
        {
            return Err(invalid("amount", "invalid"));
        }
        Ok(())
    }

    async fn receivable(&mut self, id: Uuid, currency: &str) -> Result<Account, ApiError> {
        self.person("counterparty_id", Kind::Receivable, id, currency)
            .await
    }

    /// The account of borrowed money: a person's, or one of the user's loans.
    async fn debt(
        &mut self,
        counterparty_id: Option<Uuid>,
        loan: Option<Uuid>,
        currency: &str,
    ) -> Result<Account, ApiError> {
        match (counterparty_id, loan) {
            (Some(_), Some(_)) => Err(invalid("loan", "not_allowed")),
            (None, None) => Err(invalid("counterparty_id", "required")),
            (Some(id), None) => {
                self.person("counterparty_id", Kind::Payable, id, currency)
                    .await
            }
            (None, Some(id)) => self.own("loan", id).await,
        }
    }

    async fn category(
        &mut self,
        field: &'static str,
        kind: Kind,
        key: &str,
        currency: &str,
    ) -> Result<Account, ApiError> {
        let account = db::accounts::category(self.tx, self.user_id, kind, key, currency)
            .await?
            .ok_or_else(|| invalid(field, "invalid"))?;
        if key == "uncategorised" {
            self.uncategorised = Some(account.id);
        }
        Ok(account)
    }

    async fn expense(&mut self, key: Option<&str>, currency: &str) -> Result<Account, ApiError> {
        let key = key.unwrap_or("uncategorised");
        self.category("category", Kind::Expense, key, currency)
            .await
    }

    /// A fee or interest with its category, created only when there is one.
    async fn charge<'m>(
        &mut self,
        amount: &'m Option<Money>,
        currency: &str,
    ) -> Result<Option<(Account, &'m Money)>, ApiError> {
        let Some(amount) = amount else {
            return Ok(None);
        };
        let fees = self
            .category("category", Kind::Expense, "fees_interest", currency)
            .await?;
        Ok(Some((fees, amount)))
    }

    async fn equity(&mut self, key: &str, currency: &str) -> Result<Account, ApiError> {
        Ok(db::accounts::equity(self.tx, self.user_id, key, currency).await?)
    }

    async fn others<'m>(
        &mut self,
        others: &'m [OtherShare],
        currency: &str,
    ) -> Result<Vec<(Account, &'m Money)>, ApiError> {
        if others.len() > MAX_OTHERS {
            return Err(invalid("others", "too_many"));
        }
        let mut parts = Vec::with_capacity(others.len());
        for other in others {
            let id = other.counterparty_id;
            let account = self
                .person("others", Kind::Receivable, id, currency)
                .await?;
            parts.push((account, &other.amount));
        }
        Ok(parts)
    }

    /// The category of a refund: the purchase's, else the one sent.
    async fn refunded_category(
        &mut self,
        refund_of: Option<Uuid>,
        sent: Option<&str>,
        others_sent: bool,
    ) -> Result<Option<String>, ApiError> {
        // Without a purchase the domain asks for a category if part of the refund is the user's.
        let Some(id) = refund_of else {
            return Ok(sent.map(Into::into));
        };
        let purchase = db::entries::purchase(self.tx, id)
            .await?
            .ok_or_else(|| invalid("refund_of", "not_found"))?;
        let refundable = matches!(
            purchase.event_type.as_str(),
            "expense" | "shared_expense" | "pay_for"
        );
        if !refundable || purchase.status == "void" {
            return Err(invalid("refund_of", "not_refundable"));
        }
        self.purchased_on = Some(purchase.occurred_on);
        // The app never guesses who gets the money (decision 0003, Q4).
        if purchase.shared && !others_sent {
            return Err(invalid("others", "required"));
        }
        match purchase.category_key {
            Some(_) if sent.is_some() => Err(invalid("category", "not_allowed")),
            Some(key) => Ok(Some(key)),
            None => Ok(sent.map(Into::into)),
        }
    }

    /// The entry and, for a refund, the purchase it links to.
    async fn entry(&mut self, event: &EventInput) -> Result<(Entry, Option<Uuid>), ApiError> {
        let mut linked = None;
        // Accounts other than the user's own take the currency of an own one, so an unknown
        // currency is a mismatch and not a foreign-key error. Events without an own account call
        // `known_currency` first.
        let entry = match event {
            EventInput::Income { to, source, amount } => {
                let to = self.own("to", *to).await?;
                let source = self
                    .category("source", Kind::Income, source, &to.currency)
                    .await?;
                events::income(&to, &source, amount)
            }
            EventInput::Expense {
                from,
                paid_by,
                forgiven,
                category,
                amount,
            } => {
                let from = match (*from, *paid_by, *forgiven) {
                    (None, None, None) => return Err(invalid("from", "required")),
                    (Some(id), None, None) => self.own("from", id).await?,
                    (None, Some(id), None) => {
                        self.known_currency(amount).await?;
                        self.person("paid_by", Kind::Payable, id, &amount.currency)
                            .await?
                    }
                    (None, None, Some(id)) => {
                        // Writing a debt off is a choice, so it is never left to confirm.
                        if matches!(category.as_deref(), None | Some("uncategorised")) {
                            return Err(invalid("category", "required"));
                        }
                        self.known_currency(amount).await?;
                        self.person("forgiven", Kind::Receivable, id, &amount.currency)
                            .await?
                    }
                    _ => return Err(invalid("from", "not_allowed")),
                };
                let category = self.expense(category.as_deref(), &from.currency).await?;
                events::expense(&from, &category, amount)
            }
            EventInput::CardPayment { card, from, amount } => {
                let card = self.own("card", *card).await?;
                let from = self.own("from", *from).await?;
                events::card_payment(&card, &from, amount)
            }
            EventInput::CardFee { card, amount } => {
                let card = self.own("card", *card).await?;
                let fees = self.expense(Some("fees_interest"), &card.currency).await?;
                events::card_fee(&card, &fees, amount)
            }
            EventInput::Transfer {
                from,
                to,
                amount,
                fee,
            } => {
                let from = self.own("from", *from).await?;
                let to = self.own("to", *to).await?;
                let fee = self.charge(fee, &from.currency).await?;
                events::transfer(&from, &to, amount, share(&fee))
            }
            EventInput::Lend {
                from,
                counterparty_id,
                amount,
            } => {
                let from = self.own("from", *from).await?;
                let receivable = self.receivable(*counterparty_id, &from.currency).await?;
                events::lend(&from, &receivable, amount)
            }
            EventInput::Collect {
                to,
                counterparty_id,
                amount,
            } => {
                let to = self.own("to", *to).await?;
                let receivable = self.receivable(*counterparty_id, &to.currency).await?;
                events::collect(&to, &receivable, amount)
            }
            EventInput::Borrow {
                to,
                counterparty_id,
                loan,
                amount,
            } => {
                let to = self.own("to", *to).await?;
                let debt = self.debt(*counterparty_id, *loan, &to.currency).await?;
                events::borrow(&to, &debt, amount)
            }
            EventInput::Repay {
                from,
                counterparty_id,
                loan,
                principal,
                interest,
            } => {
                let from = self.own("from", *from).await?;
                let debt = self.debt(*counterparty_id, *loan, &from.currency).await?;
                let interest = self.charge(interest, &from.currency).await?;
                events::repay(&from, &debt, principal, share(&interest))
            }
            EventInput::SharedExpense {
                from,
                category,
                amount,
                others,
            } => {
                let from = self.own("from", *from).await?;
                let category = self.expense(category.as_deref(), &from.currency).await?;
                let others = self.others(others, &from.currency).await?;
                events::shared_expense(&from, &category, amount, &shares(&others))
            }
            EventInput::PayFor {
                from,
                counterparty_id,
                amount,
            } => {
                let from = self.own("from", *from).await?;
                let receivable = self.receivable(*counterparty_id, &from.currency).await?;
                events::pay_for(&from, &receivable, amount)
            }
            EventInput::Refund {
                to,
                amount,
                refund_of,
                category,
                others,
            } => {
                let to = self.own("to", *to).await?;
                let key = self
                    .refunded_category(*refund_of, category.as_deref(), others.is_some())
                    .await?;
                let category = match key {
                    Some(key) => Some(self.expense(Some(&key), &to.currency).await?),
                    None => None,
                };
                let others = self
                    .others(others.as_deref().unwrap_or_default(), &to.currency)
                    .await?;
                linked = *refund_of;
                events::refund(&to, category.as_ref(), amount, &shares(&others))
            }
            EventInput::DepositPaid {
                from,
                deposit,
                amount,
            } => {
                let from = self.own("from", *from).await?;
                let deposit = self.own("deposit", *deposit).await?;
                events::deposit_paid(&from, &deposit, amount)
            }
            EventInput::DepositReturned {
                to,
                deposit,
                amount,
            } => {
                let to = self.own("to", *to).await?;
                let deposit = self.own("deposit", *deposit).await?;
                events::deposit_returned(&to, &deposit, amount)
            }
            EventInput::Exchange {
                from,
                from_amount,
                to,
                to_amount,
                fee,
            } => {
                let from = self.own("from", *from).await?;
                let to = self.own("to", *to).await?;
                let equity_from = self.equity(FX_TRADING, &from.currency).await?;
                let equity_to = self.equity(FX_TRADING, &to.currency).await?;
                let fee = self.charge(fee, &from.currency).await?;
                events::exchange(
                    &from,
                    from_amount,
                    &to,
                    to_amount,
                    &equity_from,
                    &equity_to,
                    share(&fee),
                )
            }
            EventInput::OpeningBalance {
                counterparty_id,
                direction,
                amount,
            } => {
                self.known_currency(amount).await?;
                // The direction carries the sign.
                if amount.amount_minor <= 0 {
                    return Err(invalid("amount", "not_positive"));
                }
                let kind = match direction {
                    Direction::OwedToMe => Kind::Receivable,
                    Direction::OwedByMe => Kind::Payable,
                };
                let account = self
                    .person("counterparty_id", kind, *counterparty_id, &amount.currency)
                    .await?;
                let equity = self.equity(OPENING_BALANCE, &amount.currency).await?;
                events::opening_balance(&account, &equity, amount)
            }
            EventInput::Adjustment { account, amount } => {
                let account = self.own("account", *account).await?;
                let equity = self.equity(BALANCE_ADJUSTMENT, &account.currency).await?;
                events::adjustment(&account, &equity, amount)
            }
        };
        Ok((entry.map_err(rule)?, linked))
    }
}

fn share<'a>(charge: &'a Option<(Account, &Money)>) -> Option<Share<'a>> {
    charge
        .as_ref()
        .map(|(account, amount)| Share { account, amount })
}

fn shares<'a>(others: &'a [(Account, &Money)]) -> Vec<Share<'a>> {
    others
        .iter()
        .map(|(account, amount)| Share { account, amount })
        .collect()
}
