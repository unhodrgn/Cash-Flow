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
    sqlx::query(
        "INSERT INTO email_tokens (id, user_id, kind, token_hash, expires_at)
         VALUES (gen_random_uuid(), $1, 'verify_email', '\\x03', now() + interval '1 day')",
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
        "SELECT count(*) FROM email_tokens",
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

/// Definer functions run as the owner, past RLS: a pinned `search_path`, and nothing for PUBLIC.
#[sqlx::test]
async fn definer_functions_are_locked_down(pool: PgPool) {
    let functions: Vec<(String, bool)> = sqlx::query_as(
        "SELECT proname::text,
                proconfig IS NOT DISTINCT FROM ARRAY['search_path=public, pg_temp']
                AND NOT has_function_privilege('public', oid, 'EXECUTE')
         FROM pg_proc WHERE prosecdef AND pronamespace = 'public'::regnamespace",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(functions.contains(&("analyze_ledger".to_string(), true)));
    assert!(functions.iter().all(|(_, locked)| *locked), "{functions:?}");
}

/// MAINTAIN would also let the app role lock whole tables, so it gets a function instead.
#[sqlx::test]
async fn app_role_refreshes_statistics_only_through_the_function(pool: PgPool) {
    let app = app_pool(&pool).await;
    let analyzed = "SELECT reltuples >= 0 FROM pg_class WHERE oid = 'entries'::regclass";
    for (sql, want) in [
        ("ANALYZE entries", false),
        ("SELECT analyze_ledger()", true),
    ] {
        sqlx::query(sql).execute(&app).await.unwrap();
        let done: bool = sqlx::query_scalar(analyzed).fetch_one(&pool).await.unwrap();
        assert_eq!(done, want, "{sql}");
    }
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
           AND c.relname NOT IN ('sessions', 'oauth_identities', 'email_tokens')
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
            "planned_cash_items",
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

#[sqlx::test]
async fn rls_isolates_linked_splits_and_locks_identity(pool: PgPool) {
    let state = common::state(&pool).await;
    let a = common::User::new(&state, &pool, "a@x.com").await;
    let b = common::User::new(&state, &pool, "b@x.com").await;
    let c = common::User::new(&state, &pool, "c@x.com").await;
    let a_id = common::uuid(&a.get("/api/v1/me").await["id"]);
    let b_id = common::uuid(&b.get("/api/v1/me").await["id"]);
    let c_id = common::uuid(&c.get("/api/v1/me").await["id"]);

    // Verify all 3 linked-split tables have ENABLE + FORCE RLS.
    let flags: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT relname::text, relrowsecurity, relforcerowsecurity
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'public'
           AND relname IN ('counterparty_link_invites', 'counterparty_links', 'split_proposals')
         ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        flags,
        vec![
            ("counterparty_link_invites".into(), true, true),
            ("counterparty_links".into(), true, true),
            ("split_proposals".into(), true, true),
        ]
    );

    let a_cp = common::uuid(&a.person("Minh").await);
    let b_cp = common::uuid(&b.person("Long").await);
    let b_archived = common::uuid(&b.person("Old").await);
    let (st, _) = b
        .call(
            "PATCH",
            &format!("/api/v1/counterparties/{b_archived}"),
            Some(serde_json::json!({ "archived": true })),
        )
        .await;
    assert_eq!(st, axum::http::StatusCode::OK);

    let a_bank = a.bank().await;
    let a_entry = common::uuid(
        &a.saved(common::event(
            "pay_for",
            serde_json::json!({ "from": a_bank, "counterparty_id": a_cp, "amount": common::krw(30_000) }),
        ))
        .await["id"],
    );

    // A creates a link invite.
    let code_hash = [7u8; 32];
    let mut tx_a = user_tx(&state.pool, a_id).await.unwrap();
    sqlx::query(
        "INSERT INTO counterparty_link_invites (code_hash, sender_user_id, sender_counterparty_id, expires_at)
         VALUES ($1, $2, $3, now() + interval '7 days')",
    )
    .bind(&code_hash[..])
    .bind(a_id)
    .bind(a_cp)
    .execute(&mut *tx_a)
    .await
    .unwrap();
    tx_a.commit().await.unwrap();

    // Self-link is rejected.
    let mut tx_a = user_tx(&state.pool, a_id).await.unwrap();
    let err = sqlx::query("SELECT accept_counterparty_link_invite($1, $2)")
        .bind(&code_hash[..])
        .bind(a_cp)
        .execute(&mut *tx_a)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("link_invite_invalid"), "{err}");

    // Archived counterparty is rejected.
    let mut tx_b = user_tx(&state.pool, b_id).await.unwrap();
    let err = sqlx::query("SELECT accept_counterparty_link_invite($1, $2)")
        .bind(&code_hash[..])
        .bind(b_archived)
        .execute(&mut *tx_b)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("archived"), "{err}");

    // Valid accept links A and B.
    let mut tx_b = user_tx(&state.pool, b_id).await.unwrap();
    let _link_id: Uuid = sqlx::query_scalar("SELECT accept_counterparty_link_invite($1, $2)")
        .bind(&code_hash[..])
        .bind(b_cp)
        .fetch_one(&mut *tx_b)
        .await
        .unwrap();
    tx_b.commit().await.unwrap();

    // Reusing the invite fails.
    let mut tx_b = user_tx(&state.pool, b_id).await.unwrap();
    let err = sqlx::query("SELECT accept_counterparty_link_invite($1, $2)")
        .bind(&code_hash[..])
        .bind(b_cp)
        .execute(&mut *tx_b)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("link_invite_invalid"), "{err}");

    // A creates a proposal and sends notification to B.
    let mut tx_a = user_tx(&state.pool, a_id).await.unwrap();
    let proposal_id: Uuid = sqlx::query_scalar(
        "INSERT INTO split_proposals
             (sender_user_id, sender_entry_id, sender_counterparty_id,
              recipient_user_id, recipient_counterparty_id, proposed_kind,
              occurred_on, description, amount_minor, currency)
         VALUES ($1, $2, $3, $4, $5, 'expense_paid_by_friend', '2026-03-01', 'Dinner', 30000, 'KRW')
         RETURNING id",
    )
    .bind(a_id)
    .bind(a_entry)
    .bind(a_cp)
    .bind(b_id)
    .bind(b_cp)
    .fetch_one(&mut *tx_a)
    .await
    .unwrap();
    sqlx::query("SELECT notify_split_recipient($1, 'split_received', $2, $3)")
        .bind(proposal_id)
        .bind(format!("split_received:{proposal_id}:1"))
        .bind(serde_json::json!({ "proposal_id": proposal_id }))
        .execute(&mut *tx_a)
        .await
        .unwrap();
    tx_a.commit().await.unwrap();

    // Sender cannot force status='accepted'.
    let mut tx_a = user_tx(&state.pool, a_id).await.unwrap();
    let err = sqlx::query("UPDATE split_proposals SET status = 'accepted' WHERE id = $1")
        .bind(proposal_id)
        .execute(&mut *tx_a)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(err), "42501");

    // Recipient cannot rewrite sender snapshot or identity columns.
    for sql in [
        "UPDATE split_proposals SET amount_minor = 1 WHERE id = $1",
        "UPDATE split_proposals SET sender_user_id = recipient_user_id WHERE id = $1",
    ] {
        let mut wtx = user_tx(&state.pool, b_id).await.unwrap();
        let err = sqlx::query(sql)
            .bind(proposal_id)
            .execute(&mut *wtx)
            .await
            .unwrap_err();
        assert_eq!(sqlstate(err), "42501", "{sql}");
    }

    // Third user C sees 0 rows in all 3 tables and cannot spoof notifications.
    let mut tx_c = user_tx(&state.pool, c_id).await.unwrap();
    for table in [
        "counterparty_link_invites",
        "counterparty_links",
        "split_proposals",
    ] {
        let n: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&mut *tx_c)
                .await
                .unwrap();
        assert_eq!(n, 0, "{table} leaked to user C");
    }
    let err =
        sqlx::query("SELECT notify_split_recipient($1, 'split_voided', 'spoof', '{}'::jsonb)")
            .bind(proposal_id)
            .execute(&mut *tx_c)
            .await
            .unwrap_err();
    assert_eq!(sqlstate(err), "42501");
}

#[sqlx::test]
async fn rls_isolates_planned_cash_items(pool: PgPool) {
    let (a, b) = (user(&pool, "A").await, user(&pool, "B").await);
    let app = app_pool(&pool).await;

    let mut tx_a = user_tx(&app, a).await.unwrap();
    sqlx::query(
        "INSERT INTO planned_cash_items
             (user_id, name, direction, amount_minor, currency, frequency, due_day, next_on)
         VALUES ($1, 'Salary', 'inflow', 3000000, 'KRW', 'monthly', 25, '2026-12-25')",
    )
    .bind(a)
    .execute(&mut *tx_a)
    .await
    .unwrap();
    let seen_by_a: i64 = sqlx::query_scalar("SELECT count(*) FROM planned_cash_items")
        .fetch_one(&mut *tx_a)
        .await
        .unwrap();
    assert_eq!(seen_by_a, 1);
    tx_a.commit().await.unwrap();

    let mut tx_b = user_tx(&app, b).await.unwrap();
    let seen_by_b: i64 = sqlx::query_scalar("SELECT count(*) FROM planned_cash_items")
        .fetch_one(&mut *tx_b)
        .await
        .unwrap();
    assert_eq!(seen_by_b, 0);
    let updated = sqlx::query("UPDATE planned_cash_items SET name = 'Stolen'")
        .execute(&mut *tx_b)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(updated, 0);
    let deleted = sqlx::query("DELETE FROM planned_cash_items")
        .execute(&mut *tx_b)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(deleted, 0);
    tx_b.commit().await.unwrap();

    let mut tx_spoof = user_tx(&app, b).await.unwrap();
    let err = sqlx::query(
        "INSERT INTO planned_cash_items
             (user_id, name, direction, amount_minor, currency, frequency, due_day, next_on)
         VALUES ($1, 'Spoof', 'outflow', 1000, 'KRW', 'once', 25, '2026-12-25')",
    )
    .bind(a)
    .execute(&mut *tx_spoof)
    .await
    .unwrap_err();
    assert_eq!(sqlstate(err), "42501");
}
