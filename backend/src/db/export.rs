//! Database reads for JSON backup and read-only CSV export (decision 0008).
//! Never reads `fx_rates`, `audit_log`, `sessions`, `oauth_identities`, or `password_hash`.

use std::collections::HashMap;

use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::{
    db::users,
    domain::export::{
        CsvRow, EXPORT_VERSION, ExportAccount, ExportBillOccurrence, ExportBudget, ExportCategory,
        ExportCounterparty, ExportDocument, ExportEntry, ExportEntryLink, ExportFxOverride,
        ExportPlannedCashItem, ExportPosting, ExportRecurringBill, ExportSettings,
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

    let budgets = sqlx::query_as!(
        ExportBudget,
        r#"SELECT id, category_key, currency::text AS "currency!", effective_month, amount_minor
           FROM budgets
           ORDER BY effective_month, category_key, currency, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let occ_rows = sqlx::query!(
        "SELECT id, bill_id, due_on, status, entry_id, acted_at
         FROM bill_occurrences
         ORDER BY bill_id, due_on, id",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut occ_by_bill: HashMap<Uuid, Vec<ExportBillOccurrence>> = HashMap::new();
    for o in occ_rows {
        occ_by_bill
            .entry(o.bill_id)
            .or_default()
            .push(ExportBillOccurrence {
                id: o.id,
                due_on: o.due_on,
                status: o.status,
                entry_id: o.entry_id,
                acted_at: o.acted_at,
            });
    }

    let bill_rows = sqlx::query!(
        r#"SELECT id, name, category_key, account_id, amount_minor,
                  currency::text AS "currency!", frequency, due_day,
                  next_due_on, remind_days_before, active, note
           FROM recurring_bills
           ORDER BY created_at, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;
    let recurring_bills = bill_rows
        .into_iter()
        .map(|b| ExportRecurringBill {
            occurrences: occ_by_bill.remove(&b.id).unwrap_or_default(),
            id: b.id,
            name: b.name,
            category_key: b.category_key,
            account_id: b.account_id,
            amount_minor: b.amount_minor,
            currency: b.currency,
            frequency: b.frequency,
            due_day: b.due_day,
            next_due_on: b.next_due_on,
            remind_days_before: b.remind_days_before,
            active: b.active,
            note: b.note,
        })
        .collect();

    let planned_cash_items = sqlx::query_as!(
        ExportPlannedCashItem,
        r#"SELECT id, name, direction, amount_minor, currency::text AS "currency!",
                  frequency, due_day, next_on, ends_on, active, note
           FROM planned_cash_items
           ORDER BY created_at, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;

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
            budgets,
            recurring_bills,
            planned_cash_items,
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
