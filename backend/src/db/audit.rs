use sqlx::PgConnection;
use uuid::Uuid;

use super::entries::EntryView;

/// `action` is `edit` or `void`.
pub async fn insert(
    tx: &mut PgConnection,
    user_id: Uuid,
    entry_id: Uuid,
    action: &str,
    before: &EntryView,
    after: &EntryView,
) -> sqlx::Result<()> {
    let json = |view| serde_json::to_string(view).expect("a view serializes");
    sqlx::query!(
        "INSERT INTO audit_log (user_id, entry_id, action, before, after)
         VALUES ($1, $2, $3, $4::text::jsonb, $5::text::jsonb)",
        user_id,
        entry_id,
        action,
        json(before),
        json(after),
    )
    .execute(tx)
    .await?;
    Ok(())
}
