mod common;

use axum::http::{StatusCode, header};
use cashflow_api::auth::token;
use common::{cookie_value, invite, send, signup, signup_body, state};
use serde_json::{Value, json};
use sqlx::PgPool;

fn login_body(email: &str, password: &str) -> Option<Value> {
    Some(json!({ "email": email, "password": password }))
}

#[sqlx::test]
async fn signup_creates_user_and_session(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ab", 1, "1 day").await;
    let (status, headers, body) = signup(&state, &code, "ann@x.com").await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["email"], "ann@x.com");
    assert_eq!(body["has_password"], true);
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.starts_with("cashflow_session="), "{set_cookie}");
    for attr in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=34560000",
    ] {
        assert!(set_cookie.contains(attr), "{set_cookie}");
    }

    let value = cookie_value(&headers);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, token::hash(&value).unwrap().to_vec());
    // The token's hex is stored nowhere, as text or as bytea (which jsonb renders as hex text).
    for table in ["sessions", "users", "invites"] {
        let leaked: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} t WHERE to_jsonb(t)::text ILIKE '%' || $1 || '%'"
        )))
        .bind(&value)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(leaked, 0, "{table}");
    }
    let used: i32 = sqlx::query_scalar("SELECT used_count FROM invites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(used, 1);
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(hash.starts_with("$argon2id$"));
}

#[sqlx::test]
async fn last_invite_use_is_given_once(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "cd", 1, "1 day").await;
    let spawn = |email: &'static str| {
        let (state, code) = (state.clone(), code.clone());
        tokio::spawn(async move { signup(&state, &code, email).await })
    };
    let (a, b) = (spawn("a@x.com"), spawn("b@x.com"));
    let (a, b) = (a.await.unwrap(), b.await.unwrap());
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::BAD_REQUEST]);
    let loser = if a.0 == StatusCode::CREATED {
        &b.2
    } else {
        &a.2
    };
    assert_eq!(loser["error"]["code"], "invite_invalid");
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(users, 1);
}

#[sqlx::test]
async fn signup_rejects_bad_input(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ef", 5, "1 day").await;

    let expired = invite(&pool, "01", 1, "-1 day").await;
    let (status, _, res) = signup(&state, &expired, "ann@x.com").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(res["error"]["code"], "invite_invalid");

    assert_eq!(
        signup(&state, &code, "A@x.com").await.0,
        StatusCode::CREATED
    );
    let (status, _, res) = signup(&state, &code, "a@x.com").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(res["error"]["code"], "email_in_use");
    // The failed sign-up rolled back, so it did not use up the invite.
    let used: i32 = sqlx::query_scalar("SELECT used_count FROM invites WHERE max_uses = 5")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(used, 1);
}

#[sqlx::test]
async fn signup_validates_each_field(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ef", 5, "1 day").await;
    for (field, value, reason) in [
        ("password", json!("123456789"), "too_short"),
        ("password", json!("a".repeat(129)), "too_long"),
        ("timezone", json!("Mars/Base"), "invalid"),
        ("base_currency", json!("EUR"), "invalid"),
        ("locale", json!("fr"), "invalid"),
        ("display_name", json!(""), "required"),
        ("display_name", json!("a".repeat(51)), "too_long"),
        ("email", json!("ann.x.com"), "invalid"),
    ] {
        let mut body = signup_body(&code, "ann@x.com");
        body[field] = value;
        let (status, _, res) = send(&state, "POST", "/api/v1/auth/signup", Some(body), None).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
        assert_eq!(res["error"]["fields"][field], reason, "{field}");
    }
}

#[sqlx::test]
async fn login_and_logout(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "23", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;

    let (status, headers, _) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ANN@x.com", "correct horse battery"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = cookie_value(&headers);

    let (status, _, me) = send(&state, "GET", "/api/v1/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["email"], "ann@x.com");

    let (status, headers, _) =
        send(&state, "POST", "/api/v1/auth/logout", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );

    let (status, _, _) = send(&state, "GET", "/api/v1/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn login_errors_do_not_reveal_accounts(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "45", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;
    let unknown = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("nobody@x.com", "whatever long enough"),
        None,
    )
    .await;
    let wrong = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "whatever long enough"),
        None,
    )
    .await;
    assert_eq!(unknown.0, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.2, wrong.2);
    assert_eq!(wrong.2["error"]["code"], "invalid_credentials");
}

#[sqlx::test]
async fn login_is_rate_limited_per_email(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "67", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;
    for _ in 0..5 {
        let (status, _, _) = send(
            &state,
            "POST",
            "/api/v1/auth/login",
            login_body("ann@x.com", "wrong password!"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, headers, res) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "correct horse battery"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.contains_key(header::RETRY_AFTER));
    assert_eq!(res["error"]["code"], "rate_limited");
}

#[sqlx::test]
async fn expired_or_revoked_session_is_401(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "89", 1, "1 day").await;
    let (_, headers, _) = signup(&state, &code, "ann@x.com").await;
    let device1 = cookie_value(&headers);
    let (_, headers, _) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "correct horse battery"),
        None,
    )
    .await;
    let device2 = cookie_value(&headers);

    sqlx::query(
        "UPDATE sessions SET expires_at = now() - interval '1 second' WHERE token_hash = $1",
    )
    .bind(token::hash(&device2).unwrap().to_vec())
    .execute(&pool)
    .await
    .unwrap();
    let (status, _, res) = send(&state, "GET", "/api/v1/me", None, Some(&device2)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(res["error"]["code"], "unauthenticated");

    // A second live device, revoked by logout-all on the first.
    let (_, headers, _) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("ann@x.com", "correct horse battery"),
        None,
    )
    .await;
    let device3 = cookie_value(&headers);
    let (status, _, _) = send(
        &state,
        "POST",
        "/api/v1/auth/logout-all",
        None,
        Some(&device1),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&state, "GET", "/api/v1/me", None, Some(&device3)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn session_slides_when_used(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ab", 1, "1 day").await;
    let (_, headers, _) = signup(&state, &code, "ann@x.com").await;
    let cookie = cookie_value(&headers);
    sqlx::query(
        "UPDATE sessions SET last_seen_at = now() - interval '2 hours', expires_at = now() + interval '1 day'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _, _) = send(&state, "GET", "/api/v1/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    let slid: bool = sqlx::query_scalar(
        "SELECT expires_at > now() + interval '29 days' AND last_seen_at > now() - interval '1 minute' FROM sessions",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(slid);
}

#[sqlx::test]
async fn successful_login_clears_failure_count(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "cd", 1, "1 day").await;
    signup(&state, &code, "ann@x.com").await;
    let attempt = |pw: &'static str| {
        send(
            &state,
            "POST",
            "/api/v1/auth/login",
            login_body("ann@x.com", pw),
            None,
        )
    };
    for _ in 0..4 {
        assert_eq!(attempt("wrong password!").await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(attempt("correct horse battery").await.0, StatusCode::OK);
    for _ in 0..5 {
        assert_eq!(attempt("wrong password!").await.0, StatusCode::UNAUTHORIZED);
    }
}

#[sqlx::test]
async fn nul_bytes_are_rejected_not_500(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ab", 1, "1 day").await;
    let mut body = signup_body(&code, "a\u{0}@x.com");
    for field in ["display_name", "locale", "base_currency", "timezone"] {
        body[field] = json!("a\u{0}b");
    }
    let (status, _, res) = send(&state, "POST", "/api/v1/auth/signup", Some(body), None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    for field in [
        "email",
        "display_name",
        "locale",
        "base_currency",
        "timezone",
    ] {
        assert_eq!(res["error"]["fields"][field], "invalid", "{field}");
    }

    let mut body = signup_body(&code, "ann@x.com");
    body["invite_code"] = json!("a\u{0}b");
    let (status, _, res) = send(&state, "POST", "/api/v1/auth/signup", Some(body), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(res["error"]["code"], "invite_invalid");

    let (status, _, res) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("a\u{0}@x.com", "whatever long enough"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(res["error"]["code"], "invalid_credentials");
}

#[sqlx::test]
async fn logout_without_valid_session_still_clears_cookie(pool: PgPool) {
    let state = state(&pool).await;
    let code = invite(&pool, "ab", 1, "1 day").await;
    let (_, headers, _) = signup(&state, &code, "ann@x.com").await;
    let cookie = cookie_value(&headers);
    sqlx::query("UPDATE sessions SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    for uri in ["/api/v1/auth/logout", "/api/v1/auth/logout-all"] {
        for cookie in [Some(cookie.as_str()), None] {
            let (status, headers, _) = send(&state, "POST", uri, None, cookie).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{uri} {}", cookie.is_some());
            let set = headers[header::SET_COOKIE].to_str().unwrap();
            assert!(set.starts_with("cashflow_session=;"), "{set}");
            assert!(set.contains("Max-Age=0"), "{set}");
        }
    }
}

#[sqlx::test]
async fn login_and_signup_are_rate_limited_per_ip(pool: PgPool) {
    // Without a peer address (oneshot) every request comes from the same fallback IP.
    let state = state(&pool).await;
    for i in 0..20 {
        let email = format!("u{i}@x.com");
        let (status, _, _) = send(
            &state,
            "POST",
            "/api/v1/auth/login",
            login_body(&email, "whatever long enough"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{i}");
    }
    let (status, _, res) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        login_body("new@x.com", "whatever long enough"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res["error"]["code"], "rate_limited");

    let mut body = signup_body("nope", "ann@x.com");
    body["password"] = json!("short");
    for i in 0..10 {
        let (status, _, _) = send(
            &state,
            "POST",
            "/api/v1/auth/signup",
            Some(body.clone()),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{i}");
    }
    let (status, _, res) = send(&state, "POST", "/api/v1/auth/signup", Some(body), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res["error"]["code"], "rate_limited");
}

#[sqlx::test]
async fn overlong_login_email_is_not_a_rate_limit_key(pool: PgPool) {
    let state = state(&pool).await;
    let email = format!("{}@x.com", "a".repeat(10_000));
    // Past the per-email limit of 5: a keyed email would now be 429.
    for i in 0..6 {
        let (status, _, res) = send(
            &state,
            "POST",
            "/api/v1/auth/login",
            login_body(&email, "whatever long enough"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{i}");
        assert_eq!(res["error"]["code"], "invalid_credentials");
    }
}
