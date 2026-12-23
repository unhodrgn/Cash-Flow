mod common;

use axum::http::StatusCode;
use common::{User, dated, event, krw, lunch, money, owes, send, state};
use serde_json::{Value, json};
use sqlx::PgPool;

const JAN: &str = "from=2026-01-01&to=2026-01-31";
const FEB: &str = "from=2026-02-01&to=2026-02-28";
const MAR: &str = "from=2026-03-01&to=2026-03-31";

async fn cash_flow(user: &User, period: &str) -> Value {
    user.get(&format!("/api/v1/reports/cash-flow?{period}"))
        .await
}

/// An account in managed cash with an opening balance.
async fn cash(user: &User, name: &str, balance: Value, opened_on: &str) -> Value {
    let body = json!({
        "name": name, "kind": "bank", "currency": balance["currency"], "opened_on": opened_on,
        "opening_balance": balance,
    });
    user.create("/api/v1/accounts", body).await
}

fn income(to: &Value, amount: i64) -> Value {
    event(
        "income",
        json!({"to": to, "source": "salary", "amount": krw(amount)}),
    )
}

#[sqlx::test]
async fn cash_flow_of_an_empty_ledger(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    assert_eq!(cash_flow(&u, JAN).await, json!([]));
    // Not managed cash.
    u.account("card", "credit_card", "USD", "2026-01-01").await;
    u.bank().await;
    let nothing = krw(0);
    assert_eq!(
        cash_flow(&u, JAN).await,
        json!([{
            "currency": "KRW", "opening": nothing, "accounts_added": nothing, "inflow": nothing,
            "outflow": nothing, "net": nothing, "closing": nothing, "rows": [],
        }])
    );
}

#[sqlx::test]
async fn rows_are_in_table_order(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let bank = u.bank().await;
    for (category, amount) in [
        ("rent", 100),
        ("food", 200),
        ("coffee", 30),
        ("medical", 100),
        ("transport", 500),
    ] {
        let body = json!({"from": bank, "category": category, "amount": krw(amount)});
        u.saved(event("expense", body)).await;
    }
    u.saved(income(&bank, 7)).await;
    let person = u.person("Huy").await;
    let lent = json!({"from": bank, "counterparty_id": person, "amount": krw(900)});
    u.saved(event("lend", lent)).await;

    let report = &cash_flow(&u, MAR).await[0];
    let row = |row: &str, key: Option<&str>, amount: i64| json!({"row": row, "category_key": key, "amount": krw(amount)});
    // Money in, then money out; expenses by their top-level category, the largest first.
    assert_eq!(
        report["rows"],
        json!([
            row("income", Some("salary"), 7),
            row("expense", Some("transport"), 500),
            row("expense", Some("living"), 230),
            row("expense", Some("medical"), 100),
            row("expense", Some("rent"), 100),
            row("lent", None, 900),
        ])
    );
}

#[sqlx::test]
async fn months_carry_over(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let bank = cash(&u, "bank", krw(1000), "2026-01-01").await;
    cash(&u, "first day", krw(300), "2026-02-01").await;
    cash(&u, "later", krw(50), "2026-02-02").await;
    u.saved(dated("2026-01-31", income(&bank, 100))).await;
    u.saved(dated("2026-02-01", income(&bank, 10))).await;
    u.saved(dated("2026-02-28", lunch(&bank, krw(4)))).await;

    let mut got = Vec::new();
    for month in [JAN, FEB, MAR] {
        let report = &cash_flow(&u, month).await[0];
        got.push(
            ["opening", "accounts_added", "net", "closing"]
                .map(|field| report[field]["amount_minor"].as_i64().unwrap()),
        );
    }
    // February opens with January's 1,100 and the account opened on its first day (decision 0003, Q2).
    assert_eq!(
        got,
        [
            [1000, 0, 100, 1100],
            [1400, 50, 6, 1456],
            [1456, 0, 0, 1456]
        ]
    );
}

#[sqlx::test]
async fn void_entries_do_not_count(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let bank = u.bank().await;
    let reports = async || {
        [
            cash_flow(&u, MAR).await,
            consumption(&u, MAR).await,
            balance_sheet(&u, "2026-03-31").await,
        ]
    };
    let before = reports().await;
    let entry = u.saved(lunch(&bank, krw(9500))).await;
    for (after, before) in reports().await.iter().zip(&before) {
        assert_ne!(after, before);
    }
    let (status, _) = u.void(&entry["id"]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reports().await, before);
}

#[sqlx::test]
async fn base_currency_first(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    for currency in ["CNY", "KRW", "USD", "VND"] {
        cash(&u, currency, money(1, currency), "2026-01-01").await;
    }
    for (base, order) in [
        ("USD", ["USD", "CNY", "KRW", "VND"]),
        ("VND", ["VND", "CNY", "KRW", "USD"]),
    ] {
        let (status, _) = u
            .call("PATCH", "/api/v1/me", Some(json!({"base_currency": base})))
            .await;
        assert_eq!(status, StatusCode::OK);
        let report = cash_flow(&u, JAN).await;
        let got: Vec<&Value> = report
            .as_array()
            .unwrap()
            .iter()
            .map(|r| &r["currency"])
            .collect();
        assert_eq!(got, order);
    }
}

#[sqlx::test]
async fn bad_periods(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    for query in [
        "consumption?from=2026-01-02&to=2026-01-01",
        "consumption?from=2026-01-01",
        "balance-sheet",
        "balance-sheet?on=2026-02-30",
    ] {
        let uri = format!("/api/v1/reports/{query}");
        let (status, res) = u.call("GET", &uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query} {res}");
        assert_eq!(res["error"]["code"], "invalid_query", "{query}");
    }
    for query in [
        "",
        "from=2026-01-01",
        "to=2026-01-31",
        "from=2026-01-02&to=2026-01-01",
        "from=2026-02-01&to=2026-02-30",
        "from=2026-01&to=2026-02",
        "from=2026-01-01&to=2026-01-31&month=1",
    ] {
        let uri = format!("/api/v1/reports/cash-flow?{query}");
        let (status, res) = u.call("GET", &uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query} {res}");
        assert_eq!(res["error"]["code"], "invalid_query", "{query}");
    }
    // One day is a period.
    assert_eq!(
        cash_flow(&u, "from=2026-01-01&to=2026-01-01").await,
        json!([])
    );
}

#[sqlx::test]
async fn reports_need_a_session(pool: PgPool) {
    let state = state(&pool).await;
    for report in [
        format!("cash-flow?{JAN}"),
        format!("consumption?{JAN}"),
        "balance-sheet?on=2026-01-01".into(),
    ] {
        let uri = format!("/api/v1/reports/{report}");
        let (status, _, _) = send(&state, "GET", &uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
    }
}

async fn consumption(user: &User, period: &str) -> Value {
    user.get(&format!("/api/v1/reports/consumption?{period}"))
        .await
}

async fn balance_sheet(user: &User, on: &str) -> Value {
    user.get(&format!("/api/v1/reports/balance-sheet?on={on}"))
        .await
}

fn spend(from: &Value, category: &str, amount: i64) -> Value {
    event(
        "expense",
        json!({"from": from, "category": category, "amount": krw(amount)}),
    )
}

fn category(key: &str, own: i64, children: &[(&str, i64)]) -> Value {
    let total = own + children.iter().map(|c| c.1).sum::<i64>();
    let children: Vec<Value> = children
        .iter()
        .map(|&(key, total)| json!({"key": key, "total": krw(total)}))
        .collect();
    json!({"key": key, "total": krw(total), "own": krw(own), "children": children})
}

/// The shown amounts of a group's lines, by name.
fn lines<'a>(report: &'a Value, group: &str) -> Vec<(&'a str, i64)> {
    let mut groups = report["groups"].as_array().unwrap().iter();
    let Some(found) = groups.find(|g| g["group"] == group) else {
        return Vec::new();
    };
    let lines = found["lines"].as_array().unwrap().iter();
    lines
        .map(|l| {
            let amount = l["amount"]["amount_minor"].as_i64().unwrap();
            (l["name"].as_str().unwrap(), amount)
        })
        .collect()
}

#[sqlx::test]
async fn living_is_counted_once(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    assert_eq!(consumption(&u, MAR).await, json!([]));
    let bank = u.bank().await;
    for (key, amount) in [
        ("living", 1000),
        ("coffee", 500),
        ("food", 2000),
        ("medical", 40),
        ("rent", 9000),
        ("education", 40),
        ("transport", 3500),
    ] {
        u.saved(spend(&bank, key, amount)).await;
    }
    // Largest first, then by key; also the children.
    assert_eq!(
        consumption(&u, MAR).await,
        json!([{
            "currency": "KRW",
            "total": krw(16080),
            "categories": [
                category("rent", 9000, &[]),
                category("living", 1000, &[("food", 2000), ("coffee", 500)]),
                // As much as living, whose name comes first.
                category("transport", 3500, &[]),
                category("education", 40, &[]),
                category("medical", 40, &[]),
            ],
        }])
    );
}

#[sqlx::test]
async fn own_child_category(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let bank = u.bank().await;
    let body = json!({"name": "Water", "kind": "expense", "parent_key": "rent"});
    let (status, water) = u.call("POST", "/api/v1/categories", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{water}");
    let water = water["key"].as_str().unwrap();
    u.saved(spend(&bank, water, 70)).await;
    assert_eq!(
        consumption(&u, MAR).await[0]["categories"],
        json!([category("rent", 0, &[(water, 70)])])
    );
    // The cash-flow table has it under its parent too.
    let row = &cash_flow(&u, MAR).await[0]["rows"][0];
    assert_eq!(row["category_key"], "rent");
}

#[sqlx::test]
async fn refund_in_a_later_month_is_negative(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let bank = u.bank().await;
    let shoes = u
        .saved(dated("2026-01-20", spend(&bank, "clothing", 50)))
        .await;
    let back = |amount: i64| {
        event(
            "refund",
            json!({"to": bank, "amount": krw(amount), "refund_of": shoes["id"]}),
        )
    };
    u.saved(dated("2026-02-03", back(20))).await;
    u.saved(dated("2026-02-04", spend(&bank, "rent", 5))).await;
    let feb = &consumption(&u, FEB).await[0];
    assert_eq!(feb["total"], krw(-15));
    let clothing = category("living", 0, &[("clothing", -20)]);
    assert_eq!(
        feb["categories"],
        json!([category("rent", 5, &[]), clothing])
    );
    assert_eq!(consumption(&u, JAN).await[0]["total"], krw(50));

    // Bought and given back in full in one month: the category stays, at 0.
    u.saved(dated("2026-01-21", back(50))).await;
    let jan = &consumption(&u, JAN).await[0];
    assert_eq!(jan["total"], krw(0));
    assert_eq!(
        jan["categories"],
        json!([category("living", 0, &[("clothing", 0)])])
    );
}

#[sqlx::test]
async fn person_with_debts_both_ways(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let bank = u.bank().await;
    let huy = u.person("Huy").await;
    let with =
        |amount: Value| json!({"from": bank, "to": bank, "counterparty_id": huy, "amount": amount});
    let only = |kind: &str, side: &str, amount: i64| {
        let mut body = with(krw(amount));
        body.as_object_mut().unwrap().remove(side);
        event(kind, body)
    };
    u.saved(only("lend", "to", 50_000)).await;
    u.saved(only("borrow", "from", 20_000)).await;
    let sheet = &balance_sheet(&u, "2026-03-31").await[0];
    // Decision 0003, Q11.
    assert_eq!(
        sheet["groups"][1],
        json!({
            "group": "receivables", "total": krw(30_000),
            "lines": [{"id": huy, "name": "Huy", "amount": krw(30_000)}],
        })
    );
    assert_eq!(lines(sheet, "payables"), []);
    assert_eq!(sheet["liabilities"], krw(0));

    u.saved(only("borrow", "from", 45_000)).await;
    let sheet = &balance_sheet(&u, "2026-03-31").await[0];
    assert_eq!(lines(sheet, "receivables"), []);
    assert_eq!(lines(sheet, "payables"), [("Huy", 15_000)]);
    // 15,000 in the bank, all of it owed.
    assert_eq!(sheet["assets"], krw(15_000));
    assert_eq!(sheet["net_worth"], krw(0));
}

#[sqlx::test]
async fn overpaid_card_stays_in_cards(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let bank = u.bank().await;
    let card = u.account("card", "credit_card", "KRW", "2026-01-01").await;
    u.saved(spend(&card, "food", 10_000)).await;
    let before = balance_sheet(&u, "2026-03-31").await;
    assert_eq!(lines(&before[0], "cards"), [("card", 10_000)]);
    let pay = json!({"card": card, "from": bank, "amount": krw(15_000)});
    u.saved(event("card_payment", pay)).await;
    let after = balance_sheet(&u, "2026-03-31").await;
    // Decision 0003, Q24: the card and the overdrawn bank keep their groups.
    assert_eq!(lines(&after[0], "cards"), [("card", -5_000)]);
    assert_eq!(lines(&after[0], "cash"), [("bank", -15_000)]);
    assert_eq!(after[0]["liabilities"], krw(-5_000));
    assert_eq!(after[0]["net_worth"], before[0]["net_worth"]);
}

#[sqlx::test]
async fn balance_sheet_in_the_past(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    assert_eq!(balance_sheet(&u, "2026-03-31").await, json!([]));
    let old = cash(&u, "old", krw(300), "2026-01-01").await;
    cash(&u, "new", krw(500), "2026-02-01").await;
    u.saved(dated("2026-02-10", spend(&old, "food", 300))).await;
    let uri = format!("/api/v1/accounts/{}", old.as_str().unwrap());
    let (status, _) = u.call("PATCH", &uri, Some(json!({"archived": true}))).await;
    assert_eq!(status, StatusCode::OK);

    for (on, expected) in [
        ("2026-01-31", vec![("old", 300)]),
        ("2026-02-01", vec![("old", 300), ("new", 500)]),
        ("2026-02-10", vec![("new", 500)]),
    ] {
        assert_eq!(
            lines(&balance_sheet(&u, on).await[0], "cash"),
            expected,
            "{on}"
        );
    }
    assert_eq!(balance_sheet(&u, "2025-12-31").await, json!([]));
}

#[sqlx::test]
async fn groups_and_currencies_stay_apart(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    let (status, _) = u
        .call("PATCH", "/api/v1/me", Some(json!({"base_currency": "USD"})))
        .await;
    assert_eq!(status, StatusCode::OK);
    let open = async |name: &str, kind: &str, is_cash: bool, balance: Value| {
        let body = json!({
            "name": name, "kind": kind, "currency": balance["currency"], "is_cash": is_cash,
            "opened_on": "2026-01-01", "opening_balance": balance,
        });
        u.create("/api/v1/accounts", body).await
    };
    open("loan", "loan", false, krw(1)).await;
    open("card", "credit_card", false, krw(2)).await;
    open("savings", "bank", false, krw(4)).await;
    open("gold", "other_asset", false, krw(8)).await;
    open("rent deposit", "deposit", false, krw(16)).await;
    open("pocket", "cash", true, krw(32)).await;
    let usd = open("usd", "bank", true, money(1250, "USD")).await;
    let coffee = json!({"from": usd, "category": "coffee", "amount": money(250, "USD")});
    u.saved(event("expense", coffee)).await;
    u.saved(owes("owed_by_me", &u.person("Huy").await, krw(64)))
        .await;

    let sheet = balance_sheet(&u, "2026-03-31").await;
    let currencies: Vec<&Value> = sheet
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["currency"])
        .collect();
    assert_eq!(currencies, ["USD", "KRW"]);
    assert_eq!(sheet[0]["net_worth"], money(1000, "USD"));
    let groups: Vec<(&str, i64)> = sheet[1]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let total = g["total"]["amount_minor"].as_i64().unwrap();
            (g["group"].as_str().unwrap(), total)
        })
        .collect();
    assert_eq!(
        groups,
        [
            ("cash", 32),
            ("deposits", 16),
            ("other_assets", 12),
            ("cards", 2),
            ("loans", 1),
            ("payables", 64),
        ]
    );
    assert_eq!(
        lines(&sheet[1], "other_assets"),
        [("savings", 4), ("gold", 8)]
    );
    assert_eq!(sheet[1]["net_worth"], krw(60 - 67));

    let spent = consumption(&u, MAR).await;
    assert_eq!(spent.as_array().unwrap().len(), 1);
    assert_eq!(spent[0]["total"], money(250, "USD"));
}
