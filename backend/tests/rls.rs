mod common;

use cashflow_api::db::{app_tx, user_tx};
use common::app_pool;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (display_name, locale, base_currency, timezone)
         VALUES ($1, 'en', 'USD', 'UTC') RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A view reads as its owner, past RLS, unless it is `security_invoker`.
#[sqlx::test]
async fn cash_flow_lines_are_isolated(pool: PgPool) {
    let state = common::state(&pool).await;
    let a = common::User::new(&state, &pool, "a@x.com").await;
    let b = common::User::new(&state, &pool, "b@x.com").await;
    let bank = a.bank().await;
    a.saved(common::lunch(&bank, common::krw(9500))).await;
    for (user, lines) in [(&a, 1), (&b, 0)] {
        let id = common::uuid(&user.get("/api/v1/me").await["id"]);
        let mut tx = user_tx(&state.pool, id).await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM cash_flow_lines")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, lines);
    }
}

fn sqlstate(e: sqlx::Error) -> String {
    e.as_database_error()
        .and_then(|d| d.code().map(|c| c.to_string()))
        .unwrap_or_default()
}

#[sqlx::test]
async fn rls_isolates_users(pool: PgPool) {
    let (a, b) = (user(&pool, "A").await, user(&pool, "B").await);
    let app = app_pool(&pool).await;

    let mut tx = user_tx(&app, a).await.unwrap();
    sqlx::query("INSERT INTO counterparties (user_id, name) VALUES ($1, 'mine')")
        .bind(a)
        .execute(&mut *tx)
        .await
        .unwrap();
    // A sees its own row, so an always-false policy cannot pass this test.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM counterparties")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 1);
    tx.commit().await.unwrap();

    let mut tx = user_tx(&app, b).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM counterparties")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let updated = sqlx::query("UPDATE counterparties SET name = 'x'")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(updated, 0);
    let err = sqlx::query("INSERT INTO counterparties (user_id, name) VALUES ($1, 'theft')")
        .bind(a)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(err), "42501");

    let mut tx = app_tx(&app).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM counterparties")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test]
async fn app_role_cannot_bypass_rls(pool: PgPool) {
    let (a, b) = (user(&pool, "A").await, user(&pool, "B").await);
    sqlx::query("INSERT INTO counterparties (user_id, name) VALUES ($1, 'mine')")
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();

    let app = app_pool(&pool).await;
    let mut tx = user_tx(&app, b).await.unwrap();
    sqlx::query("SET LOCAL row_security = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    let err = sqlx::query("SELECT * FROM counterparties")
        .fetch_all(&mut *tx)
        .await
        .unwrap_err();
    // 42501 is also plain "permission denied", so check the message too.
    assert!(err.to_string().contains("row-level security"), "{err}");
    assert_eq!(sqlstate(err), "42501");
}

#[sqlx::test]
async fn app_role_has_auth_grants(pool: PgPool) {
    let app = app_pool(&pool).await;
    let mut tx = app_tx(&app).await.unwrap();
    let uid: Uuid = sqlx::query_scalar(
        "INSERT INTO users (display_name, locale, base_currency, timezone)
         VALUES ('U', 'en', 'USD', 'UTC') RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, expires_at, last_seen_at)
         VALUES (gen_random_uuid(), $1, '\\x01', now(), now())",
    )
    .bind(uid)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invites (id, code_hash, max_uses, expires_at)
         VALUES (gen_random_uuid(), '\\x02', 1, now())",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO oauth_identities (id, user_id, provider, provider_user_id)
         VALUES (gen_random_uuid(), $1, 'google', 'g1')",
    )
    .bind(uid)
    .execute(&mut *tx)
    .await
    .unwrap();
    for sql in [
        "SELECT count(*) FROM users",
        "SELECT count(*) FROM sessions",
        "SELECT count(*) FROM invites",
        "SELECT count(*) FROM oauth_identities",
    ] {
        let n: i64 = sqlx::query_scalar(sql).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(n, 1, "{sql}");
    }
}

#[sqlx::test]
async fn reset_role_cannot_escape_rls(pool: PgPool) {
    let (a, b) = (user(&pool, "A").await, user(&pool, "B").await);
    sqlx::query("INSERT INTO counterparties (user_id, name) VALUES ($1, 'mine')")
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();

    let app = app_pool(&pool).await;
    let mut tx = user_tx(&app, b).await.unwrap();
    sqlx::query("RESET ROLE").execute(&mut *tx).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM counterparties")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let err = sqlx::query("SET ROLE cashflow")
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(err), "42501");
}

#[sqlx::test]
async fn app_role_is_not_privileged(pool: PgPool) {
    let app = app_pool(&pool).await;
    let row: (bool, bool, String) = sqlx::query_as(
        "SELECT rolsuper, rolbypassrls, current_user::text FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&app)
    .await
    .unwrap();
    assert_eq!(row, (false, false, "cashflow_app".to_string()));
}

/// Every `public` table with a `user_id`, except the auth tables (Decision 2: no RLS), and whether it has
/// ENABLE + FORCE row security, the `user_isolation` policy and all four grants to `cashflow_app`
/// (`audit_log`: only SELECT and INSERT).
async fn user_tables(conn: &mut sqlx::PgConnection) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT c.relname::text,
                c.relrowsecurity AND c.relforcerowsecurity
                AND EXISTS (SELECT 1 FROM pg_policies p
                            WHERE p.schemaname = 'public' AND p.tablename = c.relname
                              AND p.policyname = 'user_isolation')
                AND has_table_privilege('cashflow_app', c.oid, 'SELECT')
                AND has_table_privilege('cashflow_app', c.oid, 'INSERT')
                AND has_table_privilege('cashflow_app', c.oid, 'UPDATE') = (c.relname <> 'audit_log')
                AND has_table_privilege('cashflow_app', c.oid, 'DELETE') = (c.relname <> 'audit_log')
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'user_id' AND NOT a.attisdropped
         WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p')
           AND c.relname NOT IN ('sessions', 'oauth_identities')
         ORDER BY 1",
    )
    .fetch_all(conn)
    .await
    .unwrap()
}

#[sqlx::test]
async fn every_user_owned_table_has_rls(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        user_tables(&mut tx).await,
        [
            "accounts",
            "ai_usage",
            "audit_log",
            "bill_occurrences",
            "budgets",
            "counterparties",
            "entries",
            "entry_links",
            "fx_overrides",
            "notifications",
            "postings",
            "recurring_bills",
            "user_categories"
        ]
        .map(|t| (t.to_string(), true))
    );

    // The guard catches a new table that forgets RLS (rolled back with the transaction).
    sqlx::query("CREATE TABLE rls_probe (user_id uuid)")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(
        user_tables(&mut tx)
            .await
            .contains(&("rls_probe".to_string(), false))
    );
}
