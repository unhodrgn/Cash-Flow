mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use cashflow_api::app;
use common::{User, assert_conflict, count, krw, lunch, post_entry, race, send, state};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

async fn pay_bill(user: &User, id: &str, key: Option<&str>, body: &Value) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/bills/{id}/pay"))
        .header("x-requested-with", "cashflow")
        .header(header::COOKIE, format!("cashflow_session={}", user.cookie))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(key) = key {
        req = req.header("idempotency-key", key);
    }
    let req = req.body(Body::from(body.to_string())).unwrap();
    let res = app(user.state.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test]
async fn create_update_pause_with_archived_account_and_delete_preserves_entries(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;

    let (st, bill) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Rent",
                "category_key": "rent",
                "account_id": bank,
                "amount_minor": 500_000,
                "currency": "KRW",
                "frequency": "monthly",
                "due_day": 1,
                "next_due_on": "2026-04-01",
                "remind_days_before": 5,
                "note": "Landlord transfer",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{bill}");
    let bill_id = bill["id"].as_str().unwrap();

    // Planned bill never affects actual balance or creates entries.
    assert_eq!(a.balance(&bank).await, 0);
    let entries = a.get("/api/v1/entries").await;
    assert_eq!(entries["items"], json!([]));

    // Archive account -> pausing bill succeeds even with archived account.
    let (st, _) = a
        .call(
            "PATCH",
            &format!("/api/v1/accounts/{}", bank.as_str().unwrap()),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let (st, paused) = a
        .call(
            "PUT",
            &format!("/api/v1/bills/{bill_id}"),
            Some(json!({
                "name": "Rent",
                "category_key": "rent",
                "account_id": bank,
                "amount_minor": 520_000,
                "currency": "KRW",
                "frequency": "monthly",
                "due_day": 1,
                "next_due_on": "2026-04-01",
                "remind_days_before": 5,
                "active": false,
                "note": "Paused while moving",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{paused}");
    assert_eq!(paused["active"], false);
    assert_eq!(paused["due_state"], "paused");

    // Resuming with archived account fails.
    let (st, err) = a
        .call(
            "PUT",
            &format!("/api/v1/bills/{bill_id}"),
            Some(json!({
                "name": "Rent",
                "category_key": "rent",
                "account_id": bank,
                "amount_minor": 520_000,
                "currency": "KRW",
                "frequency": "monthly",
                "due_day": 1,
                "next_due_on": "2026-04-01",
                "remind_days_before": 5,
                "active": true,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["account_id"], "archived");

    // Clearing account_id and resuming succeeds.
    let (st, resumed) = a
        .call(
            "PUT",
            &format!("/api/v1/bills/{bill_id}"),
            Some(json!({
                "name": "Rent",
                "category_key": "rent",
                "account_id": null,
                "amount_minor": 520_000,
                "currency": "KRW",
                "frequency": "monthly",
                "due_day": 1,
                "next_due_on": "2026-04-01",
                "remind_days_before": 5,
                "active": true,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{resumed}");
    assert_eq!(resumed["active"], true);

    // Unarchive bank, pay bill, then delete bill -> ledger entry & balance remain intact.
    let (st, _) = a
        .call(
            "PATCH",
            &format!("/api/v1/accounts/{}", bank.as_str().unwrap()),
            Some(json!({ "archived": false })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let (st, paid) = pay_bill(
        &a,
        bill_id,
        Some("pay-rent-1"),
        &json!({ "occurred_on": "2026-03-05", "account_id": bank }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{paid}");
    assert_eq!(a.balance(&bank).await, -520_000);

    let (st, _) = a
        .call("DELETE", &format!("/api/v1/bills/{bill_id}"), None)
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(a.get("/api/v1/bills").await, json!([]));
    assert_eq!(a.balance(&bank).await, -520_000);
}

#[sqlx::test]
async fn pay_bill_creates_expense_advances_cycle_and_is_idempotent(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;

    let (st, bill) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Mobile",
                "category_key": "telecom",
                "account_id": bank,
                "amount_minor": 45_000,
                "currency": "KRW",
                "frequency": "monthly",
                "due_day": 31,
                "next_due_on": "2026-01-31",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let bill_id = bill["id"].as_str().unwrap();

    let payload = json!({ "occurred_on": "2026-01-31" });
    let (st, first) = pay_bill(&a, bill_id, Some("key-jan"), &payload).await;
    assert_eq!(st, StatusCode::CREATED, "{first}");
    assert_eq!(first["bill"]["next_due_on"], "2026-02-28");
    assert_eq!(first["bill"]["last_occurrence"]["status"], "paid");
    assert_eq!(first["bill"]["last_occurrence"]["due_on"], "2026-01-31");
    assert_eq!(a.balance(&bank).await, -45_000);

    // Exact replay returns 200 with same entry and does not advance again.
    let (st, replay) = pay_bill(&a, bill_id, Some("key-jan"), &payload).await;
    assert_eq!(st, StatusCode::OK, "{replay}");
    assert_eq!(replay["entry"]["id"], first["entry"]["id"]);
    assert_eq!(replay["bill"]["next_due_on"], "2026-02-28");
    assert_eq!(a.balance(&bank).await, -45_000);

    // Reusing key with different body returns 409.
    let (st, err) = pay_bill(
        &a,
        bill_id,
        Some("key-jan"),
        &json!({ "occurred_on": "2026-01-31", "amount_minor": 50_000 }),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "idempotency_key_reused");

    // Paying next cycle snaps back to March 31 (no end-of-month drift).
    let (st, second) = pay_bill(
        &a,
        bill_id,
        Some("key-feb"),
        &json!({ "occurred_on": "2026-02-28" }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{second}");
    assert_eq!(second["bill"]["next_due_on"], "2026-03-31");
    assert_eq!(a.balance(&bank).await, -90_000);
}

#[sqlx::test]
async fn pay_bill_key_cannot_collide_with_entries_key(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;

    let (st, _) = post_entry(
        &state,
        &a.cookie,
        Some("shared-key"),
        &lunch(&bank, krw(9_500)),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, bill) = a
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
                "next_due_on": "2026-03-10",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, err) = pay_bill(
        &a,
        bill["id"].as_str().unwrap(),
        Some("shared-key"),
        &json!({ "occurred_on": "2026-03-10" }),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "idempotency_key_reused");
}

#[sqlx::test]
async fn pay_bill_supports_fluctuating_amount_and_credit_card(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;
    let card = a.account("card", "credit_card", "KRW", "2026-01-01").await;

    let (st, bill) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Electric",
                "category_key": "living",
                "account_id": card,
                "amount_minor": 60_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-15",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, paid) = pay_bill(
        &a,
        bill["id"].as_str().unwrap(),
        Some("elec-mar"),
        &json!({
            "occurred_on": "2026-03-15",
            "amount_minor": 73_500,
            "description": "Electric (winter)",
        }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{paid}");
    assert_eq!(paid["entry"]["description"], "Electric (winter)");
    assert_eq!(a.balance(&bank).await, 0);
    assert_eq!(a.balance(&card).await, 73_500);

    let consumption = a
        .get("/api/v1/reports/consumption?from=2026-03-01&to=2026-03-31")
        .await;
    assert_eq!(consumption["currencies"][0]["total"], krw(73_500));

    // Bill with no default account requires account_id when paying.
    let (st, no_acct) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Streaming",
                "category_key": "entertainment",
                "amount_minor": 15_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-20",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let no_acct_id = no_acct["id"].as_str().unwrap();

    let (st, err) = pay_bill(
        &a,
        no_acct_id,
        Some("stream-1"),
        &json!({ "occurred_on": "2026-03-20" }),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["account_id"], "required");

    let (st, ok) = pay_bill(
        &a,
        no_acct_id,
        Some("stream-2"),
        &json!({ "occurred_on": "2026-03-20", "account_id": bank }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{ok}");
    assert_eq!(a.balance(&bank).await, -15_000);
}

#[sqlx::test]
async fn pay_bill_rejects_future_occurred_on_and_inactive(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.account("bank", "bank", "KRW", "2026-02-01").await;

    let (st, bill) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Gas",
                "category_key": "living",
                "account_id": bank,
                "amount_minor": 40_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2027-01-01",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let bill_id = bill["id"].as_str().unwrap();

    let (st, err) = pay_bill(
        &a,
        bill_id,
        Some("future-key"),
        &json!({ "occurred_on": "2099-01-01" }),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["occurred_on"], "in_future");

    let (st, err) = pay_bill(
        &a,
        bill_id,
        Some("early-key"),
        &json!({ "occurred_on": "2026-01-15" }),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["occurred_on"], "before_opening");

    // Missing idempotency key.
    let (st, err) = pay_bill(&a, bill_id, None, &json!({})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "idempotency_key_required");

    // Pause bill -> pay and skip return 409 bill_inactive.
    let (st, _) = a
        .call(
            "PUT",
            &format!("/api/v1/bills/{bill_id}"),
            Some(json!({
                "name": "Gas",
                "category_key": "living",
                "account_id": bank,
                "amount_minor": 40_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2027-01-01",
                "active": false,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let (st, err) = pay_bill(
        &a,
        bill_id,
        Some("paused-pay"),
        &json!({ "occurred_on": "2026-03-01" }),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "bill_inactive");

    let (st, err) = a
        .call("POST", &format!("/api/v1/bills/{bill_id}/skip"), None)
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "bill_inactive");
}

#[sqlx::test]
async fn skip_bill_advances_without_entry_and_voiding_paid_entry_succeeds(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;

    let (st, bill) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Gym",
                "category_key": "living",
                "account_id": bank,
                "amount_minor": 50_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-02-10",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let bill_id = bill["id"].as_str().unwrap();

    let (st, skipped) = a
        .call("POST", &format!("/api/v1/bills/{bill_id}/skip"), None)
        .await;
    assert_eq!(st, StatusCode::OK, "{skipped}");
    assert_eq!(skipped["next_due_on"], "2026-03-10");
    assert_eq!(skipped["last_occurrence"]["status"], "skipped");
    assert_eq!(a.get("/api/v1/entries").await["items"], json!([]));

    let (st, paid) = pay_bill(
        &a,
        bill_id,
        Some("gym-mar"),
        &json!({ "occurred_on": "2026-03-10" }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let entry_id = paid["entry"]["id"].clone();

    let (st, voided) = a.void(&entry_id).await;
    assert_eq!(st, StatusCode::OK, "{voided}");
    assert_eq!(voided["status"], "void");

    // Voided paid occurrence is omitted from last_occurrence (falls back to skipped Feb occurrence).
    let list = a.get("/api/v1/bills").await;
    assert_eq!(list[0]["last_occurrence"]["status"], "skipped");
    assert_eq!(list[0]["last_occurrence"]["due_on"], "2026-02-10");
}

/// A monthly bill of 50 000 KRW, due on 2026-02-10.
async fn gym(a: &User, bank: &Value) -> String {
    let id = a.create("/api/v1/bills", gym_body(bank)).await;
    id.as_str().unwrap().to_owned()
}

fn gym_body(bank: &Value) -> Value {
    json!({
        "name": "Gym",
        "category_key": "living",
        "account_id": bank,
        "amount_minor": 50_000,
        "currency": "KRW",
        "frequency": "monthly",
        "next_due_on": "2026-02-10",
    })
}

async fn due_date_back(a: &User, id: &str, bank: &Value) {
    let mut body = gym_body(bank);
    body["active"] = json!(true);
    let (st, bill) = a
        .call("PUT", &format!("/api/v1/bills/{id}"), Some(body))
        .await;
    assert_eq!(st, StatusCode::OK, "{bill}");
    assert_eq!(bill["next_due_on"], "2026-02-10");
}

#[sqlx::test]
async fn cycle_with_a_voided_payment_can_be_paid_or_skipped_again(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;
    let id = gym(&a, &bank).await;
    let skip = format!("/api/v1/bills/{id}/skip");
    let body = json!({ "occurred_on": "2026-02-10" });

    let (st, first) = pay_bill(&a, &id, Some("k1"), &body).await;
    assert_eq!(st, StatusCode::CREATED, "{first}");
    a.void(&first["entry"]["id"]).await;
    // Voiding does not move the due date back.
    assert_eq!(a.get("/api/v1/bills").await[0]["next_due_on"], "2026-03-10");
    due_date_back(&a, &id, &bank).await;

    // The old key still answers with the old payment and handles nothing.
    let (st, replay) = pay_bill(&a, &id, Some("k1"), &body).await;
    assert_eq!(st, StatusCode::OK, "{replay}");
    assert_eq!(replay["entry"]["id"], first["entry"]["id"]);
    assert_eq!(replay["bill"]["next_due_on"], "2026-02-10");

    // A double tap pays the cycle once.
    let (one, two) = race(
        &pool,
        pay_bill(&a, &id, Some("k2"), &body),
        pay_bill(&a, &id, Some("k2"), &body),
    )
    .await;
    assert_eq!(one.0, StatusCode::CREATED, "{}", one.1);
    assert_eq!(two.0, StatusCode::OK, "{}", two.1);
    let second = one.1;
    assert_ne!(second["entry"]["id"], first["entry"]["id"]);
    assert_eq!(second["bill"]["next_due_on"], "2026-03-10");
    let last = &second["bill"]["last_occurrence"];
    assert_eq!(last["due_on"], "2026-02-10");
    assert_eq!(last["entry_id"], second["entry"]["id"]);
    assert_eq!(a.balance(&bank).await, -50_000);
    assert_eq!(count(&pool, "bill_occurrences").await, 1);

    a.void(&second["entry"]["id"]).await;
    due_date_back(&a, &id, &bank).await;
    let (st, skipped) = a.call("POST", &skip, None).await;
    assert_eq!(st, StatusCode::OK, "{skipped}");
    assert_eq!(skipped["next_due_on"], "2026-03-10");
    assert_eq!(skipped["last_occurrence"]["status"], "skipped");
    assert_eq!(skipped["last_occurrence"]["due_on"], "2026-02-10");
    assert_eq!(skipped["last_occurrence"]["entry_id"], Value::Null);
    assert_eq!(count(&pool, "bill_occurrences").await, 1);
}

#[sqlx::test]
async fn cycle_with_a_live_payment_or_a_skip_stays_handled(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;
    let body = json!({ "occurred_on": "2026-02-10" });

    let paid = gym(&a, &bank).await;
    let (st, res) = pay_bill(&a, &paid, Some("k1"), &body).await;
    assert_eq!(st, StatusCode::CREATED, "{res}");
    let skipped = gym(&a, &bank).await;
    let (st, res) = a
        .call("POST", &format!("/api/v1/bills/{skipped}/skip"), None)
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");

    for id in [&paid, &skipped] {
        due_date_back(&a, id, &bank).await;
        let again = pay_bill(&a, id, Some("k2"), &body).await;
        assert_conflict(again, "bill_cycle_already_handled");
        let again = a
            .call("POST", &format!("/api/v1/bills/{id}/skip"), None)
            .await;
        assert_conflict(again, "bill_cycle_already_handled");
    }
    // The refused payments left no entry behind.
    assert_eq!(a.balance(&bank).await, -50_000);
}

#[sqlx::test]
async fn validation_unknown_fields_and_rls_isolation(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let bank = a.bank().await;
    let deposit = a.account("dep", "deposit", "KRW", "2026-01-01").await;
    let vnd_bank = a.account("vnd", "bank", "VND", "2026-01-01").await;

    let (st, _, _) = send(&state, "GET", "/api/v1/bills", None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, err) = a
        .call("POST", "/api/v1/bills", Some(json!({ "extra": 1 })))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_body");

    for (body, field, reason) in [
        (
            json!({
                "name": "Bad",
                "category_key": "uncategorised",
                "amount_minor": 1000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-01",
            }),
            "category_key",
            "invalid",
        ),
        (
            json!({
                "name": "Bad",
                "category_key": "salary",
                "amount_minor": 1000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-01",
            }),
            "category_key",
            "invalid",
        ),
        (
            json!({
                "name": "Bad",
                "category_key": "rent",
                "account_id": deposit,
                "amount_minor": 1000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-01",
            }),
            "account_id",
            "wrong_kind",
        ),
        (
            json!({
                "name": "Bad",
                "category_key": "rent",
                "account_id": vnd_bank,
                "amount_minor": 1000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-01",
            }),
            "account_id",
            "currency_mismatch",
        ),
        (
            json!({
                "name": "Bad",
                "category_key": "rent",
                "amount_minor": 0,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-01",
                "due_day": 32,
                "remind_days_before": 31,
                "note": "x".repeat(201),
            }),
            "amount_minor",
            "not_positive",
        ),
    ] {
        let (st, err) = a.call("POST", "/api/v1/bills", Some(body)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
        assert_eq!(err["error"]["fields"][field], reason, "{err}");
    }

    let (st, bill) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "A bill",
                "category_key": "rent",
                "account_id": bank,
                "amount_minor": 100_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-04-01",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let bill_id = bill["id"].as_str().unwrap();

    // User B cannot see or touch A's bill.
    assert_eq!(b.get("/api/v1/bills").await, json!([]));
    let (st, _) = b
        .call(
            "PUT",
            &format!("/api/v1/bills/{bill_id}"),
            Some(json!({
                "name": "Steal",
                "category_key": "rent",
                "amount_minor": 1,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-04-01",
                "active": true,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = pay_bill(&b, bill_id, Some(&Uuid::new_v4().to_string()), &json!({})).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = b
        .call("POST", &format!("/api/v1/bills/{bill_id}/skip"), None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = b
        .call("DELETE", &format!("/api/v1/bills/{bill_id}"), None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}
