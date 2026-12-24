use sqlx::PgConnection;
use uuid::Uuid;

pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    token_hash: &[u8; 32],
    user_agent: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query!(
        "INSERT INTO sessions (user_id, token_hash, expires_at, last_seen_at, user_agent)
         VALUES ($1, $2, now() + interval '30 days', now(), $3)",
        user_id,
        token_hash.as_slice(),
        user_agent,
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// (session id, user id) of a live session of a live user. Slides the expiry when last used over an hour ago.
pub async fn touch(
    tx: &mut PgConnection,
    token_hash: &[u8; 32],
) -> sqlx::Result<Option<(Uuid, Uuid)>> {
    let found = sqlx::query!(
        "SELECT s.id, s.user_id FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.expires_at > now() AND u.deleted_at IS NULL",
        token_hash.as_slice(),
    )
    .fetch_optional(&mut *tx)
    .await?
    .map(|r| (r.id, r.user_id));
    if let Some((id, _)) = found {
        sqlx::query!(
            "UPDATE sessions SET last_seen_at = now(), expires_at = now() + interval '30 days'
             WHERE id = $1 AND last_seen_at < now() - interval '1 hour'",
            id,
        )
        .execute(tx)
        .await?;
    }
    Ok(found)
}

pub async fn delete(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<()> {
    sqlx::query!("DELETE FROM sessions WHERE id = $1", id)
        .execute(tx)
        .await?;
    Ok(())
}

pub async fn delete_all(tx: &mut PgConnection, user_id: Uuid) -> sqlx::Result<()> {
    sqlx::query!("DELETE FROM sessions WHERE user_id = $1", user_id)
        .execute(tx)
        .await?;
    Ok(())
}

pub async fn prune_expired(tx: &mut PgConnection) -> sqlx::Result<u64> {
    let res = sqlx::query!("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(tx)
        .await?;
    Ok(res.rows_affected())
}
