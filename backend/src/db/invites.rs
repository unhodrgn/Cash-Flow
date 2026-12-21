use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::token;

/// Uses one slot of the invite in a single statement, so two concurrent redemptions of the last
/// slot cannot both succeed. `None`: unknown, used up or expired.
pub async fn redeem(tx: &mut PgConnection, code: &str) -> sqlx::Result<Option<Uuid>> {
    let Some(hash) = token::hash(code) else {
        return Ok(None);
    };
    sqlx::query_scalar!(
        "UPDATE invites SET used_count = used_count + 1
         WHERE code_hash = $1 AND used_count < max_uses AND expires_at > now() RETURNING id",
        hash.as_slice(),
    )
    .fetch_optional(tx)
    .await
}

/// Stores a new invite; returns its code.
pub async fn create(tx: &mut PgConnection, max_uses: i32, days: i32) -> sqlx::Result<String> {
    let (code, hash) = token::generate();
    sqlx::query!(
        "INSERT INTO invites (code_hash, max_uses, expires_at)
         VALUES ($1, $2, now() + make_interval(days => $3))",
        hash.as_slice(),
        max_uses,
        days,
    )
    .execute(tx)
    .await?;
    Ok(code)
}
