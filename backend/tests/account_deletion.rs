mod common;

use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use cashflow_api::{AppState, app, auth::token, db};
use common::{User, count, event, krw, lunch, send, state, uuid};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

async fn delete_me(
    state: &AppState,
    body: Option<Value>,
    cookie: Option<&str>,
    csrf: bool,
) -> (StatusCode, HeaderMap, Value) {
    let mut req = Request::builder().method("DELETE").uri("/api/v1/me");
    if csrf {
        req = req.header("x-requested-with", "cashflow");
    }
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, format!("cashflow_session={c}"));
    }
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app(state.clone()).oneshot(req).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn count_for_user(pool: &PgPool, table: &'static str, user_id: Uuid) -> i64 {
    let col = if table == "users" { "id" } else { "user_id" };
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM {table} WHERE {col} = $1"
    )))
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn deletes_user_with_full_ledger_and_audit_log(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let b_id = uuid(&b.get("/api/v1/me").await["id"]);

    // User A builds a full ledger touching every user-owned table.
    let bank = a.bank().await;
    let card = a.account("card", "credit_card", "KRW", "2026-01-01").await;
    let archived = a.account("old", "cash", "KRW", "2026-01-01").await;
    let (st, _) = a
        .call(
            "PATCH",
            &format!("/api/v1/accounts/{}", archived.as_str().unwrap()),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let parent_cat = a
        .create(
            "/api/v1/categories",
            json!({ "kind": "expense", "name": "Pets" }),
        )
        .await;
    let (st, _, _) = send(
        &state,
        "POST",
        "/api/v1/categories",
        Some(json!({ "kind": "expense", "name": "Cat food", "parent_key": parent_cat })),
        Some(&a.cookie),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let a_person = a.person("Minh").await;

    // Purchase -> edit (creates audit_log 'edit') -> refund (creates entry_links).
    let purchase = a.saved(lunch(&bank, krw(50_000))).await;
    a.edited(&purchase["id"], lunch(&card, krw(50_000))).await;
    a.saved(event(
        "refund",
        json!({ "to": bank, "refund_of": purchase["id"], "amount": krw(10_000) }),
    ))
    .await;

    // Second expense -> void (creates audit_log 'void').
    let doomed = a.saved(lunch(&bank, krw(5_000))).await;
    let (st, _) = a.void(&doomed["id"]).await;
    assert_eq!(st, StatusCode::OK);

    // User's own exchange rate override.
    let (st, _) = a
        .call(
            "PUT",
            "/api/v1/rates/own",
            Some(json!({ "date": "2026-03-01", "from": "CNY", "to": "KRW", "rate": "190" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    // Planning tables for A: budget, recurring bills (with and without account_id), occurrences, notification.
    sqlx::query(
        "INSERT INTO budgets (user_id, category_key, currency, effective_month, amount_minor)
         VALUES ($1, 'food', 'KRW', '2026-03-01', 300000)",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO planned_cash_items
             (user_id, name, direction, amount_minor, currency, frequency, due_day, next_on)
         VALUES ($1, 'Salary', 'inflow', 3000000, 'KRW', 'monthly', 25, '2026-04-25')",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    let a_bill_id: Uuid = sqlx::query_scalar(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'Rent', 'rent', $2, 500000, 'KRW', 'monthly', 1, '2026-04-01')
         RETURNING id",
    )
    .bind(a_id)
    .bind(uuid(&bank))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'Phone', 'telecom', NULL, 40000, 'KRW', 'monthly', 15, '2026-04-15')",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO bill_occurrences (user_id, bill_id, due_on, status, entry_id)
         VALUES ($1, $2, '2026-03-01', 'paid', $3),
                ($1, $2, '2026-02-01', 'skipped', NULL)",
    )
    .bind(a_id)
    .bind(a_bill_id)
    .bind(uuid(&purchase["id"]))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notifications (user_id, kind, dedupe_key, payload)
         VALUES ($1, 'daily_reminder', 'daily_reminder:2026-03-01', '{\"date\":\"2026-03-01\"}'::jsonb)",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO ai_usage (user_id, usage_date, count) VALUES ($1, '2026-03-01', 3)")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();

    // Second session, OAuth identity, and an invite created by A.
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, expires_at, last_seen_at)
         VALUES ($1, '\\xaa', now() + interval '1 day', now())",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO email_tokens (user_id, kind, token_hash, expires_at)
         VALUES ($1, 'verify_email', '\\xcc', now() + interval '1 day')",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO oauth_identities (user_id, provider, provider_user_id)
         VALUES ($1, 'google', 'google-a')",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    let invite_id: Uuid = sqlx::query_scalar(
        "INSERT INTO invites (code_hash, created_by, max_uses, expires_at)
         VALUES ('\\xbb', $1, 1, now() + interval '1 day') RETURNING id",
    )
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // User B also has data across all ledger and planning tables that must remain untouched.
    let b_bank = b.bank().await;
    let b_person = b.person("Long").await;
    let b_entry = b.saved(lunch(&b_bank, krw(12_000))).await;

    // Linked-split rows between A and B (plus an extra invite from A).
    let code_used = [0x11u8; 32];
    let code_pending = [0x22u8; 32];
    sqlx::query(
        "INSERT INTO counterparty_link_invites (code_hash, sender_user_id, sender_counterparty_id, expires_at)
         VALUES ($1, $2, $3, now() + interval '7 days'), ($4, $2, $3, now() + interval '7 days')",
    )
    .bind(&code_used[..])
    .bind(a_id)
    .bind(uuid(&a_person))
    .bind(&code_pending[..])
    .execute(&pool)
    .await
    .unwrap();
    let mut b_tx = db::user_tx(&state.pool, b_id).await.unwrap();
    let _: Uuid = sqlx::query_scalar("SELECT accept_counterparty_link_invite($1, $2)")
        .bind(&code_used[..])
        .bind(uuid(&b_person))
        .fetch_one(&mut *b_tx)
        .await
        .unwrap();
    b_tx.commit().await.unwrap();
    sqlx::query(
        "INSERT INTO split_proposals
             (sender_user_id, sender_entry_id, sender_counterparty_id,
              recipient_user_id, recipient_counterparty_id, recipient_entry_id,
              proposed_kind, occurred_on, description, amount_minor, currency, status)
         VALUES ($1, $2, $3, $4, $5, $6, 'expense_paid_by_friend', '2026-03-01', 'Dinner', 12000, 'KRW', 'accepted')",
    )
    .bind(a_id)
    .bind(uuid(&purchase["id"]))
    .bind(uuid(&a_person))
    .bind(b_id)
    .bind(uuid(&b_person))
    .bind(uuid(&b_entry["id"]))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO budgets (user_id, category_key, currency, effective_month, amount_minor)
         VALUES ($1, 'food', 'KRW', '2026-03-01', 200000)",
    )
    .bind(b_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO planned_cash_items
             (user_id, name, direction, amount_minor, currency, frequency, due_day, next_on)
         VALUES ($1, 'Bonus', 'inflow', 500000, 'KRW', 'once', 10, '2026-04-10')",
    )
    .bind(b_id)
    .execute(&pool)
    .await
    .unwrap();
    let b_bill_id: Uuid = sqlx::query_scalar(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'Gym', 'living', $2, 30000, 'KRW', 'monthly', 5, '2026-04-05')
         RETURNING id",
    )
    .bind(b_id)
    .bind(uuid(&b_bank))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO bill_occurrences (user_id, bill_id, due_on, status, entry_id)
         VALUES ($1, $2, '2026-03-05', 'paid', $3)",
    )
    .bind(b_id)
    .bind(b_bill_id)
    .bind(uuid(&b_entry["id"]))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notifications (user_id, kind, dedupe_key, payload)
         VALUES ($1, 'daily_reminder', 'daily_reminder:2026-03-01', '{\"date\":\"2026-03-01\"}'::jsonb)",
    )
    .bind(b_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO ai_usage (user_id, usage_date, count) VALUES ($1, '2026-03-01', 2)")
        .bind(b_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO email_tokens (user_id, kind, token_hash, expires_at)
         VALUES ($1, 'verify_email', '\\xdd', now() + interval '1 day')",
    )
    .bind(b_id)
    .execute(&pool)
    .await
    .unwrap();

    // Delete A.
    let (status, headers, _) = delete_me(
        &state,
        Some(json!({ "password": "correct horse battery" })),
        Some(&a.cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.starts_with("cashflow_session=;"), "{set_cookie}");
    assert!(set_cookie.contains("Max-Age=0"), "{set_cookie}");

    for table in [
        "users",
        "sessions",
        "email_tokens",
        "oauth_identities",
        "accounts",
        "counterparties",
        "user_categories",
        "entries",
        "postings",
        "entry_links",
        "audit_log",
        "fx_overrides",
        "budgets",
        "planned_cash_items",
        "recurring_bills",
        "bill_occurrences",
        "notifications",
        "ai_usage",
    ] {
        assert_eq!(count_for_user(&pool, table, a_id).await, 0, "{table}");
    }
    let a_invites: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM counterparty_link_invites WHERE sender_user_id = $1",
    )
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let a_links: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM counterparty_links WHERE user_a_id = $1 OR user_b_id = $1",
    )
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let a_proposals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM split_proposals WHERE sender_user_id = $1 OR recipient_user_id = $1",
    )
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((a_invites, a_links, a_proposals), (0, 0, 0));

    // Invite survives with created_by set to NULL.
    let created_by: Option<Uuid> =
        sqlx::query_scalar("SELECT created_by FROM invites WHERE id = $1")
            .bind(invite_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(created_by, None);

    // A's old session no longer works.
    let (status, _, err) = send(&state, "GET", "/api/v1/me", None, Some(&a.cookie)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(err["error"]["code"], "unauthenticated");

    // B is completely untouched.
    assert_eq!(count_for_user(&pool, "users", b_id).await, 1);
    assert_eq!(count_for_user(&pool, "email_tokens", b_id).await, 1);
    assert_eq!(count_for_user(&pool, "budgets", b_id).await, 1);
    assert_eq!(count_for_user(&pool, "planned_cash_items", b_id).await, 1);
    assert_eq!(count_for_user(&pool, "recurring_bills", b_id).await, 1);
    assert_eq!(count_for_user(&pool, "bill_occurrences", b_id).await, 1);
    assert_eq!(count_for_user(&pool, "notifications", b_id).await, 1);
    assert_eq!(count_for_user(&pool, "ai_usage", b_id).await, 1);
    assert_eq!(b.get("/api/v1/me").await["email"], "b@x.com");
    assert_eq!(b.balance(&b_bank).await, -12_000);
}

#[sqlx::test]
async fn wrong_password_and_missing_password(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    for body in [json!({}), json!({ "password": "" })] {
        let (status, _, err) = delete_me(&state, Some(body), Some(&a.cookie), true).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["error"]["code"], "validation");
        assert_eq!(err["error"]["fields"]["password"], "required");
    }

    let (status, _, err) = delete_me(
        &state,
        Some(json!({ "password": "wrong" })),
        Some(&a.cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(err["error"]["code"], "wrong_password");

    assert_eq!(count(&pool, "users").await, 1);
    assert_eq!(a.get("/api/v1/me").await["email"], "a@x.com");
}

#[sqlx::test]
async fn delete_is_rate_limited(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    for _ in 0..5 {
        let (status, _, err) = delete_me(
            &state,
            Some(json!({ "password": "wrong" })),
            Some(&a.cookie),
            true,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(err["error"]["code"], "wrong_password");
    }
    let (status, headers, err) = delete_me(
        &state,
        Some(json!({ "password": "wrong" })),
        Some(&a.cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(err["error"]["code"], "rate_limited");
    assert!(headers.contains_key(header::RETRY_AFTER));
}

#[sqlx::test]
async fn oauth_only_user_requires_delete_confirm(pool: PgPool) {
    let state = state(&pool).await;
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (display_name, locale, base_currency, timezone)
         VALUES ('OAuth User', 'en', 'USD', 'UTC') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (tok, hash) = token::generate();
    let mut tx = db::app_tx(&state.pool).await.unwrap();
    db::sessions::insert(&mut tx, user_id, &hash, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for body in [json!({}), json!({ "confirm": "   " })] {
        let (status, _, err) = delete_me(&state, Some(body), Some(&tok), true).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["error"]["fields"]["confirm"], "required");
    }

    let (status, _, err) = delete_me(
        &state,
        Some(json!({ "confirm": "delete" })),
        Some(&tok),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["confirm"], "invalid");

    let (status, headers, _) = delete_me(
        &state,
        Some(json!({ "confirm": "DELETE" })),
        Some(&tok),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    assert_eq!(count_for_user(&pool, "users", user_id).await, 0);
}

#[sqlx::test]
async fn guards_csrf_auth_and_unknown_fields(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    let (status, _, err) = delete_me(
        &state,
        Some(json!({ "password": "x", "extra": 1 })),
        Some(&a.cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_body");

    let (status, _, err) = delete_me(&state, Some(json!({})), None, true).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(err["error"]["code"], "unauthenticated");

    let (status, _, err) = delete_me(&state, Some(json!({})), Some(&a.cookie), false).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(err["error"]["code"], "csrf_header_missing");
}

#[sqlx::test]
async fn delete_user_account_refuses_other_user_id(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let b_id = uuid(&b.get("/api/v1/me").await["id"]);

    let mut tx = db::user_tx(&state.pool, a_id).await.unwrap();
    let err = sqlx::query("SELECT delete_user_account($1)")
        .bind(b_id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let code = err
        .as_database_error()
        .and_then(|d| d.code().map(|c| c.to_string()))
        .unwrap_or_default();
    assert_eq!(code, "42501");
    assert_eq!(count_for_user(&pool, "users", b_id).await, 1);
}

#[sqlx::test]
async fn rls_isolates_planning_tables_and_enforces_bill_account_fk(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let b_id = uuid(&b.get("/api/v1/me").await["id"]);
    let a_bank = uuid(&a.bank().await);
    let b_bank = uuid(&b.bank().await);

    sqlx::query(
        "INSERT INTO budgets (user_id, category_key, currency, effective_month, amount_minor)
         VALUES ($1, 'food', 'KRW', '2026-03-01', 300000)",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO planned_cash_items
             (user_id, name, direction, amount_minor, currency, frequency, due_day, next_on)
         VALUES ($1, 'Salary', 'inflow', 3000000, 'KRW', 'monthly', 25, '2026-04-25')",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    let a_bill_id: Uuid = sqlx::query_scalar(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'Rent', 'rent', $2, 500000, 'KRW', 'monthly', 1, '2026-04-01')
         RETURNING id",
    )
    .bind(a_id)
    .bind(a_bank)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO bill_occurrences (user_id, bill_id, due_on, status, entry_id)
         VALUES ($1, $2, '2026-03-01', 'skipped', NULL)",
    )
    .bind(a_id)
    .bind(a_bill_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notifications (user_id, kind, dedupe_key, payload)
         VALUES ($1, 'daily_reminder', 'daily_reminder:2026-03-01', '{}'::jsonb)",
    )
    .bind(a_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO ai_usage (user_id, usage_date, count) VALUES ($1, '2026-03-01', 1)")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();

    // User B sees 0 of user A's rows through cashflow_app + RLS.
    let mut tx = db::user_tx(&state.pool, b_id).await.unwrap();
    for table in [
        "budgets",
        "planned_cash_items",
        "recurring_bills",
        "bill_occurrences",
        "notifications",
        "ai_usage",
    ] {
        let visible: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(visible, 0, "{table} leaked across RLS");
    }

    // User B cannot insert rows claiming user A's user_id (RLS WITH CHECK).
    for query in [
        "INSERT INTO budgets (user_id, category_key, currency, effective_month, amount_minor)
         VALUES ($1, 'rent', 'KRW', '2026-03-01', 100)",
        "INSERT INTO recurring_bills (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'X', 'rent', NULL, 100, 'KRW', 'monthly', 1, '2026-04-01')",
        "INSERT INTO notifications (user_id, kind, dedupe_key, payload)
         VALUES ($1, 'daily_reminder', 'daily_reminder:2026-03-02', '{}'::jsonb)",
        "INSERT INTO ai_usage (user_id, usage_date, count)
         VALUES ($1, '2026-03-02', 1)",
    ] {
        let mut wtx = db::user_tx(&state.pool, b_id).await.unwrap();
        let err = sqlx::query(query)
            .bind(a_id)
            .execute(&mut *wtx)
            .await
            .unwrap_err();
        let code = err
            .as_database_error()
            .and_then(|d| d.code().map(|c| c.to_string()))
            .unwrap_or_default();
        assert_eq!(code, "42501", "{query}");
    }
    let mut wtx = db::user_tx(&state.pool, b_id).await.unwrap();
    let err = sqlx::query(
        "INSERT INTO bill_occurrences (user_id, bill_id, due_on, status, entry_id)
         VALUES ($1, $2, '2026-04-01', 'skipped', NULL)",
    )
    .bind(a_id)
    .bind(a_bill_id)
    .execute(&mut *wtx)
    .await
    .unwrap_err();
    let code = err
        .as_database_error()
        .and_then(|d| d.code().map(|c| c.to_string()))
        .unwrap_or_default();
    assert_eq!(code, "42501");

    // Wrong currency account FK fails.
    let err = sqlx::query(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'Mismatch', 'rent', $2, 10000, 'VND', 'monthly', 1, '2026-04-01')",
    )
    .bind(b_id)
    .bind(b_bank)
    .execute(&pool)
    .await
    .unwrap_err();
    assert!(err.as_database_error().unwrap().is_foreign_key_violation());

    // Another user's account FK fails.
    let err = sqlx::query(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'CrossUser', 'rent', $2, 10000, 'KRW', 'monthly', 1, '2026-04-01')",
    )
    .bind(b_id)
    .bind(a_bank)
    .execute(&pool)
    .await
    .unwrap_err();
    assert!(err.as_database_error().unwrap().is_foreign_key_violation());

    // NULL account_id succeeds.
    sqlx::query(
        "INSERT INTO recurring_bills
             (user_id, name, category_key, account_id, amount_minor, currency, frequency, due_day, next_due_on)
         VALUES ($1, 'NoAcct', 'telecom', NULL, 10000, 'KRW', 'monthly', 1, '2026-04-01')",
    )
    .bind(b_id)
    .execute(&pool)
    .await
    .unwrap();
}
