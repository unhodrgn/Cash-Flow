mod common;

use std::time::Duration;

use axum::http::StatusCode;
use cashflow_api::{
    AppState,
    db::{self, user_tx},
    domain::{Kind, Money, categories, events},
};
use common::{send, signed_up, state};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, Month};
use uuid::Uuid;

fn account(name: &str, kind: &str, currency: &str, amount: i64) -> Value {
    json!({
        "name": name, "kind": kind, "currency": currency, "opened_on": "2026-01-01",
        "opening_balance": {"amount_minor": amount, "currency": currency}
    })
}

fn first_of(month: Month) -> Date {
    Date::from_calendar_date(2026, month, 1).unwrap()
}

async fn create(state: &AppState, cookie: &str, body: Value) -> (StatusCode, Value) {
    let (status, _, body) = send(state, "POST", "/api/v1/accounts", Some(body), Some(cookie)).await;
    (status, body)
}

async fn get(state: &AppState, cookie: &str, uri: &str) -> Value {
    let (status, _, body) = send(state, "GET", uri, None, Some(cookie)).await;
    assert_eq!(status, StatusCode::OK, "{uri}");
    body
}

async fn count(owner: &PgPool, table: &'static str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(owner)
        .await
        .unwrap()
}

async fn user_id(owner: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE email = $1::text::citext")
        .bind(email)
        .fetch_one(owner)
        .await
        .unwrap()
}

#[sqlx::test]
async fn create_and_list_accounts(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&state, &pool, "ann@x.com").await;

    let (status, bank) = create(
        &state,
        &cookie,
        account("  Kookmin  ", "bank", "KRW", 1_000_000),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        bank,
        json!({
            "id": bank["id"], "name": "Kookmin", "kind": "bank", "currency": "KRW",
            "is_cash": true, "opened_on": "2026-01-01", "archived": false,
            "balance": {"amount_minor": 1_000_000, "currency": "KRW"},
            "opening_balance": {"amount_minor": 1_000_000, "currency": "KRW"}
        })
    );
    let (status, card) = create(
        &state,
        &cookie,
        account("Card", "credit_card", "KRW", 40_000),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(card["is_cash"], false);
    assert_eq!(card["balance"]["amount_minor"], 40_000);

    let list = get(&state, &cookie, "/api/v1/accounts").await;
    assert_eq!(list, json!([bank, card]), "oldest first, debt positive");

    let stored: Vec<(String, i64, String, Date, String)> = sqlx::query_as(
        "SELECT a.kind, p.amount_minor, e.status, e.occurred_on, q.category_key
         FROM postings p
         JOIN accounts a ON a.id = p.account_id AND a.name IS NOT NULL
         JOIN entries e ON e.id = p.entry_id AND e.event_type = 'opening_balance'
         JOIN postings o ON o.entry_id = e.id AND o.id <> p.id
         JOIN accounts q ON q.id = o.account_id AND q.kind = 'equity' AND q.currency = a.currency
         ORDER BY a.kind",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let row = |kind: &str, amount| {
        (
            kind.to_string(),
            amount,
            "confirmed".to_string(),
            first_of(Month::January),
            categories::OPENING_BALANCE.to_string(),
        )
    };
    assert_eq!(
        stored,
        [row("bank", 1_000_000), row("credit_card", -40_000)]
    );

    // The balance leaves out void entries.
    sqlx::query("UPDATE entries SET status = 'void'")
        .execute(&pool)
        .await
        .unwrap();
    let list = get(&state, &cookie, "/api/v1/accounts").await;
    assert_eq!(list[0]["balance"]["amount_minor"], 0);
    assert_eq!(list[0]["opening_balance"]["amount_minor"], 0);
}

#[sqlx::test]
async fn zero_opening_balance_has_no_entry(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&state, &pool, "ann@x.com").await;
    let mut body = account("Cash", "cash", "VND", 0);
    body["is_cash"] = json!(false);
    let (status, res) = create(&state, &cookie, body).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(res["is_cash"], false);
    assert_eq!(
        res["balance"],
        json!({"amount_minor": 0, "currency": "VND"})
    );
    assert_eq!(count(&pool, "entries").await, 0);
    assert_eq!(get(&state, &cookie, "/api/v1/accounts").await, json!([res]));
}

#[sqlx::test]
async fn same_name_and_currency_is_409(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&state, &pool, "ann@x.com").await;
    let krw = account("Kookmin", "bank", "KRW", 10);
    let (status, _) = create(&state, &cookie, krw.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, err) = create(&state, &cookie, krw).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "name_in_use");
    assert_eq!(count(&pool, "entries").await, 1);
    // The bank and its equity account.
    assert_eq!(count(&pool, "accounts").await, 2);

    let (status, _) = create(&state, &cookie, account("Kookmin", "bank", "CNY", 10)).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[sqlx::test]
async fn account_validation(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&state, &pool, "ann@x.com").await;
    let (today, tomorrow): (Date, Date) = sqlx::query_as(
        "SELECT (now() AT TIME ZONE 'Asia/Seoul')::date, (now() AT TIME ZONE 'Asia/Seoul')::date + 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let good = || account("A", "bank", "KRW", 5);
    let with = |key: &str, value: Value| {
        let mut body = good();
        body[key] = value;
        body
    };
    let money = |amount: i64, currency: &str| {
        with(
            "opening_balance",
            json!({"amount_minor": amount, "currency": currency}),
        )
    };
    let cases = [
        (with("name", json!("  ")), "name", "required"),
        (with("name", json!("a".repeat(51))), "name", "too_long"),
        (with("name", json!("a\0")), "name", "invalid"),
        (with("kind", json!("receivable")), "kind", "invalid"),
        (with("kind", json!("nope")), "kind", "invalid"),
        (account("A", "bank", "EUR", 5), "currency", "invalid"),
        (account("A", "bank", "KRW ", 5), "currency", "invalid"),
        (account("A", "bank", "K\0W", 5), "currency", "invalid"),
        (
            json!({
                "name": "A", "kind": "deposit", "currency": "KRW", "is_cash": true,
                "opened_on": "2026-01-01",
                "opening_balance": {"amount_minor": 5, "currency": "KRW"}
            }),
            "is_cash",
            "invalid",
        ),
        (
            with("opened_on", json!(tomorrow.to_string())),
            "opened_on",
            "in_future",
        ),
        (
            with("opened_on", json!("1899-12-31")),
            "opened_on",
            "invalid",
        ),
        (money(5, "USD"), "opening_balance", "currency_mismatch"),
        (money(0, "USD"), "opening_balance", "currency_mismatch"),
        (
            money(1_000_000_000_000_001, "KRW"),
            "opening_balance",
            "too_large",
        ),
        (money(i64::MIN, "KRW"), "opening_balance", "too_large"),
    ];
    // A misspelt `is_cash` would otherwise give a cash account, which cannot be changed later.
    let (status, err) = create(&state, &cookie, with("iscash", json!(false))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_body");
    for (body, field, reason) in cases {
        let (status, err) = create(&state, &cookie, body.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(err["error"]["code"], "validation", "{body}");
        assert_eq!(err["error"]["fields"], json!({field: reason}), "{body}");
    }

    // A year before 0 is refused either by the parser or by the range check, never with a 500.
    let (status, _) = create(&state, &cookie, with("opened_on", json!("-0001-01-01"))).await;
    assert!(status.is_client_error(), "{status}");
    for body in [
        with("opened_on", json!("2026-02-30")),
        money(5, "KRW")
            .to_string()
            .replace("\"amount_minor\":5", "\"amount_minor\":12.5")
            .parse()
            .unwrap(),
    ] {
        let (status, _) = create(&state, &cookie, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let body = json!({
        "name": "", "kind": "equity", "currency": "EUR", "is_cash": true, "opened_on": "1800-01-01",
        "opening_balance": {"amount_minor": 1_000_000_000_000_001_i64, "currency": "KRW"}
    });
    let (_, err) = create(&state, &cookie, body).await;
    assert_eq!(
        err["error"]["fields"],
        json!({
            "name": "required", "kind": "invalid", "currency": "invalid", "is_cash": "invalid",
            "opened_on": "invalid", "opening_balance": "currency_mismatch"
        })
    );
    assert_eq!(count(&pool, "accounts").await, 0);
    assert_eq!(count(&pool, "entries").await, 0);

    // The limits themselves are accepted.
    for (name, opened_on, amount) in [
        ("today", today.to_string(), 1_000_000_000_000_000_i64),
        ("old", "1900-01-01".into(), -1_000_000_000_000_000),
    ] {
        let mut body = account(name, "bank", "KRW", amount);
        body["opened_on"] = json!(opened_on);
        let (status, res) = create(&state, &cookie, body).await;
        assert_eq!(status, StatusCode::CREATED, "{res}");
        assert_eq!(res["balance"]["amount_minor"], amount);
    }
}

/// 25 hours apart, so their dates differ at any time of day.
#[sqlx::test]
async fn opened_on_is_judged_in_the_users_timezone(pool: PgPool) {
    let state = state(&pool).await;
    let today: Date = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Pacific/Kiritimati')::date")
        .fetch_one(&pool)
        .await
        .unwrap();
    for (email, zone, expected) in [
        ("ann@x.com", "Pacific/Kiritimati", StatusCode::CREATED),
        (
            "bob@x.com",
            "Pacific/Pago_Pago",
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let cookie = signed_up(&state, &pool, email).await;
        let body = Some(json!({ "timezone": zone }));
        let (status, _, _) = send(&state, "PATCH", "/api/v1/me", body, Some(&cookie)).await;
        assert_eq!(status, StatusCode::OK);
        let mut body = account("A", "bank", "KRW", 5);
        body["opened_on"] = json!(today.to_string());
        let (status, res) = create(&state, &cookie, body).await;
        assert_eq!(status, expected, "{zone}: {res}");
        if status != StatusCode::CREATED {
            assert_eq!(res["error"]["fields"], json!({"opened_on": "in_future"}));
        }
    }
}

#[sqlx::test]
async fn person_accounts_are_per_kind_and_currency(pool: PgPool) {
    let state = state(&pool).await;
    signed_up(&state, &pool, "ann@x.com").await;
    let user = user_id(&pool, "ann@x.com").await;
    let mut tx = user_tx(&state.pool, user).await.unwrap();
    let minh = db::counterparties::insert(&mut tx, user, "Minh")
        .await
        .unwrap();

    let mut ids = Vec::new();
    for (kind, currency) in [
        (Kind::Receivable, "KRW"),
        (Kind::Receivable, "KRW"),
        (Kind::Payable, "KRW"),
        (Kind::Receivable, "VND"),
    ] {
        let account = db::accounts::person(&mut tx, user, kind, minh, currency)
            .await
            .unwrap();
        assert_eq!((account.kind, account.currency.as_str()), (kind, currency));
        ids.push(account.id);
    }
    assert_eq!(ids[0], ids[1]);
    assert_ne!(ids[0], ids[2]);
    assert_ne!(ids[0], ids[3]);
    assert_ne!(ids[2], ids[3]);
}

#[sqlx::test]
async fn accounts_and_people_are_private(pool: PgPool) {
    let state = state(&pool).await;
    let ann = signed_up(&state, &pool, "ann@x.com").await;
    let bob = signed_up(&state, &pool, "bob@x.com").await;
    let (status, _) = create(&state, &ann, account("Kookmin", "bank", "KRW", 10)).await;
    assert_eq!(status, StatusCode::CREATED);

    let post = async |cookie: &str, name: &str| {
        let body = json!({ "name": name });
        send(
            &state,
            "POST",
            "/api/v1/counterparties",
            Some(body),
            Some(cookie),
        )
        .await
    };
    let (status, _, minh) = post(&ann, " Minh ").await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        minh,
        json!({"id": minh["id"], "name": "Minh", "archived": false, "linked_display_name": null, "balances": []})
    );
    let body = json!({ "name": "An", "nickname": "A" });
    let (status, _, err) = send(
        &state,
        "POST",
        "/api/v1/counterparties",
        Some(body),
        Some(&ann),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    let (status, _, other) = post(&ann, "Lan").await;
    assert_eq!(status, StatusCode::CREATED);
    for (name, reason) in [("", "required"), ("a\0", "invalid")] {
        let (status, _, err) = post(&ann, name).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["error"]["fields"], json!({"name": reason}));
    }
    let (_, _, err) = post(&ann, &"a".repeat(51)).await;
    assert_eq!(err["error"]["fields"], json!({"name": "too_long"}));

    let people = get(&state, &ann, "/api/v1/counterparties").await;
    let people = people.as_array().unwrap();
    assert_eq!(people.len(), 2);
    assert!(people.contains(&minh) && people.contains(&other));
    assert_eq!(get(&state, &bob, "/api/v1/accounts").await, json!([]));
    assert_eq!(get(&state, &bob, "/api/v1/counterparties").await, json!([]));

    // The functions Task 6 looks ids up with see only the caller's rows.
    let account_id: Uuid = sqlx::query_scalar("SELECT id FROM accounts WHERE name = 'Kookmin'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let minh_id: Uuid = minh["id"].as_str().unwrap().parse().unwrap();
    for (email, visible) in [("ann@x.com", true), ("bob@x.com", false)] {
        let mut tx = user_tx(&state.pool, user_id(&pool, email).await)
            .await
            .unwrap();
        let own = db::accounts::own(&mut tx, account_id).await.unwrap();
        assert_eq!(own.is_some(), visible);
        if let Some(own) = own {
            assert_eq!(own.account.kind, Kind::Bank);
            assert_eq!(own.account.currency, "KRW");
            assert_eq!(own.opened_on, first_of(Month::January));
        }
        let archived = db::counterparties::archived(&mut tx, minh_id)
            .await
            .unwrap();
        assert_eq!(archived, visible.then_some(false));
    }
}

#[sqlx::test]
async fn categories_list(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&state, &pool, "ann@x.com").await;
    let list = get(&state, &cookie, "/api/v1/categories").await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 20);
    assert!(list.contains(
        &json!({"key": "food", "kind": "expense", "parent_key": "living",
                                    "name": null, "archived": false})
    ));
    assert!(list.contains(
        &json!({"key": "salary", "kind": "income", "parent_key": null,
                                    "name": null, "archived": false})
    ));

    for uri in [
        "/api/v1/categories",
        "/api/v1/accounts",
        "/api/v1/counterparties",
    ] {
        let (status, _, _) = send(&state, "GET", uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test]
async fn first_use_of_a_category_at_the_same_time(pool: PgPool) {
    let state = state(&pool).await;
    signed_up(&state, &pool, "ann@x.com").await;
    let user = user_id(&pool, "ann@x.com").await;

    let mut first = user_tx(&state.pool, user).await.unwrap();
    let food = db::accounts::category(&mut first, user, Kind::Expense, "food", "VND")
        .await
        .unwrap()
        .unwrap();
    let app = state.pool.clone();
    let second = tokio::spawn(async move {
        let mut tx = user_tx(&app, user).await.unwrap();
        let food = db::accounts::category(&mut tx, user, Kind::Expense, "food", "VND")
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        food
    });
    // Long enough for the second to reach the first's uncommitted row and wait on it.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!second.is_finished());
    first.commit().await.unwrap();
    assert_eq!(second.await.unwrap().id, food.id);

    let rows: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT a.category_key, a.currency::text, p.category_key IS NOT DISTINCT FROM 'living'
         FROM accounts a LEFT JOIN accounts p ON p.id = a.parent_id ORDER BY a.category_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("food".into(), "VND".into(), true),
            ("living".into(), "VND".into(), false)
        ]
    );
}

#[sqlx::test]
async fn insert_entry_idempotency_and_refund_link(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&state, &pool, "ann@x.com").await;
    let (_, bank) = create(&state, &cookie, account("Kookmin", "bank", "KRW", 0)).await;
    let bank_id: Uuid = bank["id"].as_str().unwrap().parse().unwrap();
    let user = user_id(&pool, "ann@x.com").await;

    let mut tx = user_tx(&state.pool, user).await.unwrap();
    let bank = db::accounts::own(&mut tx, bank_id).await.unwrap().unwrap();
    let food = db::accounts::category(&mut tx, user, Kind::Expense, "food", "KRW")
        .await
        .unwrap()
        .unwrap();
    let amount = Money {
        amount_minor: 9_500,
        currency: "KRW".into(),
    };
    let spent = events::expense(&bank.account, &food, &amount).unwrap();
    let mut new = db::entries::NewEntry {
        occurred_on: first_of(Month::March),
        description: "lunch",
        to_confirm: true,
        refund_of: None,
        idempotency: Some(("key-1", b"hash")),
    };
    let first = db::entries::insert(&mut tx, user, &new, &spent)
        .await
        .unwrap();
    let refunded = events::refund(&bank.account, Some(&food), &amount, &[]).unwrap();
    new.to_confirm = false;
    new.refund_of = Some(first);
    new.idempotency = None;
    let refund = db::entries::insert(&mut tx, user, &new, &refunded)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // A taken key is an error, which aborts its transaction.
    let mut tx = user_tx(&state.pool, user).await.unwrap();
    new.refund_of = None;
    new.idempotency = Some(("key-1", b"hash"));
    let err = db::entries::insert(&mut tx, user, &new, &spent)
        .await
        .unwrap_err();
    let constraint = err.as_database_error().and_then(|e| e.constraint());
    assert_eq!(constraint, Some("entries_idempotency_key"));
    drop(tx);

    assert_eq!(count(&pool, "entries").await, 2);
    assert_eq!(count(&pool, "postings").await, 4);
    let links: Vec<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT from_entry_id, to_entry_id, kind FROM entry_links")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(links, [(refund, first, "refund_of".to_string())]);
    let status: String = sqlx::query_scalar("SELECT status FROM entries WHERE id = $1")
        .bind(first)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "to_confirm");
}
