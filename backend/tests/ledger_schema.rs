mod common;

use cashflow_api::db::{app_tx, user_tx};
use cashflow_api::domain::Kind;
use common::app_pool;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

type Tx = Transaction<'static, Postgres>;

async fn user(app: &PgPool) -> Uuid {
    let mut tx = app_tx(app).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO users (display_name, locale, base_currency, timezone)
         VALUES ('U', 'en', 'USD', 'UTC') RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

#[track_caller]
fn assert_violates(e: sqlx::Error, sqlstate: &str, constraint: &str) {
    let d = e.as_database_error().expect("a database error");
    assert_eq!(
        (d.code().as_deref(), d.constraint()),
        (Some(sqlstate), Some(constraint)),
        "{d}"
    );
}

#[derive(Clone, Copy)]
struct Acc {
    kind: &'static str,
    name: Option<&'static str>,
    category_key: Option<&'static str>,
    counterparty: Option<Uuid>,
    parent: Option<Uuid>,
    currency: &'static str,
    is_cash: bool,
    opened_on: Option<&'static str>,
}

const NONE: Acc = Acc {
    kind: "",
    name: None,
    category_key: None,
    counterparty: None,
    parent: None,
    currency: "KRW",
    is_cash: false,
    opened_on: None,
};

fn own(kind: &'static str, name: &'static str) -> Acc {
    Acc {
        kind,
        name: Some(name),
        opened_on: Some("2026-01-01"),
        ..NONE
    }
}

fn category(kind: &'static str, key: &'static str) -> Acc {
    Acc {
        kind,
        category_key: Some(key),
        ..NONE
    }
}

fn person(kind: &'static str, id: Uuid) -> Acc {
    Acc {
        kind,
        counterparty: Some(id),
        ..NONE
    }
}

async fn account(tx: &mut Tx, user: Uuid, a: Acc) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO accounts (user_id, kind, name, category_key, counterparty_id, parent_id,
                               currency, is_cash, opened_on)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::date) RETURNING id",
    )
    .bind(user)
    .bind(a.kind)
    .bind(a.name)
    .bind(a.category_key)
    .bind(a.counterparty)
    .bind(a.parent)
    .bind(a.currency)
    .bind(a.is_cash)
    .bind(a.opened_on)
    .fetch_one(&mut **tx)
    .await
}

async fn counterparty(tx: &mut Tx, user: Uuid) -> Uuid {
    sqlx::query_scalar("INSERT INTO counterparties (user_id, name) VALUES ($1, 'F') RETURNING id")
        .bind(user)
        .fetch_one(&mut **tx)
        .await
        .unwrap()
}

async fn entry(tx: &mut Tx, user: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO entries (user_id, occurred_on, event_type)
         VALUES ($1, '2026-01-05', 'expense') RETURNING id",
    )
    .bind(user)
    .fetch_one(&mut **tx)
    .await
    .unwrap()
}

async fn post(
    tx: &mut Tx,
    user: Uuid,
    entry: Uuid,
    account: Uuid,
    amount: i64,
    currency: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO postings (user_id, entry_id, account_id, amount_minor, currency)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(user)
    .bind(entry)
    .bind(account)
    .bind(amount)
    .bind(currency)
    .execute(&mut **tx)
    .await
    .map(drop)
}

async fn link(
    tx: &mut Tx,
    user: Uuid,
    from: Uuid,
    to: Uuid,
    kind: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO entry_links (user_id, from_entry_id, to_entry_id, kind)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(user)
    .bind(from)
    .bind(to)
    .bind(kind)
    .execute(&mut **tx)
    .await
    .map(drop)
}

async fn audit(tx: &mut Tx, user: Uuid, entry: Uuid, action: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO audit_log (user_id, entry_id, action, before, after)
         VALUES ($1, $2, $3, '{}', '{}')",
    )
    .bind(user)
    .bind(entry)
    .bind(action)
    .execute(&mut **tx)
    .await
    .map(drop)
}

async fn user_category(
    tx: &mut Tx,
    user: Uuid,
    key: &str,
    kind: &str,
    name: Option<&str>,
    archived: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_categories (user_id, key, kind, name, archived)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(user)
    .bind(key)
    .bind(kind)
    .bind(name)
    .bind(archived)
    .execute(&mut **tx)
    .await
    .map(drop)
}

/// A committed balanced KRW expense of 5 and the rows it uses.
struct Ledger {
    user: Uuid,
    person: Uuid,
    bank: Uuid,
    food: Uuid,
    entry: Uuid,
}

async fn ledger(app: &PgPool) -> Ledger {
    let user = user(app).await;
    let mut tx = user_tx(app, user).await.unwrap();
    let person = counterparty(&mut tx, user).await;
    let bank = account(&mut tx, user, own("bank", "Bank")).await.unwrap();
    let food = account(&mut tx, user, category("expense", "food"))
        .await
        .unwrap();
    let entry = entry(&mut tx, user).await;
    post(&mut tx, user, entry, food, 5, "KRW").await.unwrap();
    post(&mut tx, user, entry, bank, -5, "KRW").await.unwrap();
    tx.commit().await.unwrap();
    Ledger {
        user,
        person,
        bank,
        food,
        entry,
    }
}

#[sqlx::test]
async fn unbalanced_entry_fails_at_commit(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    let cny = Acc {
        currency: "CNY",
        ..own("bank", "CNY")
    };
    let cny = account(&mut tx, l.user, cny).await.unwrap();
    tx.commit().await.unwrap();

    for (account, amount, currency) in [(l.bank, -4, "KRW"), (cny, -5, "CNY")] {
        let mut tx = user_tx(&app, l.user).await.unwrap();
        let e = entry(&mut tx, l.user).await;
        post(&mut tx, l.user, e, l.food, 5, "KRW").await.unwrap();
        post(&mut tx, l.user, e, account, amount, currency)
            .await
            .unwrap();
        assert_violates(tx.commit().await.unwrap_err(), "23514", "postings_balanced");
    }
    // `ledger` above committed +5/-5 KRW.
}

#[sqlx::test]
async fn updating_or_deleting_one_posting_fails_at_commit(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    for sql in [
        "UPDATE postings SET amount_minor = 6 WHERE amount_minor > 0 AND entry_id = $1",
        "DELETE FROM postings WHERE amount_minor > 0 AND entry_id = $1",
    ] {
        let mut tx = user_tx(&app, l.user).await.unwrap();
        let done = sqlx::query(sql)
            .bind(l.entry)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(done.rows_affected(), 1);
        assert_violates(tx.commit().await.unwrap_err(), "23514", "postings_balanced");
    }

    // The destination ends up balanced, so only the check of the old entry can catch the move.
    let mut tx = user_tx(&app, l.user).await.unwrap();
    let other = entry(&mut tx, l.user).await;
    post(&mut tx, l.user, other, l.bank, -5, "KRW")
        .await
        .unwrap();
    sqlx::query("UPDATE postings SET entry_id = $1 WHERE entry_id = $2 AND amount_minor > 0")
        .bind(other)
        .bind(l.entry)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_violates(tx.commit().await.unwrap_err(), "23514", "postings_balanced");
}

#[sqlx::test]
async fn foreign_keys_cannot_cross_users(pool: PgPool) {
    let app = app_pool(&pool).await;
    let a = ledger(&app).await;
    let b = ledger(&app).await;
    let as_b = || async { user_tx(&app, b.user).await.unwrap() };

    let mut tx = as_b().await;
    let e = post(&mut tx, b.user, b.entry, a.bank, 5, "KRW").await;
    assert_violates(e.unwrap_err(), "23503", "postings_account_fk");

    let mut tx = as_b().await;
    let e = post(&mut tx, b.user, a.entry, b.bank, 5, "KRW").await;
    assert_violates(e.unwrap_err(), "23503", "postings_entry_fk");

    let mut tx = as_b().await;
    let e = account(&mut tx, b.user, person("receivable", a.person)).await;
    assert_violates(e.unwrap_err(), "23503", "accounts_counterparty_fk");

    let mut tx = as_b().await;
    let child = Acc {
        parent: Some(a.food),
        ..category("expense", "coffee")
    };
    let e = account(&mut tx, b.user, child).await;
    assert_violates(e.unwrap_err(), "23503", "accounts_parent_fk");

    for (from, to, constraint) in [
        (b.entry, a.entry, "entry_links_to_fk"),
        (a.entry, b.entry, "entry_links_from_fk"),
    ] {
        let mut tx = as_b().await;
        let e = link(&mut tx, b.user, from, to, "refund_of").await;
        assert_violates(e.unwrap_err(), "23503", constraint);
    }

    let mut tx = as_b().await;
    let e = audit(&mut tx, b.user, a.entry, "edit").await;
    assert_violates(e.unwrap_err(), "23503", "audit_log_entry_fk");
}

#[sqlx::test]
async fn parent_must_have_the_same_currency(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    let child = Acc {
        parent: Some(l.food),
        currency: "VND",
        ..category("expense", "coffee")
    };
    let e = account(&mut tx, l.user, child).await;
    assert_violates(e.unwrap_err(), "23503", "accounts_parent_fk");
}

#[sqlx::test]
async fn posting_currency_must_match_account(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    let e = post(&mut tx, l.user, l.entry, l.bank, 5, "USD").await;
    assert_violates(e.unwrap_err(), "23503", "postings_account_fk");
}

#[sqlx::test]
async fn deleting_a_user_removes_the_ledger(pool: PgPool) {
    const ROWS: &str = "SELECT ARRAY[
        (SELECT count(*) FROM accounts), (SELECT count(*) FROM counterparties),
        (SELECT count(*) FROM entries), (SELECT count(*) FROM entry_links),
        (SELECT count(*) FROM postings), (SELECT count(*) FROM audit_log),
        (SELECT count(*) FROM user_categories)]";
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    account(&mut tx, l.user, person("receivable", l.person))
        .await
        .unwrap();
    let child = Acc {
        parent: Some(l.food),
        ..category("expense", "coffee")
    };
    account(&mut tx, l.user, child).await.unwrap();
    let refund = entry(&mut tx, l.user).await;
    link(&mut tx, l.user, refund, l.entry, "refund_of")
        .await
        .unwrap();
    audit(&mut tx, l.user, l.entry, "edit").await.unwrap();
    user_category(&mut tx, l.user, "food", "expense", None, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Another user sees none of it.
    let other = user(&app).await;
    let mut tx = user_tx(&app, other).await.unwrap();
    let n: Vec<i64> = sqlx::query_scalar(ROWS).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(n, [0, 0, 0, 0, 0, 0, 0]);
    drop(tx);

    let n: Vec<i64> = sqlx::query_scalar(ROWS).fetch_one(&pool).await.unwrap();
    assert_eq!(n, [4, 1, 2, 1, 2, 1, 1]);
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(l.user)
        .execute(&pool)
        .await
        .unwrap();
    let n: Vec<i64> = sqlx::query_scalar(ROWS).fetch_one(&pool).await.unwrap();
    assert_eq!(n, [0, 0, 0, 0, 0, 0, 0]);
}

#[sqlx::test]
async fn account_checks(pool: PgPool) {
    let app = app_pool(&pool).await;
    let user = user(&app).await;
    let mut tx = user_tx(&app, user).await.unwrap();
    let friend = counterparty(&mut tx, user).await;
    let cash = |kind: Kind| Acc {
        is_cash: true,
        ..own(kind.as_str(), kind.as_str())
    };
    let plain = |kind: Kind| own(kind.as_str(), kind.as_str());
    // Every kind the domain knows.
    for a in [
        cash(Kind::Bank),
        cash(Kind::Cash),
        cash(Kind::Wallet),
        plain(Kind::Deposit),
        plain(Kind::OtherAsset),
        plain(Kind::CreditCard),
        plain(Kind::Loan),
        person(Kind::Receivable.as_str(), friend),
        person(Kind::Payable.as_str(), friend),
        category(Kind::Income.as_str(), "salary"),
        category(Kind::Expense.as_str(), "food"),
        category(Kind::Equity.as_str(), "opening"),
        // The limit counts characters: 50 of these are 150 bytes.
        own(
            "bank",
            "가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가가",
        ),
    ] {
        account(&mut tx, user, a).await.expect(a.kind);
    }
    tx.commit().await.unwrap();

    let long = "123456789012345678901234567890123456789012345678901";
    let cases = [
        (
            Acc {
                kind: "gold",
                ..NONE
            },
            "accounts_kind_check",
        ),
        (
            Acc {
                name: None,
                ..own("bank", "")
            },
            "accounts_own_check",
        ),
        (own("loan", ""), "accounts_own_check"),
        (own("bank", long), "accounts_own_check"),
        (
            Acc {
                opened_on: None,
                ..own("credit_card", "n")
            },
            "accounts_own_check",
        ),
        (
            Acc {
                opened_on: Some("2026-01-01"),
                ..category("expense", "x")
            },
            "accounts_own_check",
        ),
        (
            Acc {
                kind: "receivable",
                ..NONE
            },
            "accounts_counterparty_check",
        ),
        (
            Acc {
                counterparty: Some(friend),
                ..own("bank", "n")
            },
            "accounts_counterparty_check",
        ),
        (
            Acc {
                kind: "expense",
                ..NONE
            },
            "accounts_category_check",
        ),
        (
            Acc {
                category_key: Some("x"),
                ..own("bank", "n")
            },
            "accounts_category_check",
        ),
        (
            Acc {
                is_cash: true,
                ..own("deposit", "n")
            },
            "accounts_cash_check",
        ),
    ];
    for (a, constraint) in cases {
        let mut tx = user_tx(&app, user).await.unwrap();
        let e = account(&mut tx, user, a).await;
        assert_violates(e.expect_err(constraint), "23514", constraint);
    }
}

#[sqlx::test]
async fn account_unique_indexes(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    account(&mut tx, l.user, person("receivable", l.person))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for (a, constraint) in [
        (category("expense", "food"), "accounts_category_unique"),
        (person("receivable", l.person), "accounts_person_unique"),
        (own("bank", "Bank"), "accounts_name_key"),
    ] {
        let mut tx = user_tx(&app, l.user).await.unwrap();
        let e = account(&mut tx, l.user, a).await;
        assert_violates(e.expect_err(constraint), "23505", constraint);
        drop(tx);

        let mut tx = user_tx(&app, l.user).await.unwrap();
        let usd = Acc {
            currency: "USD",
            ..a
        };
        account(&mut tx, l.user, usd).await.expect(constraint);
    }

    // Another kind may share a name (a bank and its card) or a category key.
    let mut tx = user_tx(&app, l.user).await.unwrap();
    for a in [own("credit_card", "Bank"), category("income", "food")] {
        account(&mut tx, l.user, a).await.expect(a.kind);
    }
    drop(tx);

    // Another user may use the name; so may the same user once the account is archived.
    ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    sqlx::query("UPDATE accounts SET archived = true WHERE id = $1")
        .bind(l.bank)
        .execute(&mut *tx)
        .await
        .unwrap();
    account(&mut tx, l.user, own("bank", "Bank")).await.unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test]
async fn entry_posting_and_link_checks(pool: PgPool) {
    const INSERT: &str = "INSERT INTO entries
        (user_id, occurred_on, event_type, status, idempotency_key, request_hash)
        VALUES ($1, '2026-01-05', $2, $3, $4, $5)";
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let other = user(&app).await;
    let hash: &[u8] = b"h";

    // The 17 constructors of `domain::events`; then keys may repeat across users only.
    let mut tx = user_tx(&app, l.user).await.unwrap();
    for event_type in [
        "income",
        "expense",
        "card_payment",
        "card_fee",
        "transfer",
        "lend",
        "collect",
        "borrow",
        "repay",
        "shared_expense",
        "pay_for",
        "refund",
        "deposit_paid",
        "deposit_returned",
        "exchange",
        "opening_balance",
        "adjustment",
    ] {
        sqlx::query(INSERT)
            .bind(l.user)
            .bind(event_type)
            .bind("to_confirm")
            .bind(None::<&str>)
            .bind(None::<&[u8]>)
            .execute(&mut *tx)
            .await
            .expect(event_type);
    }
    tx.commit().await.unwrap();
    for user in [l.user, other] {
        let mut tx = user_tx(&app, user).await.unwrap();
        sqlx::query(INSERT)
            .bind(user)
            .bind("income")
            .bind("void")
            .bind("k")
            .bind(hash)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    for (event_type, status, key, hash, sqlstate, constraint) in [
        (
            "gift",
            "confirmed",
            None,
            None,
            "23514",
            "entries_event_type_check",
        ),
        (
            "income",
            "planned",
            None,
            None,
            "23514",
            "entries_status_check",
        ),
        (
            "income",
            "confirmed",
            Some("k"),
            Some(hash),
            "23505",
            "entries_idempotency_key",
        ),
        (
            "income",
            "confirmed",
            Some("k2"),
            None,
            "23514",
            "entries_idempotency_check",
        ),
        (
            "income",
            "confirmed",
            None,
            Some(hash),
            "23514",
            "entries_idempotency_check",
        ),
    ] {
        let mut tx = user_tx(&app, l.user).await.unwrap();
        let e = sqlx::query(INSERT)
            .bind(l.user)
            .bind(event_type)
            .bind(status)
            .bind(key)
            .bind(hash)
            .execute(&mut *tx)
            .await;
        assert_violates(e.expect_err(constraint), sqlstate, constraint);
    }

    let mut tx = user_tx(&app, l.user).await.unwrap();
    let e = post(&mut tx, l.user, l.entry, l.bank, 0, "KRW").await;
    assert_violates(e.unwrap_err(), "23514", "postings_amount_check");

    let mut tx = user_tx(&app, l.user).await.unwrap();
    let e = link(&mut tx, l.user, l.entry, l.entry, "settles").await;
    assert_violates(e.unwrap_err(), "23514", "entry_links_kind_check");
}

#[sqlx::test]
async fn a_refund_has_one_purchase(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    let (other, refund) = (entry(&mut tx, l.user).await, entry(&mut tx, l.user).await);
    link(&mut tx, l.user, refund, l.entry, "refund_of")
        .await
        .unwrap();
    let e = link(&mut tx, l.user, refund, other, "refund_of").await;
    assert_violates(e.unwrap_err(), "23505", "entry_links_from_key");
}

#[sqlx::test]
async fn audit_log_is_append_only(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    for action in ["edit", "void"] {
        audit(&mut tx, l.user, l.entry, action).await.unwrap();
    }
    // Not the start of the transaction, which says nothing about the order.
    let times: i64 = sqlx::query_scalar("SELECT count(DISTINCT at) FROM audit_log")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(times, 2);
    tx.commit().await.unwrap();

    for sql in [
        "UPDATE audit_log SET action = 'void'",
        "DELETE FROM audit_log",
    ] {
        let mut tx = user_tx(&app, l.user).await.unwrap();
        let e = sqlx::query(sql).execute(&mut *tx).await.unwrap_err();
        let code = e.as_database_error().and_then(|d| d.code());
        assert_eq!(code.as_deref(), Some("42501"), "{sql}");
    }

    let mut tx = user_tx(&app, l.user).await.unwrap();
    let e = audit(&mut tx, l.user, l.entry, "restore").await;
    assert_violates(e.unwrap_err(), "23514", "audit_log_action_check");
}

#[sqlx::test]
async fn user_category_checks(pool: PgPool) {
    let app = app_pool(&pool).await;
    let owner = user(&app).await;
    let mut tx = user_tx(&app, owner).await.unwrap();
    let long = "가".repeat(50);
    for (key, kind, name, archived) in [
        ("a", "expense", Some("Pets"), false),
        // Free: another kind, an archived one, and defaults without a name.
        ("b", "income", Some("Pets"), false),
        ("c", "expense", Some("Pets"), true),
        ("d", "expense", None, false),
        ("e", "expense", None, false),
        ("f", "expense", Some(long.as_str()), false),
    ] {
        user_category(&mut tx, owner, key, kind, name, archived)
            .await
            .expect(key);
    }
    tx.commit().await.unwrap();

    let too_long = "a".repeat(51);
    for (key, kind, name, sqlstate, constraint) in [
        ("a", "expense", None, "23505", "user_categories_pkey"),
        (
            "g",
            "expense",
            Some("Pets"),
            "23505",
            "user_categories_name_key",
        ),
        ("g", "equity", None, "23514", "user_categories_kind_check"),
        (
            "g",
            "expense",
            Some(""),
            "23514",
            "user_categories_name_check",
        ),
        (
            "g",
            "expense",
            Some(too_long.as_str()),
            "23514",
            "user_categories_name_check",
        ),
    ] {
        let mut tx = user_tx(&app, owner).await.unwrap();
        let e = user_category(&mut tx, owner, key, kind, name, false).await;
        assert_violates(e.expect_err(constraint), sqlstate, constraint);
    }
}

#[sqlx::test]
async fn open_people_have_different_names(pool: PgPool) {
    let app = app_pool(&pool).await;
    let l = ledger(&app).await;
    let mut tx = user_tx(&app, l.user).await.unwrap();
    sqlx::query("UPDATE counterparties SET archived = true")
        .execute(&mut *tx)
        .await
        .unwrap();
    counterparty(&mut tx, l.user).await;
    let e = sqlx::query("UPDATE counterparties SET archived = false")
        .execute(&mut *tx)
        .await;
    assert_violates(e.unwrap_err(), "23505", "counterparties_name_key");
}
