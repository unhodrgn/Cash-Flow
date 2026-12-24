mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use cashflow_api::{app, db, notifications};
use common::{User, krw, send, state, uuid};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::date;
use tower::ServiceExt;

async fn pay_bill(user: &User, id: &str, key: &str, body: &Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/bills/{id}/pay"))
        .header("x-requested-with", "cashflow")
        .header(header::COOKIE, format!("cashflow_session={}", user.cookie))
        .header(header::CONTENT_TYPE, "application/json")
        .header("idempotency-key", key)
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app(user.state.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = http_body_util::BodyExt::collect(res.into_body())
        .await
        .unwrap()
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn current_month_str(pool: &PgPool, user_id: uuid::Uuid) -> String {
    sqlx::query_scalar(
        "SELECT to_char((now() AT TIME ZONE timezone)::date, 'YYYY-MM') FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn today_str(pool: &PgPool, user_id: uuid::Uuid) -> String {
    sqlx::query_scalar(
        "SELECT to_char((now() AT TIME ZONE timezone)::date, 'YYYY-MM-DD') FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn sync_deduplicates_across_repeated_calls(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let bank = a.bank().await;
    let month = current_month_str(&pool, a_id).await;
    let today = today_str(&pool, a_id).await;

    let (st, _) = a
        .call(
            "PUT",
            "/api/v1/budgets",
            Some(json!({
                "category_key": "living",
                "currency": "KRW",
                "month": month,
                "amount_minor": 100_000,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    a.saved(json!({
        "occurred_on": today,
        "type": "expense",
        "from": bank,
        "category": "food",
        "amount": krw(85_000),
    }))
    .await;

    let first = a.get("/api/v1/notifications").await;
    let second = a.get("/api/v1/notifications").await;
    assert_eq!(first["unread_count"], 1);
    assert_eq!(second["unread_count"], 1);
    assert_eq!(
        first["items"].as_array().unwrap().len(),
        second["items"].as_array().unwrap().len()
    );
    assert_eq!(first["items"][0]["payload"]["kind"], "budget_warning");
    assert_eq!(first["items"][0]["payload"]["used_percent"], 85);
}

#[sqlx::test]
async fn expense_triggers_budget_warning_then_exceeded_and_jump_emits_exceeded_only(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let bank = a.bank().await;
    let month = current_month_str(&pool, a_id).await;
    let today = today_str(&pool, a_id).await;

    // Exact 100% emits warning only (not exceeded).
    assert_eq!(
        a.call(
            "PUT",
            "/api/v1/budgets",
            Some(json!({
                "category_key": "rent",
                "currency": "KRW",
                "month": month,
                "amount_minor": 100_000,
            })),
        )
        .await
        .0,
        StatusCode::OK
    );
    a.saved(json!({
        "occurred_on": today,
        "type": "expense",
        "from": bank,
        "category": "rent",
        "amount": krw(100_000),
    }))
    .await;

    let list = a.get("/api/v1/notifications").await;
    assert_eq!(list["unread_count"], 1);
    assert_eq!(list["items"][0]["payload"]["kind"], "budget_warning");

    // Exceeding rent marks unread warning as read and emits budget_exceeded.
    a.saved(json!({
        "occurred_on": today,
        "type": "expense",
        "from": bank,
        "category": "rent",
        "amount": krw(20_000),
    }))
    .await;

    let list = a.get("/api/v1/notifications").await;
    assert_eq!(list["unread_count"], 1);
    let items = list["items"].as_array().unwrap();
    let exceeded = items
        .iter()
        .find(|n| n["payload"]["kind"] == "budget_exceeded")
        .expect("exceeded alert");
    let warning = items
        .iter()
        .find(|n| n["payload"]["kind"] == "budget_warning")
        .expect("warning alert");
    assert_eq!(exceeded["payload"]["over"], krw(20_000));
    assert!(exceeded["read_at"].is_null());
    assert!(warning["read_at"].is_string());

    // Jumping straight from 0% to >100% on living emits budget_exceeded only (no warning).
    assert_eq!(
        a.call(
            "PUT",
            "/api/v1/budgets",
            Some(json!({
                "category_key": "living",
                "currency": "KRW",
                "month": month,
                "amount_minor": 50_000,
            })),
        )
        .await
        .0,
        StatusCode::OK
    );
    a.saved(json!({
        "occurred_on": today,
        "type": "expense",
        "from": bank,
        "category": "food",
        "amount": krw(75_000),
    }))
    .await;

    let list = a.get("/api/v1/notifications").await;
    let living_alerts: Vec<&Value> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["payload"]["category_key"] == "living")
        .collect();
    assert_eq!(living_alerts.len(), 1);
    assert_eq!(living_alerts[0]["payload"]["kind"], "budget_exceeded");
}

#[sqlx::test]
async fn bill_due_overdue_and_auto_read_on_pay_skip_and_pause(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let bank = a.bank().await;
    let today = today_str(&pool, a_id).await;
    let yesterday: String = sqlx::query_scalar(
        "SELECT to_char((now() AT TIME ZONE timezone)::date - 1, 'YYYY-MM-DD') FROM users WHERE id = $1",
    )
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (_, b_pay) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "PayMe",
                "category_key": "telecom",
                "account_id": bank,
                "amount_minor": 30_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": today,
            })),
        )
        .await;
    let (_, b_skip) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "SkipMe",
                "category_key": "living",
                "account_id": bank,
                "amount_minor": 20_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": yesterday,
            })),
        )
        .await;
    let (_, b_pause) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "PauseMe",
                "category_key": "rent",
                "account_id": bank,
                "amount_minor": 40_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": today,
            })),
        )
        .await;
    let (_, b_delete) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "DeleteMe",
                "category_key": "rent",
                "account_id": bank,
                "amount_minor": 15_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": yesterday,
            })),
        )
        .await;

    let list = a.get("/api/v1/notifications").await;
    assert_eq!(list["unread_count"], 4);

    // Pay -> marks bill_due read.
    let (st, _) = pay_bill(
        &a,
        b_pay["id"].as_str().unwrap(),
        "pay-notif-1",
        &json!({ "occurred_on": today }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 3);

    // Skip -> marks bill_overdue read.
    let (st, _) = a
        .call(
            "POST",
            &format!("/api/v1/bills/{}/skip", b_skip["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 2);

    // Pause -> marks bill_due read.
    let (st, _) = a
        .call(
            "PUT",
            &format!("/api/v1/bills/{}", b_pause["id"].as_str().unwrap()),
            Some(json!({
                "name": "PauseMe",
                "category_key": "rent",
                "account_id": bank,
                "amount_minor": 40_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": today,
                "active": false,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 1);

    // Delete -> marks unread bill_overdue read.
    let (st, _) = a
        .call(
            "DELETE",
            &format!("/api/v1/bills/{}", b_delete["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 0);
}

#[sqlx::test]
async fn due_date_back_to_a_voided_payment_raises_the_reminder_again(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let bank = a.bank().await;
    let today = today_str(&pool, a_id).await;
    let yesterday: String = sqlx::query_scalar(
        "SELECT to_char((now() AT TIME ZONE timezone)::date - 1, 'YYYY-MM-DD') FROM users WHERE id = $1",
    )
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let body = |name: &str, due: &str| {
        json!({
            "name": name,
            "category_key": "living",
            "account_id": bank,
            "amount_minor": 20_000,
            "currency": "KRW",
            "frequency": "monthly",
            "next_due_on": due,
        })
    };
    let edit = async |id: &Value, name: &str, due: &str| {
        let mut body = body(name, due);
        body["active"] = json!(true);
        let uri = format!("/api/v1/bills/{}", id.as_str().unwrap());
        let (st, bill) = a.call("PUT", &uri, Some(body)).await;
        assert_eq!(st, StatusCode::OK, "{bill}");
        a.get("/api/v1/notifications").await
    };

    for (due, kind) in [(&today, "bill_due"), (&yesterday, "bill_overdue")] {
        let id = a.create("/api/v1/bills", body(kind, due)).await;
        assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 1);
        let paid = json!({ "occurred_on": today });
        let (st, res) = pay_bill(&a, id.as_str().unwrap(), kind, &paid).await;
        assert_eq!(st, StatusCode::CREATED, "{res}");

        // The payment is live: the cycle stays handled and its reminder stays read.
        assert_eq!(edit(&id, kind, due).await["unread_count"], 0);

        let next = res["bill"]["next_due_on"].as_str().unwrap();
        edit(&id, kind, next).await;
        a.void(&res["entry"]["id"]).await;
        let list = edit(&id, kind, due).await;
        assert_eq!(list["unread_count"], 1, "{kind}");
        assert_eq!(list["items"][0]["read_at"], Value::Null);
        assert_eq!(list["items"][0]["payload"]["kind"], kind);
        assert_eq!(list["items"][0]["payload"]["due_on"], **due);

        // An edit that keeps the due date leaves a read reminder read.
        let (st, _) = a.call("POST", "/api/v1/notifications/read-all", None).await;
        assert!(st.is_success(), "{st}");
        assert_eq!(edit(&id, "Renamed", due).await["unread_count"], 0);
    }

    let id = a.create("/api/v1/bills", body("Skipped", &today)).await;
    assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 1);
    let skip = format!("/api/v1/bills/{}/skip", id.as_str().unwrap());
    let (st, res) = a.call("POST", &skip, None).await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(edit(&id, "Skipped", &today).await["unread_count"], 0);
}

#[sqlx::test]
async fn void_raises_the_reminder_again_only_if_the_bill_is_back_on_that_cycle(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let bank = a.bank().await;
    let today = today_str(&pool, a_id).await;

    for (name, date_back, unread) in [("Moved on", false, 0), ("Date back", true, 1)] {
        let mut body = json!({
            "name": name,
            "category_key": "living",
            "account_id": bank,
            "amount_minor": 20_000,
            "currency": "KRW",
            "frequency": "monthly",
            "next_due_on": today,
        });
        let id = a.create("/api/v1/bills", body.clone()).await;
        let id = id.as_str().unwrap();
        assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 1);
        let (st, res) = pay_bill(&a, id, id, &json!({ "occurred_on": today })).await;
        assert_eq!(st, StatusCode::CREATED, "{res}");
        if date_back {
            body["active"] = json!(true);
            let uri = format!("/api/v1/bills/{id}");
            let (st, bill) = a.call("PUT", &uri, Some(body)).await;
            assert_eq!(st, StatusCode::OK, "{bill}");
        }
        assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 0);

        a.void(&res["entry"]["id"]).await;
        let list = a.get("/api/v1/notifications").await;
        assert_eq!(list["unread_count"], unread, "{name}");
    }
}

#[sqlx::test]
async fn bill_due_updates_days_until_due_in_place_while_unread(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let bank = a.bank().await;

    let (st, _) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Water",
                "category_key": "living",
                "account_id": bank,
                "amount_minor": 12_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_due_on": "2026-03-13",
                "remind_days_before": 3,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);

    let mut tx = db::user_tx(&state.pool, a_id).await.unwrap();
    db::notifications::sync_for_user_at(&mut tx, a_id, date!(2026 - 03 - 10), 10, false, 20)
        .await
        .unwrap();
    let list = db::notifications::list(&mut tx).await.unwrap();
    assert_eq!(list.items.len(), 1);
    assert_eq!(
        serde_json::to_value(&list.items[0].payload).unwrap()["days_until_due"],
        3
    );

    db::notifications::sync_for_user_at(&mut tx, a_id, date!(2026 - 03 - 13), 10, false, 20)
        .await
        .unwrap();
    let list = db::notifications::list(&mut tx).await.unwrap();
    assert_eq!(list.items.len(), 1);
    assert_eq!(
        serde_json::to_value(&list.items[0].payload).unwrap()["days_until_due"],
        0
    );
    tx.commit().await.unwrap();
}

#[sqlx::test]
async fn daily_reminder_respects_timezone_and_suppresses_when_entry_exists(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let bank = a.bank().await;
    let day = date!(2026 - 03 - 10);

    // Before reminder hour -> nothing emitted.
    let mut tx = db::user_tx(&state.pool, a_id).await.unwrap();
    db::notifications::sync_for_user_at(&mut tx, a_id, day, 19, true, 20)
        .await
        .unwrap();
    assert_eq!(
        db::notifications::list(&mut tx).await.unwrap().unread_count,
        0
    );

    // At reminder hour with no entries -> daily_reminder emitted once.
    db::notifications::sync_for_user_at(&mut tx, a_id, day, 20, true, 20)
        .await
        .unwrap();
    db::notifications::sync_for_user_at(&mut tx, a_id, day, 21, true, 20)
        .await
        .unwrap();
    let list = db::notifications::list(&mut tx).await.unwrap();
    assert_eq!(list.unread_count, 1);
    assert_eq!(list.items[0].payload.kind_str(), "daily_reminder");
    tx.commit().await.unwrap();

    // Next day WITH an entry -> suppressed.
    let next_day = date!(2026 - 03 - 11);
    a.saved(json!({
        "occurred_on": "2026-03-11",
        "type": "expense",
        "from": bank,
        "category": "food",
        "amount": krw(5_000),
    }))
    .await;
    let mut tx = db::user_tx(&state.pool, a_id).await.unwrap();
    db::notifications::sync_for_user_at(&mut tx, a_id, next_day, 21, true, 20)
        .await
        .unwrap();
    assert_eq!(
        db::notifications::list(&mut tx).await.unwrap().unread_count,
        1
    );
    tx.commit().await.unwrap();

    // Background batch helper syncs live users cleanly.
    let synced = notifications::sync_all(&state.pool).await.unwrap();
    assert_eq!(synced, 1);
}

#[sqlx::test]
async fn mark_read_mark_all_read_and_rls_isolation(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let month = current_month_str(&pool, a_id).await;
    let today = today_str(&pool, a_id).await;
    let bank = a.bank().await;

    assert_eq!(
        send(&state, "GET", "/api/v1/notifications", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );

    // Seed two notifications for A.
    a.call(
        "PUT",
        "/api/v1/budgets",
        Some(json!({ "category_key": "rent", "currency": "KRW", "month": month, "amount_minor": 10_000 })),
    )
    .await;
    a.saved(json!({ "occurred_on": today, "type": "expense", "from": bank, "category": "rent", "amount": krw(9_000) })).await;
    a.call(
        "POST",
        "/api/v1/bills",
        Some(json!({ "name": "Net", "category_key": "telecom", "account_id": bank, "amount_minor": 20_000, "currency": "KRW", "frequency": "monthly", "next_due_on": today })),
    )
    .await;

    let list = a.get("/api/v1/notifications").await;
    assert_eq!(list["unread_count"], 2);
    let first_id = list["items"][0]["id"].as_str().unwrap();

    // User B sees 0 notifications and gets 404 marking A's notification read.
    assert_eq!(b.get("/api/v1/notifications").await["unread_count"], 0);
    let (st, _) = b
        .call(
            "POST",
            &format!("/api/v1/notifications/{first_id}/read"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Missing CSRF header -> 403.
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/notifications/read-all")
        .header(header::COOKIE, format!("cashflow_session={}", a.cookie))
        .body(Body::empty())
        .unwrap();
    let res = app(state.clone()).oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Mark one read -> unread_count becomes 1.
    let (st, read_one) = a
        .call(
            "POST",
            &format!("/api/v1/notifications/{first_id}/read"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(read_one["read_at"].is_string());
    assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 1);

    // Mark all read -> unread_count becomes 0.
    let (st, _) = a.call("POST", "/api/v1/notifications/read-all", None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(a.get("/api/v1/notifications").await["unread_count"], 0);
}

#[sqlx::test]
async fn sync_all_prunes_expired_sessions_and_inactive_link_invites(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let cp_id = uuid(&a.person("Minh").await);

    // Insert 1 expired session alongside User::new's live session.
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, expires_at, last_seen_at)
         VALUES ($1, decode(repeat('aa', 32), 'hex'), now() - interval '1 hour', now() - interval '2 hours')",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();

    // Insert 1 revoked/expired link invite and 1 active live link invite.
    sqlx::query(
        "INSERT INTO counterparty_link_invites (code_hash, sender_user_id, sender_counterparty_id, expires_at, revoked_at)
         VALUES (decode(repeat('bb', 32), 'hex'), $1, $2, now() - interval '1 hour', now() - interval '1 hour')",
    )
    .bind(a_id)
    .bind(cp_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO counterparty_link_invites (code_hash, sender_user_id, sender_counterparty_id, expires_at)
         VALUES (decode(repeat('cc', 32), 'hex'), $1, $2, now() + interval '7 days')",
    )
    .bind(a_id)
    .bind(cp_id)
    .execute(&pool)
    .await
    .unwrap();

    cashflow_api::notifications::sync_all(&state.pool)
        .await
        .unwrap();

    let session_count: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
        .bind(a_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(session_count, 1, "expired session pruned, live kept");

    let invite_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM counterparty_link_invites WHERE sender_user_id = $1",
    )
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(invite_count, 1, "inactive invite pruned, active kept");
}
