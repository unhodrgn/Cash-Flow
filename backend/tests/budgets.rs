mod common;

use axum::http::StatusCode;
use cashflow_api::domain::MAX_AMOUNT_MINOR;
use common::{User, event, krw, send, state};
use serde_json::{Value, json};
use sqlx::PgPool;

fn item<'a>(report: &'a Value, currency: &str, key: &str) -> Option<&'a Value> {
    report["currencies"]
        .as_array()?
        .iter()
        .find(|c| c["currency"] == currency)?["items"]
        .as_array()?
        .iter()
        .find(|i| i["category_key"] == key)
}

async fn set_budget(user: &User, key: &str, currency: &str, month: &str, amount: i64) -> Value {
    let (status, body) = user
        .call(
            "PUT",
            "/api/v1/budgets",
            Some(json!({
                "category_key": key,
                "currency": currency,
                "month": month,
                "amount_minor": amount,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn expense_on(
    user: &User,
    date: &str,
    account: &Value,
    category: &str,
    amount: i64,
) -> Value {
    user.saved(json!({
        "occurred_on": date,
        "type": "expense",
        "from": account,
        "category": category,
        "amount": krw(amount),
    }))
    .await
}

#[sqlx::test]
async fn effective_month_carries_forward_and_preserves_history(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    set_budget(&a, "living", "KRW", "2026-01", 300_000).await;

    for month in ["2026-01", "2026-02", "2026-03"] {
        let report = a.get(&format!("/api/v1/budgets?month={month}")).await;
        let living = item(&report, "KRW", "living").expect("living present");
        assert_eq!(living["budget"], krw(300_000));
        assert_eq!(living["effective_month"], "2026-01");
        assert_eq!(living["spent"], krw(0));
        assert_eq!(living["status"], "ok");
    }

    set_budget(&a, "living", "KRW", "2026-03", 400_000).await;

    for month in ["2026-01", "2026-02"] {
        let report = a.get(&format!("/api/v1/budgets?month={month}")).await;
        let living = item(&report, "KRW", "living").unwrap();
        assert_eq!(living["budget"], krw(300_000));
        assert_eq!(living["effective_month"], "2026-01");
    }
    for month in ["2026-03", "2026-04"] {
        let report = a.get(&format!("/api/v1/budgets?month={month}")).await;
        let living = item(&report, "KRW", "living").unwrap();
        assert_eq!(living["budget"], krw(400_000));
        assert_eq!(living["effective_month"], "2026-03");
    }
}

#[sqlx::test]
async fn clear_writes_zero_sentinel_only_when_prior_exists(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    set_budget(&a, "living", "KRW", "2026-01", 300_000).await;
    set_budget(&a, "living", "KRW", "2026-03", 400_000).await;

    // Clear living in 2026-03 where prior 2026-01 exists -> writes 0 sentinel at 2026-03-01.
    let (status, _) = a
        .call(
            "DELETE",
            "/api/v1/budgets?category_key=living&currency=KRW&month=2026-03",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    for month in ["2026-01", "2026-02"] {
        let report = a.get(&format!("/api/v1/budgets?month={month}")).await;
        assert_eq!(
            item(&report, "KRW", "living").unwrap()["budget"],
            krw(300_000)
        );
    }
    for month in ["2026-03", "2026-04"] {
        let report = a.get(&format!("/api/v1/budgets?month={month}")).await;
        assert!(item(&report, "KRW", "living").is_none());
    }
    let sentinel: i64 = sqlx::query_scalar(
        "SELECT amount_minor FROM budgets WHERE category_key = 'living' AND effective_month = '2026-03-01'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sentinel, 0);

    // Re-set in 2026-04 (prior row is the 0 sentinel in 2026-03) and clear -> deletes 2026-04 row.
    set_budget(&a, "living", "KRW", "2026-04", 350_000).await;
    let (status, _) = a
        .call(
            "DELETE",
            "/api/v1/budgets?category_key=living&currency=KRW&month=2026-04",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let count_04: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM budgets WHERE category_key = 'living' AND effective_month = '2026-04-01'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count_04, 0);

    // Set rent in 2026-05 with no prior row, then clear -> zero rows remain.
    set_budget(&a, "rent", "KRW", "2026-05", 500_000).await;
    let (status, _) = a
        .call(
            "DELETE",
            "/api/v1/budgets?category_key=rent&currency=KRW&month=2026-05",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let rent_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM budgets WHERE category_key = 'rent'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rent_rows, 0);
}

#[sqlx::test]
async fn budget_matches_consumption_report_and_excludes_non_expenses(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;
    let bank2 = a.account("bank2", "bank", "KRW", "2026-01-01").await;
    let card = a.account("card", "credit_card", "KRW", "2026-01-01").await;
    let deposit = a.account("deposit", "deposit", "KRW", "2026-01-01").await;
    let friend = a.person("Lan").await;

    set_budget(&a, "rent", "KRW", "2026-03", 500_000).await;
    set_budget(&a, "living", "KRW", "2026-03", 100_000).await;

    // Exact 100% rent budget -> warning (NOT over).
    expense_on(&a, "2026-03-01", &bank, "rent", 500_000).await;
    // Credit card purchase on food (child of living) counts on purchase date.
    let food_purchase = expense_on(&a, "2026-03-05", &card, "food", 90_000).await;
    // Partial refund reduces living spending.
    a.saved(json!({
        "occurred_on": "2026-03-06",
        "type": "refund",
        "to": card,
        "refund_of": food_purchase["id"],
        "amount": krw(10_000),
    }))
    .await;
    // Unbudgeted expense.
    expense_on(&a, "2026-03-07", &bank, "medical", 30_000).await;
    // Non-expenses must be excluded from spending.
    a.saved(event(
        "card_payment",
        json!({ "from": bank, "card": card, "amount": krw(50_000) }),
    ))
    .await;
    a.saved(event(
        "lend",
        json!({ "from": bank, "counterparty_id": friend, "amount": krw(40_000) }),
    ))
    .await;
    a.saved(event(
        "deposit_paid",
        json!({ "from": bank, "deposit": deposit, "amount": krw(1_000_000) }),
    ))
    .await;
    a.saved(event(
        "transfer",
        json!({ "from": bank, "to": bank2, "amount": krw(200_000) }),
    ))
    .await;
    // Voided expense excluded.
    let voided = expense_on(&a, "2026-03-08", &bank, "living", 70_000).await;
    let (st, _) = a.void(&voided["id"]).await;
    assert_eq!(st, StatusCode::OK);

    // Check report for March 2026 (note: common::event uses 2026-03-01 by default).
    let report = a.get("/api/v1/budgets?month=2026-03").await;
    let rent = item(&report, "KRW", "rent").unwrap();
    assert_eq!(rent["spent"], krw(500_000));
    assert_eq!(rent["remaining"], krw(0));
    assert_eq!(rent["used_percent"], 100);
    assert_eq!(rent["status"], "warning");

    let living = item(&report, "KRW", "living").unwrap();
    assert_eq!(living["spent"], krw(80_000));
    assert_eq!(living["remaining"], krw(20_000));
    assert_eq!(living["used_percent"], 80);
    assert_eq!(living["status"], "warning");
    assert_eq!(
        living["children"],
        json!([{ "key": "food", "total": krw(80_000) }])
    );

    let medical = item(&report, "KRW", "medical").unwrap();
    assert!(medical["budget"].is_null());
    assert!(medical["remaining"].is_null());
    assert!(medical["used_percent"].is_null());
    assert_eq!(medical["status"], "unbudgeted");
    assert_eq!(medical["spent"], krw(30_000));

    // Matches consumption report identically.
    let consumption = a
        .get("/api/v1/reports/consumption?from=2026-03-01&to=2026-03-31")
        .await;
    assert_eq!(
        report["currencies"][0]["total_spent"],
        consumption["currencies"][0]["total"]
    );

    // Push living strictly over budget -> over with negative remaining.
    expense_on(&a, "2026-03-10", &bank, "coffee", 25_000).await;
    let report = a.get("/api/v1/budgets?month=2026-03").await;
    let living = item(&report, "KRW", "living").unwrap();
    assert_eq!(living["spent"], krw(105_000));
    assert_eq!(living["remaining"], krw(-5_000));
    assert_eq!(living["used_percent"], 105);
    assert_eq!(living["status"], "over");
}

#[sqlx::test]
async fn rejects_child_system_archived_and_income_categories(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    let (st, custom) = a
        .call(
            "POST",
            "/api/v1/categories",
            Some(json!({ "kind": "expense", "name": "Pets" })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{custom}");
    let custom_key = custom["key"].clone();
    let (st, archived) = a
        .call(
            "POST",
            "/api/v1/categories",
            Some(json!({ "kind": "expense", "name": "OldCat" })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{archived}");
    let archived_key = archived["key"].clone();
    let (st, _) = a
        .call(
            "PATCH",
            &format!("/api/v1/categories/{}", archived_key.as_str().unwrap()),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    // Custom open top-level expense category works.
    let saved = set_budget(&a, custom_key.as_str().unwrap(), "KRW", "2026-03", 50_000).await;
    assert_eq!(saved["category_key"], custom_key);

    for (key, currency, month, amount, field, reason) in [
        ("food", "KRW", "2026-03", 10_000, "category_key", "invalid"),
        (
            "salary",
            "KRW",
            "2026-03",
            10_000,
            "category_key",
            "invalid",
        ),
        (
            "uncategorised",
            "KRW",
            "2026-03",
            10_000,
            "category_key",
            "invalid",
        ),
        (
            "fees_interest",
            "KRW",
            "2026-03",
            10_000,
            "category_key",
            "invalid",
        ),
        ("nope", "KRW", "2026-03", 10_000, "category_key", "invalid"),
        (
            archived_key.as_str().unwrap(),
            "KRW",
            "2026-03",
            10_000,
            "category_key",
            "archived",
        ),
        ("rent", "KRW", "2026-03", 0, "amount_minor", "not_positive"),
        ("rent", "KRW", "2026-03", -1, "amount_minor", "not_positive"),
        (
            "rent",
            "KRW",
            "2026-03",
            MAX_AMOUNT_MINOR + 1,
            "amount_minor",
            "too_large",
        ),
        ("rent", "EUR", "2026-03", 10_000, "currency", "invalid"),
        ("rent", "KRW", "2026-13", 10_000, "month", "invalid"),
    ] {
        let (status, res) = a
            .call(
                "PUT",
                "/api/v1/budgets",
                Some(json!({
                    "category_key": key,
                    "currency": currency,
                    "month": month,
                    "amount_minor": amount,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{key} {res}");
        assert_eq!(res["error"]["fields"][field], reason, "{key} {res}");
    }
}

#[sqlx::test]
async fn budgets_are_isolated_by_rls(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let a_bank = a.bank().await;

    set_budget(&a, "living", "KRW", "2026-03", 300_000).await;
    expense_on(&a, "2026-03-04", &a_bank, "food", 50_000).await;

    let b_report = b.get("/api/v1/budgets?month=2026-03").await;
    assert_eq!(b_report["currencies"], json!([]));

    // B attempting to clear A's budget has zero effect on A.
    let (status, _) = b
        .call(
            "DELETE",
            "/api/v1/budgets?category_key=living&currency=KRW&month=2026-03",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let a_report = a.get("/api/v1/budgets?month=2026-03").await;
    let living = item(&a_report, "KRW", "living").unwrap();
    assert_eq!(living["budget"], krw(300_000));
    assert_eq!(living["spent"], krw(50_000));
}

#[sqlx::test]
async fn validates_query_unknown_fields_and_auth(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    let (st, _, _) = send(&state, "GET", "/api/v1/budgets?month=2026-03", None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, _) = a.call("GET", "/api/v1/budgets?month=bad", None).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = a
        .call("GET", "/api/v1/budgets?month=2026-03&extra=1", None)
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _) = a
        .call(
            "PUT",
            "/api/v1/budgets",
            Some(json!({
                "category_key": "rent",
                "currency": "KRW",
                "month": "2026-03",
                "amount_minor": 10_000,
                "extra": 1,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _) = a
        .call(
            "DELETE",
            "/api/v1/budgets?category_key=rent&currency=KRW&month=2026-13",
            None,
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Missing CSRF header.
    let req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/api/v1/budgets?category_key=rent&currency=KRW&month=2026-03")
        .header(
            axum::http::header::COOKIE,
            format!("cashflow_session={}", a.cookie),
        )
        .body(axum::body::Body::empty())
        .unwrap();
    let res = tower::ServiceExt::oneshot(cashflow_api::app(state.clone()), req)
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}
