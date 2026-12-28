use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use super::reports::CashRow;
use crate::domain::{
    Entry, Kind, Money,
    input::{EventInput, Line, RefundOf, event_of},
};

const PAGE: i64 = 50;

#[derive(PartialEq, Serialize, ToSchema)]
pub struct EntryView {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub event_type: String,
    pub occurred_on: Date,
    pub description: String,
    pub status: String,
    pub refund_of: Option<Uuid>,
    pub postings: Vec<PostingView>,
    /// The request that saves this entry again; null for an own account's opening balance.
    pub event: Option<EventInput>,
    /// Only in a list filtered by `category` or `cash_row`: the part of this entry in that figure.
    /// Of a cash-flow row, money in is above 0; of a category alone, consumption is, and a refund below.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub counted: Option<Money>,
}

/// Debit positive, credit negative.
#[derive(PartialEq, Serialize, ToSchema)]
pub struct PostingView {
    pub account_id: Uuid,
    /// Of an income, expense or equity account; a linked refund's category is only here.
    pub category_key: Option<String>,
    pub amount: Money,
}

#[derive(Serialize, ToSchema)]
pub struct EntryPage {
    pub items: Vec<EntryView>,
    /// The `cursor` of the next page; null on the last one.
    pub next: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct ToConfirmSummary {
    pub count: i64,
    /// The net total without a category, per currency.
    pub amounts: Vec<Money>,
}

/// Which entries to read; a field that is not set does not filter.
#[derive(Default)]
pub struct Filter {
    /// Also finds a void entry; every other search leaves those out.
    pub id: Option<Uuid>,
    pub to_confirm: bool,
    pub account_id: Option<Uuid>,
    pub counterparty_id: Option<Uuid>,
    pub refund_of: Option<Uuid>,
    /// Both dates count.
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub currency: Option<String>,
    /// This category or a child of it; needs `currency`.
    pub category: Option<String>,
    /// Needs `currency`.
    pub cash_row: Option<CashRow>,
    /// Only what comes after this entry.
    pub cursor: Option<Uuid>,
    /// Case-insensitive substring match against `description`.
    pub q: Option<String>,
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
    let id = sqlx::query_scalar!(
        "INSERT INTO entries
             (user_id, occurred_on, event_type, description, status, idempotency_key, request_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id",
        user_id,
        new.occurred_on,
        entry.event_type(),
        new.description,
        status(new),
        new.idempotency.map(|(key, _)| key),
        new.idempotency.map(|(_, hash)| hash),
    )
    .fetch_one(&mut *tx)
    .await?;
    insert_lines(tx, user_id, id, new, entry).await?;
    Ok(id)
}

/// Writes entry `id` again; it keeps its idempotency key, so a replay finds it.
pub async fn replace(
    tx: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    new: &NewEntry<'_>,
    entry: &Entry,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE entries SET occurred_on = $2, event_type = $3, description = $4, status = $5
         WHERE id = $1",
        id,
        new.occurred_on,
        entry.event_type(),
        new.description,
        status(new),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!("DELETE FROM postings WHERE entry_id = $1", id)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM entry_links WHERE from_entry_id = $1", id)
        .execute(&mut *tx)
        .await?;
    insert_lines(tx, user_id, id, new, entry).await
}

pub async fn void(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<()> {
    sqlx::query!("UPDATE entries SET status = 'void' WHERE id = $1", id)
        .execute(tx)
        .await?;
    Ok(())
}

fn status(new: &NewEntry<'_>) -> &'static str {
    if new.to_confirm {
        "to_confirm"
    } else {
        "confirmed"
    }
}

/// The postings and the link of a refund.
async fn insert_lines(
    tx: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    new: &NewEntry<'_>,
    entry: &Entry,
) -> sqlx::Result<()> {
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
    Ok(())
}

pub async fn get(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<EntryView>> {
    let filter = Filter {
        id: Some(id),
        ..Filter::default()
    };
    Ok(find(tx, &filter, None).await?.pop())
}

pub async fn page(tx: &mut PgConnection, filter: &Filter) -> sqlx::Result<EntryPage> {
    // One more than the page, to know if there is a next one.
    let mut items = find(tx, filter, Some(PAGE + 1)).await?;
    let more = items.len() > PAGE as usize;
    items.truncate(PAGE as usize);
    let next = items.last().filter(|_| more).map(|e| e.id);
    Ok(EntryPage { items, next })
}

/// The refunds of a purchase, without void ones.
pub async fn refunds(tx: &mut PgConnection, purchase: Uuid) -> sqlx::Result<Vec<EntryView>> {
    let filter = Filter {
        refund_of: Some(purchase),
        ..Filter::default()
    };
    find(tx, &filter, None).await
}

/// Newest first. One statement, so an entry is never read half before and half after an edit.
/// Its postings are in a fixed order, so reading it twice gives the same result.
async fn find(
    tx: &mut PgConnection,
    filter: &Filter,
    limit: Option<i64>,
) -> sqlx::Result<Vec<EntryView>> {
    let rows = sqlx::query!(
        r#"WITH page AS (
               SELECT e.id, e.event_type, e.occurred_on, e.description, e.status, e.created_at,
                      l.to_entry_id AS refund_of, counted.amount_minor AS counted
               FROM entries e LEFT JOIN entry_links l ON l.from_entry_id = e.id
               CROSS JOIN LATERAL (
                   SELECT sum(part.amount_minor)::bigint AS amount_minor FROM (
                       SELECT c.amount_minor FROM cash_flow_lines c
                       WHERE $12::text IS NOT NULL AND c.entry_id = e.id AND c.currency = $10
                         AND c.cash_row = $12
                         AND ($11::text IS NULL OR $11 IN (c.category_key, c.parent_key))
                       UNION ALL
                       SELECT p.amount_minor FROM postings p
                       JOIN accounts a ON a.id = p.account_id
                       LEFT JOIN accounts parent ON parent.id = a.parent_id
                       WHERE $12 IS NULL AND p.entry_id = e.id AND p.currency = $10
                         AND $11 IN (a.category_key, parent.category_key)
                   ) part
               ) counted
               WHERE ($1::uuid IS NULL OR e.id = $1)
                 AND ($1::uuid IS NOT NULL OR e.status <> 'void')
                 AND (NOT $2::bool OR e.status = 'to_confirm')
                 AND ($3::uuid IS NULL OR EXISTS (
                     SELECT 1 FROM postings p WHERE p.entry_id = e.id AND p.account_id = $3))
                 AND ($4::uuid IS NULL OR EXISTS (
                     SELECT 1 FROM postings p JOIN accounts a ON a.id = p.account_id
                     WHERE p.entry_id = e.id AND a.counterparty_id = $4))
                 AND ($5::uuid IS NULL OR l.to_entry_id = $5)
                 AND ($6::uuid IS NULL OR (e.occurred_on, e.created_at, e.id) <
                     (SELECT c.occurred_on, c.created_at, c.id FROM entries c WHERE c.id = $6))
                 AND ($8::date IS NULL OR e.occurred_on >= $8)
                 AND ($9::date IS NULL OR e.occurred_on <= $9)
                 AND ($10::text IS NULL OR EXISTS (
                     SELECT 1 FROM postings p WHERE p.entry_id = e.id AND p.currency = $10))
                 AND (($11 IS NULL AND $12 IS NULL) OR counted.amount_minor IS NOT NULL)
                 AND ($13::text IS NULL OR strpos(lower(e.description), lower($13)) > 0)
               ORDER BY e.occurred_on DESC, e.created_at DESC, e.id DESC
               LIMIT $7
           )
           SELECT e.id, e.event_type, e.occurred_on, e.description, e.status,
                  e.refund_of AS "refund_of?", e.counted AS "counted?",
                  EXISTS (SELECT 1 FROM postings p JOIN accounts a ON a.id = p.account_id
                          WHERE p.entry_id = e.refund_of AND a.kind = 'expense')
                      AS "purchase_has_category!",
                  p.account_id, p.amount_minor, p.currency::text AS "currency!",
                  a.kind, a.category_key, a.counterparty_id
           FROM page e
           JOIN postings p ON p.entry_id = e.id
           JOIN accounts a ON a.id = p.account_id
           ORDER BY e.occurred_on DESC, e.created_at DESC, e.id DESC, p.account_id, p.amount_minor"#,
        filter.id,
        filter.to_confirm,
        filter.account_id,
        filter.counterparty_id,
        filter.refund_of,
        filter.cursor,
        limit,
        filter.from,
        filter.to,
        filter.currency,
        filter.category,
        filter.cash_row as Option<CashRow>,
        filter.q,
    )
    .fetch_all(tx)
    .await?;
    let views = rows.chunk_by(|a, b| a.id == b.id).map(|rows| {
        let entry = &rows[0];
        let lines: Vec<Line> = rows
            .iter()
            .map(|r| Line {
                account_id: r.account_id,
                kind: Kind::parse(&r.kind).expect("accounts_kind_check"),
                category_key: r.category_key.clone(),
                counterparty_id: r.counterparty_id,
                amount: Money {
                    amount_minor: r.amount_minor,
                    currency: r.currency.clone(),
                },
            })
            .collect();
        let refund_of = entry.refund_of.map(|id| RefundOf {
            id,
            has_category: entry.purchase_has_category,
        });
        EntryView {
            id: entry.id,
            event_type: entry.event_type.clone(),
            occurred_on: entry.occurred_on,
            description: entry.description.clone(),
            status: entry.status.clone(),
            refund_of: entry.refund_of,
            event: event_of(&entry.event_type, &lines, refund_of),
            counted: entry.counted.map(|amount_minor| Money {
                amount_minor,
                currency: filter.currency.clone().expect("needed to count"),
            }),
            postings: lines
                .into_iter()
                .map(|l| PostingView {
                    account_id: l.account_id,
                    category_key: l.category_key,
                    amount: l.amount,
                })
                .collect(),
        }
    });
    Ok(views.collect())
}

pub async fn to_confirm(tx: &mut PgConnection) -> sqlx::Result<ToConfirmSummary> {
    // An entry has at most one posting on `uncategorised`, so the counts of the currencies add up.
    let rows = sqlx::query!(
        r#"SELECT p.currency::text AS "currency!", count(*) AS "count!",
                  sum(p.amount_minor)::bigint AS "amount_minor!"
           FROM entries e
           JOIN postings p ON p.entry_id = e.id
           JOIN accounts a ON a.id = p.account_id
           WHERE e.status = 'to_confirm' AND a.category_key = 'uncategorised'
           GROUP BY p.currency ORDER BY p.currency"#,
    )
    .fetch_all(tx)
    .await?;
    Ok(ToConfirmSummary {
        count: rows.iter().map(|r| r.count).sum(),
        amounts: rows
            .into_iter()
            .map(|r| Money {
                amount_minor: r.amount_minor,
                currency: r.currency,
            })
            .collect(),
    })
}

/// The entry with an own account's opening balance; there is none while it is 0.
pub async fn account_opening(
    tx: &mut PgConnection,
    account_id: Uuid,
) -> sqlx::Result<Option<EntryView>> {
    let id = sqlx::query_scalar!(
        "SELECT e.id FROM entries e JOIN postings p ON p.entry_id = e.id
         WHERE p.account_id = $1 AND e.event_type = 'opening_balance' AND e.status <> 'void'",
        account_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    match id {
        Some(id) => get(tx, id).await,
        None => Ok(None),
    }
}

/// The entry has a posting on an archived account or person.
pub async fn touches_archived(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM postings p
               JOIN accounts a ON a.id = p.account_id
               LEFT JOIN counterparties c ON c.id = a.counterparty_id
               WHERE p.entry_id = $1 AND (a.archived OR c.archived)) AS "exists!""#,
        id,
    )
    .fetch_one(tx)
    .await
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
