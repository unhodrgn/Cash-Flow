use std::{collections::BTreeMap, net::SocketAddr, time::Duration, time::Instant};

use axum::{
    Json,
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
};
use serde::Deserialize;
use sqlx::PgConnection;
use utoipa::ToSchema;

use crate::{
    ApiError, AppState,
    auth::{
        client_ip::client_ip,
        password,
        session::{self, CurrentUser},
    },
    db::{
        self, invites,
        users::{self, Me, NewUser},
    },
    routes::ApiJson,
};

const LOCALES: [&str; 4] = ["vi", "ko", "en", "zh"];
const QUARTER_HOUR: Duration = Duration::from_secs(15 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);

// Absent when the router runs without `into_make_service_with_connect_info` (tests).
type Peer = Option<Extension<ConnectInfo<SocketAddr>>>;

pub(crate) fn user_agent(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::USER_AGENT)?.to_str().ok()
}

fn ip(state: &AppState, headers: &HeaderMap, peer: Peer) -> std::net::IpAddr {
    client_ip(
        headers,
        peer.map(|Extension(ConnectInfo(addr))| addr),
        state.config.trust_proxy,
    )
}

/// Argon2 is CPU-bound; keep it off the async workers.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        tracing::error!(error = %e, "blocking task failed");
        ApiError::internal()
    })
}

/// Checks the profile fields that are `Some`; `display_name` must already be trimmed.
pub(crate) async fn validate_profile(
    tx: &mut PgConnection,
    fields: &mut BTreeMap<&'static str, &'static str>,
    display_name: Option<&str>,
    locale: Option<&str>,
    base_currency: Option<&str>,
    timezone: Option<&str>,
) -> sqlx::Result<()> {
    if let Some(name) = display_name {
        if name.is_empty() {
            fields.insert("display_name", "required");
        } else if name.chars().count() > 50 {
            fields.insert("display_name", "too_long");
        }
    }
    if locale.is_some_and(|l| !LOCALES.contains(&l)) {
        fields.insert("locale", "invalid");
    }
    if let Some(code) = base_currency
        && !users::currency_exists(tx, code).await?
    {
        fields.insert("base_currency", "invalid");
    }
    if let Some(name) = timezone
        && !users::timezone_exists(tx, name).await?
    {
        fields.insert("timezone", "invalid");
    }
    Ok(())
}

#[derive(Deserialize, ToSchema)]
pub struct SignupRequest {
    invite_code: String,
    email: String,
    password: String,
    display_name: String,
    locale: String,
    base_currency: String,
    timezone: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/signup",
    request_body = SignupRequest,
    responses(
        (status = 201, description = "Account created; session cookie set", body = Me),
        (status = 400, description = "invite_invalid or invalid_body"),
        (status = 409, description = "email_in_use"),
        (status = 422, description = "validation"),
        (status = 429, description = "rate_limited"),
    )
)]
pub async fn signup(
    State(state): State<AppState>,
    peer: Peer,
    headers: HeaderMap,
    ApiJson(req): ApiJson<SignupRequest>,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1], Json<Me>), ApiError> {
    let key = format!("signup-ip:{}", ip(&state, &headers, peer));
    state
        .rate_limiter
        .check(&key, 10, HOUR, Instant::now())
        .map_err(ApiError::rate_limited)?;

    let email = req.email.trim().to_string();
    let display_name = req.display_name.trim().to_string();
    let mut tx = db::app_tx(&state.pool).await?;

    let mut fields = BTreeMap::new();
    if !email.contains('@') || email.chars().count() > 254 {
        fields.insert("email", "invalid");
    }
    match req.password.chars().count() {
        0..10 => fields.insert("password", "too_short"),
        10..=128 => None,
        _ => fields.insert("password", "too_long"),
    };
    validate_profile(
        &mut tx,
        &mut fields,
        Some(&display_name),
        Some(&req.locale),
        Some(&req.base_currency),
        Some(&req.timezone),
    )
    .await?;
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }

    if invites::redeem(&mut tx, &req.invite_code).await?.is_none() {
        return Err(ApiError::bad_request("invite_invalid"));
    }
    let password = req.password;
    let password_hash = blocking(move || password::hash(&password)).await?;
    let user_id = users::insert(
        &mut tx,
        &NewUser {
            email: Some(&email),
            password_hash: Some(&password_hash),
            display_name: &display_name,
            locale: &req.locale,
            base_currency: &req.base_currency,
            timezone: &req.timezone,
        },
    )
    .await
    .map_err(|e| match e.as_database_error() {
        Some(d) if d.is_unique_violation() => ApiError::conflict("email_in_use"),
        _ => e.into(),
    })?;
    let token = session::create(&mut tx, user_id, user_agent(&headers)).await?;
    let me = users::me(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        [(header::SET_COOKIE, session::cookie(&token))],
        Json(me),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    email: String,
    password: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Signed in; session cookie set", body = Me),
        (status = 401, description = "invalid_credentials"),
        (status = 429, description = "rate_limited"),
    )
)]
pub async fn login(
    State(state): State<AppState>,
    peer: Peer,
    headers: HeaderMap,
    ApiJson(req): ApiJson<LoginRequest>,
) -> Result<([(header::HeaderName, HeaderValue); 1], Json<Me>), ApiError> {
    let now = Instant::now();
    let ip_key = format!("login-ip:{}", ip(&state, &headers, peer));
    state
        .rate_limiter
        .check(&ip_key, 20, QUARTER_HOUR, now)
        .map_err(ApiError::rate_limited)?;
    let email = req.email.trim().to_string();
    let email_key = format!("login-email:{}", email.to_lowercase());
    // Counted before the slow verify, so a parallel burst cannot slip past the limit.
    state
        .rate_limiter
        .check(&email_key, 5, QUARTER_HOUR, now)
        .map_err(ApiError::rate_limited)?;

    let mut tx = db::app_tx(&state.pool).await?;
    let found = users::credentials(&mut tx, &email).await?;
    let password = req.password;
    // An unknown email is checked against a dummy hash so both failures take the same time.
    let verified = match found {
        Some((id, hash)) => blocking(move || password::verify(&password, &hash))
            .await?
            .then_some(id),
        None => {
            blocking(move || password::verify_dummy(&password)).await?;
            None
        }
    };
    let Some(user_id) = verified else {
        return Err(invalid_credentials());
    };
    let token = session::create(&mut tx, user_id, user_agent(&headers)).await?;
    let me = users::me(&mut tx, user_id).await?;
    tx.commit().await?;
    state.rate_limiter.reset(&email_key);
    Ok(([(header::SET_COOKIE, session::cookie(&token))], Json(me)))
}

fn invalid_credentials() -> ApiError {
    ApiError {
        status: StatusCode::UNAUTHORIZED,
        ..ApiError::bad_request("invalid_credentials")
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    responses((status = 204, description = "Session deleted, cookie cleared"), (status = 401, description = "Not signed in"))
)]
pub async fn logout(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1]), ApiError> {
    let mut tx = db::app_tx(&state.pool).await?;
    db::sessions::delete(&mut tx, user.session_id).await?;
    tx.commit().await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session::clear_cookie())],
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout-all",
    responses((status = 204, description = "Every session of the user deleted, cookie cleared"), (status = 401, description = "Not signed in"))
)]
pub async fn logout_all(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1]), ApiError> {
    let mut tx = db::app_tx(&state.pool).await?;
    db::sessions::delete_all(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session::clear_cookie())],
    ))
}
