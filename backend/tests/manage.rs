mod common;

use axum::http::StatusCode;
use common::{
    User, assert_conflict, assert_not_found, audit, count, event, krw, lunch, money, owes, race,
    share, state, uuid,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PEOPLE: &str = "/api/v1/counterparties";
const CATEGORIES: &str = "/api/v1/categories";

fn account(id: &Value) -> String {
    format!("/api/v1/accounts/{}", id.as_str().unwrap())
}

fn person(id: &Value) -> String {
    format!("{PEOPLE}/{}", id.as_str().unwrap())
}

fn category(key: &str) -> String {
    format!("{CATEGORIES}/{key}")
}

impl User {
    async fn patch(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.call("PATCH", uri, Some(body)).await
    }

    async fn patched(&self, uri: &str, body: Value) -> Value {
        let (status, res) = self.patch(uri, body).await;
        assert_eq!(status, StatusCode::OK, "{uri} {res}");
        res
    }

    /// An account with an opening balance on 2026-01-01.
    async fn opened(&self, kind: &str, amount: i64) -> Value {
        let body = json!({
            "name": kind, "kind": kind, "currency": "KRW", "opened_on": "2026-01-01",
            "opening_balance": krw(amount)
        });
        self.create("/api/v1/accounts", body).await
    }

    async fn new_category(&self, body: Value) -> (StatusCode, Value) {
        self.call("POST", CATEGORIES, Some(body)).await
    }

    async fn own_category(&self, body: Value) -> Value {
        let (status, res) = self.new_category(body).await;
        assert_eq!(status, StatusCode::CREATED, "{res}");
        res
    }

    async fn category(&self, key: &str) -> Value {
        let list = self.get(CATEGORIES).await;
        let mut all = list.as_array().unwrap().iter();
        all.find(|c| c["key"] == key).unwrap().clone()
    }
}

#[track_caller]
fn assert_invalid((status, res): (StatusCode, Value), fields: Value) {
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{res}");
    assert_eq!(res["error"]["fields"], fields);
}

#[track_caller]
fn assert_ok((status, res): (StatusCode, Value)) {
    assert!(status.is_success(), "{status} {res}");
}

/// The errors every `PATCH` with a name has.
async fn name_errors(user: &User, uri: &str) {
    for (name, reason) in [
        (" ".to_string(), "required"),
        ("a\0".into(), "invalid"),
        ("a".repeat(51), "too_long"),
    ] {
        let res = user.patch(uri, json!({ "name": name })).await;
        assert_invalid(res, json!({ "name": reason }));
    }
    let (status, res) = user.patch(uri, json!({"nmae": "x"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{res}");
    assert_eq!(res["error"]["code"], "invalid_body");
}

#[sqlx::test]
async fn rename_and_archive_an_account(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = account(&ann.bank().await);
    let view = ann.patched(&bank, json!({"name": "  Kookmin "})).await;
    assert_eq!(
        view,
        json!({
            "id": view["id"], "name": "Kookmin", "kind": "bank", "currency": "KRW",
            "is_cash": true, "opened_on": "2026-01-01", "archived": false,
            "balance": krw(0), "opening_balance": krw(0)
        })
    );
    let list = async || ann.get("/api/v1/accounts").await;
    assert_eq!(list().await, json!([view]));
    for same in [json!({}), json!({"name": null, "archived": null})] {
        assert_eq!(ann.patched(&bank, same).await, view);
    }

    let gone = ann.patched(&bank, json!({"archived": true})).await;
    assert_eq!(gone["archived"], true);
    assert_eq!(list().await, json!([gone]));
    assert_eq!(ann.patched(&bank, json!({"archived": true})).await, gone);
    let gone = ann.patched(&bank, json!({"name": "Old"})).await;
    assert_eq!(
        (&gone["name"], &gone["archived"]),
        (&json!("Old"), &json!(true))
    );

    // An archived account does not hold its name; an open one does.
    let other = account(&ann.account("Old", "bank", "KRW", "2026-01-01").await);
    let open = json!({"archived": false});
    assert_conflict(ann.patch(&bank, open.clone()).await, "name_in_use");
    assert_eq!(list().await[0], gone);
    let back = json!({"archived": false, "name": "Older"});
    assert_eq!(ann.patched(&bank, back).await["archived"], false);
    let taken = json!({"name": "Older"});
    assert_conflict(ann.patch(&other, taken).await, "name_in_use");

    name_errors(&ann, &bank).await;
    let both = json!({"name": "", "opening_balance": money(1, "USD")});
    assert_invalid(
        ann.patch(&bank, both).await,
        json!({"name": "required", "opening_balance": "currency_mismatch"}),
    );
}

#[sqlx::test]
async fn archive_needs_a_zero_balance(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let gone = json!({"archived": true});
    let bank = ann.opened("bank", 100).await;
    let refused = json!({"archived": true, "name": "x"});
    assert_conflict(
        ann.patch(&account(&bank), refused).await,
        "balance_not_zero",
    );
    let list = ann.get("/api/v1/accounts").await;
    assert_eq!(
        (&list[0]["archived"], &list[0]["name"]),
        (&json!(false), &json!("bank"))
    );
    // What counts is the balance, not the opening balance.
    ann.saved(lunch(&bank, krw(100))).await;
    ann.patched(&account(&bank), gone.clone()).await;

    let empty = json!({"archived": true, "opening_balance": krw(0)});
    let cash = account(&ann.opened("cash", 100).await);
    let view = ann.patched(&cash, empty).await;
    assert_eq!(
        (&view["archived"], &view["balance"]),
        (&json!(true), &krw(0))
    );

    // A deleted entry leaves the balance.
    let card = ann.opened("credit_card", 0).await;
    let spent = ann.saved(lunch(&card, krw(5))).await;
    assert_conflict(
        ann.patch(&account(&card), gone.clone()).await,
        "balance_not_zero",
    );
    assert_ok(ann.void(&spent["id"]).await);
    ann.patched(&account(&card), gone.clone()).await;

    // Both debts are open, although the net is zero.
    let wallet = ann.opened("wallet", 0).await;
    let minh = ann.person("Minh").await;
    ann.saved(owes("owed_to_me", &minh, krw(10_000))).await;
    ann.saved(owes("owed_by_me", &minh, krw(10_000))).await;
    assert_eq!(ann.get(PEOPLE).await[0]["balances"], json!([]));
    let settle = |kind: &str, side: &str, amount: &str| {
        let fields = json!({side: wallet, "counterparty_id": minh, amount: krw(10_000)});
        event(kind, fields)
    };
    let refused = async || {
        assert_conflict(
            ann.patch(&person(&minh), json!({"archived": true, "name": "x"}))
                .await,
            "balance_not_zero",
        );
    };
    refused().await;
    ann.saved(settle("collect", "to", "amount")).await;
    refused().await;
    ann.saved(settle("repay", "from", "principal")).await;
    let abroad = ann
        .saved(owes("owed_by_me", &minh, money(500, "USD")))
        .await;
    refused().await;
    assert_ok(ann.void(&abroad["id"]).await);
    let view = ann.patched(&person(&minh), gone).await;
    assert_eq!(
        view,
        json!({"id": minh, "name": "Minh", "archived": true, "linked_display_name": null, "balances": []})
    );
    assert_eq!(ann.get(PEOPLE).await, json!([view]));
}

#[sqlx::test]
async fn archived_accounts_are_frozen(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let (bank, old) = (ann.bank().await, ann.opened("cash", 0).await);
    let (minh, lan) = (ann.person("Minh").await, ann.person("Lan").await);
    let with_minh = |kind: &str, side: &str| {
        let fields = json!({side: bank, "counterparty_id": minh, "amount": krw(10)});
        event(kind, fields)
    };
    let refund = |of: &Value, others: Value| {
        event(
            "refund",
            json!({"to": old, "amount": krw(10), "refund_of": of["id"], "others": others}),
        )
    };
    let bill = |category: &str| {
        event(
            "shared_expense",
            json!({"from": bank, "category": category, "amount": krw(20),
                   "others": [share(&lan, 10)]}),
        )
    };
    // The archived account keeps an expense and two refunds, one of them only Lan's.
    let bought = ann.saved(lunch(&bank, krw(10))).await;
    let shared = ann.saved(bill("food")).await;
    let mine = ann.saved(refund(&bought, json!([]))).await;
    ann.saved(refund(&shared, json!([share(&lan, 10)]))).await;
    let spent = ann.saved(lunch(&old, krw(20))).await;
    let lent = ann.saved(with_minh("lend", "from")).await;
    ann.saved(with_minh("collect", "to")).await;
    for uri in [account(&old), person(&minh)] {
        ann.patched(&uri, json!({"archived": true})).await;
    }

    let new = [
        (lunch(&old, krw(1)), "from"),
        (
            event(
                "adjustment",
                json!({"account": old, "amount": krw(1), "description": "x"}),
            ),
            "account",
        ),
        (with_minh("lend", "from"), "counterparty_id"),
        (with_minh("borrow", "to"), "counterparty_id"),
        (
            owes("owed_by_me", &minh, money(5, "USD")),
            "counterparty_id",
        ),
        (
            event("expense", json!({"paid_by": minh, "amount": krw(1)})),
            "paid_by",
        ),
        (
            event(
                "expense",
                json!({"forgiven": minh, "category": "food", "amount": krw(1)}),
            ),
            "forgiven",
        ),
        (
            event(
                "shared_expense",
                json!({"from": bank, "amount": krw(9), "others": [share(&minh, 3)]}),
            ),
            "others",
        ),
    ];
    let open = ann.saved(lunch(&bank, krw(1))).await;
    let entries = count(&pool, "entries").await;
    for (body, field) in &new {
        ann.rejected(body.clone(), field, "archived").await;
        // An expense never becomes an opening balance.
        if body["type"] != "opening_balance" {
            ann.put_rejected(&open["id"], body.clone(), field, "archived")
                .await;
        }
    }
    // Moving the entry away would change the archived balance too.
    for entry in [&spent, &lent] {
        let id = &entry["id"];
        assert_conflict(ann.put(id, lunch(&bank, krw(1))).await, "archived");
        assert_conflict(ann.void(id).await, "archived");
        assert_eq!(ann.entry(id).await, *entry);
    }
    let reopened = json!({"opening_balance": krw(5)});
    for body in [
        reopened.clone(),
        json!({"opening_balance": krw(0)}),
        json!({"archived": true, "opening_balance": krw(0)}),
    ] {
        assert_conflict(ann.patch(&account(&old), body).await, "archived");
    }
    // The refund would move with its purchase, so the purchase stays too.
    let coffee = event(
        "expense",
        json!({"from": bank, "category": "coffee", "amount": krw(10)}),
    );
    assert_conflict(ann.put(&bought["id"], coffee.clone()).await, "archived");
    assert_eq!(ann.entry(&bought["id"]).await, bought);
    assert_eq!(ann.entry(&mine["id"]).await, mine);
    assert_eq!(count(&pool, "entries").await, entries);
    assert_eq!(count(&pool, "audit_log").await, 0);
    // Without a new category no refund moves, and Lan's has no category to change.
    ann.edited(&bought["id"], lunch(&bank, krw(11))).await;
    ann.edited(&shared["id"], bill("coffee")).await;

    for uri in [account(&old), person(&minh)] {
        ann.patched(&uri, json!({"archived": false})).await;
    }
    for (body, _) in new {
        ann.saved(body).await;
    }
    ann.edited(&bought["id"], coffee).await;
    ann.edited(&spent["id"], lunch(&bank, krw(1))).await;
    assert_ok(ann.void(&lent["id"]).await);
    let view = ann.patched(&account(&old), reopened).await;
    assert_eq!(view["opening_balance"], krw(5));
}

#[sqlx::test]
async fn edit_opening_balance(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.opened("bank", 100).await;
    ann.saved(lunch(&bank, krw(10))).await;
    let adjusted = json!({"account": bank, "amount": krw(-1), "description": "counted"});
    ann.saved(event("adjustment", adjusted)).await;
    let set = async |amount: i64| {
        let body = json!({"opening_balance": krw(amount)});
        let view = ann.patched(&account(&bank), body).await;
        assert_eq!(view["opening_balance"], krw(amount));
        assert_eq!(view["balance"], krw(amount - 11));
        assert_eq!(view["opened_on"], "2026-01-01");
        assert_eq!(ann.get("/api/v1/accounts").await[0], view);
    };
    // (status, date, amount on the bank), oldest first.
    let openings = async || -> Vec<(String, String, i64)> {
        sqlx::query_as(
            "SELECT e.status, e.occurred_on::text, p.amount_minor FROM entries e
             JOIN postings p ON p.entry_id = e.id AND p.account_id = $1
             WHERE e.event_type = 'opening_balance' ORDER BY e.created_at",
        )
        .bind(uuid(&bank))
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    let row = |status: &str, amount| (status.to_string(), "2026-01-01".to_string(), amount);

    set(100).await;
    assert_eq!(count(&pool, "audit_log").await, 0);
    set(200).await;
    assert_eq!(openings().await, [row("confirmed", 200)]);
    set(0).await;
    assert_eq!(openings().await, [row("void", 200)]);
    set(0).await;
    set(50).await;
    assert_eq!(openings().await, [row("void", 200), row("confirmed", 50)]);
    set(-5).await;

    let rows = audit(&pool).await;
    let changes: Vec<_> = rows
        .iter()
        .map(|(_, action, before, after)| {
            let amount = |view: &Value| {
                let mut postings = view["postings"].as_array().unwrap().iter();
                let own = postings.find(|p| p["account_id"] == bank).unwrap();
                own["amount"]["amount_minor"].as_i64().unwrap()
            };
            let status = after["status"].as_str().unwrap();
            (action.as_str(), amount(before), amount(after), status)
        })
        .collect();
    assert_eq!(
        changes,
        [
            ("edit", 100, 200, "confirmed"),
            ("void", 200, 200, "void"),
            ("edit", 50, -5, "confirmed")
        ]
    );

    // A card shows what is owed.
    let card = ann.opened("credit_card", 100).await;
    let body = json!({"opening_balance": krw(150)});
    let view = ann.patched(&account(&card), body).await;
    assert_eq!(
        (&view["balance"], &view["opening_balance"]),
        (&krw(150), &krw(150))
    );
    let stored: i64 = sqlx::query_scalar("SELECT amount_minor FROM postings WHERE account_id = $1")
        .bind(uuid(&card))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, -150);

    for (balance, reason) in [
        (money(5, "USD"), "currency_mismatch"),
        (money(0, "USD"), "currency_mismatch"),
        (krw(1_000_000_000_000_001), "too_large"),
        (krw(i64::MIN), "too_large"),
    ] {
        let body = json!({ "opening_balance": balance });
        assert_invalid(
            ann.patch(&account(&card), body).await,
            json!({ "opening_balance": reason }),
        );
    }

    // Un-archiving and a new balance in one request.
    let cash = account(&ann.opened("cash", 0).await);
    ann.patched(&cash, json!({"archived": true})).await;
    let body = json!({"archived": false, "opening_balance": krw(7)});
    let view = ann.patched(&cash, body).await;
    assert_eq!(
        (&view["archived"], &view["balance"]),
        (&json!(false), &krw(7))
    );
}

#[sqlx::test]
async fn archive_races_with_an_entry(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let (bank, cash) = (ann.bank().await, ann.opened("cash", 0).await);
    let minh = ann.person("Minh").await;
    let (cash_uri, minh_uri) = (account(&cash), person(&minh));
    let lend = event(
        "lend",
        json!({"from": bank, "counterparty_id": minh, "amount": krw(1)}),
    );
    for (uri, entry, field) in [
        (&cash_uri, lunch(&cash, krw(1)), "from"),
        (&minh_uri, lend, "counterparty_id"),
    ] {
        let archive = || ann.patch(uri, json!({"archived": true}));
        let (archived, saved) = race(&pool, archive(), ann.post(&entry)).await;
        assert_ok(archived);
        assert_invalid(saved, json!({field: "archived"}));

        ann.patched(uri, json!({"archived": false})).await;
        let (saved, archived) = race(&pool, ann.post(&entry), archive()).await;
        assert_ok(saved);
        assert_conflict(archived, "balance_not_zero");
    }
}

/// `race` only ends when both requests wait for the user's lock.
#[sqlx::test]
async fn every_change_waits_for_the_users_lock(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let (bank, minh) = (ann.bank().await, ann.person("Minh").await);
    let (bank, minh, coffee) = (account(&bank), person(&minh), category("coffee"));
    let body = json!({
        "name": "new", "kind": "bank", "currency": "KRW", "opened_on": "2026-01-01",
        "opening_balance": krw(1)
    });
    let created = ann.call("POST", "/api/v1/accounts", Some(body));
    let renamed = ann.patch(&bank, json!({"name": "x"}));
    let (a, b) = race(&pool, created, renamed).await;
    let (c, d) = race(
        &pool,
        ann.patch(&minh, json!({"name": "x"})),
        ann.patch(&coffee, json!({"name": "x"})),
    )
    .await;
    // A child never joins a parent that is being archived.
    let rent = category("rent");
    let child = json!({"kind": "expense", "name": "y", "parent_key": "rent"});
    let (e, f) = race(
        &pool,
        ann.patch(&rent, json!({"archived": true})),
        ann.new_category(child),
    )
    .await;
    for res in [a, b, c, d, e] {
        assert_ok(res);
    }
    assert_invalid(f, json!({"parent_key": "invalid"}));
}

#[sqlx::test]
async fn person_balance_is_net_per_currency(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let (minh, lan) = (ann.person("Minh").await, ann.person("Lan").await);
    ann.saved(owes("owed_to_me", &minh, krw(50_000))).await;
    ann.saved(owes("owed_by_me", &minh, krw(20_000))).await;
    ann.saved(owes("owed_by_me", &minh, money(500, "USD")))
        .await;
    for direction in ["owed_to_me", "owed_by_me"] {
        ann.saved(owes(direction, &minh, money(100, "CNY"))).await;
    }
    let deleted = ann.saved(owes("owed_to_me", &minh, money(9, "VND"))).await;
    assert_ok(ann.void(&deleted["id"]).await);

    let people = json!([
        {"id": lan, "name": "Lan", "archived": false, "linked_display_name": null, "balances": []},
        {"id": minh, "name": "Minh", "archived": false, "linked_display_name": null,
         "balances": [krw(30_000), money(-500, "USD")]}
    ]);
    assert_eq!(ann.get(PEOPLE).await, people);
    assert_eq!(ann.patched(&person(&minh), json!({})).await, people[1]);
}

#[sqlx::test]
async fn an_open_persons_name_is_unique(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let add = |name: &str| ann.call("POST", PEOPLE, Some(json!({ "name": name })));
    let minh = person(&ann.person("Minh").await);
    assert_conflict(add(" Minh ").await, "name_in_use");
    let (a, b) = tokio::join!(add("Lan"), add("Lan"));
    let mut both = [a.0, b.0];
    both.sort();
    assert_eq!(both, [StatusCode::CREATED, StatusCode::CONFLICT]);
    assert_eq!(count(&pool, "counterparties").await, 2);

    assert_conflict(
        ann.patch(&minh, json!({"name": "Lan"})).await,
        "name_in_use",
    );
    ann.patched(&minh, json!({"archived": true})).await;
    ann.person("Minh").await;
    let open = json!({"archived": false});
    assert_conflict(ann.patch(&minh, open).await, "name_in_use");
    let renamed = json!({"archived": false, "name": " Minh Le "});
    let view = ann.patched(&minh, renamed).await;
    assert_eq!(
        (&view["name"], &view["archived"]),
        (&json!("Minh Le"), &json!(false))
    );
    name_errors(&ann, &minh).await;
}

#[sqlx::test]
async fn custom_category_works_like_a_default(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let dong = ann.account("dong", "bank", "VND", "2026-01-01").await;
    let pets = ann
        .own_category(json!({"kind": "expense", "name": " Pets ", "parent_key": "living"}))
        .await;
    let key = pets["key"].as_str().unwrap();
    let id = key.strip_prefix("c_").unwrap();
    assert!(id.parse::<Uuid>().is_ok(), "{key}");
    assert_eq!(
        pets,
        json!({"key": key, "kind": "expense", "parent_key": "living", "name": "Pets",
               "archived": false})
    );
    let hobby = ann
        .own_category(json!({"kind": "expense", "name": "Hobby"}))
        .await;
    let music = ann
        .own_category(json!({"kind": "expense", "name": "Music", "parent_key": hobby["key"]}))
        .await;
    let gifts = ann
        .own_category(json!({"kind": "income", "name": "Gifts"}))
        .await;
    let list = ann.get(CATEGORIES).await;
    assert_eq!(
        list.as_array().unwrap()[20..],
        [&pets, &hobby, &music, &gifts].map(Clone::clone)
    );

    let spend = |from: &Value, key: &Value, amount: Value| {
        event(
            "expense",
            json!({"from": from, "category": key, "amount": amount}),
        )
    };
    for body in [
        spend(&bank, &pets["key"], krw(5)),
        spend(&bank, &pets["key"], krw(6)),
        spend(&dong, &pets["key"], money(7, "VND")),
        spend(&bank, &music["key"], krw(8)),
    ] {
        let saved = ann.saved(body.clone()).await;
        assert_eq!(saved["status"], "confirmed");
        assert_eq!(saved["event"]["category"], body["category"]);
        assert_eq!(ann.edited(&saved["id"], body).await, saved);
    }
    let paid = json!({"to": bank, "source": gifts["key"], "amount": krw(9)});
    let paid = ann.saved(event("income", paid)).await;
    assert_eq!(paid["event"]["source"], gifts["key"]);

    // A linked refund follows its purchase into an own category.
    let bought = ann.saved(lunch(&bank, krw(10))).await;
    let refund = event(
        "refund",
        json!({"to": bank, "amount": krw(2), "refund_of": bought["id"]}),
    );
    let refunded = |view: &Value| {
        let mut postings = view["postings"].as_array().unwrap().iter();
        let expense = postings.find(|p| p["account_id"] != bank).unwrap();
        expense["category_key"].clone()
    };
    let back = ann.saved(refund.clone()).await;
    assert_eq!(refunded(&back), "food");
    ann.edited(&bought["id"], spend(&bank, &pets["key"], krw(10)))
        .await;
    assert_eq!(refunded(&ann.entry(&back["id"]).await), pets["key"]);
    assert_eq!(refunded(&ann.saved(refund).await), pets["key"]);

    let rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT a.category_key, a.currency::text, p.category_key, p.currency::text
         FROM accounts a LEFT JOIN accounts p ON p.id = a.parent_id
         WHERE a.category_key LIKE 'c\\_%' ORDER BY a.created_at, a.currency",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let row = |own: &Value, currency: &str, parent: Option<&str>| {
        (
            own["key"].as_str().unwrap().to_string(),
            currency.to_string(),
            parent.map(Into::into),
            parent.map(|_| currency.into()),
        )
    };
    let mut expected = [
        row(&pets, "KRW", Some("living")),
        row(&pets, "VND", Some("living")),
        row(&hobby, "KRW", None),
        row(&music, "KRW", hobby["key"].as_str()),
        row(&gifts, "KRW", None),
    ];
    let mut rows = rows;
    rows.sort();
    expected.sort();
    assert_eq!(rows, expected);
}

#[sqlx::test]
async fn rename_and_archive_a_default(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let before = ann.get(CATEGORIES).await;
    let coffee = category("coffee");
    assert_eq!(
        ann.patched(&coffee, json!({})).await,
        json!({"key": "coffee", "kind": "expense", "parent_key": "living", "name": null,
               "archived": false})
    );
    assert_eq!(ann.get(CATEGORIES).await, before);

    let mut renamed = ann.category("coffee").await;
    renamed["name"] = json!("Cà phê");
    let body = json!({"name": " Cà phê "});
    assert_eq!(ann.patched(&coffee, body).await, renamed);
    renamed["archived"] = json!(true);
    let body = json!({"archived": true});
    assert_eq!(ann.patched(&coffee, body).await, renamed);
    // In its old place.
    let mut expected = before.clone();
    let place = expected.as_array_mut().unwrap().iter_mut();
    *place.into_iter().find(|c| c["key"] == "coffee").unwrap() = renamed;
    assert_eq!(ann.get(CATEGORIES).await, expected);

    // It only leaves the pickers.
    let spent = event(
        "expense",
        json!({"from": bank, "category": "coffee", "amount": krw(5)}),
    );
    let saved = ann.saved(spent).await;
    assert_eq!(saved["event"]["category"], "coffee");

    let back = ann.patched(&coffee, json!({"archived": false})).await;
    assert_eq!(
        (&back["name"], &back["archived"]),
        (&json!("Cà phê"), &json!(false))
    );
    // A default without a name keeps its translated one.
    let rent = ann
        .patched(&category("rent"), json!({"archived": true}))
        .await;
    assert_eq!(rent["name"], Value::Null);
}

#[sqlx::test]
async fn category_rules(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bank = ann.bank().await;
    let (gone, open) = (json!({"archived": true}), json!({"archived": false}));

    for key in ["uncategorised", "fees_interest"] {
        for body in [&gone, &json!({"name": "x"})] {
            let res = ann.patch(&category(key), body.clone()).await;
            assert_conflict(res, "system_category");
        }
    }

    // A parent goes after its children and comes back before them.
    let pets = json!({"kind": "expense", "name": "Pets", "parent_key": "living"});
    let pets = ann.own_category(pets).await["key"].clone();
    let pets = category(pets.as_str().unwrap());
    let living = category("living");
    for child in ["food", "coffee", "household", "entertainment", "clothing"] {
        ann.patched(&category(child), gone.clone()).await;
    }
    assert_conflict(ann.patch(&living, gone.clone()).await, "has_children");
    ann.patched(&pets, gone.clone()).await;
    ann.patched(&living, gone.clone()).await;
    for child in [&pets, &category("food")] {
        assert_conflict(ann.patch(child, open.clone()).await, "parent_archived");
    }
    let child = |kind: &str, parent: &str| json!({"kind": kind, "name": "x", "parent_key": parent});
    let refused = json!({"parent_key": "invalid"});
    let res = ann.new_category(child("expense", "living")).await;
    assert_invalid(res, refused.clone());
    ann.patched(&living, open.clone()).await;
    for child in [&pets, &category("food")] {
        ann.patched(child, open.clone()).await;
    }

    for body in [
        child("expense", "food"),
        child("expense", "salary"),
        child("expense", "nope"),
        child("expense", "uncategorised"),
        child("expense", "fees_interest"),
        child("expense", "a\0"),
        child("income", "living"),
        child("income", "salary"),
    ] {
        assert_invalid(ann.new_category(body).await, refused.clone());
    }
    for (body, fields) in [
        (
            json!({"kind": "equity", "name": "x"}),
            json!({"kind": "invalid"}),
        ),
        (
            json!({"kind": "", "name": " "}),
            json!({"kind": "invalid", "name": "required"}),
        ),
        (
            json!({"kind": "income", "name": "a\0"}),
            json!({"name": "invalid"}),
        ),
        (
            json!({"kind": "income", "name": "a".repeat(51)}),
            json!({"name": "too_long"}),
        ),
    ] {
        assert_invalid(ann.new_category(body).await, fields);
    }
    let unknown = json!({"kind": "expense", "name": "x", "parent": "living"});
    let (status, _) = ann.new_category(unknown).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    name_errors(&ann, &pets).await;

    // One open category per kind and name.
    let named = |kind: &str| json!({"kind": kind, "name": "Pets"});
    assert_conflict(ann.new_category(named("expense")).await, "name_in_use");
    ann.own_category(named("income")).await;
    let taken = json!({"name": "Pets"});
    assert_conflict(
        ann.patch(&category("rent"), taken.clone()).await,
        "name_in_use",
    );
    ann.patched(&pets, gone.clone()).await;
    ann.patched(&category("rent"), taken).await;
    assert_conflict(ann.patch(&pets, open).await, "name_in_use");

    // A key of the other kind, and keys that name nothing.
    let food = |key: &str| {
        event(
            "expense",
            json!({"from": bank, "category": key, "amount": krw(1)}),
        )
    };
    let paid = |key: &str| {
        event(
            "income",
            json!({"to": bank, "source": key, "amount": krw(1)}),
        )
    };
    let none = format!("c_{}", Uuid::new_v4());
    for key in ["salary", "a\0", "opening_balance", &none] {
        ann.rejected(food(key), "category", "invalid").await;
    }
    for key in ["food", "a\0", &none] {
        ann.rejected(paid(key), "source", "invalid").await;
    }
    for key in ["nope", "%00", "food%00", "%FF", &none] {
        for body in [json!({}), gone.clone()] {
            assert_not_found(ann.patch(&category(key), body).await);
        }
    }
}

#[sqlx::test]
async fn manage_is_private(pool: PgPool) {
    let state = state(&pool).await;
    let ann = User::new(&state, &pool, "ann@x.com").await;
    let bob = User::new(&state, &pool, "bob@x.com").await;
    let (hers, his) = (ann.bank().await, bob.bank().await);
    let minh = ann.person("Minh").await;
    ann.saved(owes("owed_to_me", &minh, krw(5))).await;
    let pets = ann
        .own_category(json!({"kind": "expense", "name": "Pets"}))
        .await["key"]
        .clone();
    let pets = pets.as_str().unwrap();
    ann.patched(&category("coffee"), json!({"name": "Mine"}))
        .await;
    let lists = async |user: &User| {
        let mut all = Vec::new();
        for uri in ["/api/v1/accounts", PEOPLE, CATEGORIES] {
            all.push(user.get(uri).await);
        }
        all
    };
    let before = lists(&ann).await;

    let missing = json!(Uuid::new_v4());
    for uri in [
        account(&hers),
        account(&missing),
        account(&json!("abc")),
        person(&minh),
        person(&missing),
        person(&json!("abc")),
        category(pets),
    ] {
        for body in [json!({}), json!({"name": "x", "archived": true})] {
            assert_not_found(bob.patch(&uri, body).await);
        }
    }
    let spent = json!({"from": his, "category": pets, "amount": krw(1)});
    bob.rejected(event("expense", spent), "category", "invalid")
        .await;
    let child = json!({"kind": "expense", "name": "x", "parent_key": pets});
    let res = bob.new_category(child).await;
    assert_invalid(res, json!({"parent_key": "invalid"}));

    // The same names are free for him, and he sees none of hers.
    assert_eq!(bob.category("coffee").await["name"], Value::Null);
    bob.patched(&category("coffee"), json!({"name": "Mine"}))
        .await;
    bob.own_category(json!({"kind": "expense", "name": "Pets"}))
        .await;
    let his_minh = bob.person("Minh").await;
    assert_eq!(
        bob.get(PEOPLE).await,
        json!([{"id": his_minh, "name": "Minh", "archived": false, "linked_display_name": null, "balances": []}])
    );
    assert_eq!(bob.get(CATEGORIES).await.as_array().unwrap().len(), 21);
    assert_eq!(lists(&ann).await, before);

    for (method, uri) in [
        ("PATCH", account(&hers)),
        ("PATCH", person(&minh)),
        ("PATCH", category("food")),
        ("POST", CATEGORIES.to_string()),
    ] {
        let body = Some(json!({"kind": "expense", "name": "x"}));
        let (status, _, _) = common::send(&state, method, &uri, body, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
}
