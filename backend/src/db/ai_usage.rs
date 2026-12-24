//! Atomic per-user daily AI usage quota tracking (decision 0010).

use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

/// Atomically increments today's AI usage counter if it is strictly below `daily_limit`.
/// Returns `true` when a slot was reserved, `false` when the daily quota is exhausted.
pub async fn reserve(
    tx: &mut PgConnection,
    user_id: Uuid,
    usage_date: Date,
    daily_limit: i32,
) -> sqlx::Result<bool> {
    let row = sqlx::query_scalar!(
        "INSERT INTO ai_usage (user_id, usage_date, count)
         VALUES ($1, $2, 1)
         ON CONFLICT (user_id, usage_date) DO UPDATE
         SET count = ai_usage.count + 1
         WHERE ai_usage.count < $3
         RETURNING count",
        user_id,
        usage_date,
        daily_limit,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.is_some())
}

/// Decrements a previously reserved slot after an upstream AI failure or timeout.
pub async fn refund(tx: &mut PgConnection, user_id: Uuid, usage_date: Date) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE ai_usage
         SET count = GREATEST(count - 1, 0)
         WHERE user_id = $1 AND usage_date = $2",
        user_id,
        usage_date,
    )
    .execute(tx)
    .await?;
    Ok(())
}
