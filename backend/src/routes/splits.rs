use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::{session::CurrentUser, token},
    db::{
        self,
        counterparties::Counterparty,
        splits::{
            LinkInviteCreated, LinkInvitePreview, LockedProposal, SplitList, SplitProposalView,
        },
    },
    domain::{
        Money,
        input::EventInput,
        splits::{ProposalStatus, ProposedKind, clamp_date},
    },
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, auth::check_name, entries, name_in_use},
};

const LINK_INVITE_TTL_DAYS: i64 = 7;
const LINK_INVITE_LIMIT: u32 = 20;
const LINK_INVITE_WINDOW: Duration = Duration::from_secs(300);

fn map_link_db_error(e: sqlx::Error) -> ApiError {
    if let Some(db_err) = e.as_database_error()
        && db_err.code().as_deref() == Some("P0001")
    {
        return match db_err.message() {
            "link_invite_invalid" => ApiError::not_found_code("link_invite_invalid"),
            "already_linked" => ApiError::conflict("already_linked"),
            "archived" => ApiError::conflict("archived"),
            "not_found" => ApiError::validation(BTreeMap::from([("counterparty_id", "not_found")])),
            _ => e.into(),
        };
    }
    e.into()
}

fn check_invite_rate_limit(state: &AppState, user_id: Uuid) -> Result<(), ApiError> {
    state
        .rate_limiter
        .check(
            &format!("link_invite:{user_id}"),
            LINK_INVITE_LIMIT,
            LINK_INVITE_WINDOW,
            Instant::now(),
        )
        .map_err(ApiError::rate_limited)
}

#[utoipa::path(
    post,
    operation_id = "create_counterparty_link_invite",
    path = "/api/v1/counterparties/{id}/link-invite",
    params(("id" = Uuid, Path)),
    responses(
        (status = 201, description = "One-time 7-day link invite code", body = LinkInviteCreated),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "archived, already_linked", body = ErrorBody),
        InternalError,
    )
)]
pub async fn create_link_invite(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<LinkInviteCreated>), ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    let archived = db::counterparties::archived(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if archived {
        return Err(ApiError::conflict("archived"));
    }
    if db::splits::has_active_link_for_counterparty(&mut tx, user.id, id).await? {
        return Err(ApiError::conflict("already_linked"));
    }

    let (code, code_hash) = token::generate();
    let expires_at = OffsetDateTime::now_utc() + time::Duration::days(LINK_INVITE_TTL_DAYS);
    db::splits::create_link_invite(&mut tx, user.id, id, &code_hash, expires_at).await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(LinkInviteCreated { code, expires_at }),
    ))
}

#[utoipa::path(
    get,
    operation_id = "preview_counterparty_link_invite",
    path = "/api/v1/counterparties/link-invites/{code}",
    params(("code" = String, Path)),
    responses(
        (status = 200, description = "Sender display name and invite expiry", body = LinkInvitePreview),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "link_invite_invalid", body = ErrorBody),
        (status = 429, description = "rate_limited", body = ErrorBody),
        InternalError,
    )
)]
pub async fn preview_link_invite(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(code): ApiPath<String>,
) -> Result<Json<LinkInvitePreview>, ApiError> {
    check_invite_rate_limit(&state, user.id)?;
    let code_hash =
        token::hash(code.trim()).ok_or_else(|| ApiError::not_found_code("link_invite_invalid"))?;
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let preview = db::splits::preview_link_invite(&mut tx, &code_hash)
        .await?
        .ok_or_else(|| ApiError::not_found_code("link_invite_invalid"))?;
    Ok(Json(preview))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptLinkInviteRequest {
    counterparty_id: Option<Uuid>,
    new_name: Option<String>,
}

#[utoipa::path(
    post,
    operation_id = "accept_counterparty_link_invite",
    path = "/api/v1/counterparties/link-invites/{code}/accept",
    params(("code" = String, Path)),
    request_body = AcceptLinkInviteRequest,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The newly linked counterparty", body = Counterparty),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "link_invite_invalid", body = ErrorBody),
        (status = 409, description = "already_linked, archived, name_in_use", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
        (status = 429, description = "rate_limited", body = ErrorBody),
    )
)]
pub async fn accept_link_invite(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(code): ApiPath<String>,
    ApiJson(req): ApiJson<AcceptLinkInviteRequest>,
) -> Result<Json<Counterparty>, ApiError> {
    check_invite_rate_limit(&state, user.id)?;
    let code_hash =
        token::hash(code.trim()).ok_or_else(|| ApiError::not_found_code("link_invite_invalid"))?;

    let trimmed_name = req.new_name.as_deref().map(str::trim);
    let has_id = req.counterparty_id.is_some();
    let has_name = trimmed_name.is_some_and(|n| !n.is_empty());
    if has_id == has_name {
        return Err(ApiError::validation(BTreeMap::from([(
            "counterparty_id",
            "required",
        )])));
    }

    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    let counterparty_id = if let Some(id) = req.counterparty_id {
        id
    } else {
        let name = trimmed_name.expect("has_name is true");
        let mut fields = BTreeMap::new();
        check_name(&mut fields, "new_name", name);
        if !fields.is_empty() {
            return Err(ApiError::validation(fields));
        }
        db::counterparties::insert(&mut tx, user.id, name)
            .await
            .map_err(name_in_use)?
    };

    db::splits::accept_link_invite(&mut tx, &code_hash, counterparty_id)
        .await
        .map_err(map_link_db_error)?;
    let person = db::counterparties::get(&mut tx, counterparty_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(person))
}

#[utoipa::path(
    delete,
    operation_id = "delete_counterparty_link",
    path = "/api/v1/counterparties/{id}/link",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204, description = "Unlinked (past entries preserved)"),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        InternalError,
    )
)]
pub async fn delete_link(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    db::counterparties::archived(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    db::splits::delete_link_for_counterparty(&mut tx, user.id, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    operation_id = "list_splits",
    path = "/api/v1/splits",
    responses(
        (status = 200, description = "Incoming and outgoing split proposals", body = SplitList),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<SplitList>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::splits::list_for_user(&mut tx, user.id).await?))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptSplitRequest {
    account_id: Option<Uuid>,
    category: Option<String>,
    description: Option<String>,
    occurred_on: Option<Date>,
}

fn existing_account_if_same_currency(event: &EventInput, target_currency: &str) -> Option<Uuid> {
    match event {
        EventInput::Borrow {
            to,
            loan: None,
            amount,
            ..
        }
        | EventInput::Lend {
            from: to, amount, ..
        }
        | EventInput::Collect { to, amount, .. }
        | EventInput::Repay {
            from: to,
            loan: None,
            principal: amount,
            ..
        } if amount.currency == target_currency => Some(*to),
        _ => None,
    }
}

fn existing_category(event: &EventInput) -> Option<String> {
    match event {
        EventInput::Expense { category, .. } => category.clone(),
        _ => None,
    }
}

fn build_recipient_event(
    p: &LockedProposal,
    req: &AcceptSplitRequest,
    before_event: Option<&EventInput>,
) -> Result<EventInput, ApiError> {
    let amount = Money {
        amount_minor: p.amount_minor,
        currency: p.currency.clone(),
    };
    let cp = p.recipient_counterparty_id;

    match p.proposed_kind {
        ProposedKind::ExpensePaidByFriend => {
            let category = match req.category.as_deref().map(str::trim) {
                Some("") => None,
                Some(k) => Some(k.to_string()),
                None => before_event.and_then(existing_category),
            };
            Ok(EventInput::Expense {
                from: None,
                paid_by: Some(cp),
                forgiven: None,
                category,
                amount,
            })
        }
        kind => {
            let acct = req
                .account_id
                .or_else(|| {
                    before_event.and_then(|e| existing_account_if_same_currency(e, &p.currency))
                })
                .ok_or_else(|| {
                    ApiError::validation(BTreeMap::from([("account_id", "required")]))
                })?;
            Ok(match kind {
                ProposedKind::Borrow => EventInput::Borrow {
                    to: acct,
                    counterparty_id: Some(cp),
                    loan: None,
                    amount,
                },
                ProposedKind::Lend => EventInput::Lend {
                    from: acct,
                    counterparty_id: cp,
                    amount,
                },
                ProposedKind::Collect => EventInput::Collect {
                    to: acct,
                    counterparty_id: cp,
                    amount,
                },
                ProposedKind::Repay => EventInput::Repay {
                    from: acct,
                    counterparty_id: Some(cp),
                    loan: None,
                    principal: amount,
                    interest: None,
                },
                ProposedKind::ExpensePaidByFriend => unreachable!(),
            })
        }
    }
}

fn month_start(d: Date) -> Date {
    Date::from_calendar_date(d.year(), d.month(), 1).expect("valid month")
}

#[utoipa::path(
    post,
    operation_id = "accept_split",
    path = "/api/v1/splits/{id}/accept",
    params(("id" = Uuid, Path)),
    request_body = AcceptSplitRequest,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "Accepted or updated proposal", body = SplitProposalView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "split_invalid_state, entry_void, archived", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn accept(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<AcceptSplitRequest>,
) -> Result<Json<SplitProposalView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    db::splits::move_pending_to_current_link(&mut tx, user.id, id).await?;
    let p = db::splits::lock_for_recipient(&mut tx, user.id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;

    if p.status == ProposalStatus::Accepted {
        db::notifications::mark_split_notifications_read(&mut tx, p.id).await?;
        let view = db::splits::get_view_for_user(&mut tx, user.id, p.id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        tx.commit().await?;
        return Ok(Json(view));
    }

    if !matches!(
        p.status,
        ProposalStatus::Pending | ProposalStatus::SenderUpdated
    ) {
        return Err(ApiError::conflict("split_invalid_state"));
    }

    let recipient_today = db::users::today(&mut tx, user.id).await?;
    let occurred_on = req
        .occurred_on
        .unwrap_or_else(|| clamp_date(p.occurred_on, recipient_today));
    let description = req.description.as_deref().unwrap_or(&p.description);

    let entry_id = match p.status {
        ProposalStatus::Pending => {
            let event = build_recipient_event(&p, &req, None)?;
            let (new, entry) =
                entries::checked(&mut tx, user.id, None, occurred_on, description, &event).await?;
            let id = db::entries::insert(&mut tx, user.id, &new, &entry).await?;
            let _ = db::notifications::sync_budgets_for_month(
                &mut tx,
                user.id,
                month_start(occurred_on),
            )
            .await?;
            id
        }
        ProposalStatus::SenderUpdated => {
            let existing_id = p
                .recipient_entry_id
                .ok_or_else(|| ApiError::conflict("split_invalid_state"))?;
            let before = entries::view(&mut tx, existing_id).await?;
            if before.status == "void" {
                return Err(ApiError::conflict("entry_void"));
            }
            let event = build_recipient_event(&p, &req, before.event.as_ref())?;
            let (before, after) = entries::update_checked(
                &mut tx,
                user.id,
                existing_id,
                occurred_on,
                description,
                &event,
            )
            .await?;
            let old_month = month_start(before.occurred_on);
            let new_month = month_start(after.occurred_on);
            let _ = db::notifications::sync_budgets_for_month(&mut tx, user.id, old_month).await?;
            if new_month != old_month {
                let _ =
                    db::notifications::sync_budgets_for_month(&mut tx, user.id, new_month).await?;
            }
            existing_id
        }
        _ => unreachable!(),
    };

    db::splits::mark_accepted(&mut tx, p.id, entry_id).await?;
    db::notifications::mark_split_notifications_read(&mut tx, p.id).await?;
    let view = db::splits::get_view_for_user(&mut tx, user.id, p.id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(view))
}

#[utoipa::path(
    post,
    operation_id = "decline_split",
    path = "/api/v1/splits/{id}/decline",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, description = "Declined proposal or dismissed sender update/void", body = SplitProposalView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "split_invalid_state", body = ErrorBody),
        InternalError,
    )
)]
pub async fn decline(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<SplitProposalView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    let p = db::splits::lock_for_recipient(&mut tx, user.id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;

    let next_status = match p.status {
        ProposalStatus::Pending => Some(ProposalStatus::Declined),
        ProposalStatus::SenderUpdated | ProposalStatus::SenderVoided => {
            Some(ProposalStatus::Accepted)
        }
        ProposalStatus::Declined => None,
        _ => return Err(ApiError::conflict("split_invalid_state")),
    };
    if let Some(status) = next_status {
        db::splits::mark_status(&mut tx, p.id, status).await?;
    }
    db::notifications::mark_split_notifications_read(&mut tx, p.id).await?;
    let view = db::splits::get_view_for_user(&mut tx, user.id, p.id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(view))
}

#[utoipa::path(
    post,
    operation_id = "apply_void_split",
    path = "/api/v1/splits/{id}/apply-void",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, description = "Recipient copy voided and proposal cancelled", body = SplitProposalView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 409, description = "split_invalid_state, has_refunds, archived", body = ErrorBody),
        InternalError,
    )
)]
pub async fn apply_void(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<SplitProposalView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;
    let p = db::splits::lock_for_recipient(&mut tx, user.id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;

    if p.status == ProposalStatus::Cancelled {
        db::notifications::mark_split_notifications_read(&mut tx, p.id).await?;
        let view = db::splits::get_view_for_user(&mut tx, user.id, p.id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        tx.commit().await?;
        return Ok(Json(view));
    }
    if p.status != ProposalStatus::SenderVoided {
        return Err(ApiError::conflict("split_invalid_state"));
    }

    let recipient_entry_id = p
        .recipient_entry_id
        .ok_or_else(|| ApiError::conflict("split_invalid_state"))?;
    let before = entries::view(&mut tx, recipient_entry_id).await?;
    if before.status != "void" {
        let _ = entries::void_checked(&mut tx, user.id, recipient_entry_id).await?;
        let _ = db::notifications::sync_budgets_for_month(
            &mut tx,
            user.id,
            month_start(before.occurred_on),
        )
        .await?;
    }
    db::splits::mark_status(&mut tx, p.id, ProposalStatus::Cancelled).await?;
    db::notifications::mark_split_notifications_read(&mut tx, p.id).await?;
    let view = db::splits::get_view_for_user(&mut tx, user.id, p.id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(view))
}
