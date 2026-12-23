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

    let _person = a.person("Minh").await;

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

    // User B also has data that must remain untouched.
    let b_bank = b.bank().await;
    b.saved(lunch(&b_bank, krw(12_000))).await;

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
        "oauth_identities",
        "accounts",
        "counterparties",
        "user_categories",
        "entries",
        "postings",
        "entry_links",
        "audit_log",
        "fx_overrides",
    ] {
        assert_eq!(count_for_user(&pool, table, a_id).await, 0, "{table}");
    }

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
