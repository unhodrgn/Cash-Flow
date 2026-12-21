use axum::{
    extract::{FromRequestParts, OptionalFromRequestParts},
    http::{HeaderMap, HeaderValue, header, request::Parts},
};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{ApiError, AppState, db, db::sessions};

pub const COOKIE_NAME: &str = "cashflow_session";

/// Server-side session lifetime is 30 days (SQL); the cookie lives the 400-day browser maximum.
pub fn cookie(token: &str) -> HeaderValue {
    format!("{COOKIE_NAME}={token}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=34560000")
        .parse()
        .expect("hex token is a valid header value")
}

pub fn clear_cookie() -> HeaderValue {
    format!("{COOKIE_NAME}=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0")
        .parse()
        .expect("constant cookie")
}

/// Value of the request cookie `name`, from any `Cookie` header.
pub(crate) fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(name)?.strip_prefix('='))
}

/// Stores a new session for `user_id`; returns the hex token for the cookie.
pub async fn create(
    tx: &mut PgConnection,
    user_id: Uuid,
    user_agent: Option<&str>,
) -> sqlx::Result<String> {
    let (token, hash) = super::token::generate();
    sessions::insert(tx, user_id, &hash, user_agent).await?;
    Ok(token)
}

/// The signed-in user, from the session cookie; otherwise `401 unauthenticated`.
/// As `Option<CurrentUser>`: `None` when there is no valid session.
pub struct CurrentUser {
    pub id: Uuid,
    pub session_id: Uuid,
}

impl OptionalFromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Option<Self>, ApiError> {
        let Some(hash) = cookie_value(&parts.headers, COOKIE_NAME).and_then(super::token::hash)
        else {
            return Ok(None);
        };
        let mut tx = db::app_tx(&state.pool).await?;
        let found = sessions::touch(&mut tx, &hash).await?;
        tx.commit().await?;
        Ok(found.map(|(session_id, id)| CurrentUser { id, session_id }))
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        <Self as OptionalFromRequestParts<AppState>>::from_request_parts(parts, state)
            .await?
            .ok_or_else(ApiError::unauthenticated)
    }
}
