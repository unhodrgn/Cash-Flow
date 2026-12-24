mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use cashflow_api::{AppState, app, db};
use common::{User, assert_conflict, event, krw, send, state, uuid, waiting};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn link_pair(a: &User, b: &User, a_cp_name: &str, b_cp_name: &str) -> (Value, Value) {
    let a_cp = a.person(a_cp_name).await;
    let (st, inv) = a
        .call(
            "POST",
            &format!(
                "/api/v1/counterparties/{}/link-invite",
                a_cp.as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{inv}");
    let code = inv["code"].as_str().unwrap();

    let (st, accepted) = b
        .call(
            "POST",
            &format!("/api/v1/counterparties/link-invites/{code}/accept"),
            Some(json!({ "new_name": b_cp_name })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{accepted}");
    let b_cp = accepted["id"].clone();
    (a_cp, b_cp)
}

async fn splits_of(u: &User) -> Value {
    u.get("/api/v1/splits").await
}

#[sqlx::test]
async fn invite_lifecycle_privacy_guards_and_unlink(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let c = User::new(&state, &pool, "c@x.com").await;
    let a_cp = a.person("Minh").await;
    let a_cp_str = a_cp.as_str().unwrap();

    // Unauthenticated & missing CSRF guards.
    let (st, _, _) = send(
        &state,
        "POST",
        &format!("/api/v1/counterparties/{a_cp_str}/link-invite"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/counterparties/{a_cp_str}/link-invite"))
        .header(header::COOKIE, format!("cashflow_session={}", a.cookie))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app(state.clone()).oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // Create invite.
    let (st, inv) = a
        .call(
            "POST",
            &format!("/api/v1/counterparties/{a_cp_str}/link-invite"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{inv}");
    let code = inv["code"].as_str().unwrap();

    // Unknown field rejected on accept.
    let (st, err) = b
        .call(
            "POST",
            &format!("/api/v1/counterparties/link-invites/{code}/accept"),
            Some(json!({ "new_name": "Long", "extra": true })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_body");

    // Preview exposes only display_name and expires_at (never email).
    let (st, prev) = b
        .call(
            "GET",
            &format!("/api/v1/counterparties/link-invites/{code}"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{prev}");
    assert_eq!(prev["sender_display_name"], "Ann");
    assert!(!prev.to_string().contains("a@x.com"), "{prev}");

    // Self-link is rejected.
    let (st, err) = a
        .call(
            "GET",
            &format!("/api/v1/counterparties/link-invites/{code}"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(err["error"]["code"], "link_invite_invalid");

    // B links with an existing counterparty.
    let b_cp = b.person("Long").await;
    let b_cp_str = b_cp.as_str().unwrap();
    let (st, linked) = b
        .call(
            "POST",
            &format!("/api/v1/counterparties/link-invites/{code}/accept"),
            Some(json!({ "counterparty_id": b_cp })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{linked}");
    assert_eq!(linked["linked_display_name"], "Ann");

    // Both sides show linked_display_name without email.
    let a_list = a.get("/api/v1/counterparties").await;
    assert_eq!(a_list[0]["linked_display_name"], "Ann");
    assert!(!a_list.to_string().contains("b@x.com"));

    // Re-inviting already linked counterparty fails.
    let (st, err) = a
        .call(
            "POST",
            &format!("/api/v1/counterparties/{a_cp_str}/link-invite"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "already_linked");

    // Reusing the code fails.
    let (st, err) = c
        .call(
            "POST",
            &format!("/api/v1/counterparties/link-invites/{code}/accept"),
            Some(json!({ "new_name": "Ann" })),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(err["error"]["code"], "link_invite_invalid");

    // Save an entry, unlink, verify entry remains.
    let a_bank = a.bank().await;
    let entry = a
        .saved(event(
            "pay_for",
            json!({ "from": a_bank, "counterparty_id": a_cp, "amount": krw(10_000) }),
        ))
        .await;
    let (st, _) = b
        .call(
            "DELETE",
            &format!("/api/v1/counterparties/{b_cp_str}/link"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert!(a.get("/api/v1/counterparties").await[0]["linked_display_name"].is_null());
    assert_eq!(
        a.get(&format!(
            "/api/v1/entries/{}",
            entry["id"].as_str().unwrap()
        ))
        .await["id"],
        entry["id"]
    );
}

#[sqlx::test]
async fn six_event_mappings_exclusions_and_zero_ping_pong(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let c = User::new(&state, &pool, "c@x.com").await;
    let (a_cp, _b_cp) = link_pair(&a, &b, "Minh", "Long").await;

    let a_bank = a.bank().await;
    let a_loan = a.account("BankLoan", "loan", "KRW", "2026-01-01").await;
    let b_bank = b.bank().await;

    // 1. shared_expense -> expense_paid_by_friend (share only).
    a.saved(event(
        "shared_expense",
        json!({
            "from": a_bank,
            "category": "food",
            "amount": krw(60_000),
            "others": [{ "counterparty_id": a_cp, "amount": krw(30_000) }]
        }),
    ))
    .await;
    // 2. pay_for -> expense_paid_by_friend.
    a.saved(event(
        "pay_for",
        json!({ "from": a_bank, "counterparty_id": a_cp, "amount": krw(12_000) }),
    ))
    .await;
    // 3. lend -> borrow.
    a.saved(event(
        "lend",
        json!({ "from": a_bank, "counterparty_id": a_cp, "amount": krw(50_000) }),
    ))
    .await;
    // 4. borrow (peer) -> lend.
    a.saved(event(
        "borrow",
        json!({ "to": a_bank, "counterparty_id": a_cp, "amount": krw(20_000) }),
    ))
    .await;
    // 5. repay (peer with interest) -> collect (principal ONLY).
    a.saved(event(
        "repay",
        json!({
            "from": a_bank,
            "counterparty_id": a_cp,
            "principal": krw(10_000),
            "interest": krw(1_500)
        }),
    ))
    .await;
    // 6. collect -> repay.
    a.saved(event(
        "collect",
        json!({ "to": a_bank, "counterparty_id": a_cp, "amount": krw(15_000) }),
    ))
    .await;

    // Exclusions: bank loan borrow/repay and expense(paid_by) emit ZERO proposals.
    a.saved(event(
        "borrow",
        json!({ "to": a_bank, "loan": a_loan, "amount": krw(100_000) }),
    ))
    .await;
    a.saved(event(
        "repay",
        json!({ "from": a_bank, "loan": a_loan, "principal": krw(20_000) }),
    ))
    .await;
    a.saved(event(
        "expense",
        json!({ "paid_by": a_cp, "category": "food", "amount": krw(8_000) }),
    ))
    .await;

    let b_splits = splits_of(&b).await;
    assert_eq!(b_splits["pending_count"], 6);
    let incoming = b_splits["incoming"].as_array().unwrap();
    let summary: Vec<(&str, i64)> = incoming
        .iter()
        .map(|p| {
            (
                p["proposed_kind"].as_str().unwrap(),
                p["amount"]["amount_minor"].as_i64().unwrap(),
            )
        })
        .collect();
    for expected in [
        ("expense_paid_by_friend", 30_000),
        ("expense_paid_by_friend", 12_000),
        ("borrow", 50_000),
        ("lend", 20_000),
        ("collect", 10_000),
        ("repay", 15_000),
    ] {
        assert!(
            summary.contains(&expected),
            "missing {expected:?} in {summary:?}"
        );
    }

    // Third user C cannot read or accept B's proposal.
    let first_id = incoming[0]["id"].as_str().unwrap();
    let (st, _) = c
        .call(
            "POST",
            &format!("/api/v1/splits/{first_id}/accept"),
            Some(json!({})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Accept all 6 proposals as B -> zero reverse proposals emitted back to A (no ping-pong).
    for p in incoming {
        let pid = p["id"].as_str().unwrap();
        let kind = p["proposed_kind"].as_str().unwrap();
        let body = if kind == "expense_paid_by_friend" {
            json!({ "category": "food" })
        } else {
            json!({ "account_id": b_bank })
        };
        let (st, accepted) = b
            .call("POST", &format!("/api/v1/splits/{pid}/accept"), Some(body))
            .await;
        assert_eq!(st, StatusCode::OK, "{kind}: {accepted}");
        assert_eq!(accepted["status"], "accepted");

        // Double-accept is idempotent and does not duplicate entries.
        let (st, again) = b
            .call(
                "POST",
                &format!("/api/v1/splits/{pid}/accept"),
                Some(json!({})),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{again}");
        assert_eq!(again["entry_id"], accepted["entry_id"]);
    }

    let a_splits = splits_of(&a).await;
    assert_eq!(a_splits["incoming"].as_array().unwrap().len(), 0);
    assert_eq!(a_splits["pending_count"], 0);
}

#[sqlx::test]
async fn edit_void_versioned_notifications_declined_and_currency_change(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _b_cp) = link_pair(&a, &b, "Minh", "Long").await;
    let a_bank = a.bank().await;
    let a_usd = a.account("UsdBank", "bank", "USD", "2026-01-01").await;
    let b_bank = b.bank().await;
    let b_usd = b.account("BUsd", "bank", "USD", "2026-01-01").await;

    // 1. Accepted bill edited twice after B reads the first notification -> versioned dedupe notifies again.
    let e = a
        .saved(json!({
            "occurred_on": "2026-03-01",
            "description": "BBQ",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(30_000),
        }))
        .await;
    let pid = splits_of(&b).await["incoming"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, acc) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({ "category": "food" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{acc}");

    // First edit (30k -> 35k).
    a.edited(
        &e["id"],
        json!({
            "occurred_on": "2026-03-01",
            "description": "BBQ",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(35_000),
        }),
    )
    .await;
    let notifs1 = b.get("/api/v1/notifications").await;
    assert_eq!(notifs1["unread_count"], 1, "{notifs1}");
    assert_eq!(notifs1["items"][0]["payload"]["kind"], "split_updated");
    b.call("POST", "/api/v1/notifications/read-all", None).await;
    assert_eq!(b.get("/api/v1/notifications").await["unread_count"], 0);

    // Second edit (35k -> 40k): new version triggers a fresh unread notification.
    a.edited(
        &e["id"],
        json!({
            "occurred_on": "2026-03-01",
            "description": "BBQ v2",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(40_000),
        }),
    )
    .await;
    let notifs2 = b.get("/api/v1/notifications").await;
    assert_eq!(notifs2["unread_count"], 1, "{notifs2}");
    assert_eq!(notifs2["items"][0]["payload"]["kind"], "split_updated");

    // 2. Sender changes kind+currency (expense -> lend USD) -> B must pick a USD account.
    a.edited(
        &e["id"],
        json!({
            "occurred_on": "2026-03-01",
            "description": "BBQ Loan",
            "type": "lend",
            "from": a_usd,
            "counterparty_id": a_cp,
            "amount": { "amount_minor": 3000, "currency": "USD" },
        }),
    )
    .await;
    let view = splits_of(&b).await;
    assert_eq!(view["incoming"][0]["needs_account_pick"], true);
    let (st, err) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert_eq!(err["error"]["fields"]["account_id"], "required");
    // Incompatible KRW account rejected.
    let (st, _) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({ "account_id": b_bank })),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    // Compatible USD account succeeds.
    let (st, updated) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({ "account_id": b_usd })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{updated}");
    assert_eq!(updated["status"], "accepted");

    // 3. Sender voids -> decline keeps B's copy and returns to accepted; re-trigger via another entry for apply-void.
    let (st, _) = a.void(&e["id"]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        splits_of(&b).await["incoming"][0]["status"],
        "sender_voided"
    );
    let (st, kept) = b
        .call("POST", &format!("/api/v1/splits/{pid}/decline"), None)
        .await;
    assert_eq!(st, StatusCode::OK, "{kept}");
    assert_eq!(kept["status"], "accepted");

    // 4. Declined proposal ignores description-only edit, reopens on amount change.
    let e2 = a
        .saved(json!({
            "occurred_on": "2026-03-02",
            "description": "Coffee",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(5_000),
        }))
        .await;
    let pid2 = splits_of(&b).await["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["description"] == "Coffee")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _) = b
        .call("POST", &format!("/api/v1/splits/{pid2}/decline"), None)
        .await;
    assert_eq!(st, StatusCode::OK);

    a.edited(
        &e2["id"],
        json!({
            "occurred_on": "2026-03-02",
            "description": "Iced Coffee",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(5_000),
        }),
    )
    .await;
    let p2_after_desc = splits_of(&b).await["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == pid2.as_str())
        .unwrap()["status"]
        .clone();
    assert_eq!(p2_after_desc, "declined");

    a.edited(
        &e2["id"],
        json!({
            "occurred_on": "2026-03-02",
            "description": "Iced Coffee",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(6_000),
        }),
    )
    .await;
    let p2_after_amt = splits_of(&b).await["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == pid2.as_str())
        .unwrap()["status"]
        .clone();
    assert_eq!(p2_after_amt, "pending");

    // 5. apply-void enforces has_refunds, and succeeds idempotently when B already voided.
    let e3 = a
        .saved(json!({
            "occurred_on": "2026-03-03",
            "description": "Shoes",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(100_000),
        }))
        .await;
    let pid3 = splits_of(&b).await["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["description"] == "Shoes")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, acc3) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid3}/accept"),
            Some(json!({ "category": "clothing" })),
        )
        .await;
    let b_entry3 = acc3["entry_id"].clone();
    let refund = b
        .saved(event(
            "refund",
            json!({ "to": b_bank, "refund_of": b_entry3, "amount": krw(20_000) }),
        ))
        .await;
    a.void(&e3["id"]).await;

    let (st, err) = b
        .call("POST", &format!("/api/v1/splits/{pid3}/apply-void"), None)
        .await;
    assert_eq!(st, StatusCode::CONFLICT, "{err}");
    assert_eq!(err["error"]["code"], "has_refunds");

    // After removing refund and voiding B's entry directly, apply-void still finishes idempotently.
    b.void(&refund["id"]).await;
    b.void(&b_entry3).await;
    let (st, done) = b
        .call("POST", &format!("/api/v1/splits/{pid3}/apply-void"), None)
        .await;
    assert_eq!(st, StatusCode::OK, "{done}");
    assert_eq!(done["status"], "cancelled");
}

#[sqlx::test]
async fn timezone_clamp_accepts_ahead_sender_date(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let a_id = uuid(&a.get("/api/v1/me").await["id"]);
    let b_id = uuid(&b.get("/api/v1/me").await["id"]);
    sqlx::query("UPDATE users SET timezone = 'Pacific/Kiritimati' WHERE id = $1")
        .bind(a_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET timezone = 'Pacific/Honolulu' WHERE id = $1")
        .bind(b_id)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx_a = db::user_tx(&state.pool, a_id).await.unwrap();
    let a_today = db::users::today(&mut tx_a, a_id).await.unwrap();
    let mut tx_b = db::user_tx(&state.pool, b_id).await.unwrap();
    let b_today = db::users::today(&mut tx_b, b_id).await.unwrap();
    assert!(a_today > b_today);

    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let a_bank = a.bank().await;
    a.saved(json!({
        "occurred_on": a_today.to_string(),
        "description": "Early Breakfast",
        "type": "pay_for",
        "from": a_bank,
        "counterparty_id": a_cp,
        "amount": krw(10_000),
    }))
    .await;

    let pid = splits_of(&b).await["incoming"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, acc) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({ "category": "food" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{acc}");
    let b_entry = b
        .get(&format!(
            "/api/v1/entries/{}",
            acc["entry_id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(b_entry["occurred_on"], b_today.to_string());
}

#[sqlx::test]
async fn sender_updated_refund_guards_entry_void_pending_cancel_archive_preview_and_rate_limit(
    pool: PgPool,
) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _b_cp) = link_pair(&a, &b, "Minh", "Long").await;
    let a_bank = a.bank().await;
    let b_bank = b.bank().await;

    // 1. sender_updated enforces has_refunds, after_refund, and cascades refund category.
    let e = a
        .saved(json!({
            "occurred_on": "2026-03-01",
            "description": "Jacket",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(100_000),
        }))
        .await;
    let pid = splits_of(&b).await["incoming"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, acc) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({ "category": "food" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{acc}");
    let b_entry_id = acc["entry_id"].clone();
    let b_refund = b
        .saved(json!({
            "occurred_on": "2026-03-05",
            "description": "Partial refund",
            "type": "refund",
            "to": b_bank,
            "refund_of": b_entry_id,
            "amount": krw(20_000),
        }))
        .await;

    // A changes type to lend -> B apply-update blocked by 409 has_refunds.
    a.edited(
        &e["id"],
        json!({
            "occurred_on": "2026-03-01",
            "description": "Jacket Loan",
            "type": "lend",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(100_000),
        }),
    )
    .await;
    let (st, err) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({ "account_id": b_bank })),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT, "{err}");
    assert_eq!(err["error"]["code"], "has_refunds");

    // A moves purchase date after B's refund date -> blocked by 422 after_refund.
    a.edited(
        &e["id"],
        json!({
            "occurred_on": "2026-03-10",
            "description": "Jacket",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(100_000),
        }),
    )
    .await;
    let (st, err) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert_eq!(err["error"]["fields"]["occurred_on"], "after_refund");

    // A edits amount on 2026-03-01 and B changes category -> refund category moves to living.
    a.edited(
        &e["id"],
        json!({
            "occurred_on": "2026-03-01",
            "description": "Jacket v2",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(90_000),
        }),
    )
    .await;
    let (st, upd) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({ "category": "living" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{upd}");
    let r_view = b
        .get(&format!(
            "/api/v1/entries/{}",
            b_refund["id"].as_str().unwrap()
        ))
        .await;
    assert!(
        r_view["postings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["category_key"] == "living"),
        "{r_view}"
    );

    // 2. sender_updated returns 409 entry_void after B voids their copy manually.
    b.void(&b_refund["id"]).await;
    b.void(&b_entry_id).await;
    a.edited(
        &e["id"],
        json!({
            "occurred_on": "2026-03-01",
            "description": "Jacket v3",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(85_000),
        }),
    )
    .await;
    let (st, err) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{pid}/accept"),
            Some(json!({})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT, "{err}");
    assert_eq!(err["error"]["code"], "entry_void");

    // 3. Voiding a pending proposal cancels it and clears B's unread split notification.
    b.call("POST", "/api/v1/notifications/read-all", None).await;
    assert_eq!(b.get("/api/v1/notifications").await["unread_count"], 0);
    let e_pending = a
        .saved(json!({
            "occurred_on": "2026-03-02",
            "description": "Mistake",
            "type": "pay_for",
            "from": a_bank,
            "counterparty_id": a_cp,
            "amount": krw(5_000),
        }))
        .await;
    assert_eq!(b.get("/api/v1/notifications").await["unread_count"], 1);
    a.void(&e_pending["id"]).await;
    assert_eq!(b.get("/api/v1/notifications").await["unread_count"], 0);

    // 4. preview hides invite for already-linked peer (b) and after sender archives counterparty (c).
    let c = User::new(&state, &pool, "c@x.com").await;
    let a_other = a.person("SoonArchived").await;
    let (st, inv) = a
        .call(
            "POST",
            &format!(
                "/api/v1/counterparties/{}/link-invite",
                a_other.as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{inv}");
    let inv_code = inv["code"].as_str().unwrap();
    // Already-linked B gets 404.
    let (st, err) = b
        .call(
            "GET",
            &format!("/api/v1/counterparties/link-invites/{inv_code}"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND, "{err}");
    assert_eq!(err["error"]["code"], "link_invite_invalid");
    // Unlinked C gets 200 before archive, 404 after archive.
    let (st, _) = c
        .call(
            "GET",
            &format!("/api/v1/counterparties/link-invites/{inv_code}"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    a.call(
        "PATCH",
        &format!("/api/v1/counterparties/{}", a_other.as_str().unwrap()),
        Some(json!({ "archived": true })),
    )
    .await;
    let (st, err) = c
        .call(
            "GET",
            &format!("/api/v1/counterparties/link-invites/{inv_code}"),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND, "{err}");
    assert_eq!(err["error"]["code"], "link_invite_invalid");

    // 5. Rate limit on preview/accept invite (20 calls / 5m allowed; 21st returns 429).
    let d = User::new(&state, &pool, "d@x.com").await;
    for _ in 0..20 {
        let (st, _) = d
            .call(
                "GET",
                &format!("/api/v1/counterparties/link-invites/{inv_code}"),
                None,
            )
            .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }
    let (st, headers, err) = send(
        &state,
        "GET",
        &format!("/api/v1/counterparties/link-invites/{inv_code}"),
        None,
        Some(&d.cookie),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{err}");
    assert_eq!(err["error"]["code"], "rate_limited");
    assert!(headers.contains_key(header::RETRY_AFTER));
}

#[sqlx::test]
async fn archiving_linked_counterparty_unlinks_and_stops_future_proposals(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, b_cp) = link_pair(&a, &b, "FriendB", "FriendA").await;
    let a_cp_str = a_cp.as_str().unwrap();
    let b_cp_str = b_cp.as_str().unwrap();

    // Both sides show linked_display_name before archiving.
    let a_people = a.get("/api/v1/counterparties").await;
    assert_eq!(
        a_people[0]["linked_display_name"].as_str(),
        Some("Ann"),
        "{a_people}"
    );
    let b_people = b.get("/api/v1/counterparties").await;
    assert_eq!(
        b_people[0]["linked_display_name"].as_str(),
        Some("Ann"),
        "{b_people}"
    );

    // Archiving A's counterparty removes the link for both users.
    let (st, archived) = a
        .call(
            "PATCH",
            &format!("/api/v1/counterparties/{a_cp_str}"),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{archived}");
    assert_eq!(archived["archived"], true);
    assert!(archived["linked_display_name"].is_null(), "{archived}");

    let b_people_after = b.get("/api/v1/counterparties").await;
    let b_row = b_people_after
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == b_cp_str)
        .unwrap();
    assert!(b_row["linked_display_name"].is_null(), "{b_row}");

    // B's new pay_for entry for b_cp must NOT create a split proposal for A.
    let b_bank = b
        .create(
            "/api/v1/accounts",
            json!({
                "name": "B Bank",
                "kind": "bank",
                "currency": "KRW",
                "opened_on": "2026-01-01",
                "opening_balance": krw(100_000),
            }),
        )
        .await;
    b.saved(json!({
        "occurred_on": "2026-03-05",
        "description": "Coffee after archive",
        "type": "pay_for",
        "from": b_bank,
        "counterparty_id": b_cp,
        "amount": krw(5_000),
    }))
    .await;
    assert!(
        splits_of(&a).await["incoming"]
            .as_array()
            .unwrap()
            .is_empty(),
        "archived link must not generate proposals"
    );
}

#[sqlx::test]
async fn edits_after_unlinking_void_only_when_the_friend_leaves_the_entry(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let c = User::new(&state, &pool, "c@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let a_bank = a.bank().await;
    let bill = |description: &str, person: &Value| {
        json!({
            "occurred_on": "2026-03-01",
            "description": description,
            "type": "shared_expense",
            "from": a_bank,
            "category": "food",
            "amount": krw(60_000),
            "others": [{ "counterparty_id": person, "amount": krw(30_000) }],
        })
    };
    let new_amount = |mut body: Value| {
        body["others"][0]["amount"] = krw(20_000);
        body
    };
    let found = |splits: &Value, description: &str| {
        splits["incoming"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["description"] == description)
            .unwrap()
            .clone()
    };

    let accepted = a.saved(bill("BBQ", &a_cp)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    let (st, res) = b
        .call(
            "POST",
            &format!("/api/v1/splits/{}/accept", pid.as_str().unwrap()),
            Some(json!({ "category": "food" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    let pending = a.saved(bill("Cafe", &a_cp)).await;
    let taxi = a.saved(bill("Taxi", &a_cp)).await;
    let hotel = a.saved(bill("Hotel", &a_cp)).await;

    let (st, _) = a
        .call(
            "DELETE",
            &format!("/api/v1/counterparties/{}/link", a_cp.as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let splits = splits_of(&b).await;
    let notifications = b.get("/api/v1/notifications").await;

    // The friend is still in both bills, so nothing reaches B.
    a.edited(&accepted["id"], new_amount(bill("BBQ v2", &a_cp)))
        .await;
    a.edited(&pending["id"], bill("Cafe v2", &a_cp)).await;
    assert_eq!(splits_of(&b).await, splits);
    assert_eq!(b.get("/api/v1/notifications").await, notifications);

    // A new amount cancels a pending proposal: B cannot accept the outdated one.
    a.edited(&taxi["id"], new_amount(bill("Taxi", &a_cp))).await;
    let splits = splits_of(&b).await;
    assert_eq!(found(&splits, "Taxi")["status"], "cancelled");
    assert_eq!(found(&splits, "Cafe")["status"], "pending");
    let taxi_pid = found(&splits, "Taxi")["id"].clone();
    let refused = b
        .call(
            "POST",
            &format!("/api/v1/splits/{}/accept", taxi_pid.as_str().unwrap()),
            Some(json!({})),
        )
        .await;
    assert_conflict(refused, "split_invalid_state");
    let notifications = b.get("/api/v1/notifications").await;

    // The same person now linked to C: C gets the bill, B's proposal still stays.
    let (st, inv) = a
        .call(
            "POST",
            &format!(
                "/api/v1/counterparties/{}/link-invite",
                a_cp.as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{inv}");
    let (st, res) = c
        .call(
            "POST",
            &format!(
                "/api/v1/counterparties/link-invites/{}/accept",
                inv["code"].as_str().unwrap()
            ),
            Some(json!({ "new_name": "Long" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    a.edited(&accepted["id"], bill("BBQ v3", &a_cp)).await;
    assert_eq!(splits_of(&b).await, splits);
    assert_eq!(b.get("/api/v1/notifications").await, notifications);
    assert_eq!(splits_of(&c).await["incoming"][0]["status"], "pending");
    a.edited(&hotel["id"], new_amount(bill("Hotel", &a_cp)))
        .await;
    assert_eq!(
        found(&splits_of(&b).await, "Hotel")["status"],
        "cancelled",
        "the link to C must not keep B's outdated amount open"
    );
    // Any edit offers C the share, so B may no longer accept the same one.
    a.edited(&pending["id"], bill("Cafe v3", &a_cp)).await;
    assert_eq!(
        found(&splits_of(&b).await, "Cafe")["status"],
        "cancelled",
        "only one friend can take a share"
    );
    assert_eq!(found(&splits_of(&c).await, "Cafe v3")["status"], "pending");

    // Really taken out of the bills: accepted is voided, pending is cancelled.
    a.edited(&accepted["id"], bill("BBQ v3", &local)).await;
    a.edited(&pending["id"], bill("Cafe v2", &local)).await;
    let after = splits_of(&b).await;
    assert_eq!(found(&after, "BBQ")["status"], "sender_voided");
    assert_eq!(found(&after, "Cafe")["status"], "cancelled");
    let notifications = b.get("/api/v1/notifications").await;
    assert_eq!(notifications["unread_count"], 1, "{notifications}");
    assert_eq!(notifications["items"][0]["payload"]["kind"], "split_voided");
}

/// A bill of 60,000 that `person` owes `amount` of.
fn shared_bill(bank: &Value, person: &Value, amount: i64) -> Value {
    json!({
        "occurred_on": "2026-03-01",
        "description": "BBQ",
        "type": "shared_expense",
        "from": bank,
        "category": "food",
        "amount": krw(60_000),
        "others": [{ "counterparty_id": person, "amount": krw(amount) }],
    })
}

async fn act(u: &User, pid: &Value, action: &str) -> Value {
    let uri = format!("/api/v1/splits/{}/{action}", pid.as_str().unwrap());
    let (st, res) = u.call("POST", &uri, Some(json!({}))).await;
    assert_eq!(st, StatusCode::OK, "{res}");
    res
}

#[sqlx::test]
async fn friend_added_back_after_applying_the_void_gets_the_proposal_again(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;

    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let first = splits_of(&b).await["incoming"][0].clone();
    let old_entry = act(&b, &first["id"], "accept").await["entry_id"].clone();
    a.edited(&bill["id"], shared_bill(&bank, &local, 30_000))
        .await;
    let cancelled = act(&b, &first["id"], "apply-void").await;
    assert_eq!(cancelled["status"], "cancelled");

    a.edited(&bill["id"], shared_bill(&bank, &a_cp, 20_000))
        .await;
    let splits = splits_of(&b).await;
    let again = &splits["incoming"][0];
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["status"], "pending", "{splits}");
    assert_eq!(again["amount"], krw(20_000));
    assert_eq!(again["entry_id"], Value::Null);
    assert!(again["version"].as_i64() > cancelled["version"].as_i64());
    let notifications = b.get("/api/v1/notifications").await;
    assert_eq!(notifications["unread_count"], 1, "{notifications}");
    let payload = &notifications["items"][0]["payload"];
    assert_eq!(payload["kind"], "split_received");
    assert_eq!(payload["version"], again["version"]);

    let accepted = act(&b, &first["id"], "accept").await;
    assert_eq!(accepted["status"], "accepted");
    assert_ne!(accepted["entry_id"], old_entry);
    let new = b.entry(&accepted["entry_id"]).await;
    assert_ne!(new["status"], "void");
    assert_eq!(new["event"]["amount"], krw(20_000));
    assert_eq!(b.entry(&old_entry).await["status"], "void");

    // The old entry is no longer linked to the proposal, but voiding it again still sends nothing.
    assert_eq!(b.void(&old_entry).await.0, StatusCode::OK);
    assert_eq!(splits_of(&b).await["outgoing"], json!([]));
    assert_eq!(splits_of(&b).await["incoming"][0]["status"], "accepted");
}

/// Otherwise a `cancelled` proposal could keep a live entry, and reopening it would add a second.
#[sqlx::test]
async fn removing_a_friend_who_is_just_accepting_voids_instead_of_cancelling(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();

    // B's accept reaches the proposal first, A's edit second.
    let mut gate = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM split_proposals FOR UPDATE")
        .execute(&mut *gate)
        .await
        .unwrap();
    let remove = async {
        waiting(&pool, 1).await;
        a.edited(&bill["id"], shared_bill(&bank, &local, 30_000))
            .await
    };
    let release = async {
        waiting(&pool, 2).await;
        gate.commit().await.unwrap();
    };
    tokio::join!(act(&b, &pid, "accept"), remove, release);

    let splits = splits_of(&b).await;
    assert_eq!(splits["incoming"][0]["status"], "sender_voided", "{splits}");
}

async fn user_id(pool: &PgPool, email: &str) -> uuid::Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Updates a proposal directly in the database as `actor`; always rolled back.
async fn try_update(
    state: &AppState,
    actor: uuid::Uuid,
    pid: &Value,
    assignments: &str,
) -> Result<u64, String> {
    let mut tx = db::user_tx(&state.pool, actor).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE split_proposals SET {assignments} WHERE id = $1"
    )))
    .bind(uuid(pid))
    .execute(&mut *tx)
    .await
    .map(|done| done.rows_affected())
    .map_err(|e| e.as_database_error().unwrap().code().unwrap().to_string())
}

#[sqlx::test]
async fn sender_can_unlink_the_recipient_entry_only_by_reopening_a_cancelled_proposal(
    pool: PgPool,
) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    let a_id = user_id(&pool, "a@x.com").await;
    let set = async |assignments: &str| try_update(&state, a_id, &pid, assignments).await;
    let forbidden = Err("42501".to_string());
    let reopen = "recipient_entry_id = NULL, status = 'pending'";

    act(&b, &pid, "accept").await;
    assert_eq!(set(reopen).await, forbidden, "accepted");
    assert_eq!(set("status = 'cancelled'").await, forbidden, "live entry");
    a.void(&bill["id"]).await;
    assert_eq!(set(reopen).await, forbidden, "sender_voided");

    act(&b, &pid, "apply-void").await;
    for assignments in [
        "recipient_entry_id = NULL",
        "recipient_entry_id = NULL, status = 'declined'",
        "recipient_entry_id = NULL, status = 'accepted'",
        "recipient_entry_id = gen_random_uuid()",
        "recipient_entry_id = gen_random_uuid(), status = 'pending'",
    ] {
        assert_eq!(set(assignments).await, forbidden, "{assignments}");
    }
    assert_eq!(set(reopen).await, Ok(1));
}

#[sqlx::test]
async fn every_edit_transition_sets_status_version_entry_and_notification(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    let first = b.get("/api/v1/notifications").await["items"][0]["payload"].clone();
    assert_eq!(
        json!([first["kind"], first["version"]]),
        json!(["split_received", 1])
    );
    // A edits the bill; B then sees this status, version, entry and new notification (if any).
    let edit = async |person: &Value, amount: i64, expected: Value| {
        b.call("POST", "/api/v1/notifications/read-all", None).await;
        a.edited(&bill["id"], shared_bill(&bank, person, amount))
            .await;
        let split = splits_of(&b).await["incoming"][0].clone();
        assert_eq!(split["id"], pid);
        let inbox = b.get("/api/v1/notifications").await;
        let sent: Vec<Value> = inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .take(inbox["unread_count"].as_u64().unwrap() as usize)
            .map(|n| json!([n["payload"]["kind"], n["payload"]["version"]]))
            .collect();
        assert_eq!(
            json!([split["status"], split["version"], split["entry_id"], sent]),
            expected
        );
    };

    edit(&a_cp, 30_000, json!(["pending", 1, null, []])).await;
    let received = |v: i32| json!(["pending", v, null, [["split_received", v]]]);
    edit(&a_cp, 29_000, received(2)).await;

    act(&b, &pid, "decline").await;
    edit(&a_cp, 29_000, json!(["declined", 2, null, []])).await;
    edit(&a_cp, 28_000, received(3)).await;

    edit(&local, 28_000, json!(["cancelled", 3, null, []])).await;
    edit(&a_cp, 28_000, received(4)).await;

    let entry = act(&b, &pid, "accept").await["entry_id"].clone();
    edit(&a_cp, 28_000, json!(["accepted", 4, entry, []])).await;
    let updated = |v: i32| json!(["sender_updated", v, entry, [["split_updated", v]]]);
    edit(&a_cp, 27_000, updated(5)).await;
    edit(&a_cp, 27_000, json!(["sender_updated", 5, entry, []])).await;
    edit(&a_cp, 26_000, updated(6)).await;

    let voided = json!(["sender_voided", 6, entry, [["split_voided", null]]]);
    edit(&local, 26_000, voided).await;
    edit(&a_cp, 26_000, updated(7)).await;
}

#[sqlx::test]
async fn friend_who_kept_their_entry_is_not_told_again_by_later_edits(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;
    let described = |person: &Value, description: &str| {
        let mut body = shared_bill(&bank, person, 30_000);
        body["description"] = json!(description);
        body
    };

    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    act(&b, &pid, "accept").await;
    a.edited(&bill["id"], shared_bill(&bank, &local, 30_000))
        .await;
    assert_eq!(
        splits_of(&b).await["incoming"][0]["status"],
        "sender_voided"
    );
    assert_eq!(act(&b, &pid, "decline").await["status"], "accepted");

    b.call("POST", "/api/v1/notifications/read-all", None).await;
    let splits = splits_of(&b).await;
    let notifications = b.get("/api/v1/notifications").await;
    for description in ["BBQ v2", "BBQ v3"] {
        a.edited(&bill["id"], described(&local, description)).await;
        assert_eq!(splits_of(&b).await, splits, "{description}");
        assert_eq!(b.get("/api/v1/notifications").await, notifications);
    }

    a.edited(&bill["id"], shared_bill(&bank, &a_cp, 20_000))
        .await;
    let again = splits_of(&b).await["incoming"][0].clone();
    assert_eq!(again["status"], "sender_updated");
    assert_eq!(again["amount"], krw(20_000));
    let notifications = b.get("/api/v1/notifications").await;
    assert_eq!(notifications["unread_count"], 1, "{notifications}");
    assert_eq!(
        notifications["items"][0]["payload"]["kind"],
        "split_updated"
    );
}

/// A proposal with an entry keeps the counterparty it was accepted for.
#[sqlx::test]
async fn friend_linked_again_as_another_counterparty_is_told_when_they_leave(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (old_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;

    let bill = a.saved(shared_bill(&bank, &old_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    act(&b, &pid, "accept").await;
    let uri = format!("/api/v1/counterparties/{}/link", old_cp.as_str().unwrap());
    assert_eq!(a.call("DELETE", &uri, None).await.0, StatusCode::NO_CONTENT);
    let (new_cp, _) = link_pair(&a, &b, "Minh 2", "Long 2").await;
    a.edited(&bill["id"], shared_bill(&bank, &new_cp, 20_000))
        .await;
    assert_eq!(act(&b, &pid, "accept").await["status"], "accepted");

    a.edited(&bill["id"], shared_bill(&bank, &local, 20_000))
        .await;
    let left = splits_of(&b).await["incoming"][0].clone();
    assert_eq!(left["id"], pid);
    assert_eq!(left["status"], "sender_voided");
}

async fn unlink(u: &User, person: &Value) {
    let uri = format!("/api/v1/counterparties/{}/link", person.as_str().unwrap());
    assert_eq!(u.call("DELETE", &uri, None).await.0, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn friend_linked_again_as_a_new_person_accepts_the_reopened_proposal_on_that_person(
    pool: PgPool,
) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_old, b_old) = link_pair(&a, &b, "Minh", "Ay").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;

    let bill = a.saved(shared_bill(&bank, &a_old, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    act(&b, &pid, "accept").await;
    unlink(&b, &b_old).await;
    let (a_new, b_new) = link_pair(&a, &b, "Minh 2", "Ay2").await;
    a.edited(&bill["id"], shared_bill(&bank, &local, 30_000))
        .await;
    act(&b, &pid, "apply-void").await;
    let uri = format!("/api/v1/counterparties/{}", b_old.as_str().unwrap());
    let (st, res) = b
        .call("PATCH", &uri, Some(json!({ "archived": true })))
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");

    a.edited(&bill["id"], shared_bill(&bank, &a_new, 20_000))
        .await;
    let accepted = act(&b, &pid, "accept").await;
    assert_eq!(accepted["counterparty_id"], b_new);
    let entry = b.entry(&accepted["entry_id"]).await;
    assert_eq!(entry["event"]["paid_by"], b_new);
    assert_eq!(splits_of(&a).await["outgoing"][0]["counterparty_id"], a_new);
    let balances: Vec<(uuid::Uuid, i64)> = sqlx::query_as(
        "SELECT a.counterparty_id, sum(p.amount_minor)::bigint
         FROM postings p
         JOIN accounts a ON a.id = p.account_id
         JOIN entries e ON e.id = p.entry_id
         WHERE a.user_id = $1 AND a.counterparty_id IS NOT NULL AND e.status <> 'void'
         GROUP BY a.counterparty_id",
    )
    .bind(user_id(&pool, "b@x.com").await)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(balances, [(uuid(&b_new), -20_000)]);
}

#[sqlx::test]
async fn pending_and_reopened_declined_proposals_move_to_the_current_link(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_1, b_1) = link_pair(&a, &b, "Minh", "Ay").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_1, 30_000)).await;
    let incoming = async || splits_of(&b).await["incoming"][0].clone();
    let pid = incoming().await["id"].clone();

    unlink(&b, &b_1).await;
    let (a_2, b_2) = link_pair(&a, &b, "Minh 2", "Ay2").await;
    // Only the person changes.
    a.edited(&bill["id"], shared_bill(&bank, &a_2, 30_000))
        .await;
    let moved = incoming().await;
    assert_eq!(
        json!([moved["status"], moved["version"], moved["counterparty_id"]]),
        json!(["pending", 2, b_2])
    );

    act(&b, &pid, "decline").await;
    unlink(&b, &b_2).await;
    let (a_3, b_3) = link_pair(&a, &b, "Minh 3", "Ay3").await;
    a.edited(&bill["id"], shared_bill(&bank, &a_3, 30_000))
        .await;
    assert_eq!(incoming().await["status"], "declined");
    a.edited(&bill["id"], shared_bill(&bank, &a_3, 20_000))
        .await;
    let reopened = incoming().await;
    assert_eq!(
        json!([reopened["status"], reopened["counterparty_id"]]),
        json!(["pending", b_3])
    );
}

#[sqlx::test]
async fn sender_can_move_only_a_pending_proposal_and_only_to_the_linked_persons(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_old, b_old) = link_pair(&a, &b, "Minh", "Ay").await;
    let (a_other, b_other) = (a.person("Other").await, b.person("Private").await);
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_old, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    let a_id = user_id(&pool, "a@x.com").await;
    let b_id = user_id(&pool, "b@x.com").await;
    let to = |a_cp: &Value, b_cp: &Value| {
        format!(
            "sender_counterparty_id = '{}', recipient_counterparty_id = '{}'",
            a_cp.as_str().unwrap(),
            b_cp.as_str().unwrap()
        )
    };
    let forbidden = Err("42501".to_string());

    unlink(&b, &b_old).await;
    // Without a link there is nobody to move to.
    let unlinked = try_update(&state, a_id, &pid, &to(&a_old, &b_other)).await;
    assert_eq!(unlinked, forbidden);
    let (a_new, b_new) = link_pair(&a, &b, "Minh 2", "Ay2").await;
    let linked = to(&a_new, &b_new);

    for (a_cp, b_cp) in [
        (&a_new, &b_other),
        (&a_old, &b_other),
        (&a_other, &b_new),
        (&a_old, &b_new),
        (&a_new, &b_old),
    ] {
        let moved = try_update(&state, a_id, &pid, &to(a_cp, b_cp)).await;
        assert_eq!(moved, forbidden, "{a_cp} {b_cp}");
    }
    for assignments in [
        format!("{linked}, status = 'cancelled'"),
        format!("{linked}, sender_user_id = recipient_user_id"),
        format!("{linked}, recipient_user_id = sender_user_id"),
        format!("{linked}, sender_entry_id = gen_random_uuid()"),
    ] {
        let moved = try_update(&state, a_id, &pid, &assignments).await;
        assert_eq!(moved, forbidden, "{assignments}");
    }
    assert_eq!(try_update(&state, b_id, &pid, &linked).await, forbidden);
    assert_eq!(try_update(&state, a_id, &pid, &linked).await, Ok(1));

    act(&b, &pid, "accept").await;
    unlink(&b, &b_new).await;
    let (a_3, b_3) = link_pair(&a, &b, "Minh 3", "Ay3").await;
    let linked = to(&a_3, &b_3);
    let reopen = format!("{linked}, recipient_entry_id = NULL, status = 'pending'");
    let updated = format!("{linked}, status = 'sender_updated'");
    for assignments in [&linked, &updated, &reopen] {
        let moved = try_update(&state, a_id, &pid, assignments).await;
        assert_eq!(moved, forbidden, "accepted: {assignments}");
    }
    a.void(&bill["id"]).await;
    act(&b, &pid, "apply-void").await;
    assert_eq!(try_update(&state, a_id, &pid, &linked).await, forbidden);
    assert_eq!(try_update(&state, a_id, &pid, &reopen).await, Ok(1));
}

/// Without the person in the entry an accepted proposal only means that B kept their own copy.
#[sqlx::test]
async fn friend_who_kept_their_entry_is_not_told_when_the_bill_is_voided(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    act(&b, &pid, "accept").await;
    a.edited(&bill["id"], shared_bill(&bank, &local, 30_000))
        .await;
    assert_eq!(act(&b, &pid, "decline").await["status"], "accepted");
    let splits = splits_of(&b).await;
    let notifications = b.get("/api/v1/notifications").await;

    assert_eq!(a.void(&bill["id"]).await.0, StatusCode::OK);
    assert_eq!(splits_of(&b).await, splits);
    assert_eq!(b.get("/api/v1/notifications").await, notifications);
}

/// Voiding twice succeeds, but only the first time is news.
#[sqlx::test]
async fn friend_who_kept_their_entry_is_not_told_when_the_void_is_repeated(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    act(&b, &pid, "accept").await;
    a.void(&bill["id"]).await;
    let status = splits_of(&b).await["incoming"][0]["status"].clone();
    assert_eq!(status, "sender_voided");
    assert_eq!(act(&b, &pid, "decline").await["status"], "accepted");
    let splits = splits_of(&b).await;

    assert_eq!(a.void(&bill["id"]).await.0, StatusCode::OK);
    assert_eq!(splits_of(&b).await, splits);
}

#[sqlx::test]
async fn accepting_after_linking_again_uses_the_person_of_the_current_link(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_old, b_old) = link_pair(&a, &b, "Minh", "Ay").await;
    let bank = a.bank().await;
    let updated = a.saved(shared_bill(&bank, &a_old, 30_000)).await;
    let voided = a.saved(shared_bill(&bank, &a_old, 10_000)).await;
    a.saved(shared_bill(&bank, &a_old, 5_000)).await;
    let incoming = async |amount: i64| {
        let splits = splits_of(&b).await;
        let all = splits["incoming"].as_array().unwrap();
        let found = all.iter().find(|p| p["amount"] == krw(amount));
        found.unwrap().clone()
    };
    let paid_by =
        async |split: &Value| b.entry(&split["entry_id"]).await["event"]["paid_by"].clone();

    unlink(&b, &b_old).await;
    let uri = format!("/api/v1/counterparties/{}", b_old.as_str().unwrap());
    let archive = Some(json!({ "archived": true }));
    assert_eq!(b.call("PATCH", &uri, archive).await.0, StatusCode::OK);
    let (a_new, b_new) = link_pair(&a, &b, "Minh 2", "Ay2").await;

    // A has not saved either bill since.
    for amount in [30_000, 10_000] {
        let accepted = act(&b, &incoming(amount).await["id"], "accept").await;
        assert_eq!(accepted["counterparty_id"], b_new);
        assert_eq!(paid_by(&accepted).await, b_new);
    }

    a.edited(&updated["id"], shared_bill(&bank, &a_new, 20_000))
        .await;
    let update = incoming(20_000).await;
    assert_eq!(update["status"], "sender_updated");
    let applied = act(&b, &update["id"], "accept").await;
    assert_eq!(applied["entry_id"], update["entry_id"]);
    assert_eq!(paid_by(&applied).await, b_new);
    a.void(&voided["id"]).await;
    assert_eq!(incoming(10_000).await["status"], "sender_voided");

    // Without a link the proposal's own person stays.
    unlink(&b, &b_new).await;
    let refused = b
        .call(
            "POST",
            &format!(
                "/api/v1/splits/{}/accept",
                incoming(5_000).await["id"].as_str().unwrap()
            ),
            Some(json!({})),
        )
        .await;
    assert_eq!(refused.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(incoming(5_000).await["counterparty_id"], b_old);
}

/// B accepted the bill on `Minh`; A then saved it with `Minh 2`, linked to B, and unlinked.
async fn moved_to_a_second_person(a: &User, b: &User, amount: i64) -> (Value, Value, Value) {
    let (a_1, b_1) = link_pair(a, b, "Minh", "Ay").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_1, 30_000)).await;
    let pid = splits_of(b).await["incoming"][0]["id"].clone();
    act(b, &pid, "accept").await;
    unlink(b, &b_1).await;
    let (a_2, _) = link_pair(a, b, "Minh 2", "Ay2").await;
    a.edited(&bill["id"], shared_bill(&bank, &a_2, amount))
        .await;
    unlink(a, &a_2).await;
    (bill["id"].clone(), bank, a_2)
}

#[sqlx::test]
async fn new_description_after_unlinking_a_second_person_is_not_a_removal(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (bill, bank, a_2) = moved_to_a_second_person(&a, &b, 20_000).await;
    let splits = splits_of(&b).await;
    assert_eq!(splits["incoming"][0]["status"], "sender_updated");
    let notifications = b.get("/api/v1/notifications").await;

    let mut body = shared_bill(&bank, &a_2, 20_000);
    body["description"] = json!("BBQ v2");
    a.edited(&bill, body).await;
    assert_eq!(splits_of(&b).await, splits);
    assert_eq!(b.get("/api/v1/notifications").await, notifications);
}

#[sqlx::test]
async fn friend_is_told_when_their_second_person_leaves_after_unlinking(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (bill, bank, _) = moved_to_a_second_person(&a, &b, 30_000).await;
    let status = async || splits_of(&b).await["incoming"][0]["status"].clone();
    assert_eq!(status().await, "accepted");

    let local = a.person("Local").await;
    a.edited(&bill, shared_bill(&bank, &local, 30_000)).await;
    assert_eq!(status().await, "sender_voided");
    let notifications = b.get("/api/v1/notifications").await;
    assert_eq!(notifications["items"][0]["payload"]["kind"], "split_voided");
}

/// The recipient may move only their side of a pending proposal, the sender only their own side of
/// one that is not pending; both only to the person of the link between the two.
#[sqlx::test]
async fn each_party_can_move_only_their_own_side_and_only_to_the_linked_person(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let c = User::new(&state, &pool, "c@x.com").await;
    let (a_old, b_old) = link_pair(&a, &b, "Minh", "Ay").await;
    let (a_c, _) = link_pair(&a, &c, "Cee", "Ay").await;
    let (b_c, _) = link_pair(&b, &c, "Cee", "Bee").await;
    let (a_other, b_other) = (a.person("Other").await, b.person("Private").await);
    let bank = a.bank().await;
    a.saved(shared_bill(&bank, &a_old, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    let a_id = user_id(&pool, "a@x.com").await;
    let b_id = user_id(&pool, "b@x.com").await;
    let sender = |cp: &Value| format!("sender_counterparty_id = '{}'", cp.as_str().unwrap());
    let recipient = |cp: &Value| format!("recipient_counterparty_id = '{}'", cp.as_str().unwrap());
    let forbidden = Err("42501".to_string());

    unlink(&b, &b_old).await;
    let unlinked = try_update(&state, b_id, &pid, &recipient(&b_other)).await;
    assert_eq!(unlinked, forbidden);
    let (a_new, b_new) = link_pair(&a, &b, "Minh 2", "Ay2").await;

    let own = recipient(&b_new);
    for assignments in [
        recipient(&b_other),
        recipient(&b_c),
        sender(&a_new),
        format!("{own}, {}", sender(&a_new)),
        format!("{own}, status = 'declined'"),
        format!("{own}, status = 'cancelled'"),
        format!("{own}, amount_minor = 1"),
    ] {
        let moved = try_update(&state, b_id, &pid, &assignments).await;
        assert_eq!(moved, forbidden, "recipient: {assignments}");
    }
    assert_eq!(try_update(&state, b_id, &pid, &own).await, Ok(1));
    let pending = try_update(&state, a_id, &pid, &sender(&a_new)).await;
    assert_eq!(pending, forbidden, "a pending proposal moves on both sides");

    act(&b, &pid, "accept").await;
    unlink(&b, &b_new).await;
    let gone = try_update(&state, a_id, &pid, &sender(&a_new)).await;
    assert_eq!(gone, forbidden, "no link");
    let (a_3, b_3) = link_pair(&a, &b, "Minh 3", "Ay3").await;
    let live = try_update(&state, b_id, &pid, &recipient(&b_3)).await;
    assert_eq!(live, forbidden, "a live entry");
    for assignments in [
        sender(&a_other),
        sender(&a_c),
        format!("{}, {}", sender(&a_3), recipient(&b_3)),
    ] {
        let moved = try_update(&state, a_id, &pid, &assignments).await;
        assert_eq!(moved, forbidden, "sender: {assignments}");
    }
    let by_recipient = try_update(&state, b_id, &pid, &sender(&a_3)).await;
    assert_eq!(by_recipient, forbidden);
    assert_eq!(try_update(&state, a_id, &pid, &sender(&a_3)).await, Ok(1));
}

#[sqlx::test]
async fn editing_a_bill_while_the_friend_deletes_their_account_does_not_deadlock(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;

    // A's edit has the proposal and waits for the notification it marks read.
    let mut gate = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM notifications FOR UPDATE")
        .execute(&mut *gate)
        .await
        .unwrap();
    let delete = async {
        waiting(&pool, 1).await;
        let password = json!({ "password": "correct horse battery" });
        b.call("DELETE", "/api/v1/me", Some(password)).await
    };
    let release = async {
        waiting(&pool, 2).await;
        gate.commit().await.unwrap();
    };
    let edit = a.edited(&bill["id"], shared_bill(&bank, &a_cp, 20_000));
    let (_, deleted, ()) = tokio::join!(edit, delete, release);
    assert_eq!(deleted.0, StatusCode::NO_CONTENT, "{}", deleted.1);
    assert_eq!(splits_of(&a).await["outgoing"], json!([]));
}

/// B accepted 30,000 and has not applied A's update to 20,000 when A unlinks.
#[sqlx::test]
async fn new_amount_after_unlinking_withdraws_an_update_that_was_not_applied(pool: PgPool) {
    let state = state(&pool).await;
    let a = User::new(&state, &pool, "a@x.com").await;
    let b = User::new(&state, &pool, "b@x.com").await;
    let (a_cp, _) = link_pair(&a, &b, "Minh", "Long").await;
    let local = a.person("Local").await;
    let bank = a.bank().await;
    let bill = a.saved(shared_bill(&bank, &a_cp, 30_000)).await;
    let pid = splits_of(&b).await["incoming"][0]["id"].clone();
    let a_id = user_id(&pool, "a@x.com").await;
    let accept_for_b = async || try_update(&state, a_id, &pid, "status = 'accepted'").await;
    let forbidden = Err("42501".to_string());
    let status = async || splits_of(&b).await["incoming"][0]["status"].clone();

    let recipient_entry = format!("recipient_entry_id = '{}'", bill["id"].as_str().unwrap());
    assert_eq!(accept_for_b().await, forbidden, "pending");
    let entry = act(&b, &pid, "accept").await["entry_id"].clone();
    let entry_uri = format!("/api/v1/entries/{}", entry.as_str().unwrap());
    let kept = b.get(&entry_uri).await;
    a.edited(&bill["id"], shared_bill(&bank, &a_cp, 20_000))
        .await;
    unlink(&a, &a_cp).await;
    let mut described = shared_bill(&bank, &a_cp, 20_000);
    described["description"] = json!("BBQ v2");
    a.edited(&bill["id"], described).await;
    assert_eq!(status().await, "sender_updated", "only a description");
    let swapped = format!("status = 'accepted', {recipient_entry}");
    assert_eq!(
        try_update(&state, a_id, &pid, &swapped).await,
        forbidden,
        "another entry"
    );

    a.edited(&bill["id"], shared_bill(&bank, &a_cp, 10_000))
        .await;
    assert_eq!(status().await, "accepted");
    assert_eq!(b.get(&entry_uri).await, kept);
    let notifications = b.get("/api/v1/notifications").await;
    assert_eq!(notifications["unread_count"], 0, "{notifications}");
    // A tap on a page that still shows the update no longer applies it.
    act(&b, &pid, "accept").await;
    assert_eq!(b.get(&entry_uri).await, kept);

    // B is still in the bill, so leaving it is still told.
    a.edited(&bill["id"], shared_bill(&bank, &local, 10_000))
        .await;
    assert_eq!(status().await, "sender_voided");
    assert_eq!(accept_for_b().await, forbidden, "sender_voided");
}
