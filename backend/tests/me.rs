mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use cashflow_api::{AppState, app};
use common::{cookie_value, invite, signup, state};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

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
    let code = invite(pool, "ab", 1, "1 day").await;
    let (status, headers, _) = signup(state, &code, "ann@x.com").await;
    assert_eq!(status, StatusCode::CREATED);
    cookie_value(&headers)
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
    assert_eq!(me["daily_reminder_enabled"], false);
    assert_eq!(me["daily_reminder_hour"], 20);
    assert_eq!(me["has_password"], true);
    assert_eq!(me["identities"], json!([]));
}

#[sqlx::test]
async fn patch_me_updates_and_validates_daily_reminder(pool: PgPool) {
    let state = state(&pool).await;
    let cookie = signed_up(&pool, &state).await;

    let (status, me) = send(
        &state,
        "PATCH",
        Some(json!({ "daily_reminder_enabled": true, "daily_reminder_hour": 0 })),
        Some(&cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["daily_reminder_enabled"], true);
    assert_eq!(me["daily_reminder_hour"], 0);

    let (status, me) = send(
        &state,
        "PATCH",
        Some(json!({ "daily_reminder_hour": 23 })),
        Some(&cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["daily_reminder_enabled"], true);
    assert_eq!(me["daily_reminder_hour"], 23);

    // Omitted and null values leave reminder settings unchanged.
    let (status, me) = send(
        &state,
        "PATCH",
        Some(json!({ "daily_reminder_enabled": null, "daily_reminder_hour": null })),
        Some(&cookie),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["daily_reminder_enabled"], true);
    assert_eq!(me["daily_reminder_hour"], 23);

    for bad_hour in [-1, 24] {
        let (status, err) = send(
            &state,
            "PATCH",
            Some(json!({ "daily_reminder_hour": bad_hour })),
            Some(&cookie),
            true,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["error"]["fields"]["daily_reminder_hour"], "invalid");
    }

    let (_, me) = send(&state, "GET", None, Some(&cookie), true).await;
    assert_eq!(me["daily_reminder_enabled"], true);
    assert_eq!(me["daily_reminder_hour"], 23);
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

    let body = json!({"base_currency": "KRW", "timezone": "Asia/Ho_Chi_Minh"});
    let (status, me) = send(&state, "PATCH", Some(body), Some(&cookie), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["base_currency"], "KRW");
    assert_eq!(me["timezone"], "Asia/Ho_Chi_Minh");

    let body = json!({"display_name": "a".repeat(51)});
    let (status, err) = send(&state, "PATCH", Some(body), Some(&cookie), true).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["display_name"], "too_long");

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
        me["base_currency"], "KRW",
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
