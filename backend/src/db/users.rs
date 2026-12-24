use serde::Serialize;
use sqlx::{FromRow, PgConnection};
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema, FromRow)]
pub struct Me {
    pub id: Uuid,
    pub email: Option<String>,
    pub email_verified: bool,
    pub display_name: String,
    pub locale: String,
    pub base_currency: String,
    pub timezone: String,
    pub daily_reminder_enabled: bool,
    pub daily_reminder_hour: i16,
    pub has_password: bool,
    /// OAuth providers linked to the account (`google`, `kakao`).
    pub identities: Vec<String>,
}

pub async fn me(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<Me> {
    sqlx::query_as!(
        Me,
        r#"SELECT u.id, u.email::text AS "email?", u.email_verified, u.display_name, u.locale,
                  u.base_currency::text AS "base_currency!", u.timezone,
                  u.daily_reminder_enabled, u.daily_reminder_hour,
                  u.password_hash IS NOT NULL AS "has_password!",
                  ARRAY(SELECT provider FROM oauth_identities WHERE user_id = u.id ORDER BY provider) AS "identities!"
           FROM users u WHERE u.id = $1"#,
        id,
    )
    .fetch_one(tx)
    .await
}

/// `None` leaves a column unchanged.
#[allow(clippy::too_many_arguments)]
pub async fn update_profile(
    tx: &mut PgConnection,
    id: Uuid,
    display_name: Option<&str>,
    locale: Option<&str>,
    base_currency: Option<&str>,
    timezone: Option<&str>,
    daily_reminder_enabled: Option<bool>,
    daily_reminder_hour: Option<i16>,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE users SET display_name = COALESCE($2, display_name), locale = COALESCE($3, locale),
                base_currency = COALESCE($4::text, base_currency::text)::char(3),
                timezone = COALESCE($5, timezone),
                daily_reminder_enabled = COALESCE($6, daily_reminder_enabled),
                daily_reminder_hour = COALESCE($7, daily_reminder_hour)
         WHERE id = $1 AND deleted_at IS NULL",
        id,
        display_name,
        locale,
        base_currency,
        timezone,
        daily_reminder_enabled,
        daily_reminder_hour,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub struct NewUser<'a> {
    pub email: Option<&'a str>,
    pub email_verified: bool,
    pub password_hash: Option<&'a str>,
    pub display_name: &'a str,
    pub locale: &'a str,
    pub base_currency: &'a str,
    pub timezone: &'a str,
}

/// A duplicate email (any case) fails with a unique violation.
pub async fn insert(tx: &mut PgConnection, u: &NewUser<'_>) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        "INSERT INTO users (email, email_verified, password_hash, display_name, locale, base_currency, timezone)
         VALUES ($1::text::citext, $2, $3, $4, $5, $6, $7) RETURNING id",
        u.email,
        u.email_verified,
        u.password_hash,
        u.display_name,
        u.locale,
        u.base_currency,
        u.timezone,
    )
    .fetch_one(tx)
    .await
}

/// (id, password hash) of a live user with a password.
pub async fn credentials(
    tx: &mut PgConnection,
    email: &str,
) -> sqlx::Result<Option<(Uuid, String)>> {
    let row = sqlx::query!(
        r#"SELECT id, password_hash AS "password_hash!" FROM users
           WHERE email = $1::text::citext AND password_hash IS NOT NULL AND deleted_at IS NULL"#,
        email,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| (r.id, r.password_hash)))
}

/// `(id, locale)` of any live user with this email, including OAuth-only accounts.
pub async fn find_live_by_email(
    tx: &mut PgConnection,
    email: &str,
) -> sqlx::Result<Option<(Uuid, String)>> {
    let row = sqlx::query!(
        "SELECT id, locale FROM users WHERE email = $1::text::citext AND deleted_at IS NULL",
        email,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| (r.id, r.locale)))
}

pub async fn mark_email_verified(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE users SET email_verified = true WHERE id = $1 AND deleted_at IS NULL",
        user_id,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn set_password_and_verify(
    tx: &mut PgConnection,
    user_id: Uuid,
    password_hash: &str,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE users SET password_hash = $2, email_verified = true
         WHERE id = $1 AND deleted_at IS NULL",
        user_id,
        password_hash,
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn currency_exists(tx: &mut PgConnection, code: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM currencies WHERE code = $1) AS "exists!""#,
        code,
    )
    .fetch_one(tx)
    .await
}

pub async fn timezone_exists(tx: &mut PgConnection, name: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1) AS "exists!""#,
        name,
    )
    .fetch_one(tx)
    .await
}

/// Holds the user's row until commit, so one user's saves run one after another.
pub async fn lock(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<()> {
    sqlx::query!(
        "SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE",
        user_id,
    )
    .fetch_one(tx)
    .await?;
    Ok(())
}

/// Locks a live user row until commit, returning `false` if deleted or missing.
pub async fn lock_if_live(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<bool> {
    let row = sqlx::query!(
        "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
        user_id,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.is_some())
}

/// Today's date in the user's time zone.
pub async fn today(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<Date> {
    sqlx::query_scalar!(
        r#"SELECT (now() AT TIME ZONE timezone)::date AS "today!" FROM users WHERE id = $1"#,
        user_id,
    )
    .fetch_one(tx)
    .await
}

/// `None` if the user is gone/deleted; `Some(None)` for an OAuth-only account.
pub async fn password_hash(
    tx: &mut PgConnection,
    id: Uuid,
) -> sqlx::Result<Option<Option<String>>> {
    let row = sqlx::query!(
        "SELECT password_hash FROM users WHERE id = $1 AND deleted_at IS NULL",
        id,
    )
    .fetch_optional(tx)
    .await?;
    Ok(row.map(|r| r.password_hash))
}

/// Permanently deletes `user_id` and every row they own. Must run inside `user_tx(pool, user_id)`.
pub async fn delete_account(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<()> {
    sqlx::query_scalar!("SELECT delete_user_account($1)", user_id)
        .fetch_one(tx)
        .await?;
    Ok(())
}
