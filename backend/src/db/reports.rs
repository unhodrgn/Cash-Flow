//! The reports (design §9): sums of postings, without void entries, each currency on its own.

use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::Money;

/// The rows of the cash-flow table in its order, as the view `cash_flow_lines` names them: up to
/// `AdjustmentIn` money in, then money out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ToSchema, sqlx::Type)]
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
