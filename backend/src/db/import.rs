//! Transactional, idempotent import of a validated JSON backup (decision 0008).

use std::collections::{HashMap, HashSet};

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    db::users,
    domain::{
        Kind, categories as default_categories,
        import::{ImportSummary, ValidatedImport},
    },
};

pub enum ImportDbError {
    Conflict,
    Validation(&'static str, &'static str),
    Sqlx(sqlx::Error),
}

impl From<sqlx::Error> for ImportDbError {
    fn from(e: sqlx::Error) -> Self {
        Self::Sqlx(e)
    }
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
}

fn is_fk_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .is_some_and(sqlx::error::DatabaseError::is_foreign_key_violation)
}

fn map_write_err(e: sqlx::Error, field: &'static str) -> ImportDbError {
    if is_unique_violation(&e) {
        ImportDbError::Conflict
    } else if is_fk_violation(&e) {
        ImportDbError::Validation(field, "invalid")
    } else {
        ImportDbError::Sqlx(e)
    }
}

/// Imports `data` into `user_id`'s ledger inside a `user_tx`. Never modifies `users` settings.
pub async fn import_ledger(
    tx: &mut PgConnection,
    user_id: Uuid,
    data: &ValidatedImport,
) -> Result<ImportSummary, ImportDbError> {
    users::lock(tx, user_id).await?;

    // Preload RLS-scoped rows for idempotency checks and natural-key remapping.
    let category_rows = sqlx::query!("SELECT key, kind, parent_key FROM user_categories")
        .fetch_all(&mut *tx)
        .await?;
    let mut existing_categories: HashSet<String> = HashSet::with_capacity(category_rows.len());
    let mut expense_category_parents: HashMap<String, Option<String>> = HashMap::new();
    for row in category_rows {
        if row.kind == "expense" {
            expense_category_parents.insert(row.key.clone(), row.parent_key);
        }
        existing_categories.insert(row.key);
    }

    let mut existing_counterparties: HashSet<Uuid> =
        sqlx::query_scalar!("SELECT id FROM counterparties")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();

    let account_rows = sqlx::query!(
        r#"SELECT id, kind, category_key, counterparty_id, currency::text AS "currency!"
           FROM accounts"#
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut existing_account_currency: HashMap<Uuid, String> = HashMap::new();
    let mut category_account_map: HashMap<(String, String, String), Uuid> = HashMap::new();
    let mut person_account_map: HashMap<(String, Uuid, String), Uuid> = HashMap::new();
    for a in account_rows {
        existing_account_currency.insert(a.id, a.currency.clone());
        if let Some(ck) = a.category_key {
            category_account_map.insert((a.kind.clone(), ck, a.currency.clone()), a.id);
        }
        if let Some(cid) = a.counterparty_id {
            person_account_map.insert((a.kind, cid, a.currency), a.id);
        }
    }

    let mut existing_entries: HashSet<Uuid> = sqlx::query_scalar!("SELECT id FROM entries")
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();

    let mut existing_fx_overrides: HashSet<Uuid> =
        sqlx::query_scalar!("SELECT id FROM fx_overrides")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();

    let mut existing_budgets: HashSet<Uuid> = sqlx::query_scalar!("SELECT id FROM budgets")
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();

    let mut existing_bills: HashSet<Uuid> = sqlx::query_scalar!("SELECT id FROM recurring_bills")
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();

    let mut existing_planned_items: HashSet<Uuid> =
        sqlx::query_scalar!("SELECT id FROM planned_cash_items")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();

    let mut summary = ImportSummary::default();

    // 1. Categories (parents ordered before children by domain::import::validate).
    for cat in &data.categories {
        if existing_categories.contains(&cat.key) {
            summary.categories.skipped += 1;
            continue;
        }
        sqlx::query!(
            "INSERT INTO user_categories (user_id, key, kind, parent_key, name, archived)
             VALUES ($1, $2, $3, $4, $5, $6)",
            user_id,
            cat.key,
            cat.kind,
            cat.parent_key,
            cat.name,
            cat.archived,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "categories"))?;
        existing_categories.insert(cat.key.clone());
        if cat.kind == "expense" {
            expense_category_parents.insert(cat.key.clone(), cat.parent_key.clone());
        }
        summary.categories.imported += 1;
    }

    // 2. Counterparties.
    for cp in &data.counterparties {
        if existing_counterparties.contains(&cp.id) {
            summary.counterparties.skipped += 1;
            continue;
        }
        sqlx::query!(
            "INSERT INTO counterparties (id, user_id, name, note, archived)
             VALUES ($1, $2, $3, $4, $5)",
            cp.id,
            user_id,
            cp.name,
            cp.note,
            cp.archived,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "counterparties"))?;
        existing_counterparties.insert(cp.id);
        summary.counterparties.imported += 1;
    }

    // 3. Accounts (parents ordered before children). Remap natural-key duplicates.
    let mut account_id_map: HashMap<Uuid, Uuid> = HashMap::new();
    for acc in &data.accounts {
        if let Some(existing_cur) = existing_account_currency.get(&acc.id) {
            if existing_cur != &acc.currency {
                return Err(ImportDbError::Conflict);
            }
            account_id_map.insert(acc.id, acc.id);
            summary.accounts.skipped += 1;
            continue;
        }
        if let Some(ck) = &acc.category_key
            && let Some(&existing_id) =
                category_account_map.get(&(acc.kind.clone(), ck.clone(), acc.currency.clone()))
        {
            account_id_map.insert(acc.id, existing_id);
            summary.accounts.skipped += 1;
            continue;
        }
        if let Some(cid) = acc.counterparty_id
            && let Some(&existing_id) =
                person_account_map.get(&(acc.kind.clone(), cid, acc.currency.clone()))
        {
            account_id_map.insert(acc.id, existing_id);
            summary.accounts.skipped += 1;
            continue;
        }

        let parent_id = match acc.parent_id {
            Some(pid) => {
                let resolved = account_id_map
                    .get(&pid)
                    .copied()
                    .or_else(|| existing_account_currency.contains_key(&pid).then_some(pid));
                let Some(resolved) = resolved else {
                    return Err(ImportDbError::Validation("accounts", "not_found"));
                };
                Some(resolved)
            }
            None => None,
        };
        if let Some(cid) = acc.counterparty_id
            && !existing_counterparties.contains(&cid)
        {
            return Err(ImportDbError::Validation("accounts", "not_found"));
        }

        sqlx::query!(
            "INSERT INTO accounts (
                id, user_id, name, kind, category_key, parent_id, currency,
                is_cash, counterparty_id, opened_on, archived, sort_order
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
            acc.id,
            user_id,
            acc.name,
            acc.kind,
            acc.category_key,
            parent_id,
            acc.currency,
            acc.is_cash,
            acc.counterparty_id,
            acc.opened_on,
            acc.archived,
            acc.sort_order,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "accounts"))?;

        account_id_map.insert(acc.id, acc.id);
        existing_account_currency.insert(acc.id, acc.currency.clone());
        if let Some(ck) = &acc.category_key {
            category_account_map
                .insert((acc.kind.clone(), ck.clone(), acc.currency.clone()), acc.id);
        }
        if let Some(cid) = acc.counterparty_id {
            person_account_map.insert((acc.kind.clone(), cid, acc.currency.clone()), acc.id);
        }
        summary.accounts.imported += 1;
    }

    // 4. Entries & postings first, keeping links for a second pass so target entries exist.
    let mut pending_links = Vec::new();
    for entry in &data.entries {
        if existing_entries.contains(&entry.id) {
            summary.entries.skipped += 1;
            continue;
        }
        sqlx::query!(
            "INSERT INTO entries (id, user_id, occurred_on, event_type, description, status)
             VALUES ($1, $2, $3, $4, $5, $6)",
            entry.id,
            user_id,
            entry.occurred_on,
            entry.event_type,
            entry.description,
            entry.status,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "entries"))?;

        for p in &entry.postings {
            let target_account_id = account_id_map
                .get(&p.account_id)
                .copied()
                .or_else(|| {
                    existing_account_currency
                        .contains_key(&p.account_id)
                        .then_some(p.account_id)
                })
                .ok_or(ImportDbError::Validation("entries", "not_found"))?;
            let account_cur = existing_account_currency
                .get(&target_account_id)
                .ok_or(ImportDbError::Validation("entries", "not_found"))?;
            if account_cur != &p.currency {
                return Err(ImportDbError::Validation("entries", "currency_mismatch"));
            }

            sqlx::query!(
                "INSERT INTO postings (id, user_id, entry_id, account_id, amount_minor, currency)
                 VALUES ($1, $2, $3, $4, $5, $6)",
                p.id,
                user_id,
                entry.id,
                target_account_id,
                p.amount_minor,
                p.currency,
            )
            .execute(&mut *tx)
            .await
            .map_err(|e| map_write_err(e, "entries"))?;
        }

        existing_entries.insert(entry.id);
        if !entry.links.is_empty() {
            pending_links.push((entry.id, &entry.links));
        }
        summary.entries.imported += 1;
    }

    // 5. Entry links (second pass).
    for (from_id, links) in pending_links {
        for link in links {
            if !existing_entries.contains(&link.to_entry_id) {
                return Err(ImportDbError::Validation("entries", "not_found"));
            }
            sqlx::query!(
                "INSERT INTO entry_links (user_id, from_entry_id, to_entry_id, kind)
                 VALUES ($1, $2, $3, $4)",
                user_id,
                from_id,
                link.to_entry_id,
                link.kind,
            )
            .execute(&mut *tx)
            .await
            .map_err(|e| map_write_err(e, "entries"))?;
        }
    }

    // 6. User's own exchange rate overrides.
    for ov in &data.fx_overrides {
        if existing_fx_overrides.contains(&ov.raw.id) {
            summary.fx_overrides.skipped += 1;
            continue;
        }
        sqlx::query!(
            "INSERT INTO fx_overrides (id, user_id, rate_date, base, quote, rate)
             VALUES ($1, $2, $3, $4, $5, $6)",
            ov.raw.id,
            user_id,
            ov.raw.date,
            ov.raw.from,
            ov.raw.to,
            ov.rate,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "fx_overrides"))?;
        existing_fx_overrides.insert(ov.raw.id);
        summary.fx_overrides.imported += 1;
    }

    // 7. Monthly category budgets (including zero clearing sentinels).
    for b in &data.budgets {
        if existing_budgets.contains(&b.id) {
            summary.budgets.skipped += 1;
            continue;
        }
        let valid_budget_cat = !default_categories::is_system(&b.category_key)
            && (expense_category_parents
                .get(&b.category_key)
                .is_some_and(Option::is_none)
                || default_categories::find(Kind::Expense, &b.category_key)
                    .is_some_and(|c| c.parent.is_none()));
        if !valid_budget_cat {
            return Err(ImportDbError::Validation("budgets", "not_found"));
        }
        sqlx::query!(
            "INSERT INTO budgets (id, user_id, category_key, currency, effective_month, amount_minor)
             VALUES ($1, $2, $3, $4, $5, $6)",
            b.id,
            user_id,
            b.category_key,
            b.currency,
            b.effective_month,
            b.amount_minor,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "budgets"))?;
        existing_budgets.insert(b.id);
        summary.budgets.imported += 1;
    }

    // 8. Recurring bills and their cycle occurrences.
    for bill in &data.recurring_bills {
        if existing_bills.contains(&bill.id) {
            summary.recurring_bills.skipped += 1;
            continue;
        }
        let valid_bill_cat = bill.category_key != "uncategorised"
            && (expense_category_parents.contains_key(&bill.category_key)
                || default_categories::find(Kind::Expense, &bill.category_key).is_some());
        if !valid_bill_cat {
            return Err(ImportDbError::Validation("recurring_bills", "not_found"));
        }
        let target_account_id = match bill.account_id {
            Some(aid) => {
                let resolved = account_id_map
                    .get(&aid)
                    .copied()
                    .or_else(|| existing_account_currency.contains_key(&aid).then_some(aid))
                    .ok_or(ImportDbError::Validation("recurring_bills", "not_found"))?;
                let account_cur = existing_account_currency
                    .get(&resolved)
                    .ok_or(ImportDbError::Validation("recurring_bills", "not_found"))?;
                if account_cur != &bill.currency {
                    return Err(ImportDbError::Validation(
                        "recurring_bills",
                        "currency_mismatch",
                    ));
                }
                Some(resolved)
            }
            None => None,
        };
        sqlx::query!(
            "INSERT INTO recurring_bills (
                id, user_id, name, category_key, account_id, amount_minor, currency,
                frequency, due_day, next_due_on, remind_days_before, active, note
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
            bill.id,
            user_id,
            bill.name,
            bill.category_key,
            target_account_id,
            bill.amount_minor,
            bill.currency,
            bill.frequency,
            bill.due_day,
            bill.next_due_on,
            bill.remind_days_before,
            bill.active,
            bill.note,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "recurring_bills"))?;

        for occ in &bill.occurrences {
            if let Some(entry_id) = occ.entry_id
                && !existing_entries.contains(&entry_id)
            {
                return Err(ImportDbError::Validation("recurring_bills", "not_found"));
            }
            sqlx::query!(
                "INSERT INTO bill_occurrences (id, user_id, bill_id, due_on, status, entry_id, acted_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
                occ.id,
                user_id,
                bill.id,
                occ.due_on,
                occ.status,
                occ.entry_id,
                occ.acted_at,
            )
            .execute(&mut *tx)
            .await
            .map_err(|e| map_write_err(e, "recurring_bills"))?;
        }

        existing_bills.insert(bill.id);
        summary.recurring_bills.imported += 1;
    }

    // 9. Planned cash items for the forecast calendar.
    for item in &data.planned_cash_items {
        if existing_planned_items.contains(&item.id) {
            summary.planned_cash_items.skipped += 1;
            continue;
        }
        sqlx::query!(
            "INSERT INTO planned_cash_items (
                id, user_id, name, direction, amount_minor, currency,
                frequency, due_day, next_on, ends_on, active, note
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
            item.id,
            user_id,
            item.name,
            item.direction,
            item.amount_minor,
            item.currency,
            item.frequency,
            item.due_day,
            item.next_on,
            item.ends_on,
            item.active,
            item.note,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| map_write_err(e, "planned_cash_items"))?;
        existing_planned_items.insert(item.id);
        summary.planned_cash_items.imported += 1;
    }

    Ok(summary)
}

/// Refreshes the planner statistics of the ledger tables, which `cashflow_app` may not do itself.
pub async fn analyze_ledger(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query!("SELECT analyze_ledger()")
        .execute(pool)
        .await?;
    Ok(())
}
