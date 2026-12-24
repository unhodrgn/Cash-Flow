//! Planned cash items for the forecast calendar (decision 0013).

use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::{
    Money,
    forecast::{PlannedDirection, PlannedFrequency},
};

#[derive(Serialize, ToSchema)]
pub struct PlannedCashItemView {
    pub id: Uuid,
    pub name: String,
    pub direction: PlannedDirection,
    pub amount: Money,
    pub frequency: PlannedFrequency,
    pub due_day: i16,
    pub next_on: Date,
    pub ends_on: Option<Date>,
    pub active: bool,
    pub note: Option<String>,
}

pub struct PlannedItemWrite<'a> {
    pub name: &'a str,
    pub direction: PlannedDirection,
    pub amount_minor: i64,
    pub currency: &'a str,
    pub frequency: PlannedFrequency,
    pub due_day: i16,
    pub next_on: Date,
    pub ends_on: Option<Date>,
    pub active: bool,
    pub note: Option<&'a str>,
}

fn parse_direction(raw: &str) -> sqlx::Result<PlannedDirection> {
    PlannedDirection::parse(raw)
        .ok_or_else(|| sqlx::Error::Decode(format!("invalid planned direction: {raw}").into()))
}

fn parse_frequency(raw: &str) -> sqlx::Result<PlannedFrequency> {
    PlannedFrequency::parse(raw)
        .ok_or_else(|| sqlx::Error::Decode(format!("invalid planned frequency: {raw}").into()))
}

async fn fetch_views(
    tx: &mut PgConnection,
    id: Option<Uuid>,
) -> sqlx::Result<Vec<PlannedCashItemView>> {
    let rows = sqlx::query!(
        r#"SELECT id,
                  name,
                  direction,
                  amount_minor,
                  currency::text AS "currency!",
                  frequency,
                  due_day,
                  next_on,
                  ends_on,
                  active,
                  note
           FROM planned_cash_items
           WHERE $1::uuid IS NULL OR id = $1
           ORDER BY active DESC, next_on ASC, created_at ASC, id ASC"#,
        id,
    )
    .fetch_all(&mut *tx)
    .await?;

    rows.into_iter()
        .map(|r| {
            Ok(PlannedCashItemView {
                id: r.id,
                name: r.name,
                direction: parse_direction(&r.direction)?,
                amount: Money {
                    amount_minor: r.amount_minor,
                    currency: r.currency,
                },
                frequency: parse_frequency(&r.frequency)?,
                due_day: r.due_day,
                next_on: r.next_on,
                ends_on: r.ends_on,
                active: r.active,
                note: r.note,
            })
        })
        .collect()
}

pub async fn list(tx: &mut PgConnection) -> sqlx::Result<Vec<PlannedCashItemView>> {
    fetch_views(tx, None).await
}

pub async fn get(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<PlannedCashItemView>> {
    Ok(fetch_views(tx, Some(id)).await?.pop())
}

pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    item: &PlannedItemWrite<'_>,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        "INSERT INTO planned_cash_items (
            user_id, name, direction, amount_minor, currency,
            frequency, due_day, next_on, ends_on, active, note
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
        user_id,
        item.name,
        item.direction.as_str(),
        item.amount_minor,
        item.currency,
        item.frequency.as_str(),
        item.due_day,
        item.next_on,
        item.ends_on,
        item.active,
        item.note,
    )
    .fetch_one(&mut *tx)
    .await
}

pub async fn update(
    tx: &mut PgConnection,
    id: Uuid,
    item: &PlannedItemWrite<'_>,
) -> sqlx::Result<bool> {
    let rows = sqlx::query!(
        "UPDATE planned_cash_items
         SET name = $2,
             direction = $3,
             amount_minor = $4,
             currency = $5,
             frequency = $6,
             due_day = $7,
             next_on = $8,
             ends_on = $9,
             active = $10,
             note = $11
         WHERE id = $1",
        id,
        item.name,
        item.direction.as_str(),
        item.amount_minor,
        item.currency,
        item.frequency.as_str(),
        item.due_day,
        item.next_on,
        item.ends_on,
        item.active,
        item.note,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    Ok(rows > 0)
}

pub async fn delete(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    let rows = sqlx::query!("DELETE FROM planned_cash_items WHERE id = $1", id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    Ok(rows > 0)
}
