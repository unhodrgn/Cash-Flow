use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use super::categories;
use crate::domain::{Account, Kind, Money};

#[derive(Serialize, ToSchema)]
pub struct AccountView {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub currency: String,
    pub is_cash: bool,
    pub opened_on: Date,
    pub archived: bool,
    /// The shown amount: for a card or loan, what is owed.
    pub balance: Money,
    /// Its part that was there on `opened_on`.
    pub opening_balance: Money,
}

/// One of the user's own accounts, the only kind with an opening date.
pub struct OwnAccount {
    pub account: Account,
    pub opened_on: Date,
    pub archived: bool,
}

pub struct NewAccount<'a> {
    pub name: &'a str,
    pub kind: Kind,
    pub currency: &'a str,
    pub is_cash: bool,
    pub opened_on: Date,
}

/// A second open account of the same kind, name and currency violates `accounts_name_key`.
pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    new: &NewAccount<'_>,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        "INSERT INTO accounts (user_id, name, kind, currency, is_cash, opened_on)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        user_id,
        new.name,
        new.kind.as_str(),
        new.currency,
        new.is_cash,
        new.opened_on,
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
        "UPDATE accounts SET name = COALESCE($2, name), archived = $3 WHERE id = $1",
        id,
        name,
        archived,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn list(tx: &mut PgConnection) -> sqlx::Result<Vec<AccountView>> {
    find(tx, None).await
}

pub async fn get(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<AccountView>> {
    Ok(find(tx, Some(id)).await?.pop())
}

/// Own accounts, oldest first; balances leave out void entries.
async fn find(tx: &mut PgConnection, id: Option<Uuid>) -> sqlx::Result<Vec<AccountView>> {
    let rows = sqlx::query!(
        r#"SELECT a.id, a.name AS "name!", a.kind, a.currency::text AS "currency!", a.is_cash,
                  a.opened_on AS "opened_on!", a.archived,
                  COALESCE(b.balance, 0)::bigint AS "balance!",
                  COALESCE(b.opening, 0)::bigint AS "opening!"
           FROM accounts a
           CROSS JOIN LATERAL (
               SELECT sum(p.amount_minor) AS balance,
                      sum(p.amount_minor) FILTER (WHERE e.event_type = 'opening_balance') AS opening
               FROM postings p JOIN entries e ON e.id = p.entry_id
               WHERE p.account_id = a.id AND e.status <> 'void'
           ) b
           WHERE a.opened_on IS NOT NULL AND ($1::uuid IS NULL OR a.id = $1)
           ORDER BY a.created_at, a.id"#,
        id,
    )
    .fetch_all(tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let debt = Kind::parse(&r.kind).is_some_and(Kind::is_debt);
            let shown = |amount: i64| Money {
                amount_minor: if debt { -amount } else { amount },
                currency: r.currency.clone(),
            };
            AccountView {
                id: r.id,
                name: r.name,
                kind: r.kind,
                is_cash: r.is_cash,
                opened_on: r.opened_on,
                archived: r.archived,
                balance: shown(r.balance),
                opening_balance: shown(r.opening),
                currency: r.currency,
            }
        })
        .collect())
}

pub async fn own(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<OwnAccount>> {
    let row = sqlx::query!(
        r#"SELECT kind, currency::text AS "currency!", opened_on AS "opened_on!", archived
           FROM accounts WHERE id = $1 AND opened_on IS NOT NULL"#,
        id,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| OwnAccount {
        account: Account {
            id,
            kind: Kind::parse(&r.kind).expect("accounts_kind_check"),
            currency: r.currency,
        },
        opened_on: r.opened_on,
        archived: r.archived,
    }))
}

/// Get or create the account of a category, its parent first; `None` if the user has no such category.
pub async fn category(
    tx: &mut PgConnection,
    user_id: Uuid,
    kind: Kind,
    key: &str,
    currency: &str,
) -> sqlx::Result<Option<Account>> {
    let Some(category) = categories::find(tx, kind, key).await? else {
        return Ok(None);
    };
    let parent_id = match &category.parent_key {
        Some(parent) => Some(keyed(tx, user_id, kind, parent, None, currency).await?.id),
        None => None,
    };
    let account = keyed(tx, user_id, kind, key, parent_id, currency).await?;
    Ok(Some(account))
}

/// Get or create a system equity account.
pub async fn equity(
    tx: &mut PgConnection,
    user_id: Uuid,
    key: &str,
    currency: &str,
) -> sqlx::Result<Account> {
    keyed(tx, user_id, Kind::Equity, key, None, currency).await
}

/// Get or create the account of what a person owes or is owed.
pub async fn person(
    tx: &mut PgConnection,
    user_id: Uuid,
    kind: Kind,
    counterparty_id: Uuid,
    currency: &str,
) -> sqlx::Result<Account> {
    sqlx::query!(
        "INSERT INTO accounts (user_id, kind, counterparty_id, currency)
         VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
        user_id,
        kind.as_str(),
        counterparty_id,
        currency,
    )
    .execute(&mut *tx)
    .await?;
    let id = sqlx::query_scalar!(
        "SELECT id FROM accounts
         WHERE user_id = $1 AND kind = $2 AND counterparty_id = $3 AND currency = $4",
        user_id,
        kind.as_str(),
        counterparty_id,
        currency,
    )
    .fetch_one(tx)
    .await?;
    Ok(Account {
        id,
        kind,
        currency: currency.into(),
    })
}

/// The date of the opening balance on a person's account, leaving out entry `except`.
pub async fn person_opening(
    tx: &mut PgConnection,
    account_id: Uuid,
    except: Option<Uuid>,
) -> sqlx::Result<Option<Date>> {
    sqlx::query_scalar!(
        "SELECT min(e.occurred_on) FROM postings p JOIN entries e ON e.id = p.entry_id
         WHERE p.account_id = $1 AND e.event_type = 'opening_balance'
           AND e.status <> 'void' AND e.id IS DISTINCT FROM $2",
        account_id,
        except,
    )
    .fetch_one(tx)
    .await
}

/// The date of the earliest entry on an account, leaving out entry `except`.
pub async fn first_entry(
    tx: &mut PgConnection,
    account_id: Uuid,
    except: Option<Uuid>,
) -> sqlx::Result<Option<Date>> {
    sqlx::query_scalar!(
        "SELECT min(e.occurred_on) FROM postings p JOIN entries e ON e.id = p.entry_id
         WHERE p.account_id = $1 AND e.status <> 'void' AND e.id IS DISTINCT FROM $2",
        account_id,
        except,
    )
    .fetch_one(tx)
    .await
}

/// Insert then select: of two first uses at once, the second waits and finds the first's row.
async fn keyed(
    tx: &mut PgConnection,
    user_id: Uuid,
    kind: Kind,
    key: &str,
    parent_id: Option<Uuid>,
    currency: &str,
) -> sqlx::Result<Account> {
    sqlx::query!(
        "INSERT INTO accounts (user_id, kind, category_key, parent_id, currency)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
        user_id,
        kind.as_str(),
        key,
        parent_id,
        currency,
    )
    .execute(&mut *tx)
    .await?;
    let id = sqlx::query_scalar!(
        "SELECT id FROM accounts
         WHERE user_id = $1 AND kind = $2 AND category_key = $3 AND currency = $4",
        user_id,
        kind.as_str(),
        key,
        currency,
    )
    .fetch_one(tx)
    .await?;
    Ok(Account {
        id,
        kind,
        currency: currency.into(),
    })
}
