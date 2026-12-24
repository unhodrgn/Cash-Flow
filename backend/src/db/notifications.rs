//! In-app notification persistence and idempotent sync triggers (decision 0009).

use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    db,
    domain::notifications::{
        NotificationPayload, plan_bill_notification, plan_budget_notification, plan_daily_reminder,
    },
};

const LIST_LIMIT: i64 = 50;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NotificationView {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339::option")]
    pub read_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub payload: NotificationPayload,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NotificationList {
    pub unread_count: i64,
    pub items: Vec<NotificationView>,
}

async fn insert_if_missing(
    tx: &mut PgConnection,
    user_id: Uuid,
    payload: &NotificationPayload,
) -> sqlx::Result<()> {
    let json = serde_json::to_value(payload).expect("notification payload serializes");
    sqlx::query!(
        "INSERT INTO notifications (user_id, kind, dedupe_key, payload)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id, dedupe_key) DO UPDATE
         SET payload = EXCLUDED.payload
         WHERE notifications.read_at IS NULL AND notifications.kind = 'bill_due'",
        user_id,
        payload.kind_str(),
        payload.dedupe_key(),
        json,
    )
    .execute(tx)
    .await?;
    Ok(())
}

async fn mark_dedupe_read(tx: &mut PgConnection, dedupe_key: &str) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE notifications SET read_at = now()
         WHERE dedupe_key = $1 AND read_at IS NULL",
        dedupe_key,
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// Evaluates all budgeted categories for `month_start` and inserts any new warning/exceeded alert.
/// When a category reaches `Over`, any unread warning for the same month is marked read.
pub async fn sync_budgets_for_month(
    tx: &mut PgConnection,
    user_id: Uuid,
    month_start: Date,
) -> sqlx::Result<db::budgets::BudgetsReport> {
    let report = db::budgets::report(tx, user_id, month_start).await?;
    for currency in &report.currencies {
        for item in &currency.items {
            let Some(budget) = &item.budget else {
                continue;
            };
            if let Some(payload) = plan_budget_notification(
                &report.month,
                &item.category_key,
                budget,
                &item.spent,
                item.status,
                item.used_percent,
            ) {
                if matches!(payload, NotificationPayload::BudgetExceeded { .. }) {
                    let warn_key = format!(
                        "budget_warning:{}:{}:{}",
                        item.category_key, budget.currency, report.month
                    );
                    mark_dedupe_read(tx, &warn_key).await?;
                }
                insert_if_missing(tx, user_id, &payload).await?;
            }
        }
    }
    Ok(report)
}

/// Idempotent sync for a single user at an explicit local date and hour.
pub async fn sync_for_user_at(
    tx: &mut PgConnection,
    user_id: Uuid,
    today: Date,
    local_hour: i16,
    daily_reminder_enabled: bool,
    daily_reminder_hour: i16,
) -> sqlx::Result<()> {
    let month_start = Date::from_calendar_date(today.year(), today.month(), 1).expect("valid date");
    let _ = sync_budgets_for_month(tx, user_id, month_start).await?;

    let bills = db::bills::list(tx, today).await?;
    for bill in &bills {
        if let Some(payload) = plan_bill_notification(
            bill.id,
            &bill.name,
            &bill.amount,
            bill.active,
            bill.next_due_on,
            bill.remind_days_before,
            today,
        ) {
            if matches!(payload, NotificationPayload::BillOverdue { .. }) {
                let due_key = format!("bill_due:{}:{}", bill.id, bill.next_due_on);
                mark_dedupe_read(tx, &due_key).await?;
            }
            insert_if_missing(tx, user_id, &payload).await?;
        }
    }

    if daily_reminder_enabled && local_hour >= daily_reminder_hour {
        let has_entry_today = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT 1 FROM entries WHERE occurred_on = $1 AND status <> 'void'
               ) AS "exists!""#,
            today,
        )
        .fetch_one(&mut *tx)
        .await?;
        if let Some(payload) = plan_daily_reminder(
            daily_reminder_enabled,
            daily_reminder_hour,
            local_hour,
            today,
            has_entry_today,
        ) {
            insert_if_missing(tx, user_id, &payload).await?;
        }
    }

    Ok(())
}

/// Idempotent sync using Postgres `AT TIME ZONE` for the user's configured timezone.
pub async fn sync_for_user(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<()> {
    let row = sqlx::query!(
        r#"SELECT (now() AT TIME ZONE timezone)::date AS "today!",
                  EXTRACT(HOUR FROM (now() AT TIME ZONE timezone))::smallint AS "local_hour!",
                  daily_reminder_enabled,
                  daily_reminder_hour
           FROM users
           WHERE id = $1 AND deleted_at IS NULL
           FOR NO KEY UPDATE"#,
        user_id,
    )
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(r) = row {
        sync_for_user_at(
            tx,
            user_id,
            r.today,
            r.local_hour,
            r.daily_reminder_enabled,
            r.daily_reminder_hour,
        )
        .await?;
    }
    Ok(())
}

/// Marks any unread due/overdue notification for the given bill cycle as read.
pub async fn mark_bill_cycle_read(
    tx: &mut PgConnection,
    bill_id: Uuid,
    due_on: Date,
) -> sqlx::Result<()> {
    let due_key = format!("bill_due:{bill_id}:{due_on}");
    let overdue_key = format!("bill_overdue:{bill_id}:{due_on}");
    sqlx::query!(
        "UPDATE notifications SET read_at = now()
         WHERE dedupe_key IN ($1, $2) AND read_at IS NULL",
        due_key,
        overdue_key,
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// Deletes the due/overdue notifications of a cycle whose payment is void, so that the next
/// sync raises the reminder again (decision 0009).
pub async fn clear_voided_bill_cycle(
    tx: &mut PgConnection,
    bill_id: Uuid,
    due_on: Date,
) -> sqlx::Result<()> {
    let due_key = format!("bill_due:{bill_id}:{due_on}");
    let overdue_key = format!("bill_overdue:{bill_id}:{due_on}");
    sqlx::query!(
        "DELETE FROM notifications
         WHERE dedupe_key IN ($1, $2)
           AND EXISTS (SELECT 1 FROM bill_occurrences bo
                       JOIN entries e ON e.id = bo.entry_id
                       WHERE bo.bill_id = $3 AND bo.due_on = $4 AND e.status = 'void')",
        due_key,
        overdue_key,
        bill_id,
        due_on,
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// After voiding `entry_id`: clears the cycle it paid, if the bill is due on that cycle now.
pub async fn clear_cycle_paid_by(tx: &mut PgConnection, entry_id: Uuid) -> sqlx::Result<()> {
    let cycle = sqlx::query!(
        "SELECT b.id, b.next_due_on
         FROM bill_occurrences bo
         JOIN recurring_bills b ON b.id = bo.bill_id AND b.next_due_on = bo.due_on
         WHERE bo.entry_id = $1",
        entry_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(c) = cycle {
        clear_voided_bill_cycle(tx, c.id, c.next_due_on).await?;
    }
    Ok(())
}

/// Marks all unread due/overdue notifications for `bill_id` across any cycle as read.
pub async fn mark_bill_read(tx: &mut PgConnection, bill_id: Uuid) -> sqlx::Result<()> {
    let due_prefix = format!("bill_due:{bill_id}:%");
    let overdue_prefix = format!("bill_overdue:{bill_id}:%");
    sqlx::query!(
        "UPDATE notifications SET read_at = now()
         WHERE (dedupe_key LIKE $1 OR dedupe_key LIKE $2) AND read_at IS NULL",
        due_prefix,
        overdue_prefix,
    )
    .execute(tx)
    .await?;
    Ok(())
}

fn decode_view(
    id: Uuid,
    read_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
    payload: Value,
) -> sqlx::Result<NotificationView> {
    let payload: NotificationPayload =
        serde_json::from_value(payload).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
    Ok(NotificationView {
        id,
        read_at,
        created_at,
        payload,
    })
}

pub async fn list(tx: &mut PgConnection) -> sqlx::Result<NotificationList> {
    let unread_count = sqlx::query_scalar!(
        r#"SELECT count(*)::bigint AS "count!" FROM notifications WHERE read_at IS NULL"#
    )
    .fetch_one(&mut *tx)
    .await?;

    let rows = sqlx::query!(
        "SELECT id, read_at, created_at, payload
         FROM notifications
         ORDER BY created_at DESC, id DESC
         LIMIT $1",
        LIST_LIMIT,
    )
    .fetch_all(tx)
    .await?;

    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        items.push(decode_view(r.id, r.read_at, r.created_at, r.payload)?);
    }

    Ok(NotificationList {
        unread_count,
        items,
    })
}

pub async fn mark_read(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<NotificationView>> {
    let row = sqlx::query!(
        "UPDATE notifications
         SET read_at = COALESCE(read_at, now())
         WHERE id = $1
         RETURNING id, read_at, created_at, payload",
        id,
    )
    .fetch_optional(tx)
    .await?;
    row.map(|r| decode_view(r.id, r.read_at, r.created_at, r.payload))
        .transpose()
}

/// Marks all unread split notifications referencing `proposal_id` as read.
pub async fn mark_split_notifications_read(
    tx: &mut PgConnection,
    proposal_id: Uuid,
) -> sqlx::Result<()> {
    let pid = proposal_id.to_string();
    sqlx::query!(
        "UPDATE notifications SET read_at = now()
         WHERE read_at IS NULL
           AND kind IN ('split_received', 'split_updated', 'split_voided')
           AND payload->>'proposal_id' = $1",
        pid,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn mark_all_read(tx: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query!("UPDATE notifications SET read_at = now() WHERE read_at IS NULL")
        .execute(tx)
        .await?;
    Ok(())
}
