mod common;

use std::sync::Arc;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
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

/// `csrf` = send the `X-Requested-With` header.
async fn send(
    state: &AppState,
    method: &str,
    body: Option<Value>,
    cookie: Option<&str>,
    csrf: bool,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri("/api/v1/me");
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
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Signs up Ann through the API and returns her session cookie value.
async fn signed_up(pool: &PgPool, state: &AppState) -> String {
    let code = "ab".repeat(32);
    sqlx::query(
        "INSERT INTO invites (code_hash, max_uses, expires_at) VALUES ($1, 1, now() + interval '1 day')",
    )
    .bind(token::hash(&code).unwrap().to_vec())
    .execute(pool)
    .await
    .unwrap();
    let body = json!({
        "invite_code": code, "email": "ann@x.com", "password": "correct horse battery",
        "display_name": "Ann", "locale": "en", "base_currency": "USD", "timezone": "Asia/Seoul"
    });
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/signup")
        .header("x-requested-with", "cashflow")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app(state.clone()).oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let c = res.headers()[header::SET_COOKIE].to_str().unwrap();
    c.strip_prefix("cashflow_session=")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

#[sqlx::test]
async fn me_returns_profile(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&pool, &state).await;
    let (status, me) = send(&state, "GET", None, Some(&cookie), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], "ann@x.com");
    assert_eq!(me["display_name"], "Ann");
    assert_eq!(me["locale"], "en");
    assert_eq!(me["base_currency"], "USD");
    assert_eq!(me["timezone"], "Asia/Seoul");
    assert_eq!(me["has_password"], true);
    assert_eq!(me["identities"], json!([]));
}

#[sqlx::test]
async fn patch_me_updates_only_given_fields(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&pool, &state).await;

    let (status, me) = send(
        &state,
        "PATCH",
        Some(json!({"locale": "ko"})),
        Some(&cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["locale"], "ko");
    assert_eq!(me["display_name"], "Ann");
    assert_eq!(me["base_currency"], "USD");
    assert_eq!(me["timezone"], "Asia/Seoul");

    // null and a missing field both leave the value alone; names are trimmed.
    let body = json!({"display_name": "  Bo  ", "timezone": null});
    let (status, me) = send(&state, "PATCH", Some(body), Some(&cookie), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["display_name"], "Bo");
    assert_eq!(me["timezone"], "Asia/Seoul");

    let (status, me) = send(&state, "PATCH", Some(json!({})), Some(&cookie), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["display_name"], "Bo");
    assert_eq!(me["locale"], "ko");

    let (status, err) = send(
        &state,
        "PATCH",
        Some(json!({"base_currency": "EUR"})),
        Some(&cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["base_currency"], "invalid");

    let body = json!({"display_name": " ", "locale": "xx", "timezone": "Mars/Base"});
    let (status, err) = send(&state, "PATCH", Some(body), Some(&cookie), true).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["display_name"], "required");
    assert_eq!(err["error"]["fields"]["locale"], "invalid");
    assert_eq!(err["error"]["fields"]["timezone"], "invalid");

    let (_, me) = send(&state, "GET", None, Some(&cookie), true).await;
    assert_eq!(
        me["base_currency"], "USD",
        "a rejected PATCH changes nothing"
    );
    assert_eq!(me["display_name"], "Bo");
}

#[sqlx::test]
async fn me_requires_session(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&pool, &state).await;
    let (status, _) = send(&state, "GET", None, None, true).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(&state, "PATCH", Some(json!({})), None, true).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, err) = send(&state, "PATCH", Some(json!({})), Some(&cookie), false).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(err["error"]["code"], "csrf_header_missing");
}
