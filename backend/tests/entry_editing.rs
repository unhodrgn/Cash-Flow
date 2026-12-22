mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::{
    User, count, dated, event, krw, lunch, money, owes, post_entry, send, share, state, uuid,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

impl User {
    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (status, _, res) = send(&self.state, method, uri, body, Some(&self.cookie)).await;
        (status, res)
    }

    async fn get(&self, uri: &str) -> Value {
        let (status, res) = self.call("GET", uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri} {res}");
        res
    }

    async fn entry(&self, id: &Value) -> Value {
        self.get(&path(id)).await
    }

    async fn put(&self, id: &Value, body: Value) -> (StatusCode, Value) {
        self.call("PUT", &path(id), Some(body)).await
    }

    async fn edited(&self, id: &Value, body: Value) -> Value {
        let (status, res) = self.put(id, body).await;
        assert_eq!(status, StatusCode::OK, "{res}");
        res
    }

    async fn void(&self, id: &Value) -> (StatusCode, Value) {
        self.call("POST", &format!("{}/void", path(id)), None).await
    }

    async fn put_rejected(&self, id: &Value, body: Value, field: &str, reason: &str) {
        let (status, res) = self.put(id, body.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body} {res}");
        assert_eq!(res["error"]["fields"], json!({field: reason}), "{body}");
    }

    async fn balance(&self, account: &Value) -> i64 {
        let accounts = self.get("/api/v1/accounts").await;
        let mut all = accounts.as_array().unwrap().iter();
        let found = all.find(|a| a["id"] == *account).unwrap();
        found["balance"]["amount_minor"].as_i64().unwrap()
    }

    /// The ids of a list, following `next` to the end, and the size of each page.
    async fn listed(&self, query: &str) -> (Vec<Value>, Vec<usize>) {
        let (mut ids, mut pages) = (Vec::new(), Vec::new());
        let mut uri = format!("/api/v1/entries?{query}");
        loop {
            let page = self.get(&uri).await;
            let items = page["items"].as_array().unwrap();
            pages.push(items.len());
            ids.extend(items.iter().map(|e| e["id"].clone()));
            let Some(next) = page["next"].as_str() else {
                return (ids, pages);
            };
            uri = format!("/api/v1/entries?{query}&cursor={next}");
        }
    }
}

fn path(id: &Value) -> String {
    format!("/api/v1/entries/{}", id.as_str().unwrap())
}

/// The request that saves an entry as it was returned.
fn request(view: &Value) -> Value {
    let mut body = view["event"].clone();
    body["occurred_on"] = view["occurred_on"].clone();
    body["description"] = view["description"].clone();
    body
}

#[track_caller]
fn assert_conflict((status, res): (StatusCode, Value), code: &str) {
    assert_eq!(status, StatusCode::CONFLICT, "{res}");
    assert_eq!(res["error"]["code"], code);
}

#[track_caller]
fn assert_not_found((status, res): (StatusCode, Value)) {
    assert_eq!(status, StatusCode::NOT_FOUND, "{res}");
    assert_eq!(res["error"]["code"], "not_found");
}

/// (entry, action, before, after), oldest first.
async fn audit(owner: &PgPool) -> Vec<(Uuid, String, Value, Value)> {
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT entry_id, action, before::text, after::text FROM audit_log ORDER BY at",
    )
    .fetch_all(owner)
    .await
    .unwrap();
    let json = |text: String| serde_json::from_str(&text).unwrap();
    rows.into_iter()
        .map(|(id, action, before, after)| (id, action, json(before), json(after)))
        .collect()
}

/// The ids of all postings: an entry that was written again has new ones.
async fn postings(owner: &PgPool) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT id FROM postings ORDER BY id")
        .fetch_all(owner)
        .await
        .unwrap()
}

/// The category of an entry's expense posting.
async fn category(owner: &PgPool, entry: &Value) -> Option<String> {
    sqlx::query_scalar(
        "SELECT a.category_key FROM postings p JOIN accounts a ON a.id = p.account_id
         WHERE p.entry_id = $1 AND a.kind = 'expense'",
    )
    .bind(uuid(entry))
    .fetch_optional(owner)
    .await
    .unwrap()
}

/// The categories in an entry's view.
fn categories(view: &Value) -> Vec<&str> {
    let postings = view["postings"].as_array().unwrap().iter();
    postings
        .filter_map(|p| p["category_key"].as_str())
        .collect()
}

#[sqlx::test]
async fn put_of_its_own_event_changes_nothing(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let savings = ann.account("savings", "bank", "KRW", "2026-01-01").await;
    let card = ann
        .account("card", "credit_card", "KRW", "2026-01-01")
        .await;
    let loan = ann.account("loan", "loan", "KRW", "2026-01-01").await;
    let deposit = ann.account("deposit", "deposit", "KRW", "2026-01-01").await;
    let cny = ann.account("cny", "bank", "CNY", "2026-01-01").await;
    let (minh, lan) = (ann.person("Minh").await, ann.person("Lan").await);

    let bought = ann.saved(lunch(&bank, krw(10))).await;
    let bill = ann
        .saved(event(
            "shared_expense",
            json!({"from": bank, "amount": krw(10), "others": [share(&minh, 4), share(&lan, 4)]}),
        ))
        .await;
    let paid_for = ann
        .saved(event(
            "pay_for",
            json!({"from": card, "counterparty_id": minh, "amount": krw(10)}),
        ))
        .await;
    let mut saved = vec![bought.clone(), bill.clone(), paid_for.clone()];
    for (kind, fields) in [
        (
            "income",
            json!({"to": bank, "source": "salary", "amount": krw(10)}),
        ),
        ("expense", json!({"from": card, "amount": krw(10)})),
        ("expense", json!({"paid_by": minh, "amount": krw(10)})),
        (
            "expense",
            json!({"forgiven": minh, "category": "food", "amount": krw(1)}),
        ),
        (
            "card_payment",
            json!({"card": card, "from": bank, "amount": krw(10)}),
        ),
        ("card_fee", json!({"card": card, "amount": krw(10)})),
        (
            "transfer",
            json!({"from": bank, "to": savings, "amount": krw(10), "fee": krw(1)}),
        ),
        (
            "lend",
            json!({"from": bank, "counterparty_id": minh, "amount": krw(10)}),
        ),
        (
            "collect",
            json!({"to": bank, "counterparty_id": minh, "amount": krw(10)}),
        ),
        (
            "borrow",
            json!({"to": bank, "counterparty_id": minh, "amount": krw(10)}),
        ),
        (
            "borrow",
            json!({"to": bank, "loan": loan, "amount": krw(10)}),
        ),
        (
            "repay",
            json!({"from": bank, "loan": loan, "principal": krw(10), "interest": krw(1)}),
        ),
        (
            "refund",
            json!({"to": bank, "amount": krw(10), "category": "food"}),
        ),
        (
            "refund",
            json!({"to": bank, "amount": krw(5), "refund_of": bought["id"]}),
        ),
        (
            "refund",
            json!({"to": bank, "amount": krw(5), "refund_of": bill["id"], "others": []}),
        ),
        (
            "refund",
            json!({"to": card, "amount": krw(5), "refund_of": paid_for["id"],
                   "category": "food", "others": [share(&minh, 4)]}),
        ),
        (
            "deposit_paid",
            json!({"from": bank, "deposit": deposit, "amount": krw(10)}),
        ),
        (
            "deposit_returned",
            json!({"to": bank, "deposit": deposit, "amount": krw(10)}),
        ),
        (
            "exchange",
            json!({"from": cny, "from_amount": money(500, "CNY"), "to": bank,
                   "to_amount": krw(1000), "fee": money(5, "CNY")}),
        ),
        (
            "opening_balance",
            json!({"counterparty_id": minh, "direction": "owed_to_me", "amount": krw(10)}),
        ),
        (
            "opening_balance",
            json!({"counterparty_id": minh, "direction": "owed_by_me", "amount": krw(10)}),
        ),
        (
            "adjustment",
            json!({"account": card, "amount": krw(-10), "description": "counted again"}),
        ),
    ] {
        saved.push(ann.saved(event(kind, fields)).await);
    }

    let before = postings(&pool).await;
    for view in saved {
        assert_eq!(view["event"]["type"], view["type"], "{view}");
        assert_eq!(ann.entry(&view["id"]).await, view);
        assert_eq!(ann.edited(&view["id"], request(&view)).await, view);
    }
    assert_eq!(count(&pool, "audit_log").await, 0);
    assert_eq!(postings(&pool).await, before);
}

#[sqlx::test]
async fn edit_replaces_postings(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let card = ann
        .account("card", "credit_card", "KRW", "2026-01-01")
        .await;
    let old = ann.saved(lunch(&bank, krw(9_500))).await;
    let id = &old["id"];
    let new = ann
        .edited(
            id,
            json!({"type": "expense", "occurred_on": "2026-04-02", "description": "dinner",
                   "from": card, "category": "coffee", "amount": krw(12_000)}),
        )
        .await;
    assert_eq!(new["id"], *id);
    assert_eq!(new["occurred_on"], "2026-04-02");
    assert_eq!(new["description"], "dinner");
    assert_eq!(new["event"]["category"], "coffee");
    assert_eq!(ann.entry(id).await, new);
    assert_eq!(ann.balance(&bank).await, 0);
    assert_eq!(ann.balance(&card).await, 12_000);
    assert_eq!(count(&pool, "entries").await, 1);
    assert_eq!(count(&pool, "postings").await, 2);

    let rows = audit(&pool).await;
    assert_eq!(rows, [(uuid(id), "edit".into(), old, new)]);
    assert_eq!(rows[0].2["event"]["amount"], krw(9_500));
    assert_eq!(rows[0].3["event"]["amount"], krw(12_000));
}

#[sqlx::test]
async fn edit_can_change_the_type(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let minh = ann.person("Minh").await;
    let id = ann.saved(lunch(&bank, krw(60_000))).await["id"].clone();
    let shared = ann
        .edited(
            &id,
            event(
                "shared_expense",
                json!({"from": bank, "category": "food", "amount": krw(60_000),
                       "others": [share(&minh, 30_000)]}),
            ),
        )
        .await;
    assert_eq!(shared["type"], "shared_expense");
    assert_eq!(shared["event"]["others"], json!([share(&minh, 30_000)]));
    assert_eq!(count(&pool, "postings").await, 3);
    assert_eq!(ann.balance(&bank).await, -60_000);

    // A link comes and goes with the refund.
    let bought = ann.saved(lunch(&bank, krw(10))).await;
    let back = event(
        "refund",
        json!({"to": bank, "amount": krw(5), "refund_of": bought["id"]}),
    );
    assert_eq!(ann.edited(&id, back).await["refund_of"], bought["id"]);
    let plain = ann.edited(&id, lunch(&bank, krw(5))).await;
    assert_eq!(plain["refund_of"], Value::Null);
    assert_eq!(count(&pool, "entry_links").await, 0);
}

#[sqlx::test]
async fn edit_rules(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let minh = ann.person("Minh").await;

    // An own account's opening balance belongs to the account.
    let body = json!({
        "name": "old", "kind": "bank", "currency": "KRW", "opened_on": "2026-01-01",
        "opening_balance": krw(100)
    });
    let own = ann.create("/api/v1/accounts", body).await;
    let (ids, _) = ann
        .listed(&format!("account_id={}", own.as_str().unwrap()))
        .await;
    let opening = ann.entry(&ids[0]).await;
    assert_eq!(opening["type"], "opening_balance");
    assert_eq!(opening["event"], Value::Null);
    assert_conflict(
        ann.put(&ids[0], lunch(&bank, krw(1))).await,
        "account_opening",
    );
    assert_conflict(ann.void(&ids[0]).await, "account_opening");

    // An opening balance with a person stays one, and nothing else becomes one.
    let owed = ann.saved(owes("owed_to_me", &minh, krw(100))).await["id"].clone();
    let paid = ann.saved(lunch(&bank, krw(10))).await["id"].clone();
    ann.put_rejected(&owed, lunch(&bank, krw(1)), "type", "not_allowed")
        .await;
    let other = owes("owed_by_me", &minh, krw(1));
    ann.put_rejected(&paid, other, "type", "not_allowed").await;
    // Its own old version is neither a second opening balance nor an older entry.
    let later = dated("2026-03-06", owes("owed_to_me", &minh, krw(90)));
    ann.edited(&owed, later).await;
    let lend = event(
        "lend",
        json!({"from": bank, "counterparty_id": minh, "amount": krw(1)}),
    );
    let lent = ann.saved(dated("2026-03-07", lend.clone())).await["id"].clone();
    let too_late = dated("2026-03-08", owes("owed_to_me", &minh, krw(90)));
    ann.put_rejected(&owed, too_late, "occurred_on", "after_entries")
        .await;
    // Nor may it join another opening balance, in the other direction or of another person.
    let lan = ann.person("Lan").await;
    let taken = [
        owes("owed_by_me", &minh, krw(1)),
        owes("owed_to_me", &lan, krw(1)),
    ];
    for body in taken {
        ann.saved(body.clone()).await;
        ann.put_rejected(&owed, body, "counterparty_id", "opening_exists")
            .await;
    }
    ann.put_rejected(&lent, lend, "occurred_on", "before_opening")
        .await;

    // The rules of a new entry.
    for (body, field, reason) in [
        (
            dated("2999-01-01", lunch(&bank, krw(1))),
            "occurred_on",
            "in_future",
        ),
        (
            dated("2025-12-31", lunch(&bank, krw(1))),
            "occurred_on",
            "before_opening",
        ),
        (lunch(&json!(Uuid::new_v4()), krw(1)), "from", "not_found"),
        (lunch(&bank, krw(0)), "amount", "not_positive"),
        (
            event(
                "refund",
                json!({"to": bank, "amount": krw(5), "refund_of": paid}),
            ),
            "refund_of",
            "not_refundable",
        ),
    ] {
        ann.put_rejected(&paid, body, field, reason).await;
    }

    // A purchase with a refund keeps its type and cannot go, or move past the refund.
    let refund = event(
        "refund",
        json!({"to": bank, "amount": krw(5), "refund_of": paid}),
    );
    let back = ann.saved(dated("2026-03-20", refund.clone())).await["id"].clone();
    ann.saved(dated("2026-03-25", refund)).await;
    let pay_for = event(
        "pay_for",
        json!({"from": bank, "counterparty_id": minh, "amount": krw(10)}),
    );
    assert_conflict(ann.put(&paid, pay_for.clone()).await, "has_refunds");
    assert_conflict(ann.void(&paid).await, "has_refunds");
    let late = dated("2026-03-21", lunch(&bank, krw(10)));
    ann.put_rejected(&paid, late.clone(), "occurred_on", "after_refund")
        .await;
    ann.edited(&paid, dated("2026-03-20", lunch(&bank, krw(10))))
        .await;
    // It may still change who paid.
    let treated = event(
        "expense",
        json!({"paid_by": minh, "category": "food", "amount": krw(10)}),
    );
    ann.edited(&paid, treated).await;

    // Deleted refunds no longer count.
    assert_eq!(ann.void(&back).await.0, StatusCode::OK);
    ann.edited(&paid, late).await;
    let refunds = format!("refund_of={}", paid.as_str().unwrap());
    let (left, _) = ann.listed(&refunds).await;
    assert_eq!(left.len(), 1);
    assert_eq!(ann.void(&left[0]).await.0, StatusCode::OK);
    ann.edited(&paid, dated("2026-03-20", pay_for)).await;

    // Nothing brings a deleted entry back.
    assert_eq!(ann.void(&paid).await.0, StatusCode::OK);
    assert_conflict(ann.put(&paid, lunch(&bank, krw(10))).await, "entry_void");
    assert_eq!(ann.entry(&paid).await["status"], "void");
}

#[sqlx::test]
async fn void_leaves_every_total(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let body = json!({
        "name": "bank", "kind": "bank", "currency": "KRW", "opened_on": "2026-01-01",
        "opening_balance": krw(1_000)
    });
    let bank = ann.create("/api/v1/accounts", body).await;
    let spent = event("expense", json!({"from": bank, "amount": krw(10)}));
    let old = ann.saved(spent.clone()).await;
    let id = &old["id"];
    let abroad = ann.account("cny", "bank", "CNY", "2026-01-01").await;
    let abroad = event(
        "expense",
        json!({"from": abroad, "amount": money(5, "CNY")}),
    );
    ann.saved(abroad).await;
    ann.saved(event("expense", json!({"from": bank, "amount": krw(20)})))
        .await;
    let summary = "/api/v1/entries/to-confirm";
    assert_eq!(
        ann.get(summary).await,
        json!({"count": 3, "amounts": [money(5, "CNY"), krw(30)]})
    );

    let (status, gone) = ann.void(id).await;
    assert_eq!(status, StatusCode::OK, "{gone}");
    assert_eq!(gone["status"], "void");
    assert_eq!(gone["postings"], old["postings"]);
    assert_eq!(ann.entry(id).await, gone);
    assert_eq!(ann.balance(&bank).await, 980);
    assert!(!ann.listed("").await.0.contains(id));
    assert!(!ann.listed("status=to_confirm").await.0.contains(id));
    assert_eq!(
        ann.get(summary).await,
        json!({"count": 2, "amounts": [money(5, "CNY"), krw(20)]})
    );
    // Four entries of two postings each, the opening balance included.
    assert_eq!(count(&pool, "postings").await, 8);
    let row = (uuid(id), "void".into(), old.clone(), gone.clone());
    assert_eq!(audit(&pool).await, [row]);

    assert_eq!(ann.void(id).await, (StatusCode::OK, gone));
    assert_eq!(count(&pool, "audit_log").await, 1);
}

#[sqlx::test]
async fn recategorising_a_purchase_moves_its_refunds(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let minh = ann.person("Minh").await;
    let bill = |category: Option<&str>, amount: i64| {
        event(
            "shared_expense",
            json!({"from": bank, "category": category, "amount": krw(amount),
                   "others": [share(&minh, 40)]}),
        )
    };
    let bought = ann.saved(bill(None, 100)).await["id"].clone();
    let refund = |others: Value| {
        let body = event(
            "refund",
            json!({"to": bank, "amount": krw(10), "refund_of": bought, "others": others}),
        );
        dated("2026-04-05", body)
    };
    let mine = ann.saved(refund(json!([]))).await;
    let theirs = ann.saved(refund(json!([share(&minh, 10)]))).await;
    let deleted = ann.saved(refund(json!([]))).await["id"].clone();
    ann.void(&deleted).await;
    let summary = "/api/v1/entries/to-confirm";
    assert_eq!(
        ann.get(summary).await,
        json!({"count": 2, "amounts": [krw(50)]})
    );
    let edits = async || {
        let rows = audit(&pool).await.into_iter();
        let edits = rows.filter(|r| r.1 == "edit").map(|r| r.0);
        edits.collect::<Vec<_>>()
    };

    // Another amount alone leaves the refunds as they are.
    let of_refund = "SELECT id FROM postings WHERE entry_id = $1 ORDER BY id";
    let refund_postings = async || -> Vec<Uuid> {
        let query = sqlx::query_scalar(of_refund).bind(uuid(&mine["id"]));
        query.fetch_all(&pool).await.unwrap()
    };
    let untouched = refund_postings().await;
    ann.edited(&bought, bill(None, 90)).await;
    assert_eq!(refund_postings().await, untouched);
    assert_eq!(ann.entry(&mine["id"]).await, mine);
    assert_eq!(edits().await, [uuid(&bought)]);

    let new = ann.edited(&bought, bill(Some("food"), 90)).await;
    assert_eq!(new["status"], "confirmed");
    let moved = ann.entry(&mine["id"]).await;
    assert_eq!(moved["status"], "confirmed");
    assert_eq!(moved["occurred_on"], "2026-04-05");
    assert_eq!(moved["refund_of"], bought);
    for id in [&bought, &mine["id"]] {
        assert_eq!(category(&pool, id).await.as_deref(), Some("food"));
    }
    assert_eq!(ann.entry(&theirs["id"]).await, theirs);
    assert_eq!(
        category(&pool, &deleted).await.as_deref(),
        Some("uncategorised")
    );
    assert_eq!(ann.entry(&deleted).await["status"], "void");
    assert_eq!(ann.get(summary).await, json!({"count": 0, "amounts": []}));

    // One row for each entry that changed; the friends' refund did not.
    let mut changed = edits().await.split_off(1);
    changed.sort();
    let mut expected = [uuid(&bought), uuid(&mine["id"])];
    expected.sort();
    assert_eq!(changed, expected);
    let rows = audit(&pool).await;
    let row = rows.iter().find(|r| r.0 == uuid(&mine["id"])).unwrap();
    assert_eq!((&row.2, &row.3), (&mine, &moved));

    // A plain expense moves its refund too, and the refund's view names the category.
    let spent = event("expense", json!({"from": bank, "amount": krw(10)}));
    let spent = ann.saved(spent).await["id"].clone();
    let back = event(
        "refund",
        json!({"to": bank, "amount": krw(5), "refund_of": spent}),
    );
    let back = ann.saved(back).await;
    assert_eq!(categories(&back), ["uncategorised"]);
    ann.edited(&spent, lunch(&bank, krw(10))).await;
    let back = ann.entry(&back["id"]).await;
    assert_eq!(categories(&back), ["food"]);
    assert_eq!(back["event"]["category"], Value::Null);
    assert_eq!(back["status"], "confirmed");
}

#[sqlx::test]
async fn a_kept_date_is_never_in_the_future(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let live_in = async |zone: &str| {
        let body = Some(json!({ "timezone": zone }));
        let (status, _) = ann.call("PATCH", "/api/v1/me", body).await;
        assert_eq!(status, StatusCode::OK);
    };
    let today: Date = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Pacific/Kiritimati')::date")
        .fetch_one(&pool)
        .await
        .unwrap();
    let bank = ann.bank().await;
    let on = |date: Date, body: Value| dated(&date.to_string(), body);
    live_in("Pacific/Kiritimati").await;
    let spent = event("expense", json!({"from": bank, "amount": krw(10)}));
    let spent = ann.saved(on(today, spent)).await;
    let refund = event(
        "refund",
        json!({"to": bank, "amount": krw(5), "refund_of": spent["id"]}),
    );
    let back = ann.saved(on(today, refund.clone())).await["id"].clone();

    // There it is still yesterday.
    live_in("Pacific/Pago_Pago").await;
    assert_eq!(ann.edited(&spent["id"], request(&spent)).await, spent);
    ann.edited(&spent["id"], on(today, lunch(&bank, krw(10))))
        .await;
    assert_eq!(categories(&ann.entry(&back).await), ["food"]);
    let later = on(today.next_day().unwrap(), refund);
    ann.put_rejected(&back, later, "occurred_on", "in_future")
        .await;
}

#[sqlx::test]
async fn replay_after_edit_returns_the_edited_entry(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let body = lunch(&bank, krw(9_500));
    let (_, first) = post_entry(&state, &ann.cookie, Some("k1"), &body).await;
    let edited = ann.edited(&first["id"], lunch(&bank, krw(12_000))).await;
    assert_ne!(edited, first);
    let replay = post_entry(&state, &ann.cookie, Some("k1"), &body).await;
    assert_eq!(replay, (StatusCode::OK, edited));
    assert_eq!(count(&pool, "entries").await, 1);
}

/// Waits until `n` requests are held back by a lock.
async fn waiting(owner: &PgPool, n: i64) {
    let sql = "SELECT count(*) FROM pg_stat_activity
               WHERE datname = current_database() AND wait_event_type = 'Lock'";
    for attempt in 0.. {
        let found: i64 = sqlx::query_scalar(sql).fetch_one(owner).await.unwrap();
        if found == n {
            return;
        }
        assert!(attempt < 500, "{found} of {n} requests are waiting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[sqlx::test]
async fn concurrent_edits_keep_one_posting_set(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    // The first request reaches the user's lock before the second starts, and both wait there.
    let race = async |first: (&str, String, Option<Value>),
                      second: (&str, String, Option<Value>)| {
        let mut gate = pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM users FOR NO KEY UPDATE")
            .execute(&mut *gate)
            .await
            .unwrap();
        let second = async {
            waiting(&pool, 1).await;
            ann.call(second.0, &second.1, second.2).await
        };
        let release = async {
            waiting(&pool, 2).await;
            gate.commit().await.unwrap();
        };
        let (a, b, ()) = tokio::join!(ann.call(first.0, &first.1, first.2), second, release);
        (a, b)
    };
    let edit = |id: &Value, amount| ("PUT", path(id), Some(lunch(&bank, krw(amount))));
    let void = |id: &Value| ("POST", format!("{}/void", path(id)), None);

    let old = ann.saved(lunch(&bank, krw(1))).await;
    let id = &old["id"];
    let (a, b) = race(edit(id, 2), edit(id, 3)).await;
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(count(&pool, "postings").await, 2);
    assert_eq!(ann.balance(&bank).await, -3);
    assert_eq!(ann.entry(id).await, b.1);
    // Each edit saw the one before it.
    let edits: Vec<_> = audit(&pool).await.into_iter().map(|r| (r.2, r.3)).collect();
    assert_eq!(edits, [(old.clone(), a.1.clone()), (a.1, b.1)]);

    let (a, b) = race(edit(id, 4), void(id)).await;
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(b.1["status"], "void");
    let last = audit(&pool).await.pop().unwrap();
    assert_eq!((last.2, last.3), (a.1, b.1));

    let id = &ann.saved(lunch(&bank, krw(1))).await["id"];
    let (a, b) = race(void(id), edit(id, 5)).await;
    assert_eq!(a.0, StatusCode::OK);
    assert_conflict(b, "entry_void");
    assert_eq!(ann.entry(id).await, a.1);
    assert_eq!(ann.balance(&bank).await, 0);
    assert_eq!(count(&pool, "postings").await, 4);
}

#[sqlx::test]
async fn list_pages_without_gaps(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let mut expected = Vec::new();
    for n in 0..120 {
        // The second half on one date, the first half on six others, newest last.
        let day = if n < 60 { n / 10 + 1 } else { 10 };
        let on = format!("2026-03-{day:02}");
        let id = ann.saved(dated(&on, lunch(&bank, krw(1)))).await["id"].clone();
        expected.push((day, n, id));
    }
    // Half of that date in the same instant, so only the id tells them apart.
    let tied: Vec<Uuid> = expected[90..].iter().map(|e| uuid(&e.2)).collect();
    sqlx::query("UPDATE entries SET created_at = now() + interval '1 day' WHERE id = ANY($1)")
        .bind(&tied)
        .execute(&pool)
        .await
        .unwrap();
    for entry in &mut expected[90..] {
        entry.1 = 1_000;
    }
    expected.sort_by_key(|(day, n, id)| std::cmp::Reverse((*day, *n, uuid(id))));
    let expected: Vec<Value> = expected.into_iter().map(|e| e.2).collect();
    let (ids, pages) = ann.listed("").await;
    assert_eq!(pages, [50, 50, 20]);
    assert_eq!(ids, expected);
    for id in &ids[..70] {
        ann.void(id).await;
    }
    // Exactly one full page: there is no empty one after it.
    assert_eq!(ann.listed("").await, (ids[70..].to_vec(), vec![50]));
    // A cursor still works after its entry is deleted.
    let after_void = format!("cursor={}", ids[69].as_str().unwrap());
    assert_eq!(ann.listed(&after_void).await.0, ids[70..]);

    // Filters, which combine with AND.
    let cash = ann.account("cash", "cash", "KRW", "2026-01-01").await;
    let minh = ann.person("Minh").await;
    let bought = event(
        "pay_for",
        json!({"from": cash, "counterparty_id": minh, "amount": krw(5)}),
    );
    let bought = ann.saved(bought).await["id"].clone();
    let unsorted = ann
        .saved(event("expense", json!({"from": cash, "amount": krw(5)})))
        .await["id"]
        .clone();
    let back = ann
        .saved(event(
            "refund",
            json!({"to": bank, "amount": krw(5), "refund_of": unsorted}),
        ))
        .await["id"]
        .clone();
    let s = |id: &Value| id.as_str().unwrap().to_string();
    for (query, expected) in [
        ("status=to_confirm".to_string(), vec![&back, &unsorted]),
        (format!("account_id={}", s(&cash)), vec![&unsorted, &bought]),
        (format!("counterparty_id={}", s(&minh)), vec![&bought]),
        (format!("refund_of={}", s(&unsorted)), vec![&back]),
        (
            format!("status=to_confirm&account_id={}", s(&cash)),
            vec![&unsorted],
        ),
        (
            format!("account_id={}&counterparty_id={}", s(&bank), s(&minh)),
            vec![],
        ),
        (format!("cursor={}", Uuid::new_v4()), vec![]),
        (
            format!("status=to_confirm&cursor={}", s(&back)),
            vec![&unsorted],
        ),
    ] {
        let page = ann.get(&format!("/api/v1/entries?{query}")).await;
        let found = page["items"].as_array().unwrap().iter();
        let found: Vec<&Value> = found.map(|e| &e["id"]).collect();
        assert_eq!(found, expected, "{query}");
        assert_eq!(page["next"], Value::Null, "{query}");
    }

    // The account is on two postings of this entry: the transfer and its fee.
    let moved = event(
        "transfer",
        json!({"from": cash, "to": bank, "amount": krw(5), "fee": krw(1)}),
    );
    let moved = ann.saved(moved).await["id"].clone();
    let page = ann
        .get(&format!("/api/v1/entries?account_id={}", s(&cash)))
        .await;
    assert_eq!(page["items"][0], ann.entry(&moved).await);
    assert_eq!(page["items"].as_array().unwrap().len(), 3);

    for query in [
        "cursor=abc",
        "account_id=1",
        "status=void",
        "status=confirmed",
        "acount_id=x",
    ] {
        let (status, res) = ann
            .call("GET", &format!("/api/v1/entries?{query}"), None)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query} {res}");
        assert_eq!(res["error"]["code"], "invalid_query", "{query}");
    }
}

#[sqlx::test]
async fn entries_are_private(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bob = User::new(&state, &pool, "bob@x.com").await;
    let (ann_bank, bob_bank) = (ann.bank().await, bob.bank().await);
    let spent = |bank: &Value| event("expense", json!({"from": bank, "amount": krw(10)}));
    let hers = ann.saved(spent(&ann_bank)).await;
    let his = bob.saved(spent(&bob_bank)).await["id"].clone();

    for id in [&hers["id"], &json!("abc"), &json!(Uuid::new_v4())] {
        assert_not_found(bob.call("GET", &path(id), None).await);
        assert_not_found(bob.put(id, lunch(&bob_bank, krw(1))).await);
        assert_not_found(bob.void(id).await);
    }
    assert_eq!(ann.entry(&hers["id"]).await, hers);
    assert_eq!(count(&pool, "audit_log").await, 0);

    assert_eq!(bob.listed("").await.0, [his]);
    let theirs = format!("account_id={}", ann_bank.as_str().unwrap());
    assert_eq!(bob.listed(&theirs).await.0, Vec::<Value>::new());
    assert_eq!(
        bob.get("/api/v1/entries/to-confirm").await,
        json!({"count": 1, "amounts": [krw(10)]})
    );
}
