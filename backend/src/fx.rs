//! Gets the daily exchange rates (design §12). The request carries no user data.

use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::PgPool;
use thiserror::Error;
use time::{Date, Duration, OffsetDateTime, Time};

use crate::db;

const URL: &str = "https://open.er-api.com/v6/latest/USD";
const RETRY: Duration = Duration::HOUR;

#[derive(Debug, Error)]
pub enum FetchError {
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error("the answer has no usable rates")]
    Unusable,
}

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

#[derive(Deserialize)]
struct Answer {
    result: String,
    time_last_update_unix: i64,
    rates: Rates,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
struct Rates {
    krw: Decimal,
    vnd: Decimal,
    cny: Decimal,
}

/// The newest rates per 1 USD and the day the provider gives them. That they are above 0 is
/// checked by the table.
pub async fn fetch(
    http: &reqwest::Client,
    url: &str,
) -> Result<(Date, [(&'static str, Decimal); 3]), FetchError> {
    let answer: Answer = http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let day = OffsetDateTime::from_unix_timestamp(answer.time_last_update_unix)
        .map_err(|_| FetchError::Unusable)?
        .date();
    let Rates { krw, vnd, cny } = answer.rates;
    let rates = [("KRW", krw), ("VND", vnd), ("CNY", cny)];
    if answer.result != "success" {
        return Err(FetchError::Unusable);
    }
    Ok((day, rates))
}

/// Stores the newest rates, unless today's are there already. True if today's are there now.
pub async fn update(
    pool: &PgPool,
    http: &reqwest::Client,
    url: &str,
    today: Date,
) -> Result<bool, UpdateError> {
    if db::fx::has_day(&mut *db::app_tx(pool).await?, today).await? {
        return Ok(true);
    }
    let (day, rates) = fetch(http, url).await?;
    let mut tx = db::app_tx(pool).await?;
    db::fx::store(&mut tx, day, &rates).await?;
    tx.commit().await?;
    tracing::info!(%day, "exchange rates stored");
    Ok(day >= today)
}

/// Now and then daily at 00:30 UTC, when the provider has the new rates; without today's rates,
/// again in an hour.
pub async fn run(pool: PgPool, http: reqwest::Client) {
    loop {
        let now = OffsetDateTime::now_utc();
        let wait = match update(&pool, &http, URL, now.date()).await {
            Ok(true) => until_next(now),
            Ok(false) => RETRY,
            Err(e) => {
                tracing::warn!(error = %e, "no new exchange rates");
                RETRY
            }
        };
        tokio::time::sleep(wait.unsigned_abs()).await;
    }
}

/// Until 00:30 UTC of the next day.
fn until_next(now: OffsetDateTime) -> Duration {
    now.replace_time(Time::MIDNIGHT) + Duration::DAY + Duration::minutes(30) - now
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn the_next_run_is_at_half_past_midnight() {
        let wait = |now| until_next(now).whole_minutes();
        assert_eq!(wait(datetime!(2026-12-31 23:50 UTC)), 40);
        assert_eq!(wait(datetime!(2026-12-23 00:30 UTC)), 24 * 60);
        assert_eq!(wait(datetime!(2026-12-23 00:10 UTC)), 24 * 60 + 20);
    }
}
