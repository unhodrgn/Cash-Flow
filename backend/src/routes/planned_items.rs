use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        planned_items::{PlannedCashItemView, PlannedItemWrite},
    },
    domain::{
        MAX_AMOUNT_MINOR,
        bills::validate_bill_date,
        forecast::{PlannedDirection, PlannedFrequency},
    },
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::{ApiJson, ApiPath, auth::check_name},
};

#[utoipa::path(
    get,
    operation_id = "list_planned_items",
    path = "/api/v1/planned-items",
    responses(
        (status = 200, description = "Planned cash items ordered by active status and next date", body = Vec<PlannedCashItemView>),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<PlannedCashItemView>>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    Ok(Json(db::planned_items::list(&mut tx).await?))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePlannedItem {
    name: String,
    direction: PlannedDirection,
    amount_minor: i64,
    currency: String,
    frequency: PlannedFrequency,
    due_day: Option<i16>,
    next_on: Date,
    ends_on: Option<Date>,
    note: Option<String>,
}

struct PlannedDraft<'a> {
    name: &'a str,
    direction: PlannedDirection,
    amount_minor: i64,
    currency: &'a str,
    frequency: PlannedFrequency,
    due_day_raw: Option<i16>,
    due_day: i16,
    next_on: Date,
    ends_on: Option<Date>,
    active: bool,
    note: Option<&'a str>,
}

impl<'a> PlannedDraft<'a> {
    fn from_create(req: &'a CreatePlannedItem) -> Self {
        let due_day = if req.frequency == PlannedFrequency::Once {
            i16::from(req.next_on.day())
        } else {
            req.due_day.unwrap_or_else(|| i16::from(req.next_on.day()))
        };
        Self {
            name: req.name.trim(),
            direction: req.direction,
            amount_minor: req.amount_minor,
            currency: &req.currency,
            frequency: req.frequency,
            due_day_raw: req.due_day,
            due_day,
            next_on: req.next_on,
            ends_on: req.ends_on,
            active: true,
            note: clean_note(req.note.as_deref()),
        }
    }

    fn from_update(req: &'a UpdatePlannedItem) -> Self {
        let due_day = if req.frequency == PlannedFrequency::Once {
            i16::from(req.next_on.day())
        } else {
            req.due_day.unwrap_or_else(|| i16::from(req.next_on.day()))
        };
        Self {
            name: req.name.trim(),
            direction: req.direction,
            amount_minor: req.amount_minor,
            currency: &req.currency,
            frequency: req.frequency,
            due_day_raw: req.due_day,
            due_day,
            next_on: req.next_on,
            ends_on: req.ends_on,
            active: req.active,
            note: clean_note(req.note.as_deref()),
        }
    }

    fn to_write(&self) -> PlannedItemWrite<'_> {
        PlannedItemWrite {
            name: self.name,
            direction: self.direction,
            amount_minor: self.amount_minor,
            currency: self.currency,
            frequency: self.frequency,
            due_day: self.due_day,
            next_on: self.next_on,
            ends_on: self.ends_on,
            active: self.active,
            note: self.note,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdatePlannedItem {
    name: String,
    direction: PlannedDirection,
    amount_minor: i64,
    currency: String,
    frequency: PlannedFrequency,
    due_day: Option<i16>,
    next_on: Date,
    ends_on: Option<Date>,
    active: bool,
    note: Option<String>,
}

fn clean_note(note: Option<&str>) -> Option<&str> {
    note.map(str::trim).filter(|s| !s.is_empty())
}

async fn validate_planned_item(
    tx: &mut PgConnection,
    draft: &PlannedDraft<'_>,
) -> Result<(), ApiError> {
    let mut fields = BTreeMap::new();
    check_name(&mut fields, "name", draft.name);

    if draft.amount_minor <= 0 {
        fields.insert("amount_minor", "not_positive");
    } else if draft.amount_minor > MAX_AMOUNT_MINOR {
        fields.insert("amount_minor", "too_large");
    }

    if draft.currency.contains('\0') || !db::users::currency_exists(tx, draft.currency).await? {
        fields.insert("currency", "invalid");
    }

    if !validate_bill_date(draft.next_on) {
        fields.insert("next_on", "invalid");
    }

    if let Some(d) = draft.due_day_raw
        && !(1..=31).contains(&d)
    {
        fields.insert("due_day", "invalid");
    }
    if !(1..=31).contains(&draft.due_day) {
        fields.insert("due_day", "invalid");
    }

    if draft.frequency == PlannedFrequency::Once {
        if draft.ends_on.is_some() {
            fields.insert("ends_on", "invalid");
        }
    } else if let Some(ends_on) = draft.ends_on
        && (!validate_bill_date(ends_on) || ends_on < draft.next_on)
    {
        fields.insert("ends_on", "invalid");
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

#[utoipa::path(
    post,
    operation_id = "create_planned_item",
    path = "/api/v1/planned-items",
    request_body = CreatePlannedItem,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 201, description = "The new planned cash item", body = PlannedCashItemView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(req): ApiJson<CreatePlannedItem>,
) -> Result<(StatusCode, Json<PlannedCashItemView>), ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;

    let draft = PlannedDraft::from_create(&req);
    validate_planned_item(&mut tx, &draft).await?;

    let id = db::planned_items::insert(&mut tx, user.id, &draft.to_write()).await?;
    let item = db::planned_items::get(&mut tx, id)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(item)))
}

#[utoipa::path(
    put,
    operation_id = "update_planned_item",
    path = "/api/v1/planned-items/{id}",
    params(("id" = Uuid, Path, description = "Planned item id")),
    request_body = UpdatePlannedItem,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "The updated planned cash item", body = PlannedCashItemView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<UpdatePlannedItem>,
) -> Result<Json<PlannedCashItemView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::users::lock(&mut tx, user.id).await?;

    if db::planned_items::get(&mut tx, id).await?.is_none() {
        return Err(ApiError::not_found());
    }

    let draft = PlannedDraft::from_update(&req);
    validate_planned_item(&mut tx, &draft).await?;

    db::planned_items::update(&mut tx, id, &draft.to_write()).await?;
    let item = db::planned_items::get(&mut tx, id)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok(Json(item))
}

#[utoipa::path(
    delete,
    operation_id = "delete_planned_item",
    path = "/api/v1/planned-items/{id}",
    params(("id" = Uuid, Path, description = "Planned item id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 401, description = "Not signed in", body = ErrorBody),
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

    if !db::planned_items::delete(&mut tx, id).await? {
        return Err(ApiError::not_found());
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
