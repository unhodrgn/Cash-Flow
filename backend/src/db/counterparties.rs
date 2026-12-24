use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::Money;

#[derive(Serialize, ToSchema)]
pub struct Counterparty {
    pub id: Uuid,
    pub name: String,
    pub archived: bool,
    /// Display name of the linked Cash Flow user, when connected (never exposes email).
    pub linked_display_name: Option<String>,
    /// Net per currency, without zeros: above 0 the person owes the user, below 0 the user owes them.
    pub balances: Vec<Money>,
}

/// A second open person with the same name violates `counterparties_name_key`.
pub async fn insert(tx: &mut PgConnection, user_id: Uuid, name: &str) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        "INSERT INTO counterparties (user_id, name) VALUES ($1, $2) RETURNING id",
        user_id,
        name,
    )
    .fetch_one(tx)
    .await
}

/// `None` leaves the name unchanged. The name must be unique, as in `insert`.
pub async fn update(
    tx: &mut PgConnection,
    id: Uuid,
    name: Option<&str>,
    archived: bool,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE counterparties SET name = COALESCE($2, name), archived = $3 WHERE id = $1",
        id,
        name,
        archived,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn list(tx: &mut PgConnection) -> sqlx::Result<Vec<Counterparty>> {
    find(tx, None).await
}

pub async fn get(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<Counterparty>> {
    Ok(find(tx, Some(id)).await?.pop())
}

/// By name; balances leave out void entries.
async fn find(tx: &mut PgConnection, id: Option<Uuid>) -> sqlx::Result<Vec<Counterparty>> {
    let rows = sqlx::query!(
        r#"SELECT c.id, c.name, c.archived,
                  peer.display_name AS "linked_display_name?",
                  b.currency AS "currency?", b.amount_minor AS "amount_minor?"
           FROM counterparties c
           LEFT JOIN counterparty_links l
             ON (l.user_a_id = c.user_id AND l.counterparty_a_id = c.id)
             OR (l.user_b_id = c.user_id AND l.counterparty_b_id = c.id)
           LEFT JOIN users peer
             ON peer.id = CASE WHEN l.user_a_id = c.user_id THEN l.user_b_id ELSE l.user_a_id END
           LEFT JOIN (
               SELECT a.counterparty_id, a.currency::text AS currency,
                      sum(p.amount_minor)::bigint AS amount_minor
               FROM accounts a
               JOIN postings p ON p.account_id = a.id
               JOIN entries e ON e.id = p.entry_id
               WHERE a.counterparty_id IS NOT NULL AND e.status <> 'void'
               GROUP BY a.counterparty_id, a.currency
               HAVING sum(p.amount_minor) <> 0
           ) b ON b.counterparty_id = c.id
           WHERE $1::uuid IS NULL OR c.id = $1
           ORDER BY c.name, c.id, b.currency"#,
        id,
    )
    .fetch_all(tx)
    .await?;
    let people = rows.chunk_by(|a, b| a.id == b.id).map(|rows| Counterparty {
        id: rows[0].id,
        name: rows[0].name.clone(),
        archived: rows[0].archived,
        linked_display_name: rows[0].linked_display_name.clone(),
        balances: rows
            .iter()
            .filter_map(|r| {
                Some(Money {
                    amount_minor: r.amount_minor?,
                    currency: r.currency.clone()?,
                })
            })
            .collect(),
    });
    Ok(people.collect())
}

/// Whether the person is archived; `None` if the user has none with this id.
pub async fn archived(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<bool>> {
    sqlx::query_scalar!("SELECT archived FROM counterparties WHERE id = $1", id)
        .fetch_optional(tx)
        .await
}

/// One of the person's accounts is not at 0; their net can still be.
pub async fn has_open_debt(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM accounts a
               JOIN postings p ON p.account_id = a.id
               JOIN entries e ON e.id = p.entry_id
               WHERE a.counterparty_id = $1 AND e.status <> 'void'
               GROUP BY a.id HAVING sum(p.amount_minor) <> 0) AS "exists!""#,
        id,
    )
    .fetch_one(tx)
    .await
}
