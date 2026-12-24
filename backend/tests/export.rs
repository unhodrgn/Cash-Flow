mod common;

use std::collections::{BTreeMap, BTreeSet};

use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use cashflow_api::{AppState, app};
use common::{User, event, krw, lunch, money, send, state, uuid};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn get_raw(
    state: &AppState,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let mut req = Request::builder().method("GET").uri(uri);
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, format!("cashflow_session={c}"));
    }
    let res = app(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

#[sqlx::test]
async fn json_export_excludes_fx_rates_and_secrets(pool: PgPool) {
    let state = state(&pool).await;
    // Seed daily fx_rates (must NEVER appear in exports per decision 0007 #4).
    sqlx::query(
        "INSERT INTO fx_rates (rate_date, currency, per_usd, source) VALUES
            ('2026-03-01', 'KRW', 1337.544435, 'exchange_rate_api'),
            ('2026-03-01', 'VND', 26071.876599, 'exchange_rate_api'),
            ('2026-03-01', 'CNY', 6.712404, 'exchange_rate_api')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    sqlx::query(
        "INSERT INTO oauth_identities (user_id, provider, provider_user_id)
         VALUES ($1, 'google', 'google-secret-id')",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();

    let bank = a.bank().await;
    let cny_bank = a.account("cny", "bank", "CNY", "2026-01-01").await;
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
    let _person = a.person("Minh").await;

    let purchase = a.saved(lunch(&bank, krw(50_000))).await;
    a.edited(&purchase["id"], lunch(&bank, krw(45_000))).await;
    let refund = a
        .saved(event(
            "refund",
            json!({ "to": bank, "refund_of": purchase["id"], "amount": krw(10_000) }),
        ))
        .await;
    let voided = a.saved(lunch(&bank, krw(5_000))).await;
    assert_eq!(a.void(&voided["id"]).await.0, StatusCode::OK);
    let _ = cny_bank;

    let (st, _) = a
        .call(
            "PUT",
            "/api/v1/rates/own",
            Some(json!({ "date": "2026-03-01", "from": "CNY", "to": "KRW", "rate": "190" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    // Planning rows: budget + recurring bill (exported) and notification (never exported).
    assert_eq!(
        a.call(
            "PUT",
            "/api/v1/budgets",
            Some(json!({
                "category_key": "living",
                "currency": "KRW",
                "month": "2026-03",
                "amount_minor": 300_000,
            })),
        )
        .await
        .0,
        StatusCode::OK
    );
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
                "next_due_on": "2026-04-01",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{bill}");
    let (st, _) = a
        .call(
            "POST",
            "/api/v1/planned-items",
            Some(json!({
                "name": "Salary",
                "direction": "inflow",
                "amount_minor": 3_000_000,
                "currency": "KRW",
                "frequency": "monthly",
                "next_on": "2026-04-25",
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let a_id: uuid::Uuid = a.get("/api/v1/me").await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    sqlx::query(
        "INSERT INTO notifications (user_id, kind, dedupe_key, payload)
         VALUES ($1, 'daily_reminder', 'notif-secret-marker', '{\"date\":\"2026-03-01\"}'::jsonb)",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, headers, raw) = get_raw(&state, "/api/v1/export/json", Some(&a.cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains("application/json")
    );
    let cd = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        cd.starts_with("attachment; filename=\"cashflow-export-") && cd.ends_with(".json\""),
        "{cd}"
    );
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");

    // Raw payload must never leak fx_rates or OAuth secrets/hashes.
    for forbidden in [
        "1337.544435",
        "26071.876599",
        "6.712404",
        "google-secret-id",
        "password_hash",
        "a@x.com",
        "notif-secret-marker",
        "notifications",
    ] {
        assert!(!raw.contains(forbidden), "leaked {forbidden}");
    }
    // Compact: indentation would add about half to a large backup.
    assert!(!raw.contains('\n'));

    let doc: Value = serde_json::from_str(&raw).unwrap();
    let top_keys: BTreeSet<&str> = doc
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let expected_keys: BTreeSet<&str> = [
        "version",
        "exported_at",
        "settings",
        "categories",
        "counterparties",
        "accounts",
        "entries",
        "fx_overrides",
        "budgets",
        "recurring_bills",
        "planned_cash_items",
    ]
    .into_iter()
    .collect();
    assert_eq!(top_keys, expected_keys);
    assert_eq!(doc["budgets"].as_array().unwrap().len(), 1);
    assert_eq!(doc["recurring_bills"].as_array().unwrap().len(), 1);
    assert_eq!(doc["recurring_bills"][0]["name"], "Internet");
    assert_eq!(doc["planned_cash_items"].as_array().unwrap().len(), 1);
    assert_eq!(doc["planned_cash_items"][0]["name"], "Salary");
    assert_eq!(doc["version"], 1);
    assert!(doc["exported_at"].as_str().unwrap().contains('T'));

    let settings_keys: BTreeSet<&str> = doc["settings"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let expected_settings: BTreeSet<&str> = ["display_name", "locale", "base_currency", "timezone"]
        .into_iter()
        .collect();
    assert_eq!(settings_keys, expected_settings);

    // Void entry and refund links are both present.
    let entries = doc["entries"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e["id"] == voided["id"] && e["status"] == "void")
    );
    let exported_refund = entries.iter().find(|e| e["id"] == refund["id"]).unwrap();
    assert_eq!(
        exported_refund["links"],
        json!([{ "to_entry_id": purchase["id"], "kind": "refund_of" }])
    );

    // Every entry balances per currency and carries posting UUIDs.
    for entry in entries {
        let mut sums: BTreeMap<&str, i128> = BTreeMap::new();
        for p in entry["postings"].as_array().unwrap() {
            assert!(p["id"].as_str().is_some());
            *sums.entry(p["currency"].as_str().unwrap()).or_default() +=
                i128::from(p["amount_minor"].as_i64().unwrap());
        }
        assert!(sums.values().all(|&s| s == 0), "{entry}");
    }

    let overrides = doc["fx_overrides"].as_array().unwrap();
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0]["rate"], "190");
}

#[sqlx::test]
async fn export_is_isolated_by_rls(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;

    let a_bank = a.account("A-Bank", "bank", "KRW", "2026-01-01").await;
    let _a_person = a.person("A-Friend").await;
    a.create(
        "/api/v1/categories",
        json!({ "kind": "expense", "name": "A-Cat" }),
    )
    .await;
    let mut a_entry = lunch(&a_bank, krw(1000));
    a_entry["description"] = json!("A-Desc");
    a.saved(a_entry).await;

    let b_bank = b
        .account("B-Secret-Bank", "bank", "KRW", "2026-01-01")
        .await;
    let _b_person = b.person("B-Secret-Friend").await;
    b.create(
        "/api/v1/categories",
        json!({ "kind": "expense", "name": "B-Secret-Cat" }),
    )
    .await;
    let mut b_entry = lunch(&b_bank, krw(2000));
    b_entry["description"] = json!("B-Secret-Desc");
    b.saved(b_entry).await;
    let (st, _) = b
        .call(
            "PUT",
            "/api/v1/rates/own",
            Some(json!({ "date": "2026-03-01", "from": "CNY", "to": "KRW", "rate": "777.77" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let (_, _, json_body) = get_raw(&state, "/api/v1/export/json", Some(&a.cookie)).await;
    let (_, _, csv_body) = get_raw(&state, "/api/v1/export/csv", Some(&a.cookie)).await;
    for secret in [
        "B-Secret-Bank",
        "B-Secret-Friend",
        "B-Secret-Cat",
        "B-Secret-Desc",
        "777.77",
    ] {
        assert!(!json_body.contains(secret), "json leaked {secret}");
        assert!(!csv_body.contains(secret), "csv leaked {secret}");
    }
    assert!(json_body.contains("A-Bank"));
    assert!(csv_body.contains("A-Desc"));
}

#[sqlx::test]
async fn csv_export_excludes_void_formats_minor_units_and_escapes_formulas(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let bank = a.account("Bank", "bank", "KRW", "2026-01-01").await;
    let cny_bank = a.account("CNY Bank", "bank", "CNY", "2026-01-01").await;
    let evil = a.person("+EvilFriend").await;

    let mut formula_expense = lunch(&bank, krw(9_500));
    formula_expense["description"] = json!("=CMD|' /C calc'!A0");
    a.saved(formula_expense).await;

    let mut lend = event(
        "lend",
        json!({ "from": bank, "counterparty_id": evil, "amount": krw(5_000) }),
    );
    lend["description"] = json!("Lent money");
    a.saved(lend).await;

    a.saved(event(
        "exchange",
        json!({
            "from": cny_bank,
            "to": bank,
            "from_amount": money(10_000, "CNY"),
            "to_amount": krw(190_000),
            "fee": money(250, "CNY"),
        }),
    ))
    .await;

    let mut voided = lunch(&bank, krw(1_000));
    voided["description"] = json!("VOIDED_SHOULD_NOT_APPEAR");
    let voided = a.saved(voided).await;
    assert_eq!(a.void(&voided["id"]).await.0, StatusCode::OK);

    let (status, headers, raw) = get_raw(&state, "/api/v1/export/csv", Some(&a.cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "text/csv; charset=utf-8");
    let cd = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        cd.starts_with("attachment; filename=\"cashflow-entries-") && cd.ends_with(".csv\""),
        "{cd}"
    );
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(raw.starts_with('\u{FEFF}'));
    assert!(!raw.contains("VOIDED_SHOULD_NOT_APPEAR"));
    assert!(raw.contains("'=CMD|' /C calc'!A0"), "{raw}");
    assert!(raw.contains("'+EvilFriend"), "{raw}");
    assert!(raw.contains(",-9500,-9500\r\n"), "{raw}");
    assert!(
        raw.contains(",-102.50,-10250\r\n") || raw.contains(",-100.00,-10000\r\n"),
        "{raw}"
    );
    assert!(raw.contains(",2.50,250\r\n"), "{raw}");
}

#[sqlx::test]
async fn export_requires_session(pool: PgPool) {
    let state = state(&pool).await;
    for uri in ["/api/v1/export/json", "/api/v1/export/csv"] {
        let (status, _, err) = send(&state, "GET", uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(err["error"]["code"], "unauthenticated");
    }
}
