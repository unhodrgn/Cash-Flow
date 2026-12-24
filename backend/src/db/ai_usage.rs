//! Atomic per-user daily AI usage quota tracking (decision 0010).

use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

use crate::{
    db,
    domain::{
        Kind,
        nl_parser::{ContextAccount, ContextCategory, ContextPerson, ParseContext},
    },
};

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

/// Loads minimal RLS-scoped context for natural-language parsing: never reads balances,
/// past entries, email, or display name.
pub async fn load_parse_context(
    tx: &mut PgConnection,
    user_id: Uuid,
) -> sqlx::Result<ParseContext> {
    let user = sqlx::query!(
        r#"SELECT (now() AT TIME ZONE timezone)::date AS "today!",
                  base_currency::text AS "base_currency!",
                  locale
           FROM users
           WHERE id = $1"#,
        user_id,
    )
    .fetch_one(&mut *tx)
    .await?;

    let account_rows = sqlx::query!(
        r#"SELECT id, name AS "name!", kind, currency::text AS "currency!"
           FROM accounts
           WHERE opened_on IS NOT NULL AND NOT archived
           ORDER BY sort_order, created_at, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;
    let accounts = account_rows
        .into_iter()
        .filter_map(|r| {
            Some(ContextAccount {
                id: r.id,
                name: r.name,
                kind: Kind::parse(&r.kind)?,
                currency: r.currency,
            })
        })
        .collect();

    let categories = db::categories::list(&mut *tx)
        .await?
        .into_iter()
        .filter(|c| !c.archived && c.key != "uncategorised")
        .filter_map(|c| {
            Some(ContextCategory {
                key: c.key,
                kind: Kind::parse(&c.kind)?,
                label: c.name,
            })
        })
        .collect();

    let people_rows =
        sqlx::query!("SELECT id, name FROM counterparties WHERE NOT archived ORDER BY name, id")
            .fetch_all(&mut *tx)
            .await?;
    let people = people_rows
        .into_iter()
        .map(|r| ContextPerson {
            id: r.id,
            name: r.name,
        })
        .collect();

    Ok(ParseContext {
        today: user.today,
        base_currency: user.base_currency,
        locale: user.locale,
        accounts,
        categories,
        people,
    })
}
