use std::sync::Arc;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use cashflow_api::{AppState, Config, app, auth::rate_limit::RateLimiter};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

fn state() -> AppState {
    let pool = PgPoolOptions::new()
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

async fn send(req: Request<Body>) -> Response {
    app(state()).oneshot(req).await.unwrap()
}

async fn json(res: Response) -> Value {
    let body = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn unknown_route_returns_json_404() {
    let res = send(
        Request::get("/api/v1/does-not-exist")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(json(res).await["error"]["code"], "not_found");
}

#[tokio::test]
async fn openapi_lists_health() {
    let res = send(
        Request::get("/api/v1/openapi.json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(json(res).await["paths"]["/api/v1/health"]["get"].is_object());
}

#[tokio::test]
async fn openapi_error_responses_have_error_body() {
    let doc = json(
        send(
            Request::get("/api/v1/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await,
    )
    .await;
    let error_ref = "#/components/schemas/ErrorBody";
    for (path, method, status) in [
        ("/api/v1/auth/signup", "post", "422"),
        ("/api/v1/auth/login", "post", "401"),
        ("/api/v1/me", "patch", "422"),
        ("/api/v1/me", "get", "401"),
        ("/api/v1/auth/oauth/{provider}/start", "get", "404"),
    ] {
        let schema = &doc["paths"][path][method]["responses"][status]["content"]["application/json"]
            ["schema"]["$ref"];
        assert_eq!(schema, error_ref, "{method} {path} {status}");
    }
    let detail = &doc["components"]["schemas"]["ErrorDetail"];
    assert_eq!(detail["required"], serde_json::json!(["code", "message"]));
    assert!(detail["properties"]["fields"].is_object());
}

#[tokio::test]
async fn openapi_lists_common_errors_on_every_endpoint() {
    let doc = cashflow_api::openapi::openapi();
    let doc = serde_json::to_value(&doc).unwrap();
    let error_ref = "#/components/schemas/ErrorBody";
    for (path, ops) in doc["paths"].as_object().unwrap() {
        for (method, op) in ops.as_object().unwrap() {
            let mut want = vec!["500"];
            if op.get("requestBody").is_some() {
                want.extend(["400", "403", "413"]);
            }
            for status in want {
                let schema =
                    &op["responses"][status]["content"]["application/json"]["schema"]["$ref"];
                assert_eq!(schema, error_ref, "{method} {path} {status}");
            }
        }
    }
}

/// The generated client names operations by id, so a duplicate takes another endpoint's types.
#[test]
fn openapi_operation_ids_are_unique() {
    let doc = serde_json::to_value(cashflow_api::openapi::openapi()).unwrap();
    let mut seen = std::collections::HashSet::new();
    for (path, ops) in doc["paths"].as_object().unwrap() {
        for (method, op) in ops.as_object().unwrap() {
            let id = op["operationId"]
                .as_str()
                .unwrap_or_else(|| panic!("{method} {path}: no operationId"));
            assert!(seen.insert(id), "{method} {path}: {id} is taken");
        }
    }
}

fn preflight(origin: &str) -> Request<Body> {
    Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/v1/health")
        .header(header::ORIGIN, origin)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn cors_allows_only_frontend_origin() {
    let res = send(preflight("http://localhost:5173")).await;
    assert_eq!(
        res.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "http://localhost:5173"
    );
    assert_eq!(
        res.headers()[header::ACCESS_CONTROL_ALLOW_CREDENTIALS],
        "true"
    );

    let res = send(preflight("https://evil.example")).await;
    assert!(
        !res.headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
    );
}

#[tokio::test]
async fn wrong_method_returns_json_405() {
    let res = send(
        Request::post("/api/v1/health")
            .header("x-requested-with", "cashflow")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(json(res).await["error"]["code"], "method_not_allowed");
}
