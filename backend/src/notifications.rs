//! Hourly background sync generating in-app notifications per live user (decision 0009).

use std::time::Duration;

use sqlx::PgPool;

use crate::db;

const INTERVAL: Duration = Duration::from_secs(3600);

/// Runs notification sync for every live user, each inside their own RLS-scoped transaction.
pub async fn sync_all(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let mut tx = db::app_tx(pool).await?;
    let _ = db::sessions::prune_expired(&mut tx).await?;
    let user_ids: Vec<uuid::Uuid> =
        sqlx::query_scalar!("SELECT id FROM users WHERE deleted_at IS NULL")
            .fetch_all(&mut *tx)
            .await?;
    tx.commit().await?;

    let mut synced = 0;
    for user_id in user_ids {
        match async {
            let mut utx = db::user_tx(pool, user_id).await?;
            db::notifications::sync_for_user(&mut utx, user_id).await?;
            let _ = db::splits::prune_inactive_invites(&mut utx).await?;
            utx.commit().await
        }
        .await
        {
            Ok(()) => synced += 1,
            Err(e) => {
                tracing::warn!(%user_id, error = %e, "notification sync failed for user");
            }
        }
    }
    Ok(synced)
}

pub async fn run(pool: PgPool) {
    let mut ticker = tokio::time::interval(INTERVAL);
    loop {
        ticker.tick().await;
        match sync_all(&pool).await {
            Ok(count) => tracing::debug!(users = count, "notifications synced"),
            Err(e) => tracing::warn!(error = %e, "notification sync batch failed"),
        }
    }
}
