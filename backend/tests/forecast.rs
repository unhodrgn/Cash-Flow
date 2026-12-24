mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use cashflow_api::app;
use common::{User, event, krw, lunch, money, send, state};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

async fn user_today(pool: &PgPool, user: &User) -> time::Date {
    let id = common::uuid(&user.get("/api/v1/me").await["id"]);
    let mut tx = cashflow_api::db::user_tx(pool, id).await.unwrap();
    cashflow_api::db::users::today(&mut tx, id).await.unwrap()
}

#[sqlx::test]
async fn planned_items_crud_validation_guards_and_isolation(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;

    // Unauthenticated rejected.
    let (st, _, _) = send(&state, "GET", "/api/v1/planned-items", None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _, _) = send(&state, "GET", "/api/v1/reports/forecast", None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Missing CSRF header rejected on write.
    let res = app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/planned-items")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, format!("cashflow_session={}", a.cookie))
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let body: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "csrf_header_missing");

    // Unknown JSON field rejected on POST.
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Bonus",
                "direction": "inflow",
                "amount_minor": 100_000,
                "currency": "KRW",
                "frequency": "once",
                "next_on": "2027-01-10",
                "extra_field": 1,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_body");

    // Invalid forecast horizon rejected.
    for bad in ["days=0", "days=366", "days=abc"] {
        let (st, err) = a
            .call("GET", &format!("/api/v1/reports/forecast?{bad}"), None)
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad}: {err}");
        assert_eq!(err["error"]["code"], "invalid_query");
    }

    // Create one-off with ends_on -> 422.
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Bonus",
                "direction": "inflow",
                "amount_minor": 500_000,
                "currency": "KRW",
                "frequency": "once",
                "next_on": "2027-01-10",
                "ends_on": "2027-02-10",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert_eq!(err["error"]["fields"]["ends_on"], "invalid");

    // Recurring with ends_on < next_on -> 422.
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Stipend",
                "direction": "inflow",
                "amount_minor": 100_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_on": "2027-02-10",
                "ends_on": "2027-01-10",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert_eq!(err["error"]["fields"]["ends_on"], "invalid");

    // Non-positive amount & unknown currency -> 422.
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Bad",
                "direction": "outflow",
                "amount_minor": 0,
                "currency": "EUR",
                "frequency": "once",
                "next_on": "2027-01-10",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert_eq!(err["error"]["fields"]["amount_minor"], "not_positive");
    assert_eq!(err["error"]["fields"]["currency"], "invalid");

    // Valid create.
    let (st, created) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "  Salary  ",
                "direction": "inflow",
                "amount_minor": 3_000_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_on": "2027-01-25",
                "note": "  Main job  ",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    let id = created["id"].as_str().unwrap();
    assert_eq!(created["name"], "Salary");
    assert_eq!(created["due_day"], 25);
    assert_eq!(created["active"], true);
    assert_eq!(created["note"], "Main job");

    // User B cannot see, update, or delete A's planned item.
    assert_eq!(b.get("/api/v1/planned-items").await, json!([]));
    let (st, _) = b
        .call(
            "PUT",
            &format!("/api/v1/planned-items/{id}"),
            Some(json!({
                "name": "Steal",
                "direction": "inflow",
                "amount_minor": 1,
                "currency": "KRW",
                "frequency": "once",
                "next_on": "2027-01-25",
                "active": true,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = b
        .call("DELETE", &format!("/api/v1/planned-items/{id}"), None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Unknown JSON field rejected on PUT (UpdatePlannedItem is flat, not flattened).
    let (st, err) = a
        .call(
            "PUT",
            &format!("/api/v1/planned-items/{id}"),
            Some(json!({
                "name": "Bonus",
                "direction": "inflow",
                "amount_minor": 500_000,
                "currency": "KRW",
                "frequency": "once",
                "next_on": "2027-01-12",
                "active": true,
                "extra_field": 1,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_body");

    // Update A's item to inactive `once` (due_day forced to next_on.day()).
    let (st, updated) = a
        .call(
            "PUT",
            &format!("/api/v1/planned-items/{id}"),
            Some(json!({
                "name": "Bonus",
                "direction": "inflow",
                "amount_minor": 500_000,
                "currency": "KRW",
                "frequency": "once",
                "due_day": 1,
                "next_on": "2027-01-12",
                "ends_on": null,
                "active": false,
                "note": "   ",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "Bonus");
    assert_eq!(updated["due_day"], 12);
    assert_eq!(updated["active"], false);
    assert!(updated["note"].is_null());

    // Delete works once, second delete -> 404.
    let (st, _) = a
        .call("DELETE", &format!("/api/v1/planned-items/{id}"), None)
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, _) = a
        .call("DELETE", &format!("/api/v1/planned-items/{id}"), None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _) = a
        .call(
            "DELETE",
            &format!("/api/v1/planned-items/{}", Uuid::new_v4()),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn opening_cash_parity_bills_overdue_and_end_of_day_netting(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let today = user_today(&pool, &a).await;
    let today_s = today.to_string();
    let tomorrow_s = (today + Duration::days(1)).to_string();
    let month_ago = (today - Duration::days(65)).to_string();

    let bank = a
        .create(
            "/api/v1/accounts",
            json!({
                "name": "Woori", "kind": "bank", "currency": "KRW",
                "opened_on": "2026-01-01", "opening_balance": krw(1_000_000)
            }),
        )
        .await;
    let archived_cash = a
        .create(
            "/api/v1/accounts",
            json!({
                "name": "Old Wallet", "kind": "cash", "currency": "KRW",
                "opened_on": "2026-01-01", "opening_balance": krw(200_000)
            }),
        )
        .await;
    // Force-archive a cash account with remaining balance (e.g. from import) to confirm parity.
    sqlx::query("UPDATE accounts SET archived = true WHERE id = $1")
        .bind(common::uuid(&archived_cash))
        .execute(&pool)
        .await
        .unwrap();

    let card = a.account("Card", "credit_card", "KRW", "2026-01-01").await;
    a.saved(event(
        "expense",
        json!({ "from": card, "category": "food", "amount": krw(99_000), "occurred_on": today_s }),
    ))
    .await;
    let voided = a.saved(lunch(&bank, krw(50_000))).await;
    assert_eq!(a.void(&voided["id"]).await.0, StatusCode::OK);

    // Opening cash must equal cash_flow closing & balance_sheet Cash (1,200,000 KRW).
    let cf = a
        .get(&format!(
            "/api/v1/reports/cash-flow?from=2026-01-01&to={today_s}"
        ))
        .await;
    let bs = a
        .get(&format!("/api/v1/reports/balance-sheet?on={today_s}"))
        .await;
    let bs_cash = bs["currencies"][0]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["group"] == "cash")
        .unwrap()["total"]["amount_minor"]
        .as_i64()
        .unwrap();
    assert_eq!(cf["currencies"][0]["closing"]["amount_minor"], 1_200_000);
    assert_eq!(bs_cash, 1_200_000);

    // Cash bill overdue ~2 months -> emits 1 overdue on today.
    let (st, _) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Internet",
                "category_key": "telecom",
                "account_id": bank,
                "amount_minor": 30_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": month_ago,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);

    // Credit-card bill -> visible with affects_cash = false.
    let (st, _) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Netflix",
                "category_key": "living",
                "account_id": card,
                "amount_minor": 17_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": tomorrow_s,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);

    // Paused bill -> excluded.
    let (st, paused) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Paused",
                "category_key": "living",
                "account_id": bank,
                "amount_minor": 900_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": tomorrow_s,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = a
        .call(
            "PUT",
            &format!("/api/v1/bills/{}", paused["id"].as_str().unwrap()),
            Some(json!({
                "name": "Paused",
                "category_key": "living",
                "account_id": bank,
                "amount_minor": 900_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": tomorrow_s,
                "active": false,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    // Same-day huge outflow + larger inflow tomorrow -> end-of-day net is positive, no shortfall.
    let (st, _) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Rent",
                "direction": "outflow",
                "amount_minor": 2_000_000,
                "currency": "KRW",
                "frequency": "once",
                "next_on": tomorrow_s,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Salary",
                "direction": "inflow",
                "amount_minor": 3_000_000,
                "currency": "KRW",
                "frequency": "once",
                "next_on": tomorrow_s,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);

    // Inactive planned item -> excluded.
    let (st, inactive) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Ignored",
                "direction": "outflow",
                "amount_minor": 5_000_000,
                "currency": "KRW",
                "frequency": "once",
                "next_on": tomorrow_s,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = a
        .call(
            "PUT",
            &format!("/api/v1/planned-items/{}", inactive["id"].as_str().unwrap()),
            Some(json!({
                "name": "Ignored",
                "direction": "outflow",
                "amount_minor": 5_000_000,
                "currency": "KRW",
                "frequency": "once",
                "next_on": tomorrow_s,
                "active": false,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let report = a.get("/api/v1/reports/forecast?days=10").await;
    assert_eq!(report["from"], today_s);
    assert_eq!(report["days"], 10);
    assert!(report["converted"].is_null());

    let krw_rep = &report["currencies"][0];
    assert_eq!(krw_rep["currency"], "KRW");
    assert_eq!(krw_rep["opening_cash"]["amount_minor"], 1_200_000);
    assert!(krw_rep["first_shortfall_on"].is_null());
    // Overdue Internet (30k) on today -> 1,170,000; tomorrow +3M -2M -> 2,170,000 (card 17k ignored).
    assert_eq!(krw_rep["lowest_cash"]["amount_minor"], 1_170_000);
    assert_eq!(krw_rep["closing_cash"]["amount_minor"], 2_170_000);

    let days = krw_rep["days"].as_array().unwrap();
    let today_events = days[0]["events"].as_array().unwrap();
    assert_eq!(today_events.len(), 1);
    assert_eq!(today_events[0]["name"], "Internet");
    assert_eq!(today_events[0]["overdue"], true);
    assert_eq!(today_events[0]["original_due_on"], month_ago);
    assert_eq!(today_events[0]["affects_cash"], true);

    let tomorrow_events = days[1]["events"].as_array().unwrap();
    assert!(
        tomorrow_events
            .iter()
            .any(|e| e["name"] == "Netflix" && e["affects_cash"] == false)
    );
    assert!(!tomorrow_events.iter().any(|e| e["name"] == "Paused"));
    assert!(!tomorrow_events.iter().any(|e| e["name"] == "Ignored"));
}

#[sqlx::test]
async fn multi_currency_converted_day_by_day_and_missing_rate(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let (st, _) = a
        .call(
            "PATCH",
            "/api/v1/me",
            Some(json!({ "base_currency": "USD", "timezone": "UTC" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let today = OffsetDateTime::now_utc().date();
    let d1 = (today + Duration::days(1)).to_string();
    let d2 = (today + Duration::days(2)).to_string();
    let d3 = (today + Duration::days(3)).to_string();

    a.create(
        "/api/v1/accounts",
        json!({
            "name": "US Bank", "kind": "bank", "currency": "USD",
            "opened_on": "2026-01-01", "opening_balance": money(10_000, "USD")
        }),
    )
    .await;
    a.create(
        "/api/v1/accounts",
        json!({
            "name": "CN Bank", "kind": "bank", "currency": "CNY",
            "opened_on": "2026-01-01", "opening_balance": money(10_000, "CNY")
        }),
    )
    .await;

    // Day +1: USD -150 -> USD = -50, CNY = +100 (converted = +50 at 1:1).
    // Day +2: USD +200 -> USD = +150, CNY = +100.
    // Day +3: CNY -150 -> USD = +150, CNY = -50 (converted = +100 at 1:1).
    for payload in [
        json!({ "name": "USD out", "direction": "outflow", "amount_minor": 15_000, "currency": "USD", "frequency": "once", "next_on": d1 }),
        json!({ "name": "USD in", "direction": "inflow", "amount_minor": 20_000, "currency": "USD", "frequency": "once", "next_on": d2 }),
        json!({ "name": "CNY out", "direction": "outflow", "amount_minor": 15_000, "currency": "CNY", "frequency": "once", "next_on": d3 }),
    ] {
        let (st, _) = a.call("POST", "/api/v1/planned-items", Some(payload)).await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // Without FX rates, converted must be null.
    let no_fx: Value = a.get("/api/v1/reports/forecast?days=10").await;
    assert!(no_fx["converted"].is_null());

    // Add 1:1 override CNY -> USD on today.
    let (st, _) = a
        .call(
            "PUT",
            "/api/v1/rates/own",
            Some(json!({ "date": today.to_string(), "from": "CNY", "to": "USD", "rate": "1" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let with_fx: Value = a.get("/api/v1/reports/forecast?days=10").await;
    let conv = &with_fx["converted"];
    assert_eq!(conv["opening_cash"]["amount_minor"], 20_000);
    assert_eq!(conv["lowest_cash"]["amount_minor"], 5_000);
    assert_eq!(conv["lowest_on"], d1);
    assert!(conv["first_shortfall_on"].is_null());
    assert_eq!(conv["closing_cash"]["amount_minor"], 10_000);
}

#[sqlx::test]
async fn event_only_currency_appears_with_zero_opening_cash(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let today = user_today(&pool, &a).await;
    let next_day = (today + Duration::days(1)).to_string();

    let (st, _) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "USD trip",
                "direction": "outflow",
                "amount_minor": 25_000,
                "currency": "USD",
                "frequency": "once",
                "next_on": next_day,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);

    let report = a.get("/api/v1/reports/forecast?days=10").await;
    let usd = report["currencies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["currency"] == "USD")
        .expect("USD currency present");
    assert_eq!(usd["opening_cash"]["amount_minor"], 0);
    assert_eq!(usd["closing_cash"]["amount_minor"], -25_000);
    assert_eq!(usd["first_shortfall_on"], next_day);
}
