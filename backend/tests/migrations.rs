use sqlx::PgPool;

#[sqlx::test]
async fn currencies_are_seeded(pool: PgPool) {
    let rows: Vec<(String, i16)> =
        sqlx::query_as("SELECT code::text, minor_unit FROM currencies ORDER BY code")
            .fetch_all(&pool)
            .await
            .unwrap();

    let expected =
        [("CNY", 2), ("KRW", 0), ("USD", 2), ("VND", 0)].map(|(c, m)| (c.to_string(), m));
    assert_eq!(rows, expected);
}
