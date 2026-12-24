mod common;

use std::sync::{Arc, Mutex};

use axum::{
    Form, Json, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, Request, StatusCode, header},
    routing::{get, post},
};
use cashflow_api::{
    AppState, Config, app,
    config::{ProviderConfig, SignupMode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use tower::ServiceExt;

/// What the mock provider returns from `/userinfo`, and the last form posted to `/token`.
#[derive(Clone, Default)]
struct Mock {
    user: Arc<Mutex<Value>>,
    token_form: Arc<Mutex<HashMap<String, String>>>,
}

impl Mock {
    fn set_user(&self, user: Value) {
        *self.user.lock().unwrap() = user;
    }
}

/// Mock OAuth provider on 127.0.0.1:0; returns its base URL.
async fn mock_provider(mock: Mock) -> String {
    let router = Router::new()
        .route(
            "/token",
            post(
                |State(m): State<Mock>, Form(form): Form<HashMap<String, String>>| async move {
                    let ok = form.get("code").map(String::as_str) == Some("good-code");
                    *m.token_form.lock().unwrap() = form;
                    if !ok {
                        return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_grant"})));
                    }
                    (
                        StatusCode::OK,
                        Json(json!({"access_token": "at", "token_type": "bearer", "expires_in": 3600})),
                    )
                },
            ),
        )
        .route(
            "/userinfo",
            get(|State(m): State<Mock>, headers: HeaderMap| async move {
                if headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
                    != Some("Bearer at")
                {
                    return (StatusCode::UNAUTHORIZED, Json(json!({})));
                }
                (StatusCode::OK, Json(m.user.lock().unwrap().clone()))
            }),
        )
        .with_state(mock);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    base
}

fn provider(base: &str, secret: &str, scopes: &[&str]) -> ProviderConfig {
    ProviderConfig {
        client_id: "client-id".into(),
        client_secret: secret.into(),
        auth_url: format!("{base}/auth"),
        token_url: format!("{base}/token"),
        userinfo_url: format!("{base}/userinfo"),
        scopes: scopes.iter().map(|s| s.to_string()).collect(),
    }
}

async fn state(owner: &PgPool, mock: &Mock) -> AppState {
    let base = mock_provider(mock.clone()).await;
    let mut state = common::state(owner).await;
    state.config = Arc::new(Config {
        google: Some(provider(&base, "g-secret", &["openid", "email", "profile"])),
        kakao: Some(provider(&base, "", &["profile_nickname", "account_email"])),
        ..(*state.config).clone()
    });
    state
}

async fn get_req(state: &AppState, uri: &str, cookie: Option<String>) -> (StatusCode, HeaderMap) {
    let mut req = Request::builder().uri(uri);
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    let res = app(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    (res.status(), res.headers().clone())
}

fn location(headers: &HeaderMap) -> String {
    headers[header::LOCATION].to_str().unwrap().to_string()
}

/// Value of the Set-Cookie named `name`, if one is set.
fn set_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .find_map(|c| c.strip_prefix(&format!("{name}=")))
        .map(|c| c.split(';').next().unwrap().to_string())
}

fn query_param(url: &str, key: &str) -> String {
    let query = url.split_once('?').unwrap().1;
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
        .unwrap()
        .to_string()
}

/// Runs start + callback; returns the callback's Location and the new session cookie, if any.
async fn flow(
    state: &AppState,
    provider: &str,
    query: &str,
    session: Option<&str>,
) -> (String, Option<String>) {
    let (status, headers) = get_req(
        state,
        &format!("/api/v1/auth/oauth/{provider}/start?{query}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FOUND);
    let s = query_param(&location(&headers), "state");
    let oauth = set_cookie(&headers, "cashflow_oauth").unwrap();
    let mut cookie = format!("cashflow_oauth={oauth}");
    if let Some(sess) = session {
        cookie.push_str(&format!("; cashflow_session={sess}"));
    }
    let (status, headers) = get_req(
        state,
        &format!("/api/v1/auth/oauth/{provider}/callback?code=good-code&state={s}"),
        Some(cookie),
    )
    .await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(
        set_cookie(&headers, "cashflow_oauth").as_deref(),
        Some(""),
        "callback always clears the oauth cookie"
    );
    (location(&headers), set_cookie(&headers, "cashflow_session"))
}

async fn invite(pool: &PgPool, tag: &str, max_uses: i32) -> String {
    common::invite(pool, tag, max_uses, "1 day").await
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

fn google_user(sub: &str, email: &str) -> Value {
    json!({"sub": sub, "email": email, "email_verified": true, "name": "Ann Google"})
}

#[sqlx::test]
async fn start_redirects_with_pkce_and_state(pool: PgPool) {
    let mock = Mock::default();
    let state = state(&pool, &mock).await;
    let (status, headers) =
        get_req(&state, "/api/v1/auth/oauth/google/start?mode=login", None).await;
    assert_eq!(status, StatusCode::FOUND);
    let loc = location(&headers);
    assert!(loc.contains("code_challenge_method=S256"), "{loc}");
    assert!(loc.contains("code_challenge="), "{loc}");
    assert!(
        loc.contains(
            "redirect_uri=http%3A%2F%2Flocalhost%3A5173%2Fapi%2Fv1%2Fauth%2Foauth%2Fgoogle%2Fcallback"
        ),
        "{loc}"
    );
    let s = query_param(&loc, "state");
    assert!(!s.is_empty());
    let raw = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .find(|c| c.starts_with("cashflow_oauth="))
        .unwrap();
    assert!(raw.starts_with(&format!("cashflow_oauth={s}.")), "{raw}");
    for attr in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/api/v1/auth/oauth",
        "Max-Age=600",
    ] {
        assert!(raw.contains(attr), "{raw}");
    }

    let (status, _) = get_req(&state, "/api/v1/auth/oauth/github/start", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn disabled_provider_is_404(pool: PgPool) {
    let mock = Mock::default();
    let mut state = state(&pool, &mock).await;
    let mut config = (*state.config).clone();
    config.kakao = None;
    state.config = Arc::new(config);
    let res = app(state)
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/oauth/kakao/start")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let body = http_body_util::BodyExt::collect(res.into_body())
        .await
        .unwrap()
        .to_bytes();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["error"]["code"], "provider_not_configured");
}

#[sqlx::test]
async fn callback_rejects_bad_state(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 5).await;
    let (_, headers) = get_req(
        &state,
        &format!("/api/v1/auth/oauth/google/start?mode=login&invite={code}"),
        None,
    )
    .await;
    let oauth = set_cookie(&headers, "cashflow_oauth").unwrap();
    let callback = "/api/v1/auth/oauth/google/callback?code=good-code";

    for (uri, cookie) in [
        (
            format!("{callback}&state=wrong"),
            Some(format!("cashflow_oauth={oauth}")),
        ),
        (
            callback.to_string(),
            Some(format!("cashflow_oauth={oauth}")),
        ),
        (
            format!(
                "{callback}&state={}",
                query_param(&location(&headers), "state")
            ),
            None,
        ),
    ] {
        let (status, headers) = get_req(&state, &uri, cookie).await;
        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(
            location(&headers),
            "/login?error=oauth_failed&provider=google"
        );
        assert_eq!(set_cookie(&headers, "cashflow_session"), None);
        assert_eq!(set_cookie(&headers, "cashflow_oauth").as_deref(), Some(""));
    }
    assert_eq!(count(&pool, "users").await, 0);
}

#[sqlx::test]
async fn failed_code_exchange_is_oauth_failed(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;
    let (_, headers) = get_req(&state, "/api/v1/auth/oauth/google/start?mode=login", None).await;
    let s = query_param(&location(&headers), "state");
    let oauth = set_cookie(&headers, "cashflow_oauth").unwrap();
    let (status, headers) = get_req(
        &state,
        &format!("/api/v1/auth/oauth/google/callback?code=bad-code&state={s}"),
        Some(format!("cashflow_oauth={oauth}")),
    )
    .await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(
        location(&headers),
        "/login?error=oauth_failed&provider=google"
    );
    assert_eq!(set_cookie(&headers, "cashflow_session"), None);
}

#[sqlx::test]
async fn oauth_signup_needs_invite(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;

    let (loc, session) = flow(&state, "google", "mode=login", None).await;
    assert_eq!(loc, "/login?error=invite_required&provider=google");
    assert_eq!(session, None);
    assert_eq!(count(&pool, "users").await, 0);

    let code = invite(&pool, "ab", 1).await;
    let (loc, session) = flow(&state, "google", &format!("mode=login&invite={code}"), None).await;
    assert_eq!(loc, "/settings?welcome=1");
    assert!(session.is_some_and(|s| !s.is_empty()));
    let user: (Option<String>, String, String, String, String) = sqlx::query_as(
        "SELECT email::text, display_name, locale, base_currency::text, timezone FROM users",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        user,
        (
            Some("ann@x.com".into()),
            "Ann Google".into(),
            "en".into(),
            "USD".into(),
            "UTC".into()
        )
    );
    assert_eq!(count(&pool, "oauth_identities").await, 1);
    let form = mock.token_form.lock().unwrap().clone();
    assert_eq!(form["client_id"], "client-id");
    assert_eq!(form["client_secret"], "g-secret");
    assert!(form.contains_key("code_verifier"));
}

#[sqlx::test]
async fn known_identity_logs_in(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 1).await;
    let (_, first) = flow(&state, "google", &format!("mode=login&invite={code}"), None).await;

    let (loc, second) = flow(&state, "google", "mode=login", None).await;
    assert_eq!(loc, "/");
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_ne!(first, second);
    assert_eq!(count(&pool, "users").await, 1);
    let owners: i64 = sqlx::query_scalar("SELECT count(DISTINCT user_id) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((count(&pool, "sessions").await, owners), (2, 1));
}

#[sqlx::test]
async fn link_requires_session_and_unique_identity(pool: PgPool) {
    let mock = Mock::default();
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 2).await;
    let signup = format!("mode=login&invite={code}");

    mock.set_user(json!({"id": 1, "kakao_account": {"profile": {"nickname": "Ann"}}}));
    let (_, ann) = flow(&state, "kakao", &signup, None).await;
    mock.set_user(json!({"id": 2, "kakao_account": {"profile": {"nickname": "Bo"}}}));
    let (_, bo) = flow(&state, "kakao", &signup, None).await;
    let (ann, bo) = (ann.unwrap(), bo.unwrap());

    mock.set_user(google_user("g1", "ann@gmail.com"));
    let (loc, session) = flow(&state, "google", "mode=link", None).await;
    assert_eq!(loc, "/login?error=oauth_failed&provider=google");
    assert_eq!(session, None);

    let (loc, session) = flow(&state, "google", "mode=link", Some(&ann)).await;
    assert_eq!(loc, "/settings?linked=google");
    assert_eq!(session, None);
    let linked: Vec<String> = sqlx::query_scalar(
        "SELECT u.display_name FROM oauth_identities i JOIN users u ON u.id = i.user_id
         WHERE i.provider = 'google'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(linked, ["Ann"]);

    let (loc, _) = flow(&state, "google", "mode=link", Some(&bo)).await;
    assert_eq!(loc, "/settings?error=identity_in_use&provider=google");
    assert_eq!(count(&pool, "oauth_identities").await, 3);
}

#[sqlx::test]
async fn verified_email_of_existing_user_is_not_auto_linked(pool: PgPool) {
    let mock = Mock::default();
    sqlx::query(
        "INSERT INTO users (email, password_hash, display_name, locale, base_currency, timezone)
         VALUES ('a@x.com', 'hash', 'A', 'en', 'USD', 'UTC')",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_user(google_user("g-new", "A@x.com"));
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 1).await;

    let (loc, session) = flow(&state, "google", &format!("mode=login&invite={code}"), None).await;
    assert_eq!(loc, "/login?error=email_in_use&provider=google");
    assert_eq!(session, None);
    assert_eq!(count(&pool, "oauth_identities").await, 0);
    assert_eq!(count(&pool, "users").await, 1);
    let used: i32 = sqlx::query_scalar("SELECT used_count FROM invites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(used, 0, "the invite is not consumed");
}

#[sqlx::test]
async fn kakao_without_email_works(pool: PgPool) {
    let mock = Mock::default();
    // Unverified email is ignored; no email at all is fine.
    mock.set_user(json!({
        "id": 4242,
        "kakao_account": {"email": "x@y.com", "is_email_verified": false, "profile": {"nickname": ""}}
    }));
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 1).await;
    let (loc, session) = flow(&state, "kakao", &format!("mode=login&invite={code}"), None).await;
    assert_eq!(loc, "/settings?welcome=1");
    assert!(session.is_some());
    let (email, name): (Option<String>, String) =
        sqlx::query_as("SELECT email::text, display_name FROM users")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((email, name.as_str()), (None, "User"));
    let id: String = sqlx::query_scalar("SELECT provider_user_id FROM oauth_identities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(id, "4242");
    let form = mock.token_form.lock().unwrap().clone();
    assert!(
        !form.contains_key("client_secret"),
        "empty secret is not sent"
    );
}

#[sqlx::test]
async fn public_mode_oauth_signup_skips_invite_and_sets_email_verified(pool: PgPool) {
    let mock = Mock::default();
    let mut s = state(&pool, &mock).await;
    s.config = Arc::new(Config {
        signup_mode: SignupMode::Public,
        ..(*s.config).clone()
    });

    mock.set_user(google_user("g-pub", "pub@x.com"));
    let (loc, session) = flow(&s, "google", "mode=login", None).await;
    assert_eq!(loc, "/settings?welcome=1");
    assert!(session.is_some());
    let google_verified: bool =
        sqlx::query_scalar("SELECT email_verified FROM users WHERE email = 'pub@x.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(google_verified);

    mock.set_user(json!({
        "id": 7777,
        "kakao_account": {"email": "unv@x.com", "is_email_verified": false, "profile": {"nickname": "K"}}
    }));
    let (loc, session) = flow(&s, "kakao", "mode=login", None).await;
    assert_eq!(loc, "/settings?welcome=1");
    assert!(session.is_some());
    let kakao_verified: bool =
        sqlx::query_scalar("SELECT email_verified FROM users WHERE email IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!kakao_verified);
}

async fn used_count(pool: &PgPool, code: &str) -> i32 {
    sqlx::query_scalar("SELECT used_count FROM invites WHERE code_hash = sha256(decode($1, 'hex'))")
        .bind(code)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Makes the next identity insert collide, as if a parallel callback had just given the same
/// identity to the user named `Other`.
async fn race_identity_insert(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO users (display_name, locale, base_currency, timezone)
         VALUES ('Other', 'en', 'USD', 'UTC')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE FUNCTION race() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           IF pg_trigger_depth() = 1 THEN
             INSERT INTO oauth_identities (user_id, provider, provider_user_id)
             SELECT id, NEW.provider, NEW.provider_user_id FROM users WHERE display_name = 'Other';
           END IF;
           RETURN NEW;
         END $$",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("CREATE TRIGGER race BEFORE INSERT ON oauth_identities FOR EACH ROW EXECUTE FUNCTION race()")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn deleted_users_identity_cannot_log_in(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 1).await;
    flow(&state, "google", &format!("mode=login&invite={code}"), None).await;
    sqlx::query("UPDATE users SET deleted_at = now()")
        .execute(&pool)
        .await
        .unwrap();

    let (loc, session) = flow(&state, "google", "mode=login", None).await;
    assert_eq!(loc, "/login?error=oauth_failed&provider=google");
    assert_eq!(session, None);
    assert_eq!(count(&pool, "sessions").await, 1, "only the sign-up's");
}

#[sqlx::test]
async fn identity_race_on_signup_is_oauth_failed(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 1).await;
    race_identity_insert(&pool).await;

    let (loc, session) = flow(&state, "google", &format!("mode=login&invite={code}"), None).await;
    assert_eq!(loc, "/login?error=oauth_failed&provider=google");
    assert_eq!(session, None);
    assert_eq!(count(&pool, "users").await, 1, "only Other");
    assert_eq!(used_count(&pool, &code).await, 0);
}

#[sqlx::test]
async fn identity_race_on_link_is_identity_in_use(pool: PgPool) {
    let mock = Mock::default();
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 1).await;
    mock.set_user(json!({"id": 1, "kakao_account": {"profile": {"nickname": "Ann"}}}));
    let (_, ann) = flow(&state, "kakao", &format!("mode=login&invite={code}"), None).await;
    race_identity_insert(&pool).await;

    mock.set_user(google_user("g1", "ann@gmail.com"));
    let (loc, _) = flow(&state, "google", "mode=link", ann.as_deref()).await;
    assert_eq!(loc, "/settings?error=identity_in_use&provider=google");
}

#[sqlx::test]
async fn malformed_oauth_cookie_is_oauth_failed(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;
    let (_, headers) = get_req(&state, "/api/v1/auth/oauth/google/start", None).await;
    let s = query_param(&location(&headers), "state");
    let oauth = set_cookie(&headers, "cashflow_oauth").unwrap();
    let parts: Vec<&str> = oauth.split('.').collect();
    for bad in [parts[..5].join("."), format!("{oauth}.x")] {
        let (status, headers) = get_req(
            &state,
            &format!("/api/v1/auth/oauth/google/callback?code=good-code&state={s}"),
            Some(format!("cashflow_oauth={bad}")),
        )
        .await;
        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(
            location(&headers),
            "/login?error=oauth_failed&provider=google"
        );
        assert_eq!(set_cookie(&headers, "cashflow_session"), None);
    }
}

#[sqlx::test]
async fn start_drops_malformed_invite_locale_and_tz(pool: PgPool) {
    let mock = Mock::default();
    let state = state(&pool, &mock).await;
    let (_, headers) = get_req(
        &state,
        &format!(
            "/api/v1/auth/oauth/google/start?invite=NOTHEX&locale=fr&tz={}",
            "a".repeat(65)
        ),
        None,
    )
    .await;
    let oauth = set_cookie(&headers, "cashflow_oauth").unwrap();
    let parts: Vec<&str> = oauth.split('.').collect();
    assert_eq!(parts.len(), 6);
    assert_eq!(parts[3..], ["", "en", ""]);
}

#[sqlx::test]
async fn known_identity_login_does_not_use_invite(pool: PgPool) {
    let mock = Mock::default();
    mock.set_user(google_user("g1", "ann@x.com"));
    let state = state(&pool, &mock).await;
    let first = invite(&pool, "ab", 1).await;
    flow(
        &state,
        "google",
        &format!("mode=login&invite={first}"),
        None,
    )
    .await;
    let second = invite(&pool, "cd", 1).await;

    let (loc, session) = flow(
        &state,
        "google",
        &format!("mode=login&invite={second}"),
        None,
    )
    .await;
    assert_eq!(loc, "/");
    assert!(session.is_some());
    assert_eq!(used_count(&pool, &second).await, 0);
}

#[sqlx::test]
async fn oauth_signup_is_rate_limited_per_ip(pool: PgPool) {
    let mock = Mock::default();
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 20).await;
    let signup = format!("mode=login&invite={code}");
    // Without a peer address (oneshot) every request comes from the same fallback IP.
    for id in 1..=10 {
        mock.set_user(json!({"id": id, "kakao_account": {"profile": {"nickname": "U"}}}));
        let (loc, _) = flow(&state, "kakao", &signup, None).await;
        assert_eq!(loc, "/settings?welcome=1", "{id}");
    }
    mock.set_user(json!({"id": 11, "kakao_account": {"profile": {"nickname": "U"}}}));
    let (loc, session) = flow(&state, "kakao", &signup, None).await;
    assert_eq!(loc, "/login?error=rate_limited&provider=kakao");
    assert_eq!(session, None);
    assert_eq!(count(&pool, "users").await, 10);

    // Logging in with a known identity is not a sign-up, so it is not limited.
    mock.set_user(json!({"id": 1, "kakao_account": {"profile": {"nickname": "U"}}}));
    let (loc, session) = flow(&state, "kakao", "mode=login", None).await;
    assert_eq!(loc, "/");
    assert!(session.is_some());
}

#[sqlx::test]
async fn oauth_signup_takes_locale_and_time_zone_from_start(pool: PgPool) {
    let mock = Mock::default();
    let state = state(&pool, &mock).await;
    let code = invite(&pool, "ab", 3).await;
    let profile = |id: i32| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (String, String, String)>(
                "SELECT u.locale, u.base_currency::text, u.timezone
                 FROM users u JOIN oauth_identities i ON i.user_id = u.id
                 WHERE i.provider_user_id = $1",
            )
            .bind(id.to_string())
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    for (id, query, want) in [
        (1, "locale=ko&tz=Asia%2FSeoul", ("ko", "KRW", "Asia/Seoul")),
        (2, "locale=vi&tz=Mars%2FBase", ("vi", "VND", "UTC")),
        (3, "locale=fr&tz=Asia%2FSeoul", ("en", "USD", "Asia/Seoul")),
    ] {
        mock.set_user(json!({"id": id, "kakao_account": {"profile": {"nickname": "U"}}}));
        let (loc, _) = flow(
            &state,
            "kakao",
            &format!("mode=login&invite={code}&{query}"),
            None,
        )
        .await;
        assert_eq!(loc, "/settings?welcome=1", "{query}");
        let want = (want.0.into(), want.1.into(), want.2.into());
        assert_eq!(profile(id).await, want, "{query}");
    }

    // An existing user is never changed by the start parameters.
    mock.set_user(json!({"id": 1, "kakao_account": {"profile": {"nickname": "U"}}}));
    let (loc, _) = flow(
        &state,
        "kakao",
        "mode=login&locale=zh&tz=Europe%2FParis",
        None,
    )
    .await;
    assert_eq!(loc, "/");
    let want = ("ko".into(), "KRW".into(), "Asia/Seoul".into());
    assert_eq!(profile(1).await, want);
}
