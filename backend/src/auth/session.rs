use axum::{
    extract::FromRequestParts,
    http::{HeaderValue, header, request::Parts},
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
    HeaderValue::from_static("cashflow_session=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0")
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
pub struct CurrentUser {
    pub id: Uuid,
    pub session_id: Uuid,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let hash = parts
            .headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .find_map(|c| c.trim().strip_prefix("cashflow_session="))
            .and_then(super::token::hash)
            .ok_or_else(ApiError::unauthenticated)?;
        let mut tx = db::app_tx(&state.pool).await?;
        let (session_id, id) = sessions::touch(&mut tx, &hash)
            .await?
            .ok_or_else(ApiError::unauthenticated)?;
        tx.commit().await?;
        Ok(CurrentUser { id, session_id })
    }
}
