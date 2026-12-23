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
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::ApiJson,
};

pub(crate) const LOCALES: [&str; 4] = ["vi", "ko", "en", "zh"];
const QUARTER_HOUR: Duration = Duration::from_secs(15 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);

// Absent when the router runs without `into_make_service_with_connect_info` (tests).
pub(crate) type Peer = Option<Extension<ConnectInfo<SocketAddr>>>;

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

/// 10 sign-ups per IP per hour, for password and OAuth sign-up alike.
pub(crate) fn check_signup_ip(
    state: &AppState,
    headers: &HeaderMap,
    peer: Peer,
) -> Result<(), ApiError> {
    let key = format!("signup-ip:{}", ip(state, headers, peer));
    state
        .rate_limiter
        .check(&key, 10, HOUR, Instant::now())
        .map_err(ApiError::rate_limited)
}

/// 20 account deletions per IP and 5 per user per 15 minutes; returns the per-user key to reset on success.
pub(crate) fn check_delete_rate_limit(
    state: &AppState,
    headers: &HeaderMap,
    peer: Peer,
    user_id: uuid::Uuid,
) -> Result<String, ApiError> {
    let now = Instant::now();
    let ip_key = format!("delete-ip:{}", ip(state, headers, peer));
    state
        .rate_limiter
        .check(&ip_key, 20, QUARTER_HOUR, now)
        .map_err(ApiError::rate_limited)?;
    let user_key = format!("delete-user:{user_id}");
    state
        .rate_limiter
        .check(&user_key, 5, QUARTER_HOUR, now)
        .map_err(ApiError::rate_limited)?;
    Ok(user_key)
}

/// Argon2 is CPU-bound; keep it off the async workers, at most one call per permit.
pub(crate) async fn blocking<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    // Owned and moved into the task: a dropped request must not free the permit while argon2 still runs.
    let permit = state
        .argon2
        .clone()
        .acquire_owned()
        .await
        .expect("never closed");
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "blocking task failed");
        ApiError::internal()
    })
}

/// The rules for a name shown to people; `name` must already be trimmed.
pub(crate) fn check_name(
    fields: &mut BTreeMap<&'static str, &'static str>,
    field: &'static str,
    name: &str,
) {
    if name.is_empty() {
        fields.insert(field, "required");
    } else if name.contains('\0') {
        fields.insert(field, "invalid");
    } else if name.chars().count() > 50 {
        fields.insert(field, "too_long");
    }
}

/// Checks the profile fields that are `Some`; `display_name` must already be trimmed.
/// A NUL byte is `invalid` anywhere: Postgres text cannot hold one.
pub(crate) async fn validate_profile(
    tx: &mut PgConnection,
    fields: &mut BTreeMap<&'static str, &'static str>,
    display_name: Option<&str>,
    locale: Option<&str>,
    base_currency: Option<&str>,
    timezone: Option<&str>,
) -> sqlx::Result<()> {
    if let Some(name) = display_name {
        check_name(fields, "display_name", name);
    }
    if locale.is_some_and(|l| !LOCALES.contains(&l)) {
        fields.insert("locale", "invalid");
    }
    if let Some(code) = base_currency
        && (code.contains('\0') || !users::currency_exists(tx, code).await?)
    {
        fields.insert("base_currency", "invalid");
    }
    if let Some(name) = timezone
        && (name.contains('\0') || !users::timezone_exists(tx, name).await?)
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
        JsonBodyErrors,
        InternalError,
        (status = 201, description = "Account created; session cookie set", body = Me),
        (status = 400, description = "invite_invalid or invalid_body", body = ErrorBody),
        (status = 409, description = "email_in_use", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
        (status = 429, description = "rate_limited", body = ErrorBody),
    )
)]
pub async fn signup(
    State(state): State<AppState>,
    peer: Peer,
    headers: HeaderMap,
    ApiJson(req): ApiJson<SignupRequest>,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1], Json<Me>), ApiError> {
    check_signup_ip(&state, &headers, peer)?;

    let email = req.email.trim().to_string();
    let display_name = req.display_name.trim().to_string();
    let mut fields = BTreeMap::new();
    if !email.contains('@') || email.contains('\0') || email.chars().count() > 254 {
        fields.insert("email", "invalid");
    }
    match req.password.chars().count() {
        0..10 => fields.insert("password", "too_short"),
        10..=128 => None,
        _ => fields.insert("password", "too_long"),
    };
    // Hashed before the transaction, so argon2 holds neither a pooled connection nor the invite lock.
    let password_hash = if fields.contains_key("password") {
        None
    } else {
        let password = req.password;
        Some(blocking(&state, move || password::hash(&password)).await?)
    };

    let mut tx = db::app_tx(&state.pool).await?;
    validate_profile(
        &mut tx,
        &mut fields,
        Some(&display_name),
        Some(&req.locale),
        Some(&req.base_currency),
        Some(&req.timezone),
    )
    .await?;
    let Some(password_hash) = password_hash.filter(|_| fields.is_empty()) else {
        return Err(ApiError::validation(fields));
    };

    if invites::redeem(&mut tx, &req.invite_code).await?.is_none() {
        return Err(ApiError::bad_request("invite_invalid"));
    }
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
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "Signed in; session cookie set", body = Me),
        (status = 401, description = "invalid_credentials", body = ErrorBody),
        (status = 429, description = "rate_limited", body = ErrorBody),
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
    // Longer than sign-up allows, so it cannot match; never a limiter key, or huge emails would fill memory.
    let too_long = email.chars().count() > 254;
    let email_key = format!("login-email:{}", email.to_lowercase());
    // Counted before the slow verify, so a parallel burst cannot slip past the limit.
    if !too_long {
        state
            .rate_limiter
            .check(&email_key, 5, QUARTER_HOUR, now)
            .map_err(ApiError::rate_limited)?;
    }

    // A NUL byte cannot match a stored email (and Postgres would reject it), so it is an unknown email.
    let found = if too_long || email.contains('\0') {
        None
    } else {
        // Its own transaction, ended before the slow verify, so no connection is held through argon2.
        let mut tx = db::app_tx(&state.pool).await?;
        let found = users::credentials(&mut tx, &email).await?;
        tx.commit().await?;
        found
    };
    let password = req.password;
    // An unknown email is checked against a dummy hash so both failures take the same time.
    let verified = match found {
        Some((id, hash)) => blocking(&state, move || password::verify(&password, &hash))
            .await?
            .then_some(id),
        None => {
            blocking(&state, move || password::verify_dummy(&password)).await?;
            None
        }
    };
    let Some(user_id) = verified else {
        return Err(ApiError::unauthorized("invalid_credentials"));
    };
    let mut tx = db::app_tx(&state.pool).await?;
    let token = session::create(&mut tx, user_id, user_agent(&headers)).await?;
    let me = users::me(&mut tx, user_id).await?;
    tx.commit().await?;
    state.rate_limiter.reset(&email_key);
    Ok(([(header::SET_COOKIE, session::cookie(&token))], Json(me)))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    responses(
        (status = 204, description = "Session deleted if it was valid; cookie always cleared"),
        InternalError,
    )
)]
pub async fn logout(
    State(state): State<AppState>,
    user: Option<CurrentUser>,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1]), ApiError> {
    if let Some(user) = user {
        let mut tx = db::app_tx(&state.pool).await?;
        db::sessions::delete(&mut tx, user.session_id).await?;
        tx.commit().await?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session::clear_cookie())],
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout-all",
    responses(
        (status = 204, description = "Every session of the user deleted if the session was valid; cookie always cleared"),
        InternalError,
    )
)]
pub async fn logout_all(
    State(state): State<AppState>,
    user: Option<CurrentUser>,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1]), ApiError> {
    if let Some(user) = user {
        let mut tx = db::app_tx(&state.pool).await?;
        db::sessions::delete_all(&mut tx, user.id).await?;
        tx.commit().await?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session::clear_cookie())],
    ))
}
