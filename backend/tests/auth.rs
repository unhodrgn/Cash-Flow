mod common;

use std::sync::Arc;

use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use cashflow_api::{AppState, Config, app, auth::rate_limit::RateLimiter, auth::token};
use common::app_pool;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn state(owner: &PgPool) -> AppState {
    AppState {
        pool: app_pool(owner).await,
        config: Arc::new(Config {
            database_url: String::new(),
            app_database_url: String::new(),
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            frontend_origin: "http://localhost:5173".into(),
            trust_proxy: false,
            google: None,
            kakao: None,
        }),
        rate_limiter: Arc::new(RateLimiter::default()),
        http: reqwest::Client::new(),
    }
}

async fn send(
    state: &AppState,
    method: &str,
    uri: &str,
    body: Option<Value>,
    cookie: Option<&str>,
) -> (StatusCode, HeaderMap, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-requested-with", "cashflow");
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
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json)
}

fn cookie_value(headers: &HeaderMap) -> String {
    let c = headers[header::SET_COOKIE].to_str().unwrap();
    c.strip_prefix("cashflow_session=")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

/// Inserts an invite and returns its code.
async fn invite(pool: &PgPool, tag: &str, max_uses: i32, expires: &str) -> String {
    let code = tag.repeat(64 / tag.len());
    sqlx::query(
        "INSERT INTO invites (code_hash, max_uses, expires_at) VALUES ($1, $2, now() + $3::interval)",
    )
    .bind(token::hash(&code).unwrap().to_vec())
    .bind(max_uses)
    .bind(expires)
    .execute(pool)
    .await
    .unwrap();
    code
}

fn signup_body(code: &str, email: &str) -> Value {
    json!({
        "invite_code": code, "email": email, "password": "correct horse battery",
        "display_name": "Ann", "locale": "en", "base_currency": "USD", "timezone": "Asia/Seoul"
    })
}

async fn signup(state: &AppState, code: &str, email: &str) -> (StatusCode, HeaderMap, Value) {
    send(
        state,
        "POST",
        "/api/v1/auth/signup",
        Some(signup_body(code, email)),
        None,
    )
    .await
}

fn login_body(email: &str, password: &str) -> Option<Value> {
    Some(json!({ "email": email, "password": password }))
}

#[sqlx::test]
async fn signup_creates_user_and_session(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ab", 1, "1 day").await;
    let (status, headers, body) = signup(&state, &code, "ann@x.com").await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["email"], "ann@x.com");
    assert_eq!(body["has_password"], true);
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.starts_with("cashflow_session="), "{set_cookie}");
    for attr in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=34560000",
    ] {
        assert!(set_cookie.contains(attr), "{set_cookie}");
    }

    let value = cookie_value(&headers);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, token::hash(&value).unwrap().to_vec());
    let leaked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sessions s WHERE to_jsonb(s)::text LIKE $1")
            .bind(format!("%{value}%"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(leaked, 0);
    let used: i32 = sqlx::query_scalar("SELECT used_count FROM invites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(used, 1);
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(hash.starts_with("$argon2id$"));
}

#[sqlx::test]
async fn last_invite_use_is_given_once(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "cd", 1, "1 day").await;
    let (a, b) = tokio::join!(
        signup(&state, &code, "a@x.com"),
        signup(&state, &code, "b@x.com")
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::BAD_REQUEST]);
    let loser = if a.0 == StatusCode::CREATED {
        &b.2
    } else {
        &a.2
    };
    assert_eq!(loser["error"]["code"], "invite_invalid");
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(users, 1);
}

#[sqlx::test]
async fn signup_rejects_bad_input(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ef", 5, "1 day").await;

    let mut body = signup_body(&code, "ann@x.com");
    body["password"] = json!("123456789");
    let (status, _, res) = send(&state, "POST", "/api/v1/auth/signup", Some(body), None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res["error"]["fields"]["password"], "too_short");

    let mut body = signup_body(&code, "ann@x.com");
    body["timezone"] = json!("Mars/Base");
    let (status, _, res) = send(&state, "POST", "/api/v1/auth/signup", Some(body), None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res["error"]["fields"]["timezone"], "invalid");

    let expired = invite(&pool, "01", 1, "-1 day").await;
    let (status, _, res) = signup(&state, &expired, "ann@x.com").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(res["error"]["code"], "invite_invalid");

    assert_eq!(
        signup(&state, &code, "A@x.com").await.0,
        StatusCode::CREATED
    );
    let (status, _, res) = signup(&state, &code, "a@x.com").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(res["error"]["code"], "email_in_use");
    // The failed sign-up rolled back, so it did not use up the invite.
    let used: i32 = sqlx::query_scalar("SELECT used_count FROM invites WHERE max_uses = 5")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(used, 1);
}

#[sqlx::test]
async fn login_and_logout(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "23", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;

    let (status, headers, _) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ANN@x.com", "correct horse battery"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = cookie_value(&headers);

    let (status, _, me) = send(&state, "GET", "/api/v1/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], "ann@x.com");

    let (status, headers, _) =
        send(&state, "POST", "/api/v1/auth/logout", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );

    let (status, _, _) = send(&state, "GET", "/api/v1/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn login_errors_do_not_reveal_accounts(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "45", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;
    let unknown = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("nobody@x.com", "whatever long enough"),
        None,
    )
    .await;
    let wrong = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "whatever long enough"),
        None,
    )
    .await;
    assert_eq!(unknown.0, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.2, wrong.2);
    assert_eq!(wrong.2["error"]["code"], "invalid_credentials");
}

#[sqlx::test]
async fn login_is_rate_limited_per_email(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "67", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;
    for _ in 0..5 {
        let (status, _, _) = send(
            &state,
            "POST",
            "/api/v1/auth/login",
            login_body("ann@x.com", "wrong password!"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, headers, res) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "correct horse battery"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.contains_key(header::RETRY_AFTER));
    assert_eq!(res["error"]["code"], "rate_limited");
}

#[sqlx::test]
async fn expired_or_revoked_session_is_401(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "89", 1, "1 day").await;
    let (_, headers, _) = signup(&state, &code, "ann@x.com").await;
    let device1 = cookie_value(&headers);
    let (_, headers, _) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "correct horse battery"),
        None,
    )
    .await;
    let device2 = cookie_value(&headers);

    sqlx::query(
        "UPDATE sessions SET expires_at = now() - interval '1 second' WHERE token_hash = $1",
    )
    .bind(token::hash(&device2).unwrap().to_vec())
    .execute(&pool)
    .await
    .unwrap();
    let (status, _, res) = send(&state, "GET", "/api/v1/me", None, Some(&device2)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(res["error"]["code"], "unauthenticated");

    // A second live device, revoked by logout-all on the first.
    let (_, headers, _) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "correct horse battery"),
        None,
    )
    .await;
    let device3 = cookie_value(&headers);
    let (status, _, _) = send(
        &state,
        "POST",
        "/api/v1/auth/logout-all",
        None,
        Some(&device1),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&state, "GET", "/api/v1/me", None, Some(&device3)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn session_slides_when_used(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ab", 1, "1 day").await;
    let (_, headers, _) = signup(&state, &code, "ann@x.com").await;
    let cookie = cookie_value(&headers);
    sqlx::query(
        "UPDATE sessions SET last_seen_at = now() - interval '2 hours', expires_at = now() + interval '1 day'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _, _) = send(&state, "GET", "/api/v1/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    let slid: bool = sqlx::query_scalar(
        "SELECT expires_at > now() + interval '29 days' AND last_seen_at > now() - interval '1 minute' FROM sessions",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(slid);
}

#[sqlx::test]
async fn successful_login_clears_failure_count(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "cd", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;
    let attempt = |pw: &'static str| {
        send(
            &state,
            "POST",
            "/api/v1/auth/login",
            login_body("ann@x.com", pw),
            None,
        )
    };
    for _ in 0..4 {
        assert_eq!(attempt("wrong password!").await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(attempt("correct horse battery").await.0, StatusCode::OK);
    for _ in 0..5 {
        assert_eq!(attempt("wrong password!").await.0, StatusCode::UNAUTHORIZED);
    }
}
