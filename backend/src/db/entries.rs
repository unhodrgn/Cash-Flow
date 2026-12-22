use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::{Entry, Money};

#[derive(Serialize, ToSchema)]
pub struct EntryView {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub event_type: String,
    pub occurred_on: Date,
    pub description: String,
    pub status: String,
    pub refund_of: Option<Uuid>,
    pub postings: Vec<PostingView>,
}

/// Debit positive, credit negative.
#[derive(Serialize, ToSchema)]
pub struct PostingView {
    pub account_id: Uuid,
    pub amount: Money,
}

/// What a refund needs to know about its purchase.
pub struct Purchase {
    pub occurred_on: Date,
    pub event_type: String,
    pub status: String,
    /// `None` for `pay_for`, which has no expense posting.
    pub category_key: Option<String>,
    /// Someone else has a part in it. A forgiven debt takes a receivable down, so it does not count.
    pub shared: bool,
}

pub struct NewEntry<'a> {
    pub occurred_on: Date,
    pub description: &'a str,
    pub to_confirm: bool,
    pub refund_of: Option<Uuid>,
    /// Key and request hash.
    pub idempotency: Option<(&'a str, &'a [u8])>,
}

/// A taken idempotency key violates `entries_idempotency_key`.
pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    new: &NewEntry<'_>,
    entry: &Entry,
) -> sqlx::Result<Uuid> {
    let status = if new.to_confirm {
        "to_confirm"
    } else {
        "confirmed"
    };
    let id = sqlx::query_scalar!(
        "INSERT INTO entries
             (user_id, occurred_on, event_type, description, status, idempotency_key, request_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id",
        user_id,
        new.occurred_on,
        entry.event_type(),
        new.description,
        status,
        new.idempotency.map(|(key, _)| key),
        new.idempotency.map(|(_, hash)| hash),
    )
    .fetch_one(&mut *tx)
    .await?;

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
    Ok(id)
}

/// The postings are in a fixed order, so reading an entry twice gives the same result.
pub async fn get(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<EntryView> {
    let entry = sqlx::query!(
        r#"SELECT event_type, occurred_on, description, status,
                  (SELECT to_entry_id FROM entry_links
                   WHERE from_entry_id = $1 AND kind = 'refund_of') AS refund_of
           FROM entries WHERE id = $1"#,
        id,
    )
    .fetch_one(&mut *tx)
    .await?;
    let postings = sqlx::query!(
        r#"SELECT account_id, amount_minor, currency::text AS "currency!"
           FROM postings WHERE entry_id = $1 ORDER BY account_id, amount_minor"#,
        id,
    )
    .fetch_all(tx)
    .await?
    .into_iter()
    .map(|p| PostingView {
        account_id: p.account_id,
        amount: Money {
            amount_minor: p.amount_minor,
            currency: p.currency,
        },
    })
    .collect();
    Ok(EntryView {
        id,
        event_type: entry.event_type,
        occurred_on: entry.occurred_on,
        description: entry.description,
        status: entry.status,
        refund_of: entry.refund_of,
        postings,
    })
}

/// The id and request hash of the entry saved with this key.
pub async fn by_key(tx: &mut PgConnection, key: &str) -> sqlx::Result<Option<(Uuid, Vec<u8>)>> {
    let row = sqlx::query!(
        r#"SELECT id, request_hash AS "request_hash!" FROM entries WHERE idempotency_key = $1"#,
        key,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| (r.id, r.request_hash)))
}

pub async fn purchase(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<Purchase>> {
    sqlx::query_as!(
        Purchase,
        r#"SELECT e.occurred_on, e.event_type, e.status,
                  (SELECT a.category_key FROM postings p JOIN accounts a ON a.id = p.account_id
                   WHERE p.entry_id = e.id AND a.kind = 'expense' LIMIT 1) AS category_key,
                  EXISTS (SELECT 1 FROM postings p JOIN accounts a ON a.id = p.account_id
                          WHERE p.entry_id = e.id AND a.kind = 'receivable'
                            AND p.amount_minor > 0) AS "shared!"
           FROM entries e WHERE e.id = $1"#,
        id,
    )
    .fetch_optional(tx)
    .await
}
