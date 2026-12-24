//! Forward-looking cash forecast report combining active recurring bills and planned cash items
//! (decision 0013). Opening cash matches `db::reports::cash_flow` / `balance_sheet` strictly.

use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    db::{
        self,
        fx::{Rate, RateView},
    },
    domain::{
        Money,
        bills::BillFrequency,
        forecast::{
            CurrencyForecast, ForecastBillInput, ForecastInput, ForecastPlannedInput, OpeningCash,
            PlannedDirection, PlannedFrequency, build_forecast, compute_converted_totals,
        },
    },
};

#[derive(Serialize, ToSchema)]
pub struct ConvertedForecast {
    pub opening_cash: Money,
    pub total_inflow: Money,
    pub total_outflow: Money,
    pub closing_cash: Money,
    pub lowest_cash: Money,
    pub lowest_on: Date,
    pub first_shortfall_on: Option<Date>,
    pub rates: Vec<RateView>,
}

#[derive(Serialize, ToSchema)]
pub struct ForecastReport {
    pub from: Date,
    pub to: Date,
    pub days: u16,
    pub currencies: Vec<CurrencyForecast>,
    /// Present only when at least one foreign currency is listed and every needed rate exists.
    pub converted: Option<ConvertedForecast>,
}

pub async fn forecast(
    tx: &mut PgConnection,
    user_id: Uuid,
    days: u16,
) -> sqlx::Result<ForecastReport> {
    let base = db::users::me(tx, user_id).await?.base_currency;
    let today = db::users::today(tx, user_id).await?;

    // Exact parity with `db::reports::cash_flow`: managed cash (`a.is_cash`), non-void, `<= today`.
    let cash_rows = sqlx::query!(
        r#"SELECT a.currency::text AS "currency!",
                  COALESCE(sum(p.amount_minor), 0)::bigint AS "amount!"
           FROM accounts a
           LEFT JOIN (postings p JOIN entries e ON e.id = p.entry_id
                          AND e.status <> 'void' AND e.occurred_on <= $1)
               ON p.account_id = a.id
           WHERE a.is_cash
           GROUP BY a.currency"#,
        today,
    )
    .fetch_all(&mut *tx)
    .await?;
    let opening_cash: Vec<OpeningCash> = cash_rows
        .into_iter()
        .map(|r| OpeningCash {
            currency: r.currency,
            amount_minor: r.amount,
        })
        .collect();

    // Single query with LEFT JOIN accounts (no N+1). Bills without an account or targeting a cash
    // account affect cash; credit-card/non-cash bills stay visible with `affects_cash = false`.
    let bill_rows = sqlx::query!(
        r#"SELECT b.id,
                  b.name,
                  b.category_key,
                  b.amount_minor,
                  b.currency::text AS "currency!",
                  b.frequency,
                  b.due_day,
                  b.next_due_on,
                  COALESCE(a.is_cash, true) AS "affects_cash!",
                  a.name AS "account_name?"
           FROM recurring_bills b
           LEFT JOIN accounts a ON a.id = b.account_id
           WHERE b.active
           ORDER BY b.next_due_on, b.created_at, b.id"#,
    )
    .fetch_all(&mut *tx)
    .await?;
    let bills: Vec<ForecastBillInput> = bill_rows
        .into_iter()
        .map(|r| {
            let frequency = BillFrequency::parse(&r.frequency).ok_or_else(|| {
                sqlx::Error::Decode(format!("invalid bill frequency: {}", r.frequency).into())
            })?;
            Ok(ForecastBillInput {
                id: r.id,
                name: r.name,
                currency: r.currency,
                amount_minor: r.amount_minor,
                frequency,
                due_day: r.due_day,
                next_due_on: r.next_due_on,
                affects_cash: r.affects_cash,
                account_name: r.account_name,
                category_key: r.category_key,
            })
        })
        .collect::<sqlx::Result<_>>()?;

    let planned_rows = sqlx::query!(
        r#"SELECT id,
                  name,
                  direction,
                  amount_minor,
                  currency::text AS "currency!",
                  frequency,
                  due_day,
                  next_on,
                  ends_on,
                  note
           FROM planned_cash_items
           WHERE active
           ORDER BY next_on, created_at, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;
    let planned_items: Vec<ForecastPlannedInput> = planned_rows
        .into_iter()
        .map(|r| {
            let direction = PlannedDirection::parse(&r.direction).ok_or_else(|| {
                sqlx::Error::Decode(format!("invalid planned direction: {}", r.direction).into())
            })?;
            let frequency = PlannedFrequency::parse(&r.frequency).ok_or_else(|| {
                sqlx::Error::Decode(format!("invalid planned frequency: {}", r.frequency).into())
            })?;
            Ok(ForecastPlannedInput {
                id: r.id,
                name: r.name,
                direction,
                currency: r.currency,
                amount_minor: r.amount_minor,
                frequency,
                due_day: r.due_day,
                next_on: r.next_on,
                ends_on: r.ends_on,
                note: r.note,
            })
        })
        .collect::<sqlx::Result<_>>()?;

    let proj = build_forecast(ForecastInput {
        today,
        days,
        base_currency: base.clone(),
        opening_cash,
        bills,
        planned_items,
    });

    let codes: Vec<&str> = proj
        .currencies
        .iter()
        .map(|c| c.currency.as_str())
        .collect();
    let converted = db::reports::lookup_rates(tx, &codes, &base, today)
        .await?
        .and_then(|rates| {
            let rate_pairs: Vec<(String, Decimal)> =
                rates.iter().map(|r| (r.from.clone(), r.rate)).collect();
            let totals = compute_converted_totals(proj.from, &base, &proj.currencies, &rate_pairs)?;
            Some(ConvertedForecast {
                opening_cash: totals.opening_cash,
                total_inflow: totals.total_inflow,
                total_outflow: totals.total_outflow,
                closing_cash: totals.closing_cash,
                lowest_cash: totals.lowest_cash,
                lowest_on: totals.lowest_on,
                first_shortfall_on: totals.first_shortfall_on,
                rates: rates.iter().map(Rate::shown).collect(),
            })
        });

    Ok(ForecastReport {
        from: proj.from,
        to: proj.to,
        days: proj.days,
        currencies: proj.currencies,
        converted,
    })
}
