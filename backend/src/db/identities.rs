use sqlx::PgConnection;
use uuid::Uuid;

/// The user an identity belongs to.
pub async fn owner(
    tx: &mut PgConnection,
    provider: &str,
    provider_user_id: &str,
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!(
        "SELECT user_id FROM oauth_identities WHERE provider = $1 AND provider_user_id = $2",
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
