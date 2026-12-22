// Each test crate compiles its own copy and uses only some helpers (rls.rs uses only `app_pool`).
#![allow(dead_code)]

use std::sync::Arc;

use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use cashflow_api::{AppState, Config, app, auth::rate_limit::RateLimiter, auth::token};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;

/// Pool logged in as `cashflow_app`, on the same per-test database as `owner`.
/// The ALTER lives here (not in a migration, which must hold no password) so CI needs no extra step.
pub async fn app_pool(owner: &PgPool) -> PgPool {
    // Roles are cluster-wide and parallel tests race ("tuple concurrently updated"); retry.
    let mut attempt = 0;
    while let Err(e) = sqlx::query("ALTER ROLE cashflow_app LOGIN PASSWORD 'cashflow_app'")
        .execute(owner)
        .await
    {
        attempt += 1;
        assert!(attempt < 200, "{e}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let options = owner
        .connect_options()
        .as_ref()
        .clone()
        .username("cashflow_app")
        .password("cashflow_app");
    PgPoolOptions::new().connect_with(options).await.unwrap()
}

/// App state on the test database, no OAuth providers, `trust_proxy` off.
pub async fn state(owner: &PgPool) -> AppState {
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
        argon2: cashflow_api::state::argon2_permits(),
    }
}

/// Sends a JSON request with the CSRF header and, if given, the session cookie.
pub async fn send(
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

/// Value of the `cashflow_session` Set-Cookie.
pub fn cookie_value(headers: &HeaderMap) -> String {
    let c = headers[header::SET_COOKIE].to_str().unwrap();
    c.strip_prefix("cashflow_session=")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

/// Inserts an invite and returns its code.
pub async fn invite(pool: &PgPool, tag: &str, max_uses: i32, expires: &str) -> String {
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

pub fn signup_body(code: &str, email: &str) -> Value {
    json!({
        "invite_code": code, "email": email, "password": "correct horse battery",
        "display_name": "Ann", "locale": "en", "base_currency": "USD", "timezone": "Asia/Seoul"
    })
}

pub async fn signup(state: &AppState, code: &str, email: &str) -> (StatusCode, HeaderMap, Value) {
    send(
        state,
        "POST",
        "/api/v1/auth/signup",
        Some(signup_body(code, email)),
        None,
    )
    .await
}

/// Signs up `email` through the API and returns the session cookie value.
pub async fn signed_up(state: &AppState, owner: &PgPool, email: &str) -> String {
    // An invite code of its own per email: 64 hex characters.
    let hex: String = email.bytes().map(|b| format!("{b:02x}")).collect();
    let code = invite(owner, &format!("{hex:0<64.64}"), 1, "1 day").await;
    let (status, headers, _) = signup(state, &code, email).await;
    assert_eq!(status, StatusCode::CREATED);
    cookie_value(&headers)
}

/// `POST /api/v1/entries` with the CSRF header, the session cookie and, if given, `Idempotency-Key`.
pub async fn post_entry(
    state: &AppState,
    cookie: &str,
    key: Option<&str>,
    body: &Value,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/v1/entries")
        .header("x-requested-with", "cashflow")
        .header(header::COOKIE, format!("cashflow_session={cookie}"))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(key) = key {
        req = req.header("idempotency-key", key);
    }
    let req = req.body(Body::from(body.to_string())).unwrap();
    let res = app(state.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
