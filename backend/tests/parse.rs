mod common;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    body::Body,
    extract::State as AxumState,
    http::{Request, StatusCode, header},
    routing::post,
};
use cashflow_api::{AppState, Config, app, config::AiConfig};
use common::{User, krw, send, state, uuid};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower::ServiceExt;

#[derive(Clone, Default)]
struct MockAi {
    hits: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<Value>>>,
    responses: Arc<Mutex<Vec<(StatusCode, Value)>>>,
}

async fn mock_chat(
    AxumState(mock): AxumState<MockAi>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    mock.hits.fetch_add(1, Ordering::SeqCst);
    mock.requests.lock().unwrap().push(body);
    let mut queue = mock.responses.lock().unwrap();
    if queue.is_empty() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "empty mock queue" })),
        );
    }
    let (status, payload) = queue.remove(0);
    (status, Json(payload))
}

async fn start_mock_ai(mock: MockAi) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = Router::new()
        .route("/v1/chat/completions", post(mock_chat))
        .with_state(mock);
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{addr}/v1/chat/completions")
}

fn with_ai(base: &AppState, url: String, daily_limit: i32) -> AppState {
    let mut s = base.clone();
    s.config = Arc::new(Config {
        ai: Some(AiConfig {
            api_url: url,
            api_key: "test-key".into(),
            model: "mock-model".into(),
            daily_limit,
        }),
        ..(*base.config).clone()
    });
    s
}

async fn ai_usage_count(pool: &PgPool, user_id: uuid::Uuid) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(sum(count), 0)::bigint FROM ai_usage WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn chat_json_reply(content: Value) -> (StatusCode, Value) {
    (
        StatusCode::OK,
        json!({
            "choices": [{
                "message": { "content": content.to_string() }
            }]
        }),
    )
}

#[sqlx::test]
async fn guards_auth_csrf_unknown_fields_and_validation(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    let (st, _, _) = send(
        &state,
        "POST",
        "/api/v1/entries/parse",
        Some(json!({ "text": "lunch 5000" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/entries/parse")
        .header(header::COOKIE, format!("cashflow_session={}", a.cookie))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"text":"lunch 5000"}"#))
        .unwrap();
    let res = app(state.clone()).oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let (st, err) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "lunch 5000", "extra": 1 })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_body");

    for (text, reason) in [
        ("   ", "required"),
        ("bad\0text", "invalid"),
        (&"a".repeat(501), "too_long"),
    ] {
        let (st, err) = a
            .call(
                "POST",
                "/api/v1/entries/parse",
                Some(json!({ "text": text })),
            )
            .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{text:?}");
        assert_eq!(err["error"]["fields"]["text"], reason, "{err}");
    }
}

#[sqlx::test]
async fn local_mode_without_ai_key_parses_and_respects_rls(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let (st, _) = a
        .call(
            "PATCH",
            "/api/v1/me",
            Some(json!({ "base_currency": "KRW" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let woori = a.account("Woori", "bank", "KRW", "2026-01-01").await;
    a.account("Vcb", "bank", "VND", "2026-01-01").await;
    a.account("CashVnd", "cash", "VND", "2026-01-01").await;
    let _minh = a.person("Minh").await;

    b.account("SecretCard", "credit_card", "KRW", "2026-01-01")
        .await;
    b.person("Bob").await;

    let (st, res) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "ăn trưa 9500 Woori" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res["source"], "local");
    assert_eq!(res["draft"]["amount_minor"], 9_500);
    assert_eq!(res["draft"]["currency"], "KRW");
    assert_eq!(res["draft"]["category_key"], "food");
    assert_eq!(res["draft"]["account_id"], woori);

    let (st, vnd) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "phở 65k VND" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{vnd}");
    assert_eq!(vnd["draft"]["currency"], "VND");
    assert!(vnd["draft"]["account_id"].is_null());
    assert!(
        vnd["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("ambiguous_currency_account"))
    );

    let (st, dotted) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "tiền nhà 3.500.000đ" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{dotted}");
    assert_eq!(dotted["draft"]["amount_minor"], 3_500_000);
    assert_eq!(dotted["draft"]["description"], "tiền nhà");

    // User A cannot see or match User B's accounts or counterparties.
    let (st, isolated) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "SecretCard Bob 5000" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{isolated}");
    assert!(isolated["draft"]["account_id"].is_null());
    assert!(isolated["draft"]["counterparty_id"].is_null());

    assert_eq!(ai_usage_count(&pool, a_id).await, 0);
}

#[sqlx::test]
async fn ai_mode_happy_path_prompt_privacy_and_sanitization(pool: PgPool) {
    let mock = MockAi::default();
    let url = start_mock_ai(mock.clone()).await;
    let base = state(&pool).await;
    let ai_state = with_ai(&base, url, 30);

    let a = User::new(&ai_state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let woori = a
        .create(
            "/api/v1/accounts",
            json!({
                "name": "Woori",
                "kind": "bank",
                "currency": "KRW",
                "opened_on": "2026-01-01",
                "opening_balance": krw(999_999),
            }),
        )
        .await;
    let minh = a.person("Minh").await;
    a.saved(json!({
        "occurred_on": "2026-03-01",
        "description": "secret_lunch_desc",
        "type": "expense",
        "from": woori,
        "category": "food",
        "amount": krw(12_000),
    }))
    .await;

    mock.responses.lock().unwrap().push(chat_json_reply(json!({
        "type": "shared_expense",
        "occurred_on": "2026-03-05",
        "description": "BBQ with Minh",
        "amount": "60000",
        "currency": "KRW",
        "account_id": woori,
        "category_key": "food",
        "others": [{ "counterparty_id": minh, "amount": "30000" }]
    })));
    mock.responses.lock().unwrap().push(chat_json_reply(json!({
        "type": "shared_expense",
        "occurred_on": "2099-01-01",
        "description": "Injected",
        "amount": "50000",
        "currency": "KRW",
        "account_id": uuid::Uuid::from_u128(9999).to_string(),
        "others": [{ "counterparty_id": minh, "amount": "60000" }]
    })));

    let (st, res) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "chia tiền nướng 60k với Minh" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res["source"], "ai");
    assert_eq!(res["draft"]["type"], "shared_expense");
    assert_eq!(res["draft"]["amount_minor"], 60_000);
    assert_eq!(res["draft"]["account_id"], woori);
    assert_eq!(res["draft"]["others"][0]["counterparty_id"], minh);
    assert_eq!(ai_usage_count(&pool, a_id).await, 1);

    // Prompt contains open names/ids and omits balances, past entries, email, and display name.
    let captured = mock.requests.lock().unwrap()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(captured.contains("Woori"), "{captured}");
    assert!(captured.contains("Minh"), "{captured}");
    for forbidden in ["999999", "secret_lunch_desc", "a@x.com", "Ann"] {
        assert!(
            !captured.contains(forbidden),
            "{forbidden} leaked in prompt"
        );
    }

    // Prompt-injected fake UUID, future date, and invalid split are sanitized.
    let (st, injected) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "injected test" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{injected}");
    assert!(injected["draft"]["account_id"].is_null());
    assert_eq!(injected["draft"]["others"], json!([]));
    let warnings = injected["warnings"].as_array().unwrap();
    assert!(warnings.contains(&json!("unknown_account")), "{warnings:?}");
    assert!(warnings.contains(&json!("date_in_future")), "{warnings:?}");
    assert!(warnings.contains(&json!("invalid_split")), "{warnings:?}");
    assert_eq!(ai_usage_count(&pool, a_id).await, 2);
}

#[sqlx::test]
async fn ai_provider_error_refunds_quota_and_falls_back_locally(pool: PgPool) {
    let mock = MockAi::default();
    mock.responses
        .lock()
        .unwrap()
        .push((StatusCode::INTERNAL_SERVER_ERROR, json!({ "err": "boom" })));
    let url = start_mock_ai(mock.clone()).await;
    let base = state(&pool).await;
    let ai_state = with_ai(&base, url, 5);
    let a = User::new(&ai_state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let (st, _) = a
        .call(
            "PATCH",
            "/api/v1/me",
            Some(json!({ "base_currency": "KRW" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let (st, res) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "lunch 9500" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res["source"], "local");
    assert_eq!(res["draft"]["amount_minor"], 9_500);
    assert_eq!(res["draft"]["currency"], "KRW");
    assert!(
        res["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("ai_unavailable"))
    );
    assert_eq!(ai_usage_count(&pool, a_id).await, 0);
}

#[sqlx::test]
async fn daily_quota_exhaustion_skips_provider_and_falls_back(pool: PgPool) {
    let mock = MockAi::default();
    mock.responses.lock().unwrap().push(chat_json_reply(json!({
        "type": "expense",
        "description": "Coffee",
        "amount": 4500,
        "currency": "KRW"
    })));
    let url = start_mock_ai(mock.clone()).await;
    let base = state(&pool).await;
    let ai_state = with_ai(&base, url, 1);
    let a = User::new(&ai_state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);

    let (st, first) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "coffee 4500" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(first["source"], "ai");
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    assert_eq!(ai_usage_count(&pool, a_id).await, 1);

    let (st, second) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "lunch 9500" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(second["source"], "local");
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    assert!(
        second["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("quota_reached"))
    );
}

#[sqlx::test]
async fn burst_rate_limit_returns_429(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    for _ in 0..15 {
        let (st, _) = a
            .call(
                "POST",
                "/api/v1/entries/parse",
                Some(json!({ "text": "lunch 5000" })),
            )
            .await;
        assert_eq!(st, StatusCode::OK);
    }

    let (st, headers, err) = send(
        &state,
        "POST",
        "/api/v1/entries/parse",
        Some(json!({ "text": "lunch 5000" })),
        Some(&a.cookie),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(err["error"]["code"], "rate_limited");
    assert!(headers.contains_key(header::RETRY_AFTER));
}

// Minimal valid 12-byte PNG header bytes encoded as standard base64.
const TINY_PNG_B64: &str = "iVBORw0KGgoAAAANSg==";

#[sqlx::test]
async fn receipt_guards_validation_and_not_configured(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);

    let (st, _, _) = send(
        &state,
        "POST",
        "/api/v1/entries/parse-receipt",
        Some(json!({ "image_base64": TINY_PNG_B64 })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/entries/parse-receipt")
        .header(header::COOKIE, format!("cashflow_session={}", a.cookie))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"image_base64":"{TINY_PNG_B64}"}}"#
        )))
        .unwrap();
    let res = app(state.clone()).oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let (st, err) = a
        .call(
            "POST",
            "/api/v1/entries/parse-receipt",
            Some(json!({ "image_base64": TINY_PNG_B64, "extra": 1 })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_body");

    // Spoofed SVG disguised with a JPEG data URI header is rejected by magic bytes.
    let svg_spoof =
        "data:image/jpeg;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciPjwvc3ZnPg==";
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/entries/parse-receipt",
            Some(json!({ "image_base64": svg_spoof })),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert_eq!(err["error"]["fields"]["image_base64"], "invalid");
    assert_eq!(ai_usage_count(&pool, a_id).await, 0);

    // Valid PNG when AI_API_KEY is unset returns 503 without incrementing ai_usage.
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/entries/parse-receipt",
            Some(json!({ "image_base64": TINY_PNG_B64 })),
        )
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{err}");
    assert_eq!(err["error"]["code"], "ai_not_configured");
    assert_eq!(ai_usage_count(&pool, a_id).await, 0);
}

#[sqlx::test]
async fn receipt_ai_happy_path_privacy_error_refund_and_shared_quota(pool: PgPool) {
    let mock = MockAi::default();
    mock.responses.lock().unwrap().push(chat_json_reply(json!({
        "type": "expense",
        "occurred_on": "2026-03-08",
        "description": "Olive Young",
        "amount": 15000,
        "currency": "KRW",
        "category_key": "household"
    })));
    mock.responses
        .lock()
        .unwrap()
        .push((StatusCode::INTERNAL_SERVER_ERROR, json!({ "err": "boom" })));
    let url = start_mock_ai(mock.clone()).await;
    let base = state(&pool).await;
    let ai_state = with_ai(&base, url, 2);
    let a = User::new(&ai_state, &pool, "a@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let woori = a
        .create(
            "/api/v1/accounts",
            json!({
                "name": "Woori",
                "kind": "bank",
                "currency": "KRW",
                "opened_on": "2026-01-01",
                "opening_balance": krw(888_888),
            }),
        )
        .await;
    a.saved(json!({
        "occurred_on": "2026-03-01",
        "description": "private_past_entry",
        "type": "expense",
        "from": woori,
        "category": "food",
        "amount": krw(10_000),
    }))
    .await;

    // 1. Happy path: spoofed `image/jpeg` header is overwritten with detected `image/png`.
    let (st, res) = a
        .call(
            "POST",
            "/api/v1/entries/parse-receipt",
            Some(json!({ "image_base64": format!("data:image/jpeg;base64,{TINY_PNG_B64}") })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res["source"], "ai");
    assert_eq!(res["draft"]["description"], "Olive Young");
    assert_eq!(res["draft"]["amount_minor"], 15_000);
    assert_eq!(res["draft"]["currency"], "KRW");
    assert_eq!(res["draft"]["category_key"], "household");
    assert_eq!(ai_usage_count(&pool, a_id).await, 1);

    let captured_req = mock.requests.lock().unwrap()[0].clone();
    let sys_prompt = captured_req["messages"][0]["content"].as_str().unwrap();
    assert!(sys_prompt.contains("Woori"));
    for forbidden in ["888888", "private_past_entry", "a@x.com", "Ann"] {
        assert!(!sys_prompt.contains(forbidden), "{forbidden} leaked");
    }
    let img_url = captured_req["messages"][1]["content"][1]["image_url"]["url"]
        .as_str()
        .unwrap();
    assert!(
        img_url.starts_with(&format!("data:image/png;base64,{TINY_PNG_B64}")),
        "{img_url}"
    );

    // 2. Provider 500 refunds quota and returns 502 ai_unavailable.
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/entries/parse-receipt",
            Some(json!({ "image_base64": TINY_PNG_B64 })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_GATEWAY, "{err}");
    assert_eq!(err["error"]["code"], "ai_unavailable");
    assert_eq!(ai_usage_count(&pool, a_id).await, 1);

    // 3. Exhaust remaining shared daily slot with text parse, then receipt OCR gets 429 without hitting mock.
    mock.responses.lock().unwrap().push(chat_json_reply(json!({
        "type": "expense",
        "description": "Coffee",
        "amount": 4500,
        "currency": "KRW"
    })));
    let (st, _) = a
        .call(
            "POST",
            "/api/v1/entries/parse",
            Some(json!({ "text": "coffee 4500" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ai_usage_count(&pool, a_id).await, 2);
    let hits_before = mock.hits.load(Ordering::SeqCst);

    let (st, err) = a
        .call(
            "POST",
            "/api/v1/entries/parse-receipt",
            Some(json!({ "image_base64": TINY_PNG_B64 })),
        )
        .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{err}");
    assert_eq!(err["error"]["code"], "ai_quota_reached");
    assert_eq!(mock.hits.load(Ordering::SeqCst), hits_before);
}

fn encode_std_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(n >> 18) & 63] as char);
        out.push(ALPHABET[(n >> 12) & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n & 63] as char
        } else {
            '='
        });
    }
    out
}

#[sqlx::test]
async fn receipt_body_limit_and_burst_rate_limit(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;

    // 1. ~2.5 MiB PNG (~3.3 MiB base64 JSON body) exceeds Axum's 2 MiB default,
    //    proving the route's 6 MiB body limit override is active.
    let mut big_png = vec![0u8; 2_500_000];
    big_png[..8].copy_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
    let big_b64 = encode_std_base64(&big_png);
    let (st, err) = a
        .call(
            "POST",
            "/api/v1/entries/parse-receipt",
            Some(json!({ "image_base64": big_b64 })),
        )
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{err}");
    assert_eq!(err["error"]["code"], "ai_not_configured");

    // 2. Body larger than 6 MiB returns 413 payload_too_large.
    let huge_body = format!(r#"{{"image_base64":"{}"}}"#, "A".repeat(6_300_000));
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/entries/parse-receipt")
        .header(header::COOKIE, format!("cashflow_session={}", a.cookie))
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-requested-with", "cashflow")
        .body(Body::from(huge_body))
        .unwrap();
    let res = app(state.clone()).oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body_bytes = axum::body::to_bytes(res.into_body(), 16 * 1024)
        .await
        .unwrap();
    let err: Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(err["error"]["code"], "payload_too_large");

    // 3. Burst rate limit: 10 requests/min allowed, 11th returns 429 rate_limited + Retry-After.
    let b = User::new(&state, &pool, "b@x.com").await;
    for _ in 0..10 {
        let (st, _) = b
            .call(
                "POST",
                "/api/v1/entries/parse-receipt",
                Some(json!({ "image_base64": TINY_PNG_B64 })),
            )
            .await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    }
    let (st, headers, err) = send(
        &state,
        "POST",
        "/api/v1/entries/parse-receipt",
        Some(json!({ "image_base64": "not-base64" })),
        Some(&b.cookie),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{err}");
    assert_eq!(err["error"]["code"], "rate_limited");
    assert!(headers.contains_key(header::RETRY_AFTER));
}
