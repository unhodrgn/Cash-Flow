// Each test crate compiles its own copy and uses only some helpers (rls.rs uses only `app_pool`).
#![allow(dead_code)]

use std::{sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use cashflow_api::{AppState, Config, app, auth::rate_limit::RateLimiter, auth::token};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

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
        tokio::time::sleep(Duration::from_millis(50)).await;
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
            signup_mode: cashflow_api::config::SignupMode::InviteOnly,
            google: None,
            kakao: None,
            ai: None,
            email: None,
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

pub struct User {
    pub state: AppState,
    pub cookie: String,
}

impl User {
    pub async fn new(state: &AppState, owner: &PgPool, email: &str) -> Self {
        Self {
            cookie: signed_up(state, owner, email).await,
            state: state.clone(),
        }
    }

    pub async fn create(&self, uri: &str, body: Value) -> Value {
        let (status, _, res) = send(&self.state, "POST", uri, Some(body), Some(&self.cookie)).await;
        assert_eq!(status, StatusCode::CREATED, "{res}");
        res["id"].clone()
    }

    pub async fn account(&self, name: &str, kind: &str, currency: &str, opened_on: &str) -> Value {
        let body = json!({
            "name": name, "kind": kind, "currency": currency, "opened_on": opened_on,
            "opening_balance": {"amount_minor": 0, "currency": currency}
        });
        self.create("/api/v1/accounts", body).await
    }

    pub async fn bank(&self) -> Value {
        self.account("bank", "bank", "KRW", "2026-01-01").await
    }

    pub async fn person(&self, name: &str) -> Value {
        self.create("/api/v1/counterparties", json!({ "name": name }))
            .await
    }

    /// With a key of its own.
    pub async fn post(&self, body: &Value) -> (StatusCode, Value) {
        let key = Uuid::new_v4().to_string();
        post_entry(&self.state, &self.cookie, Some(&key), body).await
    }

    pub async fn saved(&self, body: Value) -> Value {
        let (status, res) = self.post(&body).await;
        assert_eq!(status, StatusCode::CREATED, "{body} {res}");
        res
    }

    pub async fn rejected(&self, body: Value, field: &str, reason: &str) {
        let (status, res) = self.post(&body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body} {res}");
        assert_eq!(res["error"]["code"], "validation", "{body}");
        assert_eq!(res["error"]["fields"], json!({field: reason}), "{body}");
    }

    pub async fn invalid_body(&self, body: Value) {
        let (status, res) = self.post(&body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} {res}");
        assert_eq!(res["error"]["code"], "invalid_body", "{body}");
    }

    pub async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (status, _, res) = send(&self.state, method, uri, body, Some(&self.cookie)).await;
        (status, res)
    }

    pub async fn get(&self, uri: &str) -> Value {
        let (status, res) = self.call("GET", uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri} {res}");
        res
    }

    /// The ids of a list, following `next` to the end, and the size of each page.
    pub async fn listed(&self, query: &str) -> (Vec<Value>, Vec<usize>) {
        let (mut ids, mut pages) = (Vec::new(), Vec::new());
        let mut uri = format!("/api/v1/entries?{query}");
        loop {
            let page = self.get(&uri).await;
            let items = page["items"].as_array().unwrap();
            pages.push(items.len());
            ids.extend(items.iter().map(|e| e["id"].clone()));
            let Some(next) = page["next"].as_str() else {
                return (ids, pages);
            };
            uri = format!("/api/v1/entries?{query}&cursor={next}");
        }
    }

    pub async fn entry(&self, id: &Value) -> Value {
        self.get(&path(id)).await
    }

    pub async fn put(&self, id: &Value, body: Value) -> (StatusCode, Value) {
        self.call("PUT", &path(id), Some(body)).await
    }

    pub async fn edited(&self, id: &Value, body: Value) -> Value {
        let (status, res) = self.put(id, body).await;
        assert_eq!(status, StatusCode::OK, "{res}");
        res
    }

    pub async fn void(&self, id: &Value) -> (StatusCode, Value) {
        self.call("POST", &format!("{}/void", path(id)), None).await
    }

    pub async fn put_rejected(&self, id: &Value, body: Value, field: &str, reason: &str) {
        let (status, res) = self.put(id, body.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body} {res}");
        assert_eq!(res["error"]["fields"], json!({field: reason}), "{body}");
    }

    pub async fn balance(&self, account: &Value) -> i64 {
        let accounts = self.get("/api/v1/accounts").await;
        let mut all = accounts.as_array().unwrap().iter();
        let found = all.find(|a| a["id"] == *account).unwrap();
        found["balance"]["amount_minor"].as_i64().unwrap()
    }
}

pub fn money(amount_minor: i64, currency: &str) -> Value {
    json!({ "amount_minor": amount_minor, "currency": currency })
}

pub fn krw(amount_minor: i64) -> Value {
    money(amount_minor, "KRW")
}

/// An event dated 2026-03-05.
pub fn event(kind: &str, mut fields: Value) -> Value {
    fields["type"] = json!(kind);
    if fields["occurred_on"].is_null() {
        fields["occurred_on"] = json!("2026-03-05");
    }
    fields
}

pub fn lunch(bank: &Value, amount: Value) -> Value {
    event(
        "expense",
        json!({"from": bank, "category": "food", "amount": amount}),
    )
}

pub fn share(person: &Value, amount: i64) -> Value {
    json!({ "counterparty_id": person, "amount": krw(amount) })
}

pub async fn count(owner: &PgPool, table: &'static str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(owner)
        .await
        .unwrap()
}

pub fn uuid(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

pub fn owes(direction: &str, person: &Value, amount: Value) -> Value {
    event(
        "opening_balance",
        json!({"counterparty_id": person, "direction": direction, "amount": amount}),
    )
}

pub fn dated(on: &str, mut body: Value) -> Value {
    body["occurred_on"] = json!(on);
    body
}

pub fn path(id: &Value) -> String {
    format!("/api/v1/entries/{}", id.as_str().unwrap())
}

#[track_caller]
pub fn assert_conflict((status, res): (StatusCode, Value), code: &str) {
    assert_eq!(status, StatusCode::CONFLICT, "{res}");
    assert_eq!(res["error"]["code"], code);
}

#[track_caller]
pub fn assert_not_found((status, res): (StatusCode, Value)) {
    assert_eq!(status, StatusCode::NOT_FOUND, "{res}");
    assert_eq!(res["error"]["code"], "not_found");
}

/// (entry, action, before, after), oldest first.
pub async fn audit(owner: &PgPool) -> Vec<(Uuid, String, Value, Value)> {
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT entry_id, action, before::text, after::text FROM audit_log ORDER BY at",
    )
    .fetch_all(owner)
    .await
    .unwrap();
    let json = |text: String| serde_json::from_str(&text).unwrap();
    rows.into_iter()
        .map(|(id, action, before, after)| (id, action, json(before), json(after)))
        .collect()
}

/// Waits until `n` requests are held back by a lock.
pub async fn waiting(owner: &PgPool, n: i64) {
    let sql = "SELECT count(*) FROM pg_stat_activity
               WHERE datname = current_database() AND wait_event_type = 'Lock'";
    for attempt in 0.. {
        let found: i64 = sqlx::query_scalar(sql).fetch_one(owner).await.unwrap();
        if found == n {
            return;
        }
        assert!(attempt < 500, "{found} of {n} requests are waiting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Both requests at once, in this order: the first reaches the user's lock before the second starts,
/// and both wait there.
pub async fn race<A, B>(
    owner: &PgPool,
    first: impl Future<Output = A>,
    second: impl Future<Output = B>,
) -> (A, B) {
    let mut gate = owner.begin().await.unwrap();
    sqlx::query("SELECT id FROM users FOR NO KEY UPDATE")
        .execute(&mut *gate)
        .await
        .unwrap();
    let second = async {
        waiting(owner, 1).await;
        second.await
    };
    let release = async {
        waiting(owner, 2).await;
        gate.commit().await.unwrap();
    };
    let (a, b, ()) = tokio::join!(first, second, release);
    (a, b)
}
