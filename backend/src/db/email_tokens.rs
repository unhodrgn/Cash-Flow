//! One-time hashed tokens for email verification and password reset (decision 0014).

use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    VerifyEmail,
    ResetPassword,
}

impl TokenKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VerifyEmail => "verify_email",
            Self::ResetPassword => "reset_password",
        }
    }

    pub fn ttl_seconds(self) -> i64 {
        match self {
            Self::VerifyEmail => 24 * 3600,
            Self::ResetPassword => 30 * 60,
        }
    }
}

/// Invalidates prior unused tokens of the same `(user_id, kind)` and stores `token_hash`.
pub async fn replace_unused(
    tx: &mut PgConnection,
    user_id: Uuid,
    kind: TokenKind,
    token_hash: &[u8; 32],
) -> sqlx::Result<()> {
    invalidate_unused(tx, user_id, kind).await?;
    sqlx::query!(
        "INSERT INTO email_tokens (user_id, kind, token_hash, expires_at)
         VALUES ($1, $2, $3, now() + ($4::bigint * interval '1 second'))",
        user_id,
        kind.as_str(),
        token_hash.as_slice(),
        kind.ttl_seconds(),
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// Atomically marks a valid unused token as used and returns its live `user_id`.
pub async fn consume(
    tx: &mut PgConnection,
    kind: TokenKind,
    token_hash: &[u8; 32],
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!(
        "UPDATE email_tokens t
         SET used_at = now()
         FROM users u
         WHERE t.token_hash = $1
           AND t.kind = $2
           AND t.used_at IS NULL
           AND t.expires_at > now()
           AND u.id = t.user_id
           AND u.deleted_at IS NULL
         RETURNING t.user_id",
        token_hash.as_slice(),
        kind.as_str(),
    )
    .fetch_optional(tx)
    .await
}

pub async fn invalidate_unused(
    tx: &mut PgConnection,
    user_id: Uuid,
    kind: TokenKind,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE email_tokens SET used_at = now()
         WHERE user_id = $1 AND kind = $2 AND used_at IS NULL",
        user_id,
        kind.as_str(),
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn delete_by_hash(tx: &mut PgConnection, token_hash: &[u8; 32]) -> sqlx::Result<()> {
    sqlx::query!(
        "DELETE FROM email_tokens WHERE token_hash = $1",
        token_hash.as_slice(),
    )
    .execute(tx)
    .await?;
    Ok(())
}
