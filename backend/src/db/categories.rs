use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::{Kind, categories::DEFAULT_CATEGORIES};

#[derive(Serialize, ToSchema)]
pub struct Category {
    pub key: String,
    /// `income` or `expense`.
    pub kind: String,
    pub parent_key: Option<String>,
    /// Null for a default category that keeps its translated name.
    pub name: Option<String>,
    /// Only hides it from the pickers; entries may still use it.
    pub archived: bool,
}

/// The defaults in code order, with the user's changes, then the user's own, oldest first.
pub async fn list(tx: &mut PgConnection) -> sqlx::Result<Vec<Category>> {
    let mut saved = sqlx::query_as!(
        Category,
        "SELECT key, kind, parent_key, name, archived FROM user_categories
         ORDER BY created_at, key",
    )
    .fetch_all(tx)
    .await?;
    let mut all = Vec::with_capacity(DEFAULT_CATEGORIES.len() + saved.len());
    for default in DEFAULT_CATEGORIES {
        let change = saved
            .iter()
            .position(|c| c.key == default.key)
            .map(|i| saved.remove(i));
        let (name, archived) = change.map_or((None, false), |c| (c.name, c.archived));
        all.push(Category {
            key: default.key.into(),
            kind: default.kind.as_str().into(),
            parent_key: default.parent.map(Into::into),
            name,
            archived,
        });
    }
    all.append(&mut saved);
    Ok(all)
}

/// Searches the list, so an unchecked key never reaches SQL.
pub async fn find(tx: &mut PgConnection, kind: Kind, key: &str) -> sqlx::Result<Option<Category>> {
    let mut all = list(tx).await?.into_iter();
    Ok(all.find(|c| c.kind == kind.as_str() && c.key == key))
}

/// Adds a category, or changes the name and `archived` of a saved or default one.
/// A second open category of the same kind and name violates `user_categories_name_key`.
pub async fn save(tx: &mut PgConnection, user_id: Uuid, c: &Category) -> sqlx::Result<()> {
    sqlx::query!(
        "INSERT INTO user_categories (user_id, key, kind, parent_key, name, archived)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (user_id, key)
         DO UPDATE SET name = EXCLUDED.name, archived = EXCLUDED.archived",
        user_id,
        c.key,
        c.kind,
        c.parent_key,
        c.name,
        c.archived,
    )
    .execute(tx)
    .await?;
    Ok(())
}
