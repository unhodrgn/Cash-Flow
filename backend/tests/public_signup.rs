mod common;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU16, Ordering},
};

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use cashflow_api::{
    AppState,
    config::{Config, EmailConfig, ProviderConfig, SignupMode},
};
use common::{cookie_value, send, state};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;

#[derive(Clone, Default)]
struct MockResend {
    sent: Arc<Mutex<Vec<Value>>>,
    status: Arc<AtomicU16>,
}

impl MockResend {
    fn ok() -> Self {
        Self {
            sent: Arc::default(),
            status: Arc::new(AtomicU16::new(200)),
        }
    }

    fn set_status(&self, status: u16) {
        self.status.store(status, Ordering::SeqCst);
    }

    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
}

async fn start_mock_resend(mock: MockResend) -> String {
    let app = Router::new()
        .route(
            "/emails",
            post(
                |State(m): State<MockResend>, Json(body): Json<Value>| async move {
                    m.sent.lock().unwrap().push(body);
                    let code = StatusCode::from_u16(m.status.load(Ordering::SeqCst))
                        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                    (code, Json(json!({ "id": "mock-id" })))
                },
            ),
        )
        .with_state(mock);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/emails")
}

fn with_config(mut s: AppState, signup_mode: SignupMode, email_url: Option<String>) -> AppState {
    s.config = Arc::new(Config {
        signup_mode,
        email: email_url.map(|api_url| EmailConfig {
            api_url,
            api_key: "re_test_key".into(),
            from: "Cash Flow <no-reply@example.com>".into(),
        }),
        ..(*s.config).clone()
    });
    s
}

fn extract_token(mail: &Value, path: &str) -> String {
    let text = mail["text"].as_str().unwrap();
    let needle = format!("{path}?token=");
    let start = text.find(&needle).expect("token link present") + needle.len();
    text[start..start + 64].to_string()
}

fn public_signup_body(email: &str) -> Value {
    json!({
        "email": email,
        "password": "correct horse battery",
        "display_name": "Injected <script>alert(1)</script>",
        "locale": "vi",
        "base_currency": "VND",
        "timezone": "Asia/Ho_Chi_Minh",
    })
}

#[sqlx::test]
async fn auth_config_reflects_mode_providers_and_email(pool: PgPool) {
    let base = state(&pool).await;
    let (st, _, body) = send(&base, "GET", "/api/v1/auth/config", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "signup_mode": "invite_only",
            "google_enabled": false,
            "kakao_enabled": false,
            "email_enabled": false,
        })
    );

    let mut custom = base.clone();
    custom.config = Arc::new(Config {
        signup_mode: SignupMode::Public,
        google: Some(ProviderConfig {
            client_id: "gid".into(),
            client_secret: "gsec".into(),
            auth_url: "https://example.test/auth".into(),
            token_url: "https://example.test/token".into(),
            userinfo_url: "https://example.test/userinfo".into(),
            scopes: vec!["openid".into()],
        }),
        email: Some(EmailConfig {
            api_url: "http://127.0.0.1:9/emails".into(),
            api_key: "re_x".into(),
            from: "no-reply@example.com".into(),
        }),
        ..(*base.config).clone()
    });
    let (st, _, body) = send(&custom, "GET", "/api/v1/auth/config", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "signup_mode": "public",
            "google_enabled": true,
            "kakao_enabled": false,
            "email_enabled": true,
        })
    );
}

#[sqlx::test]
async fn invite_only_rejects_missing_or_blank_invite_code(pool: PgPool) {
    let s = state(&pool).await;
    for body in [
        public_signup_body("a@x.com"),
        json!({
            "invite_code": "   ",
            "email": "b@x.com",
            "password": "correct horse battery",
            "display_name": "B",
            "locale": "en",
            "base_currency": "USD",
            "timezone": "UTC",
        }),
    ] {
        let (st, _, res) = send(&s, "POST", "/api/v1/auth/signup", Some(body), None).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{res}");
        assert_eq!(res["error"]["code"], "invite_invalid");
    }
}

#[sqlx::test]
async fn public_signup_verify_email_and_resend_lifecycle(pool: PgPool) {
    let mock = MockResend::ok();
    let url = start_mock_resend(mock.clone()).await;
    let s = with_config(state(&pool).await, SignupMode::Public, Some(url));

    let (st, headers, me) = send(
        &s,
        "POST",
        "/api/v1/auth/signup",
        Some(public_signup_body("new@x.com")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{me}");
    assert_eq!(me["email_verified"], false);
    let cookie = cookie_value(&headers);

    let sent = mock.take();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["to"], json!(["new@x.com"]));
    assert!(!sent[0]["html"].as_str().unwrap().contains("<script>"));
    let verify_tok = extract_token(&sent[0], "/verify-email");

    // Wrong-kind token is rejected and must not consume the verify_email token.
    let (st, _, err) = send(
        &s,
        "POST",
        "/api/v1/auth/reset-password",
        Some(json!({ "token": verify_tok, "password": "brand new strong password" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "token_invalid");

    // Verify succeeds once and flips email_verified.
    let (st, _, res) = send(
        &s,
        "POST",
        "/api/v1/auth/verify-email",
        Some(json!({ "token": verify_tok })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res, json!({ "ok": true }));

    let left_verify: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM email_tokens t JOIN users u ON u.id = t.user_id
         WHERE u.email = 'new@x.com' AND t.kind = 'verify_email'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left_verify, 0, "consumed verify_email rows are deleted");

    let (_, _, me_after) = send(&s, "GET", "/api/v1/me", None, Some(&cookie)).await;
    assert_eq!(me_after["email_verified"], true);

    // Reusing token fails.
    let (st, _, err) = send(
        &s,
        "POST",
        "/api/v1/auth/verify-email",
        Some(json!({ "token": verify_tok })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "token_invalid");

    // Resend after already verified is a 204 no-op (no email sent).
    let (st, _, _) = send(
        &s,
        "POST",
        "/api/v1/auth/resend-verification",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert!(mock.take().is_empty());
}

#[sqlx::test]
async fn transient_email_failure_behavior_and_disabled_503(pool: PgPool) {
    // Email disabled -> 503 on forgot-password & resend-verification.
    let disabled = with_config(state(&pool).await, SignupMode::Public, None);
    let (st, headers, _) = send(
        &disabled,
        "POST",
        "/api/v1/auth/signup",
        Some(public_signup_body("d@x.com")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let d_cookie = cookie_value(&headers);

    let (st, _, err) = send(
        &disabled,
        "POST",
        "/api/v1/auth/resend-verification",
        None,
        Some(&d_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(err["error"]["code"], "email_not_configured");

    let (st, _, err) = send(
        &disabled,
        "POST",
        "/api/v1/auth/forgot-password",
        Some(json!({ "email": "d@x.com" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(err["error"]["code"], "email_not_configured");

    // Mock Resend returning 500: signup STILL succeeds with 201, resend/forgot return 502 and clean token.
    let mock = MockResend::ok();
    mock.set_status(500);
    let url = start_mock_resend(mock.clone()).await;
    let s = with_config(state(&pool).await, SignupMode::Public, Some(url));

    let (st, headers, _) = send(
        &s,
        "POST",
        "/api/v1/auth/signup",
        Some(public_signup_body("e@x.com")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cookie = cookie_value(&headers);

    let (st, _, err) = send(
        &s,
        "POST",
        "/api/v1/auth/resend-verification",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_GATEWAY);
    assert_eq!(err["error"]["code"], "email_unavailable");
    let left_verify: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM email_tokens t JOIN users u ON u.id = t.user_id
         WHERE u.email = 'e@x.com' AND t.kind = 'verify_email' AND t.used_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left_verify, 0);

    let (st, _, err) = send(
        &s,
        "POST",
        "/api/v1/auth/forgot-password",
        Some(json!({ "email": "e@x.com" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_GATEWAY);
    assert_eq!(err["error"]["code"], "email_unavailable");
    let left_reset: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM email_tokens t JOIN users u ON u.id = t.user_id
         WHERE u.email = 'e@x.com' AND t.kind = 'reset_password' AND t.used_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left_reset, 0);
}

#[sqlx::test]
async fn forgot_and_reset_password_preserve_token_on_422_and_revoke_sessions(pool: PgPool) {
    let mock = MockResend::ok();
    let url = start_mock_resend(mock.clone()).await;
    let s = with_config(state(&pool).await, SignupMode::Public, Some(url));

    // Unknown email returns identical 200 without sending mail.
    let (st, _, res) = send(
        &s,
        "POST",
        "/api/v1/auth/forgot-password",
        Some(json!({ "email": "nobody@x.com" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(res, json!({ "ok": true }));
    assert!(mock.take().is_empty());

    // OAuth-only user with verified email can also receive reset link to set a password.
    sqlx::query(
        "INSERT INTO users (email, email_verified, password_hash, display_name, locale, base_currency, timezone)
         VALUES ('oauth@x.com', true, NULL, 'BadName<b>Bold</b>', 'en', 'USD', 'UTC')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (st, _, res) = send(
        &s,
        "POST",
        "/api/v1/auth/forgot-password",
        Some(json!({ "email": "oauth@x.com" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(res, json!({ "ok": true }));
    let oauth_mail = mock.take();
    assert_eq!(oauth_mail.len(), 1);
    assert!(!oauth_mail[0]["html"].as_str().unwrap().contains("BadName"));

    // Password user signs up (unverified), starts reset flow.
    let (st, headers, _) = send(
        &s,
        "POST",
        "/api/v1/auth/signup",
        Some(public_signup_body("user@x.com")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let old_cookie = cookie_value(&headers);
    mock.take();

    let (st, _, res) = send(
        &s,
        "POST",
        "/api/v1/auth/forgot-password",
        Some(json!({ "email": "USER@x.com" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(res, json!({ "ok": true }));
    let reset_mails = mock.take();
    assert_eq!(reset_mails.len(), 1);
    let reset_tok = extract_token(&reset_mails[0], "/reset-password");

    // Short password returns 422 WITHOUT burning the token.
    let (st, _, err) = send(
        &s,
        "POST",
        "/api/v1/auth/reset-password",
        Some(json!({ "token": reset_tok, "password": "short" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["fields"]["password"], "too_short");

    // Valid reset succeeds, clears cookie, revokes old session, verifies email.
    let (st, reset_headers, res) = send(
        &s,
        "POST",
        "/api/v1/auth/reset-password",
        Some(json!({ "token": reset_tok, "password": "brand new strong password" })),
        Some(&old_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res, json!({ "ok": true }));
    let set_cookie = reset_headers[axum::http::header::SET_COOKIE]
        .to_str()
        .unwrap();
    assert!(set_cookie.contains("Max-Age=0"), "{set_cookie}");

    let (st, _, _) = send(&s, "GET", "/api/v1/me", None, Some(&old_cookie)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let left_reset: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM email_tokens t JOIN users u ON u.id = t.user_id
         WHERE u.email = 'user@x.com' AND t.kind = 'reset_password'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left_reset, 0, "consumed reset_password rows are deleted");

    // Token cannot be reused.
    let (st, _, err) = send(
        &s,
        "POST",
        "/api/v1/auth/reset-password",
        Some(json!({ "token": reset_tok, "password": "another strong password" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "token_invalid");

    // Login works with new password and email_verified is now true.
    let (st, _, me) = send(
        &s,
        "POST",
        "/api/v1/auth/login",
        Some(json!({ "email": "user@x.com", "password": "brand new strong password" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{me}");
    assert_eq!(me["email_verified"], true);
}
