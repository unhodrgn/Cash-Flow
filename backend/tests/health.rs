use std::{sync::Arc, time::Duration};

use axum::{body::Body, http::Request, http::StatusCode};
use cashflow_api::{AppState, Config, app, auth::rate_limit::RateLimiter};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;

fn state(pool: PgPool) -> AppState {
    let config = Config {
        database_url: String::new(),
        app_database_url: String::new(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        frontend_origin: "http://localhost:5173".into(),
        trust_proxy: false,
        signup_mode: cashflow_api::config::SignupMode::InviteOnly,
        google: None,
        kakao: None,
        ai: None,
        email: None,
    };
    AppState {
        pool,
        config: Arc::new(config),
        rate_limiter: Arc::new(RateLimiter::default()),
        http: reqwest::Client::new(),
        argon2: cashflow_api::state::argon2_permits(),
    }
}

async fn get_health(state: AppState) -> (StatusCode, Value) {
    let res = app(state)
        .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap())
}

#[sqlx::test]
async fn health_ok_with_database(pool: PgPool) {
    let (status, body) = get_health(state(pool)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"status": "ok", "database": "ok"}));
}

#[tokio::test]
async fn health_reports_unavailable_database() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(1))
        .connect_lazy("postgres://cashflow:wrong@127.0.0.1:1/none")
        .unwrap();
    let (status, body) = get_health(state(pool)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        json!({"status": "degraded", "database": "unavailable"})
    );
}
