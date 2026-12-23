//! Database reads for JSON backup and read-only CSV export (decision 0008).
//! Never reads `fx_rates`, `audit_log`, `sessions`, `oauth_identities`, or `password_hash`.

use std::collections::HashMap;

use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::{
    db::users,
    domain::export::{
        CsvRow, EXPORT_VERSION, ExportAccount, ExportCategory, ExportCounterparty, ExportDocument,
        ExportEntry, ExportEntryLink, ExportFxOverride, ExportPosting, ExportSettings,
    },
};

/// Reads the signed-in user's full ledger backup inside a `user_tx` transaction.
pub async fn export_json(
    tx: &mut PgConnection,
    user_id: Uuid,
) -> sqlx::Result<(Date, ExportDocument)> {
    let today = users::today(tx, user_id).await?;

    let settings = sqlx::query_as!(
        ExportSettings,
        r#"SELECT display_name, locale, base_currency::text AS "base_currency!", timezone
           FROM users WHERE id = $1"#,
        user_id,
    )
    .fetch_one(&mut *tx)
    .await?;

    let categories = sqlx::query_as!(
        ExportCategory,
        r#"SELECT key, kind, parent_key, name, archived
           FROM user_categories
           ORDER BY (parent_key IS NOT NULL), kind, created_at, key"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let counterparties = sqlx::query_as!(
        ExportCounterparty,
        "SELECT id, name, note, archived
         FROM counterparties
         ORDER BY name, id",
    )
    .fetch_all(&mut *tx)
    .await?;

    let accounts = sqlx::query_as!(
        ExportAccount,
        r#"SELECT id, name, kind, category_key, parent_id, currency::text AS "currency!",
                  is_cash, counterparty_id, opened_on, archived, sort_order
           FROM accounts
           ORDER BY (parent_id IS NOT NULL), sort_order, created_at, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let entry_rows = sqlx::query!(
        "SELECT id, occurred_on, event_type, description, status
         FROM entries
         ORDER BY occurred_on, created_at, id",
    )
    .fetch_all(&mut *tx)
    .await?;

    let posting_rows = sqlx::query!(
        r#"SELECT id, entry_id, account_id, amount_minor, currency::text AS "currency!"
           FROM postings
           ORDER BY entry_id, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut postings_by_entry: HashMap<Uuid, Vec<ExportPosting>> = HashMap::new();
    for p in posting_rows {
        postings_by_entry
            .entry(p.entry_id)
            .or_default()
            .push(ExportPosting {
                id: p.id,
                account_id: p.account_id,
                amount_minor: p.amount_minor,
                currency: p.currency,
            });
    }

    let link_rows = sqlx::query!(
        "SELECT from_entry_id, to_entry_id, kind
         FROM entry_links
         ORDER BY from_entry_id, to_entry_id, kind",
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut links_by_entry: HashMap<Uuid, Vec<ExportEntryLink>> = HashMap::new();
    for l in link_rows {
        links_by_entry
            .entry(l.from_entry_id)
            .or_default()
            .push(ExportEntryLink {
                to_entry_id: l.to_entry_id,
                kind: l.kind,
            });
    }

    let entries = entry_rows
        .into_iter()
        .map(|e| ExportEntry {
            postings: postings_by_entry.remove(&e.id).unwrap_or_default(),
            links: links_by_entry.remove(&e.id).unwrap_or_default(),
            id: e.id,
            occurred_on: e.occurred_on,
            event_type: e.event_type,
            description: e.description,
            status: e.status,
        })
        .collect();

    let fx_rows = sqlx::query!(
        r#"SELECT id, rate_date AS date, base::text AS "from!", quote::text AS "to!", rate
           FROM fx_overrides
           ORDER BY rate_date, created_at, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let fx_overrides = fx_rows
        .into_iter()
        .map(|r| ExportFxOverride {
            id: r.id,
            date: r.date,
            from: r.from,
            to: r.to,
            rate: r.rate.normalize().to_string(),
        })
        .collect();

    Ok((
        today,
        ExportDocument {
            version: EXPORT_VERSION,
            exported_at: OffsetDateTime::now_utc(),
            settings,
            categories,
            counterparties,
            accounts,
            entries,
            fx_overrides,
        },
    ))
}

/// Reads non-void postings as flat rows for read-only CSV export inside a `user_tx` transaction.
pub async fn csv_rows(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<(Date, Vec<CsvRow>)> {
    let today = users::today(tx, user_id).await?;
    let rows = sqlx::query_as!(
        CsvRow,
        r#"SELECT e.occurred_on,
                  e.id AS entry_id,
                  e.event_type,
                  e.status,
                  e.description,
                  COALESCE(a.name, uc.name, c.name, a.category_key, '') AS "account!",
                  a.kind AS account_kind,
                  a.category_key,
                  c.name AS "counterparty?",
                  p.currency::text AS "currency!",
                  p.amount_minor
           FROM postings p
           JOIN entries e ON e.id = p.entry_id AND e.user_id = p.user_id
           JOIN accounts a ON a.id = p.account_id AND a.user_id = p.user_id
           LEFT JOIN counterparties c ON c.id = a.counterparty_id AND c.user_id = a.user_id
           LEFT JOIN user_categories uc
             ON uc.user_id = a.user_id AND uc.key = a.category_key AND uc.kind = a.kind
           WHERE e.status <> 'void'
           ORDER BY e.occurred_on, e.created_at, e.id, p.id"#,
    )
    .fetch_all(&mut *tx)
    .await?;
    Ok((today, rows))
}
