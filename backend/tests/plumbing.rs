use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
    routing::post,
};
use cashflow_api::{
    ApiError, AppState, Config, app, auth::rate_limit::RateLimiter, routes::ApiJson,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

async fn json(res: Response) -> Value {
    let body = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&body).unwrap()
}

fn state() -> AppState {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://cashflow:wrong@127.0.0.1:1/none")
        .unwrap();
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

async fn echo(ApiJson(v): ApiJson<Value>) -> axum::Json<Value> {
    axum::Json(v)
}

#[tokio::test]
async fn malformed_json_is_json_400() {
    let router = || Router::new().route("/", post(echo));
    let bad_body = Request::post("/")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{"))
        .unwrap();
    let no_type = Request::post("/").body(Body::from("{}")).unwrap();
    for req in [bad_body, no_type] {
        let res = router().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(json(res).await["error"]["code"], "invalid_body");
    }
}

#[tokio::test]
async fn oversized_json_is_json_413() {
    let router = Router::new().route("/", post(echo));
    // axum's default body limit is 2 MB.
    let big = format!("\"{}\"", "a".repeat(3 * 1024 * 1024));
    let req = Request::post("/")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(big))
        .unwrap();
    let res = router.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(json(res).await["error"]["code"], "payload_too_large");
}

#[tokio::test]
async fn csrf_header_must_be_cashflow_on_every_mutating_method() {
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        let req = Request::builder()
            .method(method)
            .uri("/api/v1/me")
            .body(Body::empty())
            .unwrap();
        let res = app(state()).oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "{method}");
        assert_eq!(json(res).await["error"]["code"], "csrf_header_missing");
    }
    let res = app(state())
        .oneshot(
            Request::post("/api/v1/health")
                .header("x-requested-with", "other")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    // Outside /api/v1 there is no CSRF check: the request gets its normal 404.
    for uri in ["/health", "/nope"] {
        let res = app(state())
            .oneshot(Request::post(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn post_without_csrf_header_is_403() {
    let res = app(state())
        .oneshot(Request::post("/api/v1/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(json(res).await["error"]["code"], "csrf_header_missing");

    let res = app(state())
        .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_ne!(res.status(), StatusCode::FORBIDDEN);

    // With the header the request reaches routing (405: health is GET-only).
    let res = app(state())
        .oneshot(
            Request::post("/api/v1/health")
                .header("x-requested-with", "cashflow")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn error_fields_serialize_only_when_present() {
    let res = ApiError::validation([("email", "invalid")].into());
    let res = axum::response::IntoResponse::into_response(res);
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json(res).await["error"]["fields"]["email"], "invalid");

    let res = axum::response::IntoResponse::into_response(ApiError::not_found());
    assert!(json(res).await["error"].get("fields").is_none());

    let res = axum::response::IntoResponse::into_response(ApiError::rate_limited(
        Duration::from_millis(1500),
    ));
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res.headers()["retry-after"], "2");
    assert_eq!(
        json(res).await,
        json!({"error": {"code": "rate_limited", "message": "Too many requests"}})
    );
}
