use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

use crate::domain::Entry;

pub struct NewEntry<'a> {
    pub occurred_on: Date,
    pub description: &'a str,
    pub to_confirm: bool,
    pub refund_of: Option<Uuid>,
    /// Key and request hash.
    pub idempotency: Option<(&'a str, &'a [u8])>,
}

/// `None`, with nothing written, when the idempotency key is already taken.
pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    new: &NewEntry<'_>,
    entry: &Entry,
) -> sqlx::Result<Option<Uuid>> {
    let status = if new.to_confirm {
        "to_confirm"
    } else {
        "confirmed"
    };
    let id = sqlx::query_scalar!(
        "INSERT INTO entries
             (user_id, occurred_on, event_type, description, status, idempotency_key, request_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT ON CONSTRAINT entries_idempotency_key DO NOTHING
         RETURNING id",
        user_id,
        new.occurred_on,
        entry.event_type(),
        new.description,
        status,
        new.idempotency.map(|(key, _)| key),
        new.idempotency.map(|(_, hash)| hash),
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return Ok(None);
    };

    let postings = entry.postings();
    let accounts: Vec<Uuid> = postings.iter().map(|p| p.account_id).collect();
    let amounts: Vec<i64> = postings.iter().map(|p| p.amount_minor).collect();
    let currencies: Vec<String> = postings.iter().map(|p| p.currency.clone()).collect();
    sqlx::query!(
        "INSERT INTO postings (user_id, entry_id, account_id, amount_minor, currency)
         SELECT $1, $2, account_id, amount_minor, currency
         FROM UNNEST($3::uuid[], $4::bigint[], $5::text[]) AS t (account_id, amount_minor, currency)",
        user_id,
        id,
        &accounts,
        &amounts,
        &currencies,
    )
    .execute(&mut *tx)
    .await?;

    if let Some(refunded) = new.refund_of {
        sqlx::query!(
            "INSERT INTO entry_links (user_id, from_entry_id, to_entry_id, kind)
             VALUES ($1, $2, $3, 'refund_of')",
            user_id,
            id,
            refunded,
        )
        .execute(tx)
        .await?;
    }
    Ok(Some(id))
}
