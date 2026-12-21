use sqlx::PgConnection;
use uuid::Uuid;

/// The user an identity belongs to: `None` for an unknown identity, `Some(None)` when its user is deleted.
pub async fn owner(
    tx: &mut PgConnection,
    provider: &str,
    provider_user_id: &str,
) -> sqlx::Result<Option<Option<Uuid>>> {
    sqlx::query_scalar!(
        r#"SELECT u.id AS "id?" FROM oauth_identities i
           LEFT JOIN users u ON u.id = i.user_id AND u.deleted_at IS NULL
           WHERE i.provider = $1 AND i.provider_user_id = $2"#,
        provider,
        provider_user_id,
    )
    .fetch_optional(tx)
    .await
}

/// An identity linked to another user fails with a unique violation.
pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    provider: &str,
    provider_user_id: &str,
    email: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query!(
        "INSERT INTO oauth_identities (user_id, provider, provider_user_id, email)
         VALUES ($1, $2, $3, $4::text::citext)",
        user_id,
        provider,
        provider_user_id,
        email,
    )
    .execute(tx)
    .await?;
    Ok(())
}
