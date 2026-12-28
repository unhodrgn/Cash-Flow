mod common;

use axum::http::StatusCode;
use common::{
    User, audit, count, dated, event, krw, lunch, money, owes, post_entry, send, share, state, uuid,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

async fn counts(owner: &PgPool) -> [i64; 3] {
    [
        count(owner, "accounts").await,
        count(owner, "entries").await,
        count(owner, "postings").await,
    ]
}

/// (category key, currency) of an entry's postings on accounts of `kind`.
async fn keys(owner: &PgPool, entry: &Value, kind: &str) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT a.category_key, p.currency::text FROM postings p
         JOIN accounts a ON a.id = p.account_id
         WHERE p.entry_id = $1 AND a.kind = $2 ORDER BY 1, 2",
    )
    .bind(uuid(&entry["id"]))
    .bind(kind)
    .fetch_all(owner)
    .await
    .unwrap()
}

fn pair(key: &str, currency: &str) -> (String, String) {
    (key.into(), currency.into())
}

#[sqlx::test]
async fn each_event_type_is_stored(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let savings = ann.account("savings", "bank", "KRW", "2026-01-01").await;
    let card = ann
        .account("card", "credit_card", "KRW", "2026-01-01")
        .await;
    let loan = ann.account("loan", "loan", "KRW", "2026-01-01").await;
    let deposit = ann.account("deposit", "deposit", "KRW", "2026-01-01").await;
    let cny = ann.account("cny", "bank", "CNY", "2026-01-01").await;
    let minh = ann.person("Minh").await;

    let cases = [
        (
            "income",
            json!({"to": bank, "source": "salary", "amount": krw(10)}),
        ),
        (
            "expense",
            json!({"from": card, "category": "food", "amount": krw(10)}),
        ),
        (
            "card_payment",
            json!({"card": card, "from": bank, "amount": krw(10)}),
        ),
        ("card_fee", json!({"card": card, "amount": krw(10)})),
        (
            "transfer",
            json!({"from": bank, "to": savings, "amount": krw(10)}),
        ),
        (
            "lend",
            json!({"from": bank, "counterparty_id": minh, "amount": krw(10)}),
        ),
        (
            "collect",
            json!({"to": bank, "counterparty_id": minh, "amount": krw(10)}),
        ),
        (
            "borrow",
            json!({"to": bank, "counterparty_id": minh, "amount": krw(10)}),
        ),
        (
            "borrow",
            json!({"to": bank, "loan": loan, "amount": krw(10)}),
        ),
        (
            "repay",
            json!({"from": bank, "counterparty_id": minh, "principal": krw(10)}),
        ),
        (
            "repay",
            json!({"from": bank, "loan": loan, "principal": krw(10), "interest": krw(1)}),
        ),
        (
            "shared_expense",
            json!({"from": bank, "amount": krw(10), "others": [share(&minh, 4)], "category": "food"}),
        ),
        (
            "pay_for",
            json!({"from": bank, "counterparty_id": minh, "amount": krw(10)}),
        ),
        (
            "refund",
            json!({"to": bank, "amount": krw(10), "category": "food"}),
        ),
        (
            "deposit_paid",
            json!({"from": bank, "deposit": deposit, "amount": krw(10)}),
        ),
        (
            "deposit_returned",
            json!({"to": bank, "deposit": deposit, "amount": krw(10)}),
        ),
        (
            "exchange",
            json!({"from": cny, "from_amount": money(500, "CNY"), "to": bank,
                   "to_amount": krw(1000), "fee": money(5, "CNY")}),
        ),
        (
            "opening_balance",
            json!({"counterparty_id": minh, "direction": "owed_to_me", "amount": krw(10)}),
        ),
        (
            "opening_balance",
            json!({"counterparty_id": minh, "direction": "owed_by_me", "amount": krw(10)}),
        ),
        (
            "adjustment",
            json!({"account": card, "amount": krw(-10), "description": "counted again"}),
        ),
    ];
    let mut saved = Vec::new();
    for (kind, fields) in cases {
        let res = ann.saved(event(kind, fields)).await;
        assert_eq!(res["type"], kind);
        assert_eq!(res["status"], "confirmed", "{res}");
        assert_eq!(res["occurred_on"], "2026-03-05");
        assert_eq!(res["refund_of"], Value::Null);
        let mut sums = std::collections::HashMap::<&str, i64>::new();
        for p in res["postings"].as_array().unwrap() {
            let amount = &p["amount"];
            *sums
                .entry(amount["currency"].as_str().unwrap())
                .or_default() += amount["amount_minor"].as_i64().unwrap();
        }
        assert!(sums.values().all(|&s| s == 0), "{res}");
        saved.push(res);
    }
    assert_eq!(count(&pool, "entries").await, 20);

    let exchange = &saved[16];
    assert_eq!(
        keys(&pool, exchange, "equity").await,
        [pair("fx_trading", "CNY"), pair("fx_trading", "KRW")]
    );
    assert_eq!(
        keys(&pool, exchange, "expense").await,
        [pair("fees_interest", "CNY")]
    );
    for person in [&saved[17], &saved[18]] {
        assert_eq!(
            keys(&pool, person, "equity").await,
            [pair("opening_balance", "KRW")]
        );
    }
    assert_eq!(
        keys(&pool, &saved[19], "equity").await,
        [pair("balance_adjustment", "KRW")]
    );
    assert_eq!(saved[19]["description"], "counted again");

    // Design §7.3: a transfer with a fee.
    let res = ann
        .saved(event(
            "transfer",
            json!({"from": bank, "to": savings, "amount": krw(100_000), "fee": krw(500),
                   "description": "rent share"}),
        ))
        .await;
    let fees: Uuid = sqlx::query_scalar(
        "SELECT id FROM accounts WHERE category_key = 'fees_interest' AND currency = 'KRW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut actual: Vec<(Uuid, i64)> = res["postings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                uuid(&p["account_id"]),
                p["amount"]["amount_minor"].as_i64().unwrap(),
            )
        })
        .collect();
    let mut expected = vec![
        (uuid(&savings), 100_000),
        (uuid(&bank), -100_000),
        (fees, 500),
        (uuid(&bank), -500),
    ];
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);

    // No category: uncategorised, to confirm; so is a refund of it.
    let spent = ann
        .saved(event("expense", json!({"from": bank, "amount": krw(10)})))
        .await;
    assert_eq!(spent["status"], "to_confirm");
    assert_eq!(
        keys(&pool, &spent, "expense").await,
        [pair("uncategorised", "KRW")]
    );
    let back = ann
        .saved(event(
            "refund",
            json!({"to": bank, "amount": krw(5), "refund_of": spent["id"]}),
        ))
        .await;
    assert_eq!(back["status"], "to_confirm");
    assert_eq!(back["refund_of"], spent["id"]);
}

#[sqlx::test]
async fn same_key_creates_one_entry(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let body = lunch(&bank, krw(9_500));

    let post = async |key| post_entry(&ann.state, &ann.cookie, Some(key), &body).await;
    let (first, again) = (post("k1").await, post("k1").await);
    assert_eq!(first.0, StatusCode::CREATED, "{}", first.1);
    assert_eq!(again.0, StatusCode::OK, "{}", again.1);
    assert_eq!(first.1, again.1);
    assert_eq!(count(&pool, "entries").await, 1);

    // Holds both saves back from inserting, so they overlap whatever the timing.
    let mut gate = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE entries IN SHARE MODE")
        .execute(&mut *gate)
        .await
        .unwrap();
    let release = async {
        let waiting = "SELECT count(*) FROM pg_stat_activity
                       WHERE datname = current_database() AND wait_event_type = 'Lock'";
        for attempt in 0.. {
            let n: i64 = sqlx::query_scalar(waiting).fetch_one(&pool).await.unwrap();
            if n == 2 {
                break;
            }
            assert!(attempt < 500, "{n} of 2 saves are waiting");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        gate.commit().await.unwrap();
    };
    let (a, b, ()) = tokio::join!(post("k2"), post("k2"), release);
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CREATED]);
    assert_eq!(a.1, b.1);
    assert_eq!(count(&pool, "entries").await, 2);

    // A replay still works when the rules would now refuse the request.
    sqlx::query("UPDATE accounts SET opened_on = '2026-06-01' WHERE name = 'bank'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, replay) = post("k1").await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay, first.1);
    assert_eq!(count(&pool, "entries").await, 2);
}

#[sqlx::test]
async fn same_key_with_other_body_is_409(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let post = async |body: Value| post_entry(&ann.state, &ann.cookie, Some("k1"), &body).await;
    let (status, _) = post(lunch(&bank, krw(9_500))).await;
    assert_eq!(status, StatusCode::CREATED);
    for body in [
        lunch(&bank, krw(9_600)),
        event("expense", json!({"from": bank, "amount": krw(9_500)})),
    ] {
        let (status, res) = post(body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{res}");
        assert_eq!(res["error"]["code"], "idempotency_key_reused");
    }
    assert_eq!(count(&pool, "entries").await, 1);

    // Keys are per user.
    let bob = User::new(&state, &pool, "bob@x.com").await;
    let body = lunch(&bob.bank().await, krw(1));
    let (status, _) = post_entry(&state, &bob.cookie, Some("k1"), &body).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[sqlx::test]
async fn missing_key_is_400(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let body = lunch(&ann.bank().await, krw(1));
    let long = "k".repeat(201);
    for key in [
        None,
        Some(""),
        Some("a b"),
        Some("a\tb"),
        Some(long.as_str()),
    ] {
        let (status, res) = post_entry(&state, &ann.cookie, key, &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key:?}");
        assert_eq!(res["error"]["code"], "idempotency_key_required", "{key:?}");
    }
    assert_eq!(count(&pool, "entries").await, 0);
    let (status, _) = post_entry(&state, &ann.cookie, Some(&long[1..]), &body).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = post_entry(&state, "nobody", Some("k"), &body).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn foreign_ids_are_not_found(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let ann_bank = ann.bank().await;
    let ann_loan = ann.account("loan", "loan", "KRW", "2026-01-01").await;
    let ann_minh = ann.person("Minh").await;
    let ann_lunch = ann.saved(lunch(&ann_bank, krw(10))).await["id"].clone();
    let bob = User::new(&state, &pool, "bob@x.com").await;
    let bank = bob.bank().await;
    let before = counts(&pool).await;

    for id in [None, Some(json!(Uuid::new_v4()))] {
        let pick = |theirs: &Value| id.clone().unwrap_or_else(|| theirs.clone());
        let (other_bank, loan, minh, bought) = (
            pick(&ann_bank),
            pick(&ann_loan),
            pick(&ann_minh),
            pick(&ann_lunch),
        );
        for (kind, fields, field) in [
            (
                "expense",
                json!({"from": other_bank, "amount": krw(1)}),
                "from",
            ),
            (
                "transfer",
                json!({"from": bank, "to": other_bank, "amount": krw(1)}),
                "to",
            ),
            (
                "adjustment",
                json!({"account": other_bank, "amount": krw(1), "description": "x"}),
                "account",
            ),
            (
                "card_fee",
                json!({"card": other_bank, "amount": krw(1)}),
                "card",
            ),
            (
                "deposit_paid",
                json!({"from": bank, "deposit": other_bank, "amount": krw(1)}),
                "deposit",
            ),
            (
                "lend",
                json!({"from": bank, "counterparty_id": minh, "amount": krw(1)}),
                "counterparty_id",
            ),
            (
                "expense",
                json!({"paid_by": minh, "amount": krw(1)}),
                "paid_by",
            ),
            (
                "expense",
                json!({"forgiven": minh, "category": "food", "amount": krw(1)}),
                "forgiven",
            ),
            (
                "opening_balance",
                json!({"counterparty_id": minh, "direction": "owed_to_me", "amount": krw(1)}),
                "counterparty_id",
            ),
            (
                "shared_expense",
                json!({"from": bank, "amount": krw(10), "others": [share(&minh, 1)]}),
                "others",
            ),
            (
                "borrow",
                json!({"to": bank, "loan": loan, "amount": krw(1)}),
                "loan",
            ),
            (
                "refund",
                json!({"to": bank, "amount": krw(1), "refund_of": bought}),
                "refund_of",
            ),
        ] {
            bob.rejected(event(kind, fields), field, "not_found").await;
        }
    }
    assert_eq!(counts(&pool).await, before);
}

#[sqlx::test]
async fn future_dates_use_the_users_timezone(pool: PgPool) {
    let state = state(&pool).await;
    let today: Date = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Pacific/Kiritimati')::date")
        .fetch_one(&pool)
        .await
        .unwrap();
    for (email, zone, accepted) in [
        ("ann@x.com", "Pacific/Kiritimati", true),
        ("bob@x.com", "Pacific/Pago_Pago", false),
    ] {
        let user = User::new(&state, &pool, email).await;
        let body = Some(json!({ "timezone": zone }));
        let (status, _, _) = send(&state, "PATCH", "/api/v1/me", body, Some(&user.cookie)).await;
        assert_eq!(status, StatusCode::OK);
        let mut body = lunch(&user.bank().await, krw(1));
        body["occurred_on"] = json!(today.to_string());
        if accepted {
            user.saved(body).await;
        } else {
            user.rejected(body, "occurred_on", "in_future").await;
        }
    }
}

#[sqlx::test]
async fn before_opening_is_rejected(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let late = ann.account("late", "bank", "KRW", "2026-03-01").await;
    let minh = ann.person("Minh").await;
    let dated = |on: &str, mut body: Value| {
        body["occurred_on"] = json!(on);
        body
    };
    let transfer = |from: &Value, to: &Value| {
        event(
            "transfer",
            json!({"from": from, "to": to, "amount": krw(1)}),
        )
    };
    for body in [
        dated("2026-02-28", lunch(&late, krw(1))),
        dated("2026-02-28", transfer(&bank, &late)),
        dated("2026-02-28", transfer(&late, &bank)),
    ] {
        ann.rejected(body, "occurred_on", "before_opening").await;
    }
    ann.saved(dated("2026-03-01", transfer(&bank, &late))).await;
    ann.rejected(
        dated("1899-12-31", lunch(&bank, krw(1))),
        "occurred_on",
        "invalid",
    )
    .await;
    // A person has no opening date.
    let owed = event(
        "opening_balance",
        json!({"counterparty_id": minh, "direction": "owed_to_me", "amount": krw(1)}),
    );
    ann.saved(dated("1900-01-01", owed)).await;
}

#[sqlx::test]
async fn bad_amounts_are_rejected(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let card = ann
        .account("card", "credit_card", "KRW", "2026-01-01")
        .await;
    let cny = ann.account("cny", "bank", "CNY", "2026-01-01").await;
    let minh = ann.person("Minh").await;
    const OVER: i64 = 1_000_000_000_000_001;

    ann.invalid_body(lunch(
        &bank,
        json!({"amount_minor": 12.5, "currency": "KRW"}),
    ))
    .await;
    ann.invalid_body(lunch(
        &bank,
        json!({"amount_minor": "12", "currency": "KRW"}),
    ))
    .await;
    for (amount, reason) in [
        (krw(0), "not_positive"),
        (krw(-1), "not_positive"),
        (krw(i64::MIN), "not_positive"),
        (krw(OVER), "too_large"),
        (money(1, "EUR"), "currency_mismatch"),
        (money(1, "K\0W"), "currency_mismatch"),
        (money(1, "USD"), "currency_mismatch"),
    ] {
        ann.rejected(lunch(&bank, amount), "amount", reason).await;
    }

    let owed = |amount: Value| {
        event(
            "opening_balance",
            json!({"counterparty_id": minh, "direction": "owed_by_me", "amount": amount}),
        )
    };
    for (amount, reason) in [
        (krw(0), "not_positive"),
        (krw(-1), "not_positive"),
        (krw(OVER), "too_large"),
        (money(1, "EUR"), "invalid"),
        (money(1, "K\0W"), "invalid"),
    ] {
        ann.rejected(owed(amount), "amount", reason).await;
    }

    let adjusted = |amount: Value| {
        event(
            "adjustment",
            json!({"account": card, "amount": amount, "description": "x"}),
        )
    };
    for (amount, reason) in [
        (krw(0), "zero"),
        (krw(i64::MIN), "too_large"),
        (money(1, "EUR"), "currency_mismatch"),
    ] {
        ann.rejected(adjusted(amount), "amount", reason).await;
    }

    let shared = |others: Value| {
        event(
            "shared_expense",
            json!({"from": bank, "amount": krw(10), "others": others}),
        )
    };
    for (others, reason) in [
        (json!([]), "required"),
        (json!([share(&minh, 10)]), "exceeds_total"),
        (json!([share(&minh, 0)]), "not_positive"),
        (
            json!([{"counterparty_id": minh, "amount": money(1, "EUR")}]),
            "currency_mismatch",
        ),
        (json!(vec![share(&minh, 1); 51]), "too_many"),
    ] {
        ann.rejected(shared(others), "others", reason).await;
    }
    let mut fifty = shared(json!(vec![share(&minh, 1); 50]));
    fifty["amount"] = krw(100);
    ann.saved(fifty).await;

    for (kind, fields, field, reason) in [
        (
            "transfer",
            json!({"from": bank, "to": bank, "amount": krw(1)}),
            "to",
            "same_account",
        ),
        (
            "transfer",
            json!({"from": bank, "to": cny, "amount": krw(1)}),
            "to",
            "currency_mismatch",
        ),
        (
            "exchange",
            json!({"from": cny, "from_amount": money(1, "CNY"), "to": bank,
                   "to_amount": money(1, "EUR")}),
            "to_amount",
            "currency_mismatch",
        ),
        (
            "borrow",
            json!({"to": bank, "loan": card, "amount": krw(1)}),
            "loan",
            "wrong_kind",
        ),
        (
            "borrow",
            json!({"to": bank, "loan": card, "counterparty_id": minh, "amount": krw(1)}),
            "loan",
            "not_allowed",
        ),
        (
            "repay",
            json!({"from": bank, "principal": krw(1)}),
            "counterparty_id",
            "required",
        ),
        (
            "repay",
            json!({"from": bank, "counterparty_id": minh, "principal": krw(1), "interest": krw(0)}),
            "interest",
            "not_positive",
        ),
        (
            "expense",
            json!({"from": bank, "category": "nope", "amount": krw(1)}),
            "category",
            "invalid",
        ),
        (
            "expense",
            json!({"from": bank, "category": "salary", "amount": krw(1)}),
            "category",
            "invalid",
        ),
        (
            "income",
            json!({"to": bank, "source": "food\0", "amount": krw(1)}),
            "source",
            "invalid",
        ),
    ] {
        ann.rejected(event(kind, fields), field, reason).await;
    }

    let described = |kind: &str, description: &str| {
        let mut body = adjusted(krw(1));
        if kind == "expense" {
            body = lunch(&bank, krw(1));
        }
        body["description"] = json!(description);
        body
    };
    for (kind, description, reason) in [
        ("expense", "a\0".to_string(), "invalid"),
        ("expense", "가".repeat(501), "too_long"),
        ("adjustment", "  ".to_string(), "required"),
    ] {
        ann.rejected(described(kind, &description), "description", reason)
            .await;
    }
    let mut no_reason = adjusted(krw(1));
    no_reason.as_object_mut().unwrap().remove("description");
    ann.rejected(no_reason, "description", "required").await;
    ann.saved(described("expense", &"가".repeat(500))).await;
    assert_eq!(count(&pool, "entries").await, 2);
}

#[sqlx::test]
async fn refund_rules(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let minh = ann.person("Minh").await;
    let refund = |mut fields: Value| {
        fields["to"] = bank.clone();
        fields["amount"] = krw(5);
        event("refund", fields)
    };
    let income = ann
        .saved(event(
            "income",
            json!({"to": bank, "source": "salary", "amount": krw(10)}),
        ))
        .await["id"]
        .clone();
    let expense = ann.saved(lunch(&bank, krw(10))).await["id"].clone();
    let void = ann.saved(lunch(&bank, krw(10))).await["id"].clone();
    sqlx::query("UPDATE entries SET status = 'void' WHERE id = $1")
        .bind(uuid(&void))
        .execute(&pool)
        .await
        .unwrap();
    let shared = ann
        .saved(event(
            "shared_expense",
            json!({"from": bank, "category": "coffee", "amount": krw(10),
                   "others": [share(&minh, 4)]}),
        ))
        .await["id"]
        .clone();
    let paid_for = ann
        .saved(event(
            "pay_for",
            json!({"from": bank, "counterparty_id": minh, "amount": krw(10)}),
        ))
        .await["id"]
        .clone();
    let before = counts(&pool).await;

    for (fields, field, reason) in [
        (
            json!({"refund_of": Uuid::new_v4()}),
            "refund_of",
            "not_found",
        ),
        (json!({"refund_of": income}), "refund_of", "not_refundable"),
        (json!({"refund_of": void}), "refund_of", "not_refundable"),
        (
            json!({"refund_of": expense, "category": "food"}),
            "category",
            "not_allowed",
        ),
        (
            json!({"refund_of": shared, "category": "coffee", "others": []}),
            "category",
            "not_allowed",
        ),
        (json!({}), "category", "required"),
        (json!({"others": [share(&minh, 4)]}), "category", "required"),
        (json!({"refund_of": shared}), "others", "required"),
        (json!({"refund_of": paid_for}), "others", "required"),
        (
            json!({"refund_of": paid_for, "others": [share(&minh, 4)]}),
            "category",
            "required",
        ),
        (
            json!({"refund_of": shared, "others": [share(&minh, 6)]}),
            "others",
            "exceeds_total",
        ),
    ] {
        ann.rejected(refund(fields), field, reason).await;
    }
    assert_eq!(counts(&pool).await, before);
    assert_eq!(count(&pool, "entry_links").await, 0);

    let linked = ann.saved(refund(json!({"refund_of": expense}))).await;
    assert_eq!(linked["refund_of"], expense);
    assert_eq!(keys(&pool, &linked, "expense").await, [pair("food", "KRW")]);
    let links: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT from_entry_id, to_entry_id FROM entry_links")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(links, [(uuid(&linked["id"]), uuid(&expense))]);
    // A refund cannot be refunded.
    ann.rejected(
        refund(json!({"refund_of": linked["id"]})),
        "refund_of",
        "not_refundable",
    )
    .await;

    let mine = ann
        .saved(refund(json!({"refund_of": shared, "others": []})))
        .await;
    assert_eq!(keys(&pool, &mine, "expense").await, [pair("coffee", "KRW")]);
    let part = ann
        .saved(refund(
            json!({"refund_of": paid_for, "category": "food", "others": [share(&minh, 4)]}),
        ))
        .await;
    assert_eq!(keys(&pool, &part, "expense").await, [pair("food", "KRW")]);
    // Bought before the start date: no entry to name.
    let old = ann.saved(refund(json!({"category": "food"}))).await;
    assert_eq!(old["refund_of"], Value::Null);
    // Paid for a friend before the start date: all theirs, so no category.
    let theirs = ann
        .saved(refund(json!({"others": [share(&minh, 5)]})))
        .await;
    assert_eq!(keys(&pool, &theirs, "expense").await, []);

    // Refunded in another currency than the purchase: its category, in that currency.
    let cny = ann.account("cny", "bank", "CNY", "2026-01-01").await;
    let abroad = ann
        .saved(event(
            "refund",
            json!({"to": cny, "amount": money(5, "CNY"), "refund_of": expense}),
        ))
        .await;
    assert_eq!(abroad["refund_of"], expense);
    assert_eq!(keys(&pool, &abroad, "expense").await, [pair("food", "CNY")]);

    // `to_confirm` follows the postings: this refund looks `uncategorised` up and posts nothing to it.
    let bill = ann
        .saved(event(
            "shared_expense",
            json!({"from": bank, "amount": krw(10), "others": [share(&minh, 5)]}),
        ))
        .await;
    assert_eq!(bill["status"], "to_confirm");
    let repaid = ann
        .saved(refund(
            json!({"refund_of": bill["id"], "others": [share(&minh, 5)]}),
        ))
        .await;
    assert_eq!(repaid["status"], "confirmed");
    assert_eq!(keys(&pool, &repaid, "expense").await, []);
}

#[sqlx::test]
async fn unknown_fields_are_rejected(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let minh = ann.person("Minh").await;
    let lend = json!({"from": bank, "counterparty_id": minh, "amount": krw(1)});
    let mut with_fee = lend.clone();
    with_fee["fee"] = krw(1);
    ann.invalid_body(event("lend", with_fee)).await;
    let mut typo = lend.clone();
    typo["descripton"] = json!("x");
    ann.invalid_body(event("lend", typo)).await;
    ann.invalid_body(event(
        "borrow",
        json!({"to": bank, "counterparty_id": minh, "amount": krw(1), "interest": krw(1)}),
    ))
    .await;
    let mut other = share(&minh, 1);
    other["note"] = json!("x");
    ann.invalid_body(event(
        "shared_expense",
        json!({"from": bank, "amount": krw(10), "others": [other]}),
    ))
    .await;
    let mut money = krw(1);
    money["rate"] = json!(1);
    ann.invalid_body(lunch(&bank, money)).await;
    ann.invalid_body(event("gift", lend.clone())).await;
    assert_eq!(count(&pool, "entries").await, 0);
    ann.saved(event("lend", lend)).await;
}

#[sqlx::test]
async fn rejected_entry_leaves_no_accounts(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let minh = ann.person("Minh").await;
    let before = counts(&pool).await;
    ann.rejected(lunch(&bank, money(1, "USD")), "amount", "currency_mismatch")
        .await;
    let mut early = lunch(&bank, krw(1));
    early["occurred_on"] = json!("2025-12-31");
    ann.rejected(early, "occurred_on", "before_opening").await;
    ann.rejected(
        event(
            "shared_expense",
            json!({"from": bank, "amount": krw(1), "others": [share(&minh, 1)]}),
        ),
        "others",
        "exceeds_total",
    )
    .await;
    assert_eq!(counts(&pool).await, before);
}

/// What each person owes the user, by counterparty.
async fn owed(owner: &PgPool) -> Vec<(Uuid, i64)> {
    sqlx::query_as(
        "SELECT a.counterparty_id, sum(p.amount_minor)::bigint FROM postings p
         JOIN accounts a ON a.id = p.account_id
         WHERE a.kind = 'receivable' GROUP BY 1",
    )
    .fetch_all(owner)
    .await
    .unwrap()
}

#[sqlx::test]
async fn each_friend_owes_their_own_part(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let (minh, lan) = (ann.person("Minh").await, ann.person("Lan").await);
    let expected = |m: i64, l: i64| {
        let mut owed = [(uuid(&minh), m), (uuid(&lan), l)];
        owed.sort();
        owed
    };

    let bill = ann
        .saved(event(
            "shared_expense",
            json!({"from": bank, "category": "food", "amount": krw(100),
                   "others": [share(&minh, 30), share(&lan, 50)]}),
        ))
        .await;
    let mut actual = owed(&pool).await;
    actual.sort();
    assert_eq!(actual, expected(30, 50));

    ann.saved(event(
        "refund",
        json!({"to": bank, "amount": krw(20), "refund_of": bill["id"],
               "others": [share(&minh, 4), share(&lan, 11)]}),
    ))
    .await;
    let mut actual = owed(&pool).await;
    actual.sort();
    assert_eq!(actual, expected(26, 39));
}

/// (account kind, counterparty, amount) of an entry's postings.
async fn lines(owner: &PgPool, entry: &Value) -> Vec<(String, Option<Uuid>, i64)> {
    sqlx::query_as(
        "SELECT a.kind, a.counterparty_id, p.amount_minor FROM postings p
         JOIN accounts a ON a.id = p.account_id
         WHERE p.entry_id = $1 ORDER BY 1",
    )
    .bind(uuid(&entry["id"]))
    .fetch_all(owner)
    .await
    .unwrap()
}

#[sqlx::test]
async fn expense_with_a_person(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let minh = ann.person("Minh").await;
    let spent = |mut fields: Value| {
        if fields["amount"].is_null() {
            fields["amount"] = krw(10);
        }
        event("expense", fields)
    };
    let before = counts(&pool).await;
    for (fields, field, reason) in [
        (json!({"category": "food"}), "from", "required"),
        (
            json!({"from": bank, "paid_by": minh}),
            "from",
            "not_allowed",
        ),
        (
            json!({"from": bank, "forgiven": minh, "category": "food"}),
            "from",
            "not_allowed",
        ),
        (
            json!({"paid_by": minh, "forgiven": minh, "category": "food"}),
            "from",
            "not_allowed",
        ),
        (json!({"forgiven": minh}), "category", "required"),
        (
            json!({"forgiven": minh, "category": "uncategorised"}),
            "category",
            "required",
        ),
        (
            json!({"paid_by": minh, "amount": money(1, "EUR")}),
            "amount",
            "invalid",
        ),
        (
            json!({"forgiven": minh, "category": "food", "amount": money(1, "K\0W")}),
            "amount",
            "invalid",
        ),
        (
            json!({"paid_by": minh, "amount": krw(0)}),
            "amount",
            "not_positive",
        ),
    ] {
        ann.rejected(spent(fields), field, reason).await;
    }
    assert_eq!(counts(&pool).await, before);

    let person = Some(uuid(&minh));
    let treated = ann
        .saved(spent(json!({"paid_by": minh, "category": "food"})))
        .await;
    assert_eq!(treated["type"], "expense");
    assert_eq!(
        lines(&pool, &treated).await,
        [
            ("expense".into(), None, 10),
            ("payable".into(), person, -10)
        ]
    );
    let lost = ann
        .saved(spent(json!({"forgiven": minh, "category": "food"})))
        .await;
    assert_eq!(
        lines(&pool, &lost).await,
        [
            ("expense".into(), None, 10),
            ("receivable".into(), person, -10)
        ]
    );
    // The currency is the amount's, and without a category it is still to confirm.
    let abroad = ann
        .saved(spent(json!({"paid_by": minh, "amount": money(5, "CNY")})))
        .await;
    assert_eq!(abroad["status"], "to_confirm");
    assert_eq!(
        keys(&pool, &abroad, "expense").await,
        [pair("uncategorised", "CNY")]
    );
}

#[sqlx::test]
async fn person_entries_respect_the_opening(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let cny = ann.account("cny", "bank", "CNY", "2026-01-01").await;
    let (minh, lan) = (ann.person("Minh").await, ann.person("Lan").await);
    ann.saved(owes("owed_to_me", &minh, krw(100))).await;
    ann.saved(owes("owed_by_me", &lan, krw(100))).await;

    let lend = |from: &Value, amount: Value| {
        event(
            "lend",
            json!({"from": from, "counterparty_id": minh, "amount": amount}),
        )
    };
    let collect = event(
        "collect",
        json!({"to": bank, "counterparty_id": minh, "amount": krw(1)}),
    );
    let treated = |person: &Value| {
        event(
            "expense",
            json!({"paid_by": person, "category": "food", "amount": krw(1)}),
        )
    };
    let bill = event(
        "shared_expense",
        json!({"from": bank, "amount": krw(10), "others": [share(&lan, 1), share(&minh, 1)]}),
    );
    let before = counts(&pool).await;
    for body in [
        lend(&bank, krw(1)),
        collect.clone(),
        treated(&lan),
        bill.clone(),
    ] {
        ann.rejected(dated("2026-03-04", body), "occurred_on", "before_opening")
            .await;
    }
    assert_eq!(counts(&pool).await, before);
    // The same day is allowed.
    for body in [lend(&bank, krw(1)), collect, treated(&lan), bill] {
        ann.saved(body).await;
    }
    // The other direction and another currency have no opening.
    ann.saved(dated("2026-03-04", treated(&minh))).await;
    ann.saved(dated("2026-03-04", lend(&cny, money(1, "CNY"))))
        .await;
}

#[sqlx::test]
async fn one_opening_per_person(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let (minh, lan) = (ann.person("Minh").await, ann.person("Lan").await);

    let first = ann.saved(owes("owed_to_me", &minh, krw(100))).await;
    ann.rejected(
        dated("2026-03-01", owes("owed_to_me", &minh, krw(100))),
        "counterparty_id",
        "opening_exists",
    )
    .await;
    ann.saved(owes("owed_by_me", &minh, krw(100))).await;
    ann.saved(owes("owed_to_me", &minh, money(100, "CNY")))
        .await;
    // A void one no longer counts.
    sqlx::query("UPDATE entries SET status = 'void' WHERE id = $1")
        .bind(uuid(&first["id"]))
        .execute(&pool)
        .await
        .unwrap();
    // Later than the void one, which would otherwise be an older entry.
    ann.saved(dated("2026-03-06", owes("owed_to_me", &minh, krw(100))))
        .await;

    // Entries that already exist must not be older than the opening balance.
    ann.saved(event(
        "lend",
        json!({"from": bank, "counterparty_id": lan, "amount": krw(1)}),
    ))
    .await;
    ann.rejected(
        dated("2026-03-06", owes("owed_to_me", &lan, krw(100))),
        "occurred_on",
        "after_entries",
    )
    .await;
    // Other direction.
    ann.saved(dated("2026-03-06", owes("owed_by_me", &lan, krw(100))))
        .await;
    ann.saved(owes("owed_to_me", &lan, krw(100))).await;
}

#[sqlx::test]
async fn refund_before_purchase_is_rejected(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let bought = ann.saved(lunch(&bank, krw(10))).await["id"].clone();
    let back = event(
        "refund",
        json!({"to": bank, "amount": krw(5), "refund_of": bought}),
    );
    ann.rejected(
        dated("2026-03-04", back.clone()),
        "occurred_on",
        "before_purchase",
    )
    .await;
    ann.saved(back).await;
}

const MARCH: &str = "from=2026-03-01&to=2026-03-31";

async fn list(user: &User, query: &str) -> Vec<Value> {
    let page = user.get(&format!("/api/v1/entries?{query}")).await;
    page["items"].as_array().unwrap().clone()
}

fn minor(money: &Value) -> i64 {
    money["amount_minor"].as_i64().unwrap()
}

#[sqlx::test]
async fn counted_amounts_add_up_to_the_report(pool: PgPool) {
    let ann = User::new(&state(&pool).await, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let cny = ann.account("cny", "bank", "CNY", "2026-01-01").await;
    let card = ann
        .account("card", "credit_card", "KRW", "2026-01-01")
        .await;
    let outside = json!({
        "name": "savings", "kind": "bank", "currency": "KRW", "is_cash": false,
        "opened_on": "2026-01-01", "opening_balance": krw(500_000),
    });
    let savings = ann.create("/api/v1/accounts", outside).await;
    let minh = ann.person("Minh").await;
    let spend = |from: &Value, category: &str, amount: i64| {
        let body = json!({"from": from, "category": category, "amount": krw(amount)});
        event("expense", body)
    };
    let shared = event(
        "shared_expense",
        json!({"from": bank, "amount": krw(60_000), "others": [share(&minh, 30_000)],
               "category": "food"}),
    );
    let shared = ann.saved(shared).await;
    let bought = ann.saved(spend(&card, "food", 20_000)).await;
    for (kind, fields) in [
        (
            "refund",
            json!({"to": bank, "amount": krw(5_000), "category": "food"}),
        ),
        (
            "income",
            json!({"to": bank, "source": "salary", "amount": krw(900_000)}),
        ),
        (
            "card_payment",
            json!({"card": card, "from": bank, "amount": krw(12_000)}),
        ),
        // The fee never touches cash (decision 0003, Q23).
        (
            "transfer",
            json!({"from": savings, "to": bank, "amount": krw(100_000), "fee": krw(500)}),
        ),
        (
            "transfer",
            json!({"from": bank, "to": savings, "amount": krw(7_000), "fee": krw(300)}),
        ),
        (
            "exchange",
            json!({"from": cny, "from_amount": money(100_000, "CNY"), "to": bank,
                   "to_amount": krw(190_000), "fee": money(1_000, "CNY")}),
        ),
    ] {
        ann.saved(event(kind, fields)).await;
    }
    for (category, amount) in [("living", 1_000), ("coffee", 4_000), ("rent", 350_000)] {
        ann.saved(spend(&bank, category, amount)).await;
    }
    // Neither is in March's figures.
    ann.saved(dated("2026-02-28", spend(&bank, "food", 11)))
        .await;
    let gone = ann.saved(spend(&bank, "food", 13)).await["id"].clone();
    ann.void(&gone).await;

    let mut figures = Vec::new();
    let cash_flow = ann.get(&format!("/api/v1/reports/cash-flow?{MARCH}")).await;
    for report in cash_flow["currencies"].as_array().unwrap() {
        for row in report["rows"].as_array().unwrap() {
            let mut query = format!("cash_row={}", row["row"].as_str().unwrap());
            if let Some(key) = row["category_key"].as_str() {
                query += &format!("&category={key}");
            }
            figures.push((query, row["amount"].clone()));
        }
    }
    let consumption = ann
        .get(&format!("/api/v1/reports/consumption?{MARCH}"))
        .await;
    for report in consumption["currencies"].as_array().unwrap() {
        for category in report["categories"].as_array().unwrap() {
            let children = category["children"].as_array().unwrap();
            for c in std::iter::once(category).chain(children) {
                let key = c["key"].as_str().unwrap();
                figures.push((format!("category={key}"), c["total"].clone()));
            }
        }
    }
    // KRW: income, refund, exchange_in, transfer_in, 3 expenses, card_payment, lent, transfer_out;
    // CNY: exchange_out and its fee. Consumption: living, food, coffee, rent and the fees of both.
    assert_eq!(figures.len(), 12 + 6, "{figures:?}");
    for (query, figure) in figures {
        let currency = figure["currency"].as_str().unwrap();
        let items = list(&ann, &format!("{MARCH}&currency={currency}&{query}")).await;
        assert!(items.iter().all(|e| e["counted"]["currency"] == currency));
        let sum: i64 = items.iter().map(|e| minor(&e["counted"])).sum();
        assert_eq!(sum.abs(), minor(&figure), "{query} {currency}");
    }

    // The user's part of the bill: money out is below 0 in a cash-flow row, consumption above 0.
    let counted = |items: Vec<Value>, id: &Value| {
        let found = items.into_iter().find(|e| e["id"] == *id);
        found.map(|e| minor(&e["counted"]))
    };
    let cash = format!("{MARCH}&currency=KRW&cash_row=expense&category=living");
    let used = format!("{MARCH}&currency=KRW&category=food");
    let id = &shared["id"];
    assert_eq!(counted(list(&ann, &cash).await, id), Some(-30_000));
    assert_eq!(counted(list(&ann, &used).await, id), Some(30_000));
    // Bought with the card: consumed, but no cash went out.
    let id = &bought["id"];
    assert_eq!(counted(list(&ann, &cash).await, id), None);
    assert_eq!(counted(list(&ann, &used).await, id), Some(20_000));
}

#[sqlx::test]
async fn filters_combine(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let card = ann
        .account("card", "credit_card", "KRW", "2026-01-01")
        .await;
    let usd = ann.account("usd", "bank", "USD", "2026-01-01").await;
    let on = |day: &str, from: &Value, category: Option<&str>, amount: Value| {
        let mut body = json!({"from": from, "amount": amount});
        if let Some(category) = category {
            body["category"] = json!(category);
        }
        dated(day, event("expense", body))
    };
    let mut ids = Vec::new();
    for body in [
        on("2026-03-01", &bank, Some("food"), krw(1)),
        on("2026-03-02", &card, Some("living"), krw(2)),
        on("2026-03-03", &bank, None, krw(3)),
        on("2026-03-04", &card, None, krw(4)),
        on("2026-03-05", &usd, Some("food"), money(5, "USD")),
    ] {
        ids.push(ann.saved(body).await["id"].clone());
    }
    let (bank, card) = (bank.as_str().unwrap(), card.as_str().unwrap());
    let third = ids[2].as_str().unwrap();
    for (query, expected) in [
        ("from=2026-03-02&to=2026-03-04".into(), vec![3, 2, 1]),
        ("from=2026-03-04".into(), vec![4, 3]),
        ("to=2026-03-02".into(), vec![1, 0]),
        ("from=2026-03-02&to=2026-03-02".into(), vec![1]),
        ("from=2026-03-02&status=to_confirm".into(), vec![3, 2]),
        ("to=2026-03-03&status=to_confirm".into(), vec![2]),
        (format!("from=2026-03-02&account_id={bank}"), vec![2]),
        (format!("to=2026-03-04&cursor={third}"), vec![1, 0]),
        ("currency=USD".into(), vec![4]),
        ("currency=KRW&category=living".into(), vec![1, 0]),
        ("currency=KRW&category=food".into(), vec![0]),
        ("currency=USD&category=living".into(), vec![4]),
        ("currency=KRW&category=living&to=2026-03-01".into(), vec![0]),
        (
            format!("currency=KRW&category=living&account_id={card}"),
            vec![1],
        ),
        (
            "currency=KRW&category=uncategorised&status=to_confirm".into(),
            vec![3, 2],
        ),
        ("currency=KRW&cash_row=expense".into(), vec![2, 0]),
        (
            "currency=KRW&cash_row=expense&category=living".into(),
            vec![0],
        ),
        (
            "currency=KRW&cash_row=expense&category=food".into(),
            vec![0],
        ),
        ("currency=KRW&cash_row=income&category=food".into(), vec![]),
        ("currency=KRW&cash_row=lent".into(), vec![]),
        ("currency=KRW&category=nothing".into(), vec![]),
        ("currency=krw".into(), vec![]),
        ("currency=".into(), vec![]),
    ] {
        let query: String = query;
        let expected: Vec<Value> = expected
            .into_iter()
            .map(|n: usize| ids[n].clone())
            .collect();
        assert_eq!(ann.listed(&query).await.0, expected, "{query}");
    }
    let bob = User::new(&state, &pool, "bob@x.com").await;
    for query in ["category=food", "cash_row=expense"] {
        let query = format!("currency=KRW&{query}");
        assert_eq!(bob.listed(&query).await.0, Vec::<Value>::new(), "{query}");
    }
}

#[sqlx::test]
async fn pages_keep_the_filter(pool: PgPool) {
    let ann = User::new(&state(&pool).await, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    for _ in 0..51 {
        ann.saved(lunch(&bank, krw(1))).await;
        let rent = json!({"from": bank, "category": "rent", "amount": krw(1)});
        ann.saved(event("expense", rent)).await;
    }
    for filter in ["category=food", "cash_row=expense&category=food"] {
        let (_, pages) = ann.listed(&format!("{MARCH}&currency=KRW&{filter}")).await;
        assert_eq!(pages, [50, 1], "{filter}");
    }
}

async fn invalid_query(user: &User, query: &str) {
    let uri = format!("/api/v1/entries?{query}");
    let (status, res) = user.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{query} {res}");
    assert_eq!(res["error"]["code"], "invalid_query", "{query}");
}

#[sqlx::test]
async fn report_filter_needs_a_currency(pool: PgPool) {
    let ann = User::new(&state(&pool).await, &pool, "ann@x.com").await;
    for query in [
        "category=food",
        "cash_row=expense",
        "cash_row=expense&category=food",
        "currency=KRW&cash_row=lunch",
        "from=2026-03-02&to=2026-03-01",
        "from=2026-02-30",
    ] {
        invalid_query(&ann, query).await;
    }
}

#[sqlx::test]
async fn nul_is_invalid_query(pool: PgPool) {
    let ann = User::new(&state(&pool).await, &pool, "ann@x.com").await;
    for query in ["currency=%00", "currency=KRW&category=food%00"] {
        invalid_query(&ann, query).await;
    }
}

#[sqlx::test]
async fn counted_is_absent_elsewhere(pool: PgPool) {
    let ann = User::new(&state(&pool).await, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let saved = ann.saved(lunch(&bank, krw(10))).await;
    let edited = ann.edited(&saved["id"], lunch(&bank, krw(20))).await;
    let [(_, _, before, after)] = &audit(&pool).await[..] else {
        panic!("one edit");
    };
    let read = ann.entry(&saved["id"]).await;
    let all = list(&ann, "").await.remove(0);
    let by_currency = list(&ann, &format!("{MARCH}&currency=KRW")).await.remove(0);
    for view in [&saved, &edited, before, after, &read, &all, &by_currency] {
        assert_eq!(view.get("counted"), None, "{view}");
    }
    let counted = list(&ann, "currency=KRW&category=food").await.remove(0);
    assert_eq!(counted["counted"], krw(20));
}

#[sqlx::test]
async fn search_by_description(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let card = ann
        .account("card", "credit_card", "KRW", "2026-01-01")
        .await;
    let add = |date: &str, account: &Value, desc: &str, category: Option<&str>| {
        json!({
            "occurred_on": date,
            "description": desc,
            "type": "expense",
            "from": account,
            "category": category,
            "amount": krw(10),
        })
    };
    let ids = [
        ann.saved(add("2026-03-01", &bank, "Morning Coffee", Some("food")))
            .await["id"]
            .clone(),
        ann.saved(add("2026-03-02", &card, "Phở bò", Some("food")))
            .await["id"]
            .clone(),
        ann.saved(add("2026-03-03", &bank, "Discount 50%_off", None))
            .await["id"]
            .clone(),
        ann.saved(add("2026-03-04", &card, "coffee shop", None))
            .await["id"]
            .clone(),
    ];
    let bank_id = bank.as_str().unwrap();
    let fourth = ids[3].as_str().unwrap();

    for (query, expected) in [
        ("q=coffee".into(), vec![3, 0]),
        ("q=COFFEE".into(), vec![3, 0]),
        ("q=ph%E1%BB%9F".into(), vec![1]),
        ("q=50%25_".into(), vec![2]),
        ("q=50%25x".into(), vec![]),
        ("q=___".into(), vec![]),
        ("q=%20%20".into(), vec![3, 2, 1, 0]),
        ("q=".into(), vec![3, 2, 1, 0]),
        (format!("q=coffee&account_id={bank_id}"), vec![0]),
        ("q=coffee&from=2026-03-02".into(), vec![3]),
        ("q=coffee&status=to_confirm".into(), vec![3]),
        (format!("q=coffee&cursor={fourth}"), vec![0]),
    ] {
        let query: String = query;
        let expected: Vec<Value> = expected
            .into_iter()
            .map(|n: usize| ids[n].clone())
            .collect();
        assert_eq!(ann.listed(&query).await.0, expected, "{query}");
    }

    invalid_query(&ann, "q=a%00b").await;

    let bob = User::new(&state, &pool, "bob@x.com").await;
    assert_eq!(bob.listed("q=coffee").await.0, Vec::<Value>::new());
}
