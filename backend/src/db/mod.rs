pub mod accounts;
pub mod ai_usage;
pub mod audit;
pub mod bills;
pub mod budgets;
pub mod categories;
pub mod counterparties;
pub mod email_tokens;
pub mod entries;
pub mod export;
pub mod forecast;
pub mod fx;
pub mod identities;
pub mod import;
pub mod invites;
pub mod notifications;
pub mod planned_items;
pub mod reports;
pub mod sessions;
pub mod splits;
pub mod users;

use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// Transaction on the API pool, which logs in as the non-owner `cashflow_app` (no SUPERUSER or
/// BYPASSRLS), so RLS applies and cannot be undone from SQL.
pub async fn app_tx(pool: &PgPool) -> sqlx::Result<Transaction<'static, Postgres>> {
    pool.begin().await
}

/// `app_tx` plus `app.user_id`, which the RLS policies on user-owned tables read.
pub async fn user_tx(pool: &PgPool, user_id: Uuid) -> sqlx::Result<Transaction<'static, Postgres>> {
    let mut tx = app_tx(pool).await?;
    sqlx::query("SELECT set_config('app.user_id', $1, true)")
        .bind(user_id.to_string())
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
