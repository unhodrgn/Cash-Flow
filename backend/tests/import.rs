mod common;

use std::{convert::Infallible, time::Duration};

use axum::{
    body::{Body, Bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use cashflow_api::{AppState, app};
use common::{User, event, krw, lunch, money, send, state};
use http_body_util::{BodyExt, Channel, channel::Sender};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::{task::JoinHandle, time::timeout};
use tower::ServiceExt;
use uuid::Uuid;

async fn post_import_raw(
    state: &AppState,
    raw: String,
    cookie: Option<&str>,
    csrf: bool,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/v1/import")
        .header(header::CONTENT_TYPE, "application/json");
    if csrf {
        req = req.header("x-requested-with", "cashflow");
    }
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, format!("cashflow_session={c}"));
    }
    let res = app(state.clone())
        .oneshot(req.body(Body::from(raw)).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn set_profile(user: &User, name: &str, base_currency: &str, timezone: &str) {
    let (st, _) = user
        .call(
            "PATCH",
            "/api/v1/me",
            Some(json!({
                "display_name": name,
                "base_currency": base_currency,
                "timezone": timezone,
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
}

#[sqlx::test]
async fn round_trip_after_account_deletion_matches_all_reports(pool: PgPool) {
    let state = state(&pool).await;
    sqlx::query(
        "INSERT INTO fx_rates (rate_date, currency, per_usd, source) VALUES
            ('2026-01-01', 'KRW', 1300, 'exchange_rate_api'),
            ('2026-01-01', 'VND', 25000, 'exchange_rate_api'),
            ('2026-01-01', 'CNY', 6.5, 'exchange_rate_api'),
            ('2026-01-31', 'KRW', 1350, 'exchange_rate_api'),
            ('2026-01-31', 'VND', 26000, 'exchange_rate_api'),
            ('2026-01-31', 'CNY', 6.75, 'exchange_rate_api')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let a = User::new(&state, &pool, "a@x.com").await;
    set_profile(&a, "OldName", "KRW", "Asia/Seoul").await;

    let krw_bank = a
        .create(
            "/api/v1/accounts",
            json!({
                "name": "Woori", "kind": "bank", "currency": "KRW", "opened_on": "2026-01-01",
                "opening_balance": krw(1_000_000)
            }),
        )
        .await;
    let cny_bank = a
        .create(
            "/api/v1/accounts",
            json!({
                "name": "Alipay", "kind": "bank", "currency": "CNY", "opened_on": "2026-01-01",
                "opening_balance": money(200_000, "CNY")
            }),
        )
        .await;
    let card = a.account("Card", "credit_card", "KRW", "2026-01-01").await;
    let parent_cat = a
        .create(
            "/api/v1/categories",
            json!({ "kind": "expense", "name": "Pets" }),
        )
        .await;
    a.create(
        "/api/v1/categories",
        json!({ "kind": "expense", "name": "Cat food", "parent_key": parent_cat }),
    )
    .await;
    let minh = a.person("Minh").await;

    a.saved(event(
        "expense",
        json!({ "from": krw_bank, "category": "food", "amount": krw(15_000), "occurred_on": "2026-01-10" }),
    ))
    .await;
    a.saved(event(
        "shared_expense",
        json!({
            "from": krw_bank,
            "category": "food",
            "amount": krw(60_000),
            "others": [{ "counterparty_id": minh, "amount": krw(30_000) }],
            "occurred_on": "2026-01-12",
        }),
    ))
    .await;
    let card_buy = a
        .saved(event(
            "expense",
            json!({ "from": card, "category": "food", "amount": krw(40_000), "occurred_on": "2026-01-15" }),
        ))
        .await;
    a.saved(event(
        "refund",
        json!({ "to": card, "refund_of": card_buy["id"], "amount": krw(10_000), "occurred_on": "2026-01-20" }),
    ))
    .await;
    a.saved(event(
        "exchange",
        json!({
            "from": cny_bank, "to": krw_bank,
            "from_amount": money(100_000, "CNY"), "to_amount": krw(190_000),
            "fee": money(1_000, "CNY"), "occurred_on": "2026-01-18",
        }),
    ))
    .await;
    let voided = a
        .saved(event(
            "expense",
            json!({ "from": krw_bank, "category": "food", "amount": krw(9_999), "occurred_on": "2026-01-22" }),
        ))
        .await;
    assert_eq!(a.void(&voided["id"]).await.0, StatusCode::OK);
    assert_eq!(
        a.call(
            "PUT",
            "/api/v1/rates/own",
            Some(json!({ "date": "2026-01-31", "from": "CNY", "to": "KRW", "rate": "195" })),
        )
        .await
        .0,
        StatusCode::OK
    );

    // Budget (with a later clearing sentinel) and recurring bill (with skipped + paid occurrences).
    assert_eq!(
        a.call(
            "PUT",
            "/api/v1/budgets",
            Some(json!({
                "category_key": "living",
                "currency": "KRW",
                "month": "2026-01",
                "amount_minor": 300_000,
            })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        a.call(
            "DELETE",
            "/api/v1/budgets?category_key=living&currency=KRW&month=2026-02",
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (st, bill) = a
        .call(
            "POST",
            "/api/v1/bills",
            Some(json!({
                "name": "Mobile",
                "category_key": "telecom",
                "account_id": krw_bank,
                "amount_minor": 45_000,
                "currency": "KRW",
                "frequency": "monthly",
                "due_day": 15,
                "next_due_on": "2026-01-15",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{bill}");
    assert_eq!(
        a.call(
            "POST",
            &format!("/api/v1/bills/{}/skip", bill["id"].as_str().unwrap()),
            None,
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        a.call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Salary",
                "direction": "inflow",
                "amount_minor": 3_000_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_on": "2026-02-25",
            })),
        )
        .await
        .0,
        StatusCode::CREATED
    );

    let cf_before = a
        .get("/api/v1/reports/cash-flow?from=2026-01-01&to=2026-01-31")
        .await;
    let spend_before = a
        .get("/api/v1/reports/consumption?from=2026-01-01&to=2026-01-31")
        .await;
    let bs_before = a.get("/api/v1/reports/balance-sheet?on=2026-01-31").await;
    let budgets_before = a.get("/api/v1/budgets?month=2026-01").await;
    let budgets_feb_before = a.get("/api/v1/budgets?month=2026-02").await;
    let bills_before = a.get("/api/v1/bills").await;
    let planned_before = a.get("/api/v1/planned-items").await;
    let exported = a.get("/api/v1/export/json").await;

    // Delete A and sign up a fresh account A2 with a different display name.
    let (st, _) = a
        .call(
            "DELETE",
            "/api/v1/me",
            Some(json!({ "password": "correct horse battery" })),
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let a2 = User::new(&state, &pool, "a2@x.com").await;
    set_profile(&a2, "NewName", "KRW", "Asia/Seoul").await;

    let (st, summary) = a2
        .call("POST", "/api/v1/import", Some(exported.clone()))
        .await;
    assert_eq!(st, StatusCode::OK, "{summary}");
    for key in [
        "categories",
        "counterparties",
        "accounts",
        "entries",
        "fx_overrides",
        "budgets",
        "recurring_bills",
        "planned_cash_items",
    ] {
        assert!(
            summary[key]["imported"].as_u64().unwrap() > 0,
            "{key}: {summary}"
        );
        assert_eq!(summary[key]["skipped"], 0, "{key}: {summary}");
    }

    assert_eq!(
        a2.get("/api/v1/reports/cash-flow?from=2026-01-01&to=2026-01-31")
            .await,
        cf_before
    );
    assert_eq!(
        a2.get("/api/v1/reports/consumption?from=2026-01-01&to=2026-01-31")
            .await,
        spend_before
    );
    assert_eq!(
        a2.get("/api/v1/reports/balance-sheet?on=2026-01-31").await,
        bs_before
    );
    assert_eq!(
        a2.get("/api/v1/budgets?month=2026-01").await,
        budgets_before
    );
    assert_eq!(
        a2.get("/api/v1/budgets?month=2026-02").await,
        budgets_feb_before
    );
    assert_eq!(a2.get("/api/v1/bills").await, bills_before);
    assert_eq!(a2.get("/api/v1/planned-items").await, planned_before);
    // Settings are never overwritten by import.
    assert_eq!(a2.get("/api/v1/me").await["display_name"], "NewName");

    // Re-importing the same file skips everything and leaves reports identical.
    let (st, second) = a2.call("POST", "/api/v1/import", Some(exported)).await;
    assert_eq!(st, StatusCode::OK, "{second}");
    for key in [
        "categories",
        "counterparties",
        "accounts",
        "entries",
        "fx_overrides",
        "budgets",
        "recurring_bills",
        "planned_cash_items",
    ] {
        assert_eq!(second[key]["imported"], 0, "{key}: {second}");
        assert_eq!(
            second[key]["skipped"], summary[key]["imported"],
            "{key}: {second}"
        );
    }
    assert_eq!(
        a2.get("/api/v1/reports/cash-flow?from=2026-01-01&to=2026-01-31")
            .await,
        cf_before
    );
}

#[sqlx::test]
async fn unbalanced_entry_rolls_back_everything(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank_id = Uuid::new_v4();
    let payload = json!({
        "version": 1,
        "exported_at": "2026-03-01T00:00:00Z",
        "settings": { "display_name": "A", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
        "categories": [{ "key": "c_pets", "kind": "expense", "parent_key": null, "name": "Pets", "archived": false }],
        "counterparties": [{ "id": Uuid::new_v4(), "name": "Minh", "note": null, "archived": false }],
        "accounts": [{
            "id": bank_id, "name": "Woori", "kind": "bank", "category_key": null, "parent_id": null,
            "currency": "KRW", "is_cash": true, "counterparty_id": null, "opened_on": "2026-01-01",
            "archived": false, "sort_order": 0
        }],
        "entries": [{
            "id": Uuid::new_v4(), "occurred_on": "2026-03-01", "event_type": "expense",
            "description": "Bad", "status": "confirmed",
            "postings": [
                { "id": Uuid::new_v4(), "account_id": bank_id, "amount_minor": -5000, "currency": "KRW" },
                { "id": Uuid::new_v4(), "account_id": bank_id, "amount_minor": 4999, "currency": "KRW" }
            ],
            "links": []
        }],
        "fx_overrides": []
    });

    let (st, err) = a.call("POST", "/api/v1/import", Some(payload)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["code"], "validation");
    assert_eq!(a.get("/api/v1/accounts").await, json!([]));
    assert_eq!(a.get("/api/v1/counterparties").await, json!([]));

    // Valid balance referencing a missing account UUID also rolls back everything.
    let missing_acc = Uuid::new_v4();
    let payload2 = json!({
        "version": 1,
        "exported_at": "2026-03-01T00:00:00Z",
        "settings": { "display_name": "A", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
        "categories": [{ "key": "c_pets", "kind": "expense", "parent_key": null, "name": "Pets", "archived": false }],
        "counterparties": [{ "id": Uuid::new_v4(), "name": "Minh", "note": null, "archived": false }],
        "accounts": [{
            "id": bank_id, "name": "Woori", "kind": "bank", "category_key": null, "parent_id": null,
            "currency": "KRW", "is_cash": true, "counterparty_id": null, "opened_on": "2026-01-01",
            "archived": false, "sort_order": 0
        }],
        "entries": [{
            "id": Uuid::new_v4(), "occurred_on": "2026-03-01", "event_type": "expense",
            "description": "Missing account", "status": "confirmed",
            "postings": [
                { "id": Uuid::new_v4(), "account_id": bank_id, "amount_minor": -5000, "currency": "KRW" },
                { "id": Uuid::new_v4(), "account_id": missing_acc, "amount_minor": 5000, "currency": "KRW" }
            ],
            "links": []
        }],
        "fx_overrides": []
    });
    let (st, err) = a.call("POST", "/api/v1/import", Some(payload2)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["code"], "validation");
    assert_eq!(a.get("/api/v1/accounts").await, json!([]));
    assert_eq!(a.get("/api/v1/counterparties").await, json!([]));
}

#[sqlx::test]
async fn maps_existing_category_accounts_by_natural_key(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;
    a.saved(event(
        "expense",
        json!({ "from": bank, "category": "food", "amount": krw(10_000), "occurred_on": "2026-01-05" }),
    ))
    .await;
    let exported = a.get("/api/v1/export/json").await;
    let (st, _) = a
        .call(
            "DELETE",
            "/api/v1/me",
            Some(json!({ "password": "correct horse battery" })),
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // A2 records a KRW food expense FIRST, auto-creating Expense:food KRW under a different UUID.
    let a2 = User::new(&state, &pool, "a2@x.com").await;
    set_profile(&a2, "A2", "KRW", "Asia/Seoul").await;
    let new_bank = a2.account("NewBank", "bank", "KRW", "2026-01-01").await;
    a2.saved(event(
        "expense",
        json!({ "from": new_bank, "category": "food", "amount": krw(20_000), "occurred_on": "2026-01-06" }),
    ))
    .await;

    let (st, summary) = a2.call("POST", "/api/v1/import", Some(exported)).await;
    assert_eq!(st, StatusCode::OK, "{summary}");
    assert_eq!(summary["entries"]["imported"], 1);
    // Both `food` and its parent `living` category accounts already existed in A2.
    assert_eq!(summary["accounts"]["skipped"], 2);

    let spend = a2
        .get("/api/v1/reports/consumption?from=2026-01-01&to=2026-01-31")
        .await;
    assert_eq!(spend["currencies"][0]["total"]["amount_minor"], 30_000);
}

#[sqlx::test]
async fn foreign_user_uuid_collision_returns_generic_409(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let bank = a.bank().await;
    a.saved(lunch(&bank, krw(5_000))).await;
    let exported = a.get("/api/v1/export/json").await;

    let (st, err) = b.call("POST", "/api/v1/import", Some(exported)).await;
    assert_eq!(st, StatusCode::CONFLICT, "{err}");
    assert_eq!(err["error"]["code"], "import_conflict");
    assert_eq!(b.get("/api/v1/accounts").await, json!([]));
    assert_eq!(a.balance(&bank).await, -5_000);
}

#[sqlx::test]
async fn conflicting_open_account_name_returns_409(pool: PgPool) {
    let state = state(&pool).await;
    let b = User::new(&state, &pool, "b@x.com").await;
    b.account("Woori", "bank", "KRW", "2026-01-01").await;

    let payload = json!({
        "version": 1,
        "exported_at": "2026-03-01T00:00:00Z",
        "settings": { "display_name": "B", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
        "categories": [],
        "counterparties": [],
        "accounts": [{
            "id": Uuid::new_v4(), "name": "Woori", "kind": "bank", "category_key": null, "parent_id": null,
            "currency": "KRW", "is_cash": true, "counterparty_id": null, "opened_on": "2026-01-01",
            "archived": false, "sort_order": 0
        }],
        "entries": [],
        "fx_overrides": []
    });
    let (st, err) = b.call("POST", "/api/v1/import", Some(payload)).await;
    assert_eq!(st, StatusCode::CONFLICT, "{err}");
    assert_eq!(err["error"]["code"], "import_conflict");
}

#[sqlx::test]
async fn unsupported_version_unknown_fields_and_auth_guards(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    let bad_version = json!({
        "version": 99,
        "exported_at": "2026-03-01T00:00:00Z",
        "settings": { "display_name": "A", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
        "categories": [], "counterparties": [], "accounts": [], "entries": [], "fx_overrides": []
    });
    let (st, err) = a.call("POST", "/api/v1/import", Some(bad_version)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["version"], "invalid");

    let unknown = json!({
        "version": 1,
        "exported_at": "2026-03-01T00:00:00Z",
        "settings": { "display_name": "A", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
        "categories": [], "counterparties": [], "accounts": [], "entries": [], "fx_overrides": [],
        "fx_rates": []
    });
    let (st, err) = a.call("POST", "/api/v1/import", Some(unknown)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_body");

    let (st, _, err) = send(&state, "POST", "/api/v1/import", Some(json!({})), None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(err["error"]["code"], "unauthenticated");

    let (st, err) = post_import_raw(&state, "{}".into(), Some(&a.cookie), false).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(err["error"]["code"], "csrf_header_missing");

    // A backup of many years passes 10 MiB; the pretty-printed form of older exports is even bigger.
    let padded = |spaces: usize| {
        format!(
            r#"{{"version":1,"exported_at":"2026-03-01T00:00:00Z","settings":{{"display_name":"A","locale":"en","base_currency":"KRW","timezone":"UTC"}},"categories":[],"counterparties":[],"accounts":[],"entries":[],"fx_overrides":[]{} }}"#,
            " ".repeat(spaces)
        )
    };
    let (st, err) = post_import_raw(&state, padded(49 * 1024 * 1024), Some(&a.cookie), true).await;
    assert_eq!(st, StatusCode::OK, "{err}");

    let (st, err) = post_import_raw(&state, padded(50 * 1024 * 1024), Some(&a.cookie), true).await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(err["error"]["code"], "payload_too_large");
}

/// An import whose body is being read, so it holds a permit. It ends when the sender is dropped.
async fn open_upload(
    state: &AppState,
    user: &User,
) -> (Sender<Bytes>, JoinHandle<Result<Response, Infallible>>) {
    let (mut sender, body) = Channel::<Bytes>::new(1);
    let req = Request::post("/api/v1/import")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-requested-with", "cashflow")
        .header(header::COOKIE, format!("cashflow_session={}", user.cookie))
        .body(Body::new(body))
        .unwrap();
    let upload = tokio::spawn(app(state.clone()).oneshot(req));
    // The channel holds one chunk, so the second send ends once the first is being read.
    for _ in 0..2 {
        sender.send_data(Bytes::from_static(b" ")).await.unwrap();
    }
    (sender, upload)
}

async fn assert_cut_off(upload: JoinHandle<Result<Response, Infallible>>, within: Duration) {
    let res = timeout(within, upload).await;
    let res = res.expect("the upload is cut off").unwrap().unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let err: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(status, StatusCode::REQUEST_TIMEOUT, "{err}");
    assert_eq!(err["error"]["code"], "upload_timeout");
}

// One test for all rules: the permits are global, so two tests that hold them would block each other.
#[sqlx::test]
async fn a_third_import_waits_until_a_slow_one_is_cut_off(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let mut uploads = [open_upload(&state, &a).await, open_upload(&state, &a).await];

    let third = post_import_raw(
        &state,
        r#"{"version":1,"exported_at":"2026-03-01T00:00:00Z","settings":{"display_name":"A","locale":"en","base_currency":"KRW","timezone":"UTC"},"categories":[],"counterparties":[],"accounts":[],"entries":[],"fx_overrides":[]}"#.into(),
        Some(&a.cookie),
        true,
    );
    tokio::pin!(third);
    let wait = Duration::from_millis(300);
    assert!(timeout(wait, &mut third).await.is_err());

    // From here a wait with nothing else to do jumps ahead. Slow uploads that still move stay open
    // for 15 minutes; this loop ends 20 seconds before that.
    tokio::time::pause();
    for _ in 0..44 {
        assert!(timeout(Duration::from_secs(20), &mut third).await.is_err());
        for (sender, _) in &mut uploads {
            sender.send_data(Bytes::from_static(b" ")).await.unwrap();
        }
    }
    // Sooner than 30 seconds without data. Both senders stay open.
    let [(_sender1, upload1), (_sender2, upload2)] = uploads;
    assert_cut_off(upload1, Duration::from_secs(25)).await;
    assert_cut_off(upload2, Duration::from_secs(25)).await;
    tokio::time::resume();
    // Its own 15 minutes did not run while it waited for a permit.
    let (st, err) = third.await;
    assert_eq!(st, StatusCode::OK, "{err}");

    let (_sender, stalled) = open_upload(&state, &a).await;
    tokio::time::pause();
    assert_cut_off(stalled, Duration::from_secs(31)).await;
}

/// `pg_class.reltuples` of `entries` and `postings`: -1 until the first ANALYZE.
async fn planner_rows(pool: &PgPool) -> (f32, f32) {
    sqlx::query_as(
        "SELECT (SELECT reltuples FROM pg_class WHERE oid = 'entries'::regclass),
                (SELECT reltuples FROM pg_class WHERE oid = 'postings'::regclass)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn a_large_import_refreshes_the_planner_statistics(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.bank().await;
    let food = a.saved(lunch(&bank, krw(9500))).await;
    let mut doc = a.get("/api/v1/export/json").await;
    let lunch = doc["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == food["id"])
        .unwrap()
        .clone();
    let mut import = async |entries: usize| {
        let copies = (0..entries).map(|_| {
            let mut e = lunch.clone();
            e["id"] = json!(Uuid::new_v4());
            for p in e["postings"].as_array_mut().unwrap() {
                p["id"] = json!(Uuid::new_v4());
            }
            e
        });
        doc["entries"] = copies.collect();
        let (st, res) = a.call("POST", "/api/v1/import", Some(doc.clone())).await;
        assert_eq!(st, StatusCode::OK, "{res}");
        assert_eq!(res["entries"]["imported"], entries);
    };

    import(999).await;
    assert_eq!(planner_rows(&pool).await, (-1.0, -1.0));

    // The import is saved by then, so a failure here must not turn it into an error.
    sqlx::query("REVOKE EXECUTE ON FUNCTION analyze_ledger() FROM cashflow_app")
        .execute(&pool)
        .await
        .unwrap();
    import(1000).await;
    assert_eq!(planner_rows(&pool).await, (-1.0, -1.0));

    sqlx::query("GRANT EXECUTE ON FUNCTION analyze_ledger() TO cashflow_app")
        .execute(&pool)
        .await
        .unwrap();
    import(1000).await;
    let (entries, postings) = planner_rows(&pool).await;
    assert!(
        entries >= 2999.0 && postings >= 5998.0,
        "{entries} {postings}"
    );
}

#[sqlx::test]
async fn imports_legacy_v1_json_without_budgets_or_bills(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let legacy = json!({
        "version": 1,
        "exported_at": "2026-03-01T00:00:00Z",
        "settings": { "display_name": "Legacy", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
        "categories": [],
        "counterparties": [],
        "accounts": [],
        "entries": [],
        "fx_overrides": []
    });
    let (st, summary) = a.call("POST", "/api/v1/import", Some(legacy)).await;
    assert_eq!(st, StatusCode::OK, "{summary}");
    assert_eq!(summary["budgets"], json!({ "imported": 0, "skipped": 0 }));
    assert_eq!(
        summary["recurring_bills"],
        json!({ "imported": 0, "skipped": 0 })
    );
    assert_eq!(
        summary["planned_cash_items"],
        json!({ "imported": 0, "skipped": 0 })
    );
}

#[sqlx::test]
async fn rejects_unknown_or_invalid_category_keys_in_budgets_and_bills(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    let base_doc = |budgets: Value, bills: Value, categories: Value| {
        json!({
            "version": 1,
            "exported_at": "2026-03-01T00:00:00Z",
            "settings": { "display_name": "A", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
            "categories": categories,
            "counterparties": [],
            "accounts": [],
            "entries": [],
            "fx_overrides": [],
            "budgets": budgets,
            "recurring_bills": bills,
            "planned_cash_items": []
        })
    };

    // Budgets reject unknown, child, and income categories.
    for bad_key in ["c_missing", "food", "salary"] {
        let doc = base_doc(
            json!([{
                "id": Uuid::new_v4(),
                "category_key": bad_key,
                "currency": "KRW",
                "effective_month": "2026-03-01",
                "amount_minor": 100_000
            }]),
            json!([]),
            json!([]),
        );
        let (st, err) = a.call("POST", "/api/v1/import", Some(doc)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{bad_key}: {err}");
        assert_eq!(err["error"]["fields"]["budgets"], "not_found");
    }

    // Bills reject unknown and uncategorised categories.
    for bad_key in ["c_missing", "uncategorised"] {
        let doc = base_doc(
            json!([]),
            json!([{
                "id": Uuid::new_v4(),
                "name": "Bad Bill",
                "category_key": bad_key,
                "account_id": null,
                "amount_minor": 10_000,
                "currency": "KRW",
                "frequency": "monthly",
                "due_day": 1,
                "next_due_on": "2026-04-01",
                "remind_days_before": 3,
                "active": true,
                "note": null,
                "occurrences": []
            }]),
            json!([]),
        );
        let (st, err) = a.call("POST", "/api/v1/import", Some(doc)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{bad_key}: {err}");
        assert_eq!(err["error"]["fields"]["recurring_bills"], "not_found");
    }

    // Custom expense category included in the same backup succeeds for a recurring bill.
    let valid_doc = base_doc(
        json!([]),
        json!([{
            "id": Uuid::new_v4(),
            "name": "Pet Care",
            "category_key": "c_pets",
            "account_id": null,
            "amount_minor": 25_000,
            "currency": "KRW",
            "frequency": "monthly",
            "due_day": 5,
            "next_due_on": "2026-04-05",
            "remind_days_before": 3,
            "active": true,
            "note": null,
            "occurrences": []
        }]),
        json!([{ "key": "c_pets", "kind": "expense", "parent_key": null, "name": "Pets", "archived": false }]),
    );
    let (st, summary) = a.call("POST", "/api/v1/import", Some(valid_doc)).await;
    assert_eq!(st, StatusCode::OK, "{summary}");
    assert_eq!(summary["recurring_bills"]["imported"], 1);
}
