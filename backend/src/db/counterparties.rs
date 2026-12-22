use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
pub struct Counterparty {
    pub id: Uuid,
    pub name: String,
}

pub async fn insert(tx: &mut PgConnection, user_id: Uuid, name: &str) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        "INSERT INTO counterparties (user_id, name) VALUES ($1, $2) RETURNING id",
        user_id,
        name,
    )
    .fetch_one(tx)
    .await
}

pub async fn list(tx: &mut PgConnection) -> sqlx::Result<Vec<Counterparty>> {
    sqlx::query_as!(
        Counterparty,
        "SELECT id, name FROM counterparties ORDER BY name, id"
    )
    .fetch_all(tx)
    .await
}

pub async fn exists(tx: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM counterparties WHERE id = $1) AS "exists!""#,
        id,
    )
    .fetch_one(tx)
    .await
}
