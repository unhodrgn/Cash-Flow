//! The reports (design §9): sums of postings, without void entries, each currency on its own,
//! plus an optional converted total in the user's base currency.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    db::{
        self,
        fx::{Rate, RateView},
    },
    domain::{MAX_AMOUNT_MINOR, Money, fx::convert},
};

fn checked_money(amount_minor: i64, currency: &str) -> Option<Money> {
    (amount_minor.unsigned_abs() <= MAX_AMOUNT_MINOR.unsigned_abs()).then(|| Money {
        amount_minor,
        currency: currency.into(),
    })
}

/// Rates from each foreign currency in `currencies` to `base` on `on`.
/// `None` when every currency is already `base` (or empty) or when any needed rate is missing.
pub(crate) async fn lookup_rates(
    tx: &mut PgConnection,
    currencies: &[&str],
    base: &str,
    on: Date,
) -> sqlx::Result<Option<Vec<Rate>>> {
    if currencies.iter().all(|&c| c == base) {
        return Ok(None);
    }
    let mut rates = Vec::new();
    for &currency in currencies {
        if currency == base {
            continue;
        }
        let Some(rate) = db::fx::rate_on(tx, currency, base, on).await? else {
            return Ok(None);
        };
        rates.push(rate);
    }
    Ok(Some(rates))
}

fn rate_for(rates: &[Rate], currency: &str) -> Option<Decimal> {
    rates.iter().find(|r| r.from == currency).map(|r| r.rate)
}

fn convert_sum(items: &[Money], rates: &[Rate], base: &str) -> Option<Money> {
    let mut sum = 0_i64;
    for money in items {
        let converted = if money.currency == base {
            money.amount_minor
        } else {
            convert(money, base, rate_for(rates, &money.currency)?)?.amount_minor
        };
        sum = sum.checked_add(converted)?;
    }
    checked_money(sum, base)
}

#[derive(Serialize, ToSchema)]
pub struct CashFlowReport {
    pub currencies: Vec<CashFlow>,
    /// Present only when at least one foreign currency is listed and every needed rate exists.
    pub converted: Option<ConvertedCashFlow>,
}

#[derive(Serialize, ToSchema)]
pub struct ConvertedCashFlow {
    pub opening: Money,
    pub accounts_added: Money,
    pub inflow: Money,
    pub outflow: Money,
    pub net: Money,
    pub fx_effect: Money,
    pub closing: Money,
    pub rates: Vec<RateView>,
}

#[derive(Serialize, ToSchema)]
pub struct ConsumptionReport {
    pub currencies: Vec<Consumption>,
    pub converted: Option<ConvertedTotal>,
}

#[derive(Serialize, ToSchema)]
pub struct ConvertedTotal {
    pub total: Money,
    pub rates: Vec<RateView>,
}

#[derive(Serialize, ToSchema)]
pub struct BalanceSheetReport {
    pub currencies: Vec<BalanceSheet>,
    pub converted: Option<ConvertedBalance>,
}

#[derive(Serialize, ToSchema)]
pub struct ConvertedBalance {
    pub assets: Money,
    pub liabilities: Money,
    pub net_worth: Money,
    pub rates: Vec<RateView>,
}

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

/// One item for each currency with managed cash, the base currency first, plus a converted summary.
/// Figures and rates are read in the same transaction.
pub async fn cash_flow(
    tx: &mut PgConnection,
    user_id: Uuid,
    from: Date,
    to: Date,
) -> sqlx::Result<CashFlowReport> {
    let base = db::users::me(tx, user_id).await?.base_currency;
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
           ), period_lines AS (
               SELECT entry_id, currency, cash_row,
                      COALESCE(parent_key, category_key) AS category_key, amount_minor
               FROM cash_flow_lines
               WHERE occurred_on BETWEEN $2 AND $3
           ), internal_exchanges AS (
               SELECT entry_id
               FROM period_lines
               WHERE cash_row IN ('exchange_in', 'exchange_out')
               GROUP BY entry_id
               HAVING count(DISTINCT cash_row) = 2
           ), internal_by_currency AS (
               SELECT l.currency,
                      sum(l.amount_minor) FILTER (WHERE l.cash_row = 'exchange_in') AS exchange_in,
                      sum(-l.amount_minor) FILTER (WHERE l.cash_row = 'exchange_out') AS exchange_out
               FROM period_lines l
               JOIN internal_exchanges x ON x.entry_id = l.entry_id
               WHERE l.cash_row IN ('exchange_in', 'exchange_out')
               GROUP BY l.currency
           ), lines AS (
               SELECT currency, cash_row, category_key, sum(amount_minor) AS amount
               FROM period_lines
               GROUP BY 1, 2, 3
           )
           SELECT c.currency::text AS "currency!",
                  COALESCE(c.opening, 0)::bigint AS "opening!",
                  COALESCE(c.added, 0)::bigint AS "added!",
                  COALESCE(c.closing, 0)::bigint AS "closing!",
                  COALESCE(x.exchange_in, 0)::bigint AS "internal_in!",
                  COALESCE(x.exchange_out, 0)::bigint AS "internal_out!",
                  l.cash_row AS "cash_row?: CashRow", l.category_key AS "category_key?",
                  COALESCE(l.amount, 0)::bigint AS "amount!"
           FROM cash c
           LEFT JOIN internal_by_currency x ON x.currency = c.currency
           LEFT JOIN lines l ON l.currency = c.currency
           ORDER BY c.currency <> (SELECT base_currency FROM users WHERE id = $1), c.currency,
                    abs(l.amount) DESC, l.category_key"#,
        user_id,
        from,
        to,
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut currencies = Vec::new();
    let mut internals = Vec::new();
    for rows in rows.chunk_by(|a, b| a.currency == b.currency) {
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
        currencies.push(CashFlow {
            currency: first.currency.clone(),
            opening: money(first.opening),
            accounts_added: money(first.added),
            inflow: money(inflow),
            outflow: money(outflow),
            net: money(inflow - outflow),
            closing: money(first.closing),
            rows: table,
        });
        internals.push((first.internal_in, first.internal_out));
    }

    let codes: Vec<&str> = currencies.iter().map(|c| c.currency.as_str()).collect();
    let today = db::users::today(tx, user_id).await?;
    let end_date = to.min(today);
    let converted = if let Some(to_rates) = lookup_rates(tx, &codes, &base, end_date).await? {
        let open_date = from.previous_day().unwrap_or(from).min(today);
        if let Some(open_rates) = lookup_rates(tx, &codes, &base, open_date).await? {
            convert_cash_flow(&currencies, &internals, &open_rates, &to_rates, &base)
        } else {
            None
        }
    } else {
        None
    };

    Ok(CashFlowReport {
        currencies,
        converted,
    })
}

fn convert_cash_flow(
    currencies: &[CashFlow],
    internals: &[(i64, i64)],
    open_rates: &[Rate],
    to_rates: &[Rate],
    base: &str,
) -> Option<ConvertedCashFlow> {
    let openings: Vec<Money> = currencies.iter().map(|c| c.opening.clone()).collect();
    let added: Vec<Money> = currencies
        .iter()
        .map(|c| c.accounts_added.clone())
        .collect();
    let inflows: Vec<Money> = currencies
        .iter()
        .zip(internals)
        .map(|(c, (internal_in, _))| Money {
            amount_minor: c.inflow.amount_minor - internal_in,
            currency: c.currency.clone(),
        })
        .collect();
    let outflows: Vec<Money> = currencies
        .iter()
        .zip(internals)
        .map(|(c, (_, internal_out))| Money {
            amount_minor: c.outflow.amount_minor - internal_out,
            currency: c.currency.clone(),
        })
        .collect();
    let closings: Vec<Money> = currencies.iter().map(|c| c.closing.clone()).collect();

    let opening = convert_sum(&openings, open_rates, base)?;
    let accounts_added = convert_sum(&added, to_rates, base)?;
    let inflow = convert_sum(&inflows, to_rates, base)?;
    let outflow = convert_sum(&outflows, to_rates, base)?;
    let closing = convert_sum(&closings, to_rates, base)?;
    let net = checked_money(inflow.amount_minor.checked_sub(outflow.amount_minor)?, base)?;
    let fx_effect = checked_money(
        closing
            .amount_minor
            .checked_sub(opening.amount_minor)?
            .checked_sub(accounts_added.amount_minor)?
            .checked_sub(net.amount_minor)?,
        base,
    )?;
    Some(ConvertedCashFlow {
        opening,
        accounts_added,
        inflow,
        outflow,
        net,
        fx_effect,
        closing,
        rates: to_rates.iter().map(Rate::shown).collect(),
    })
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

/// Consumption grouped by currency (base currency first) and top-level category.
/// Shared by the consumption report and monthly budgets so figures always match identically.
pub(crate) async fn consumption_by_currency(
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
    .fetch_all(&mut *tx)
    .await?;
    Ok(rows
        .chunk_by(|a, b| a.currency == b.currency)
        .map(|rows| {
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
        })
        .collect())
}

/// One item for each currency spent in, the base currency first, plus a converted total.
pub async fn consumption(
    tx: &mut PgConnection,
    user_id: Uuid,
    from: Date,
    to: Date,
) -> sqlx::Result<ConsumptionReport> {
    let base = db::users::me(tx, user_id).await?.base_currency;
    let currencies = consumption_by_currency(tx, user_id, from, to).await?;

    let codes: Vec<&str> = currencies.iter().map(|c| c.currency.as_str()).collect();
    let today = db::users::today(tx, user_id).await?;
    let converted = lookup_rates(tx, &codes, &base, to.min(today))
        .await?
        .and_then(|rates| {
            let totals: Vec<Money> = currencies.iter().map(|c| c.total.clone()).collect();
            Some(ConvertedTotal {
                total: convert_sum(&totals, &rates, &base)?,
                rates: rates.iter().map(Rate::shown).collect(),
            })
        });

    Ok(ConsumptionReport {
        currencies,
        converted,
    })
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
/// base currency first, plus a converted summary.
pub async fn balance_sheet(
    tx: &mut PgConnection,
    user_id: Uuid,
    on: Date,
) -> sqlx::Result<BalanceSheetReport> {
    let base = db::users::me(tx, user_id).await?.base_currency;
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
    .fetch_all(&mut *tx)
    .await?;
    for r in &mut rows {
        if r.group == Group::Receivables && r.amount < 0 {
            r.group = Group::Payables;
        }
        if r.group > Group::OtherAssets {
            r.amount = -r.amount;
        }
    }
    let currencies: Vec<BalanceSheet> = rows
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
        })
        .collect();

    let codes: Vec<&str> = currencies.iter().map(|s| s.currency.as_str()).collect();
    let converted = lookup_rates(tx, &codes, &base, on)
        .await?
        .and_then(|rates| {
            let all_assets: Vec<Money> = currencies.iter().map(|s| s.assets.clone()).collect();
            let all_liabilities: Vec<Money> =
                currencies.iter().map(|s| s.liabilities.clone()).collect();
            let assets = convert_sum(&all_assets, &rates, &base)?;
            let liabilities = convert_sum(&all_liabilities, &rates, &base)?;
            let net_worth = checked_money(
                assets.amount_minor.checked_sub(liabilities.amount_minor)?,
                &base,
            )?;
            Some(ConvertedBalance {
                assets,
                liabilities,
                net_worth,
                rates: rates.iter().map(Rate::shown).collect(),
            })
        });

    Ok(BalanceSheetReport {
        currencies,
        converted,
    })
}
