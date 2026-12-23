//! The reports (design §9): sums of postings, without void entries, each currency on its own.

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::Money;

/// The rows of the cash-flow table in its order, as the view `cash_flow_lines` names them: up to
/// `AdjustmentIn` money in, then money out.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum CashRow {
    Income,
    Collected,
    Borrowed,
    Refund,
    DepositReturned,
    ExchangeIn,
    TransferIn,
    AdjustmentIn,
    Expense,
    CardPayment,
    Lent,
    Repaid,
    DepositPaid,
    ExchangeOut,
    TransferOut,
    AdjustmentOut,
}

/// The managed cash of one currency in a period: `closing` = `opening` + `accounts_added` + `net`.
#[derive(Serialize, ToSchema)]
pub struct CashFlow {
    pub currency: String,
    /// With the opening balances dated on the first day.
    pub opening: Money,
    /// The opening balances dated later in the period.
    pub accounts_added: Money,
    pub inflow: Money,
    pub outflow: Money,
    pub net: Money,
    pub closing: Money,
    pub rows: Vec<CashFlowRow>,
}

#[derive(Serialize, ToSchema)]
pub struct CashFlowRow {
    pub row: CashRow,
    /// Of `income` its source, of `expense` its top-level category.
    pub category_key: Option<String>,
    /// Always above 0; the row says if the money came in or went out.
    pub amount: Money,
}

/// One item for each currency with managed cash, the base currency first. Both dates count.
/// One statement, so no figure is read before and another after an edit.
pub async fn cash_flow(
    tx: &mut PgConnection,
    user_id: Uuid,
    from: Date,
    to: Date,
) -> sqlx::Result<Vec<CashFlow>> {
    let rows = sqlx::query!(
        r#"WITH cash AS (
               SELECT a.currency,
                      sum(p.amount_minor) FILTER (
                          WHERE e.occurred_on < $2
                             OR (e.occurred_on = $2 AND e.event_type = 'opening_balance')) AS opening,
                      sum(p.amount_minor) FILTER (
                          WHERE e.occurred_on > $2 AND e.event_type = 'opening_balance') AS added,
                      sum(p.amount_minor) AS closing
               FROM accounts a
               LEFT JOIN (postings p JOIN entries e ON e.id = p.entry_id
                              AND e.status <> 'void' AND e.occurred_on <= $3)
                   ON p.account_id = a.id
               WHERE a.is_cash
               GROUP BY a.currency
           ), lines AS (
               SELECT currency, cash_row, COALESCE(parent_key, category_key) AS category_key,
                      sum(amount_minor) AS amount
               FROM cash_flow_lines WHERE occurred_on BETWEEN $2 AND $3
               GROUP BY 1, 2, 3
           )
           SELECT c.currency::text AS "currency!",
                  COALESCE(c.opening, 0)::bigint AS "opening!",
                  COALESCE(c.added, 0)::bigint AS "added!",
                  COALESCE(c.closing, 0)::bigint AS "closing!",
                  l.cash_row AS "cash_row?: CashRow", l.category_key AS "category_key?",
                  COALESCE(l.amount, 0)::bigint AS "amount!"
           FROM cash c LEFT JOIN lines l ON l.currency = c.currency
           ORDER BY c.currency <> (SELECT base_currency FROM users WHERE id = $1), c.currency,
                    abs(l.amount) DESC, l.category_key"#,
        user_id,
        from,
        to,
    )
    .fetch_all(tx)
    .await?;
    let reports = rows.chunk_by(|a, b| a.currency == b.currency).map(|rows| {
        let first = &rows[0];
        let money = |amount_minor: i64| Money {
            amount_minor,
            currency: first.currency.clone(),
        };
        let inflow = rows.iter().map(|r| r.amount.max(0)).sum();
        let outflow = rows.iter().map(|r| (-r.amount).max(0)).sum();
        let mut table: Vec<CashFlowRow> = rows
            .iter()
            .filter_map(|r| {
                Some(CashFlowRow {
                    row: r.cash_row?,
                    category_key: r.category_key.clone(),
                    amount: money(r.amount.abs()),
                })
            })
            .collect();
        // Stable, so the largest stays first within a row.
        table.sort_by_key(|r| r.row);
        CashFlow {
            currency: first.currency.clone(),
            opening: money(first.opening),
            accounts_added: money(first.added),
            inflow: money(inflow),
            outflow: money(outflow),
            net: money(inflow - outflow),
            closing: money(first.closing),
            rows: table,
        }
    });
    Ok(reports.collect())
}

/// What the user spent on themselves in a period, refunds taken off.
#[derive(Serialize, ToSchema)]
pub struct Consumption {
    pub currency: String,
    pub total: Money,
    /// Top-level ones only, the largest first; their totals add up to `total`.
    pub categories: Vec<CategoryTotal>,
}

#[derive(Serialize, ToSchema)]
pub struct CategoryTotal {
    pub key: String,
    /// `own` and the children.
    pub total: Money,
    /// Put directly on this category.
    pub own: Money,
    pub children: Vec<ChildTotal>,
}

#[derive(Serialize, ToSchema)]
pub struct ChildTotal {
    pub key: String,
    pub total: Money,
}

/// One item for each currency spent in, the base currency first. Both dates count.
pub async fn consumption(
    tx: &mut PgConnection,
    user_id: Uuid,
    from: Date,
    to: Date,
) -> sqlx::Result<Vec<Consumption>> {
    let rows = sqlx::query!(
        r#"SELECT a.currency::text AS "currency!", a.category_key AS "key!",
                  parent.category_key AS "parent_key?", sum(p.amount_minor)::bigint AS "amount!"
           FROM entries e
           JOIN postings p ON p.entry_id = e.id
           JOIN accounts a ON a.id = p.account_id
           LEFT JOIN accounts parent ON parent.id = a.parent_id
           WHERE a.kind = 'expense' AND e.status <> 'void' AND e.occurred_on BETWEEN $2 AND $3
           GROUP BY a.currency, a.category_key, parent.category_key
           ORDER BY a.currency <> (SELECT base_currency FROM users WHERE id = $1), a.currency,
                    sum(p.amount_minor) DESC, a.category_key"#,
        user_id,
        from,
        to,
    )
    .fetch_all(tx)
    .await?;
    let reports = rows.chunk_by(|a, b| a.currency == b.currency).map(|rows| {
        let money = |amount_minor: i64| Money {
            amount_minor,
            currency: rows[0].currency.clone(),
        };
        let mut categories = Vec::<CategoryTotal>::new();
        for r in rows {
            let key = r.parent_key.as_ref().unwrap_or(&r.key);
            let at = categories.iter().position(|c| c.key == *key);
            let at = at.unwrap_or_else(|| {
                categories.push(CategoryTotal {
                    key: key.clone(),
                    total: money(0),
                    own: money(0),
                    children: Vec::new(),
                });
                categories.len() - 1
            });
            let category = &mut categories[at];
            category.total.amount_minor += r.amount;
            if r.parent_key.is_some() {
                category.children.push(ChildTotal {
                    key: r.key.clone(),
                    total: money(r.amount),
                });
            } else {
                category.own = money(r.amount);
            }
        }
        categories.sort_by(|a, b| {
            let by_amount = b.total.amount_minor.cmp(&a.total.amount_minor);
            by_amount.then_with(|| a.key.cmp(&b.key))
        });
        Consumption {
            currency: rows[0].currency.clone(),
            total: money(rows.iter().map(|r| r.amount).sum()),
            categories,
        }
    });
    Ok(reports.collect())
}

/// The groups of the balance sheet in its order: up to `OtherAssets` assets, then liabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Group {
    /// Managed cash.
    Cash,
    Receivables,
    Deposits,
    /// Also bank accounts, cash and wallets outside managed cash.
    OtherAssets,
    Cards,
    Loans,
    Payables,
}

/// `net_worth` = `assets` - `liabilities`.
#[derive(Serialize, ToSchema)]
pub struct BalanceSheet {
    pub currency: String,
    /// Those with a line.
    pub groups: Vec<BalanceGroup>,
    pub assets: Money,
    pub liabilities: Money,
    pub net_worth: Money,
}

#[derive(Serialize, ToSchema)]
pub struct BalanceGroup {
    pub group: Group,
    pub total: Money,
    pub lines: Vec<BalanceLine>,
}

#[derive(Serialize, ToSchema)]
pub struct BalanceLine {
    /// Of a person in `receivables` and `payables`, else of an account.
    pub id: Uuid,
    pub name: String,
    /// The shown amount, never 0: of a debt, what is owed; below 0 for an overpaid card or an overdrawn account.
    pub amount: Money,
}

/// What the user owned and owed at the end of `on`: one item for each currency with a balance, the
/// base currency first.
pub async fn balance_sheet(
    tx: &mut PgConnection,
    user_id: Uuid,
    on: Date,
) -> sqlx::Result<Vec<BalanceSheet>> {
    // A person's two accounts are one line, their net (decision 0003, Q11).
    let mut rows = sqlx::query!(
        r#"SELECT a.currency::text AS "currency!", COALESCE(c.id, a.id) AS "id!",
                  COALESCE(c.name, a.name) AS "name!",
                  CASE WHEN c.id IS NOT NULL THEN 'receivables'
                       WHEN a.is_cash THEN 'cash'
                       WHEN a.kind = 'deposit' THEN 'deposits'
                       WHEN a.kind = 'credit_card' THEN 'cards'
                       WHEN a.kind = 'loan' THEN 'loans'
                       ELSE 'other_assets'
                  END AS "group!: Group",
                  sum(p.amount_minor)::bigint AS "amount!"
           FROM accounts a
           JOIN postings p ON p.account_id = a.id
           JOIN entries e ON e.id = p.entry_id
           LEFT JOIN counterparties c ON c.id = a.counterparty_id
           WHERE a.kind NOT IN ('income', 'expense', 'equity')
             AND e.status <> 'void' AND e.occurred_on <= $2
           GROUP BY 1, 2, 3, 4, a.currency, c.name
           HAVING sum(p.amount_minor) <> 0
           ORDER BY a.currency <> (SELECT base_currency FROM users WHERE id = $1), a.currency,
                    c.name, min(a.created_at), 2"#,
        user_id,
        on,
    )
    .fetch_all(tx)
    .await?;
    for r in &mut rows {
        if r.group == Group::Receivables && r.amount < 0 {
            r.group = Group::Payables;
        }
        if r.group > Group::OtherAssets {
            r.amount = -r.amount;
        }
    }
    let sheets = rows
        .chunk_by_mut(|a, b| a.currency == b.currency)
        .map(|rows| {
            // Stable, so lines keep their order within a group.
            rows.sort_by_key(|r| r.group);
            let money = |amount_minor: i64| Money {
                amount_minor,
                currency: rows[0].currency.clone(),
            };
            let groups = rows
                .chunk_by(|a, b| a.group == b.group)
                .map(|lines| BalanceGroup {
                    group: lines[0].group,
                    total: money(lines.iter().map(|l| l.amount).sum()),
                    lines: lines
                        .iter()
                        .map(|l| BalanceLine {
                            id: l.id,
                            name: l.name.clone(),
                            amount: money(l.amount),
                        })
                        .collect(),
                });
            let (owned, owed): (Vec<_>, Vec<_>) =
                rows.iter().partition(|r| r.group <= Group::OtherAssets);
            let assets = owned.iter().map(|r| r.amount).sum();
            let liabilities = owed.iter().map(|r| r.amount).sum();
            BalanceSheet {
                currency: rows[0].currency.clone(),
                groups: groups.collect(),
                assets: money(assets),
                liabilities: money(liabilities),
                net_worth: money(assets - liabilities),
            }
        });
    Ok(sheets.collect())
}
