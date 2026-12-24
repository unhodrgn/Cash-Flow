mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use cashflow_api::{app, db};
use common::{User, event, krw, send, state, uuid};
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
