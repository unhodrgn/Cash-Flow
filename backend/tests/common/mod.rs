use sqlx::{PgPool, postgres::PgPoolOptions};

/// Pool logged in as `cashflow_app`, on the same per-test database as `owner`.
/// The ALTER lives here (not in a migration, which must hold no password) so CI needs no extra step.
pub async fn app_pool(owner: &PgPool) -> PgPool {
    // Roles are cluster-wide and parallel tests race ("tuple concurrently updated"); retry.
    let mut attempt = 0;
    while let Err(e) = sqlx::query("ALTER ROLE cashflow_app LOGIN PASSWORD 'cashflow_app'")
        .execute(owner)
        .await
    {
        attempt += 1;
        assert!(attempt < 20, "{e}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let options = owner
        .connect_options()
        .as_ref()
        .clone()
        .username("cashflow_app")
        .password("cashflow_app");
    PgPoolOptions::new().connect_with(options).await.unwrap()
}
