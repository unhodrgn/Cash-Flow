//! Exchange rates (design §12): the daily ones and the users' own.

use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum RateSource {
    ExchangeRateApi,
    User,
}

/// 1 `from` = `rate` `to`.
pub struct Rate {
    pub from: String,
    pub to: String,
    pub rate: Decimal,
    pub date: Date,
    pub source: RateSource,
}

/// 1 `from` = `rate` `to`, in the direction in which `rate` is 1 or more.
#[derive(Serialize, ToSchema)]
pub struct RateView {
    pub from: String,
    pub to: String,
    /// At most 6 decimals. For reading only: the server converts with the exact rate.
    #[schema(example = "1337.544435")]
    pub rate: String,
    /// The day the rate is from, which may not be the day asked for.
    pub date: Date,
    pub source: RateSource,
}

impl Rate {
    pub fn shown(&self) -> RateView {
        let (from, to, rate) = if self.rate >= Decimal::ONE {
            (&self.from, &self.to, self.rate)
        } else {
            (&self.to, &self.from, Decimal::ONE / self.rate)
        };
        RateView {
            from: from.clone(),
            to: to.clone(),
            rate: rate.round_dp(6).normalize().to_string(),
            date: self.date,
            source: self.source,
        }
    }
}

/// The rate that holds on a day (decision 0003, Q27): the newest dated on or before it, on the same
/// date the user's own; if there is none, the first one after it. `from` and `to` must differ.
pub async fn rate_on(
    tx: &mut PgConnection,
    from: &str,
    to: &str,
    on: Date,
) -> sqlx::Result<Option<Rate>> {
    let row = sqlx::query!(
        r#"SELECT rate_date AS "date!", source AS "source!: RateSource",
                  to_rate AS "to_rate!", from_rate AS "from_rate!"
           FROM (
               SELECT rate_date, 'user' AS source,
                      CASE WHEN base = $1 THEN rate ELSE 1 END AS to_rate,
                      CASE WHEN base = $1 THEN 1 ELSE rate END AS from_rate
               FROM fx_overrides
               WHERE (base = $1 AND quote = $2) OR (base = $2 AND quote = $1)
               UNION ALL
               -- USD has no row and is 1; any other currency needs its row on the same date.
               SELECT rate_date, min(source),
                      coalesce(min(per_usd) FILTER (WHERE currency = $2), 1),
                      coalesce(min(per_usd) FILTER (WHERE currency = $1), 1)
               FROM fx_rates
               WHERE currency IN ($1, $2)
               GROUP BY rate_date
               HAVING count(*) = CASE WHEN 'USD' IN ($1, $2) THEN 1 ELSE 2 END
           ) r
           ORDER BY rate_date <= $3 DESC, abs(rate_date - $3), source = 'user' DESC
           LIMIT 1"#,
        from,
        to,
        on
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| Rate {
        from: from.into(),
        to: to.into(),
        rate: r.to_rate / r.from_rate,
        date: r.date,
        source: r.source,
    }))
}

pub async fn has_day(tx: &mut PgConnection, date: Date) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM fx_rates WHERE rate_date = $1) AS "exists!""#,
        date
    )
    .fetch_one(tx)
    .await
}

/// Keeps the rates a day already has.
pub async fn store(
    tx: &mut PgConnection,
    date: Date,
    per_usd: &[(&str, Decimal)],
) -> sqlx::Result<()> {
    for (currency, rate) in per_usd {
        sqlx::query!(
            "INSERT INTO fx_rates (rate_date, currency, per_usd, source) VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
            date,
            *currency,
            rate,
            RateSource::ExchangeRateApi as RateSource
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}
