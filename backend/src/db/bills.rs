//! Recurring bills and occurrence history (decision 0009).

use serde::Serialize;
use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    db::entries::EntryView,
    domain::{
        Money,
        bills::{BillDueState, BillFrequency, classify_due},
    },
};

#[derive(Serialize, ToSchema)]
pub struct BillOccurrenceView {
    pub due_on: Date,
    /// `paid` or `skipped`.
    pub status: String,
    pub entry_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub acted_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
pub struct BillView {
    pub id: Uuid,
    pub name: String,
    pub category_key: String,
    pub account_id: Option<Uuid>,
    pub amount: Money,
    pub frequency: BillFrequency,
    pub due_day: i16,
    pub next_due_on: Date,
    pub remind_days_before: i16,
    pub active: bool,
    pub note: Option<String>,
    pub days_until_due: i32,
    pub due_state: BillDueState,
    pub last_occurrence: Option<BillOccurrenceView>,
}

#[derive(Serialize, ToSchema)]
pub struct BillPayResult {
    pub bill: BillView,
    pub entry: EntryView,
}

pub struct StoredBill {
    pub id: Uuid,
    pub name: String,
    pub category_key: String,
    pub account_id: Option<Uuid>,
    pub amount_minor: i64,
    pub currency: String,
    pub frequency: BillFrequency,
    pub due_day: i16,
    pub next_due_on: Date,
    pub remind_days_before: i16,
    pub active: bool,
    pub note: Option<String>,
}

pub struct BillWrite<'a> {
    pub name: &'a str,
    pub category_key: &'a str,
    pub account_id: Option<Uuid>,
    pub amount_minor: i64,
    pub currency: &'a str,
    pub frequency: BillFrequency,
    pub due_day: i16,
    pub next_due_on: Date,
    pub remind_days_before: i16,
    pub active: bool,
    pub note: Option<&'a str>,
}

pub async fn list(tx: &mut PgConnection, today: Date) -> sqlx::Result<Vec<BillView>> {
    fetch_views(tx, None, today).await
}

pub async fn get(tx: &mut PgConnection, id: Uuid, today: Date) -> sqlx::Result<Option<BillView>> {
    Ok(fetch_views(tx, Some(id), today).await?.pop())
}

async fn fetch_views(
    tx: &mut PgConnection,
    id: Option<Uuid>,
    today: Date,
) -> sqlx::Result<Vec<BillView>> {
    let rows = sqlx::query!(
        r#"SELECT b.id,
                  b.name,
                  b.category_key,
                  b.account_id,
                  b.amount_minor,
                  b.currency::text AS "currency!",
                  b.frequency,
                  b.due_day,
                  b.next_due_on,
                  b.remind_days_before,
                  b.active,
                  b.note,
                  lo.due_on AS "last_due_on?",
                  lo.status AS "last_status?",
                  lo.entry_id AS "last_entry_id?",
                  lo.acted_at AS "last_acted_at?"
           FROM recurring_bills b
           LEFT JOIN LATERAL (
               SELECT bo.due_on, bo.status, bo.entry_id, bo.acted_at
               FROM bill_occurrences bo
               LEFT JOIN entries e ON e.id = bo.entry_id
               WHERE bo.bill_id = b.id
                 AND (bo.entry_id IS NULL OR e.status <> 'void')
               ORDER BY bo.due_on DESC, bo.acted_at DESC
               LIMIT 1
           ) lo ON true
           WHERE $1::uuid IS NULL OR b.id = $1
           ORDER BY b.active DESC, b.next_due_on ASC, b.name ASC, b.id ASC"#,
        id,
    )
    .fetch_all(tx)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let frequency = BillFrequency::parse(&r.frequency).expect("checked by DB");
            let (days_until_due, due_state) =
                classify_due(r.active, r.next_due_on, r.remind_days_before, today);
            let last_occurrence = match (r.last_due_on, r.last_status, r.last_acted_at) {
                (Some(due_on), Some(status), Some(acted_at)) => Some(BillOccurrenceView {
                    due_on,
                    status,
                    entry_id: r.last_entry_id,
                    acted_at,
                }),
                _ => None,
            };
            BillView {
                id: r.id,
                name: r.name,
                category_key: r.category_key,
                account_id: r.account_id,
                amount: Money {
                    amount_minor: r.amount_minor,
                    currency: r.currency,
                },
                frequency,
                due_day: r.due_day,
                next_due_on: r.next_due_on,
                remind_days_before: r.remind_days_before,
                active: r.active,
                note: r.note,
                days_until_due,
                due_state,
                last_occurrence,
            }
        })
        .collect())
}

pub async fn get_stored(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<StoredBill>> {
    let row = sqlx::query!(
        r#"SELECT id, name, category_key, account_id, amount_minor,
                  currency::text AS "currency!", frequency, due_day,
                  next_due_on, remind_days_before, active, note
           FROM recurring_bills
           WHERE id = $1"#,
        id,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| StoredBill {
        id: r.id,
        name: r.name,
        category_key: r.category_key,
        account_id: r.account_id,
        amount_minor: r.amount_minor,
        currency: r.currency,
        frequency: BillFrequency::parse(&r.frequency).expect("checked by DB"),
        due_day: r.due_day,
        next_due_on: r.next_due_on,
        remind_days_before: r.remind_days_before,
        active: r.active,
        note: r.note,
    }))
}

pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    bill: &BillWrite<'_>,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency,
              frequency, due_day, next_due_on, remind_days_before, active, note)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         RETURNING id",
        user_id,
        bill.name,
        bill.category_key,
        bill.account_id,
        bill.amount_minor,
        bill.currency,
        bill.frequency.as_str(),
        bill.due_day,
        bill.next_due_on,
        bill.remind_days_before,
        bill.active,
        bill.note,
    )
    .fetch_one(tx)
    .await
}

pub async fn update(tx: &mut PgConnection, id: Uuid, bill: &BillWrite<'_>) -> sqlx::Result<bool> {
    let done = sqlx::query!(
        "UPDATE recurring_bills
         SET name = $2,
             category_key = $3,
             account_id = $4,
             amount_minor = $5,
             currency = $6,
             frequency = $7,
             due_day = $8,
             next_due_on = $9,
             remind_days_before = $10,
             active = $11,
             note = $12
         WHERE id = $1",
        id,
        bill.name,
        bill.category_key,
        bill.account_id,
        bill.amount_minor,
        bill.currency,
        bill.frequency.as_str(),
        bill.due_day,
        bill.next_due_on,
        bill.remind_days_before,
        bill.active,
        bill.note,
    )
    .execute(tx)
    .await?;
    Ok(done.rows_affected() > 0)
}

pub async fn delete(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    let done = sqlx::query!("DELETE FROM recurring_bills WHERE id = $1", id)
        .execute(tx)
        .await?;
    Ok(done.rows_affected() > 0)
}

/// Returns `false` if the cycle is already handled; one whose payment is void is replaced
/// (decision 0009).
pub async fn record_occurrence(
    tx: &mut PgConnection,
    user_id: Uuid,
    bill_id: Uuid,
    due_on: Date,
    status: &str,
    entry_id: Option<Uuid>,
) -> sqlx::Result<bool> {
    let done = sqlx::query!(
        "INSERT INTO bill_occurrences (user_id, bill_id, due_on, status, entry_id)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id, bill_id, due_on) DO UPDATE
         SET status = excluded.status,
             entry_id = excluded.entry_id,
             acted_at = excluded.acted_at
         WHERE EXISTS (SELECT 1 FROM entries e
                       WHERE e.id = bill_occurrences.entry_id AND e.status = 'void')",
        user_id,
        bill_id,
        due_on,
        status,
        entry_id,
    )
    .execute(tx)
    .await?;
    Ok(done.rows_affected() > 0)
}

pub async fn set_next_due_on(
    tx: &mut PgConnection,
    id: Uuid,
    next_due_on: Date,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE recurring_bills SET next_due_on = $2 WHERE id = $1",
        id,
        next_due_on,
    )
    .execute(tx)
    .await?;
    Ok(())
}
