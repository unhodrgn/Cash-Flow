//! Effective-month category budgets joined with own consumption (decision 0009).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    db::{
        self,
        reports::{CategoryTotal, ChildTotal},
    },
    domain::{
        Money,
        budgets::{BudgetStatus, evaluate_budget, format_month, month_bounds},
    },
};

#[derive(Serialize, ToSchema)]
pub struct BudgetsReport {
    /// `YYYY-MM`.
    pub month: String,
    /// Base currency first, then alphabetically.
    pub currencies: Vec<CurrencyBudget>,
}

#[derive(Serialize, ToSchema)]
pub struct CurrencyBudget {
    pub currency: String,
    pub total_budget: Money,
    pub total_spent: Money,
    /// `None` when no category in this currency has an active budget.
    pub total_remaining: Option<Money>,
    /// `None` when no category in this currency has an active budget.
    pub total_used_percent: Option<i64>,
    pub items: Vec<BudgetItem>,
}

#[derive(Serialize, ToSchema)]
pub struct BudgetItem {
    pub category_key: String,
    pub budget: Option<Money>,
    /// The `YYYY-MM` row where the active budget took effect.
    pub effective_month: Option<String>,
    pub spent: Money,
    pub own: Money,
    pub children: Vec<ChildTotal>,
    pub remaining: Option<Money>,
    pub used_percent: Option<i64>,
    pub status: BudgetStatus,
}

struct ActiveBudget {
    effective_month: Date,
    amount_minor: i64,
}

/// Returns budget-vs-actual for `month_start` (must be the first day of a month).
pub async fn report(
    tx: &mut PgConnection,
    user_id: Uuid,
    month_start: Date,
) -> sqlx::Result<BudgetsReport> {
    let base = db::users::me(tx, user_id).await?.base_currency;
    let budget_rows = sqlx::query!(
        r#"SELECT DISTINCT ON (category_key, currency)
                  category_key,
                  currency::text AS "currency!",
                  effective_month,
                  amount_minor
           FROM budgets
           WHERE effective_month <= $1
           ORDER BY category_key, currency, effective_month DESC"#,
        month_start,
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut active: BTreeMap<String, BTreeMap<String, ActiveBudget>> = BTreeMap::new();
    for r in budget_rows {
        if r.amount_minor > 0 {
            active.entry(r.currency).or_default().insert(
                r.category_key,
                ActiveBudget {
                    effective_month: r.effective_month,
                    amount_minor: r.amount_minor,
                },
            );
        }
    }

    let (from, to) = month_bounds(month_start);
    let consumption = db::reports::consumption_by_currency(tx, user_id, from, to).await?;
    let mut spent_by_currency: BTreeMap<String, BTreeMap<String, CategoryTotal>> = BTreeMap::new();
    for c in consumption {
        let map = spent_by_currency.entry(c.currency).or_default();
        for cat in c.categories {
            map.insert(cat.key.clone(), cat);
        }
    }

    let mut currency_codes: Vec<String> = active
        .keys()
        .chain(spent_by_currency.keys())
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    currency_codes.sort_by(|a, b| (a != &base).cmp(&(b != &base)).then_with(|| a.cmp(b)));

    let mut currencies = Vec::with_capacity(currency_codes.len());
    for currency in currency_codes {
        let money = |amount_minor: i64| Money {
            amount_minor,
            currency: currency.clone(),
        };
        let mut currency_budgets = active.remove(&currency).unwrap_or_default();
        let mut currency_spent = spent_by_currency.remove(&currency).unwrap_or_default();

        let keys: BTreeSet<String> = currency_budgets
            .keys()
            .chain(currency_spent.keys())
            .cloned()
            .collect();

        let mut total_budget = 0_i64;
        let mut total_spent = 0_i64;
        let mut items = Vec::with_capacity(keys.len());

        for key in keys {
            let active_budget = currency_budgets.remove(&key);
            let spent_cat = currency_spent.remove(&key);
            let spent_minor = spent_cat.as_ref().map_or(0, |c| c.total.amount_minor);
            let own = spent_cat
                .as_ref()
                .map_or_else(|| money(0), |c| c.own.clone());
            let children = spent_cat.map_or_else(Vec::new, |c| c.children);
            let budget_minor = active_budget.as_ref().map(|b| b.amount_minor);
            if let Some(b) = budget_minor {
                total_budget = total_budget.saturating_add(b);
            }
            total_spent = total_spent.saturating_add(spent_minor);
            let eval = evaluate_budget(budget_minor, spent_minor);
            items.push(BudgetItem {
                category_key: key,
                budget: budget_minor.map(money),
                effective_month: active_budget.map(|b| format_month(b.effective_month)),
                spent: money(spent_minor),
                own,
                children,
                remaining: eval.remaining_minor.map(money),
                used_percent: eval.used_percent,
                status: eval.status,
            });
        }

        // Budgeted items first (largest budget first), then unbudgeted (largest spent first).
        items.sort_by(|a, b| {
            let a_unbudgeted = a.budget.is_none();
            let b_unbudgeted = b.budget.is_none();
            a_unbudgeted
                .cmp(&b_unbudgeted)
                .then_with(|| {
                    if a_unbudgeted {
                        b.spent.amount_minor.cmp(&a.spent.amount_minor)
                    } else {
                        let a_amt = a.budget.as_ref().map_or(0, |m| m.amount_minor);
                        let b_amt = b.budget.as_ref().map_or(0, |m| m.amount_minor);
                        b_amt.cmp(&a_amt)
                    }
                })
                .then_with(|| a.category_key.cmp(&b.category_key))
        });

        let total_eval = evaluate_budget((total_budget > 0).then_some(total_budget), total_spent);
        currencies.push(CurrencyBudget {
            currency: currency.clone(),
            total_budget: money(total_budget),
            total_spent: money(total_spent),
            total_remaining: total_eval.remaining_minor.map(money),
            total_used_percent: total_eval.used_percent,
            items,
        });
    }

    Ok(BudgetsReport {
        month: format_month(month_start),
        currencies,
    })
}

/// Inserts or updates a budget amount effective starting on `month_start`.
pub async fn upsert(
    tx: &mut PgConnection,
    user_id: Uuid,
    category_key: &str,
    currency: &str,
    month_start: Date,
    amount_minor: i64,
) -> sqlx::Result<()> {
    sqlx::query!(
        "INSERT INTO budgets (user_id, category_key, currency, effective_month, amount_minor)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id, category_key, currency, effective_month)
         DO UPDATE SET amount_minor = EXCLUDED.amount_minor",
        user_id,
        category_key,
        currency,
        month_start,
        amount_minor,
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// Clears a budget starting at `month_start`: writes a `0` sentinel when an earlier active row
/// exists (preserving history), or deletes the row at `month_start` otherwise.
pub async fn clear(
    tx: &mut PgConnection,
    user_id: Uuid,
    category_key: &str,
    currency: &str,
    month_start: Date,
) -> sqlx::Result<()> {
    let prior = sqlx::query_scalar!(
        "SELECT amount_minor
         FROM budgets
         WHERE category_key = $1 AND currency = $2 AND effective_month < $3
         ORDER BY effective_month DESC
         LIMIT 1",
        category_key,
        currency,
        month_start,
    )
    .fetch_optional(&mut *tx)
    .await?;

    if prior.is_some_and(|amount| amount > 0) {
        upsert(tx, user_id, category_key, currency, month_start, 0).await
    } else {
        sqlx::query!(
            "DELETE FROM budgets
             WHERE category_key = $1 AND currency = $2 AND effective_month = $3",
            category_key,
            currency,
            month_start,
        )
        .execute(&mut *tx)
        .await?;
        Ok(())
    }
}
