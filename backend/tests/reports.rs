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
    assert_eq!(cash_flow(&u, JAN).await["currencies"], json!([]));
    // Not managed cash.
    u.account("card", "credit_card", "USD", "2026-01-01").await;
    u.bank().await;
    let nothing = krw(0);
    assert_eq!(
        cash_flow(&u, JAN).await["currencies"],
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

    let report = &cash_flow(&u, MAR).await["currencies"][0];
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
        let report = &cash_flow(&u, month).await["currencies"][0];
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
        let got: Vec<&Value> = report["currencies"]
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
        cash_flow(&u, "from=2026-01-01&to=2026-01-01").await["currencies"],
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
    assert_eq!(consumption(&u, MAR).await["currencies"], json!([]));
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
        consumption(&u, MAR).await["currencies"],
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
        consumption(&u, MAR).await["currencies"][0]["categories"],
        json!([category("rent", 0, &[(water, 70)])])
    );
    // The cash-flow table has it under its parent too.
    let row = &cash_flow(&u, MAR).await["currencies"][0]["rows"][0];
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
    let feb = &consumption(&u, FEB).await["currencies"][0];
    assert_eq!(feb["total"], krw(-15));
    let clothing = category("living", 0, &[("clothing", -20)]);
    assert_eq!(
        feb["categories"],
        json!([category("rent", 5, &[]), clothing])
    );
    assert_eq!(
        consumption(&u, JAN).await["currencies"][0]["total"],
        krw(50)
    );

    // Bought and given back in full in one month: the category stays, at 0.
    u.saved(dated("2026-01-21", back(50))).await;
    let jan = &consumption(&u, JAN).await["currencies"][0];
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
    let sheet = &balance_sheet(&u, "2026-03-31").await["currencies"][0];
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
    let sheet = &balance_sheet(&u, "2026-03-31").await["currencies"][0];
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
    let before = balance_sheet(&u, "2026-03-31").await["currencies"].clone();
    assert_eq!(lines(&before[0], "cards"), [("card", 10_000)]);
    let pay = json!({"card": card, "from": bank, "amount": krw(15_000)});
    u.saved(event("card_payment", pay)).await;
    let after = balance_sheet(&u, "2026-03-31").await["currencies"].clone();
    // Decision 0003, Q24: the card and the overdrawn bank keep their groups.
    assert_eq!(lines(&after[0], "cards"), [("card", -5_000)]);
    assert_eq!(lines(&after[0], "cash"), [("bank", -15_000)]);
    assert_eq!(after[0]["liabilities"], krw(-5_000));
    assert_eq!(after[0]["net_worth"], before[0]["net_worth"]);
}

#[sqlx::test]
async fn balance_sheet_in_the_past(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    assert_eq!(
        balance_sheet(&u, "2026-03-31").await["currencies"],
        json!([])
    );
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
            lines(&balance_sheet(&u, on).await["currencies"][0], "cash"),
            expected,
            "{on}"
        );
    }
    assert_eq!(
        balance_sheet(&u, "2025-12-31").await["currencies"],
        json!([])
    );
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

    let sheet = balance_sheet(&u, "2026-03-31").await["currencies"].clone();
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

    let spent = consumption(&u, MAR).await["currencies"].clone();
    assert_eq!(spent.as_array().unwrap().len(), 1);
    assert_eq!(spent[0]["total"], money(250, "USD"));
}

async fn base_currency(user: &User, code: &str) {
    let (status, res) = user
        .call("PATCH", "/api/v1/me", Some(json!({"base_currency": code})))
        .await;
    assert_eq!(status, StatusCode::OK, "{res}");
}

async fn own_rate(user: &User, date: &str, from: &str, rate: &str, to: &str) {
    let body = json!({"date": date, "from": from, "to": to, "rate": rate});
    let (status, res) = user.call("PUT", "/api/v1/rates/own", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{res}");
}

/// The canonical Task 3 ledger: base KRW, 1,000,000 KRW and 2,000.00 CNY opened 2026-01-01,
/// exchange 1,000.00 CNY -> 190,000 KRW with fee 10.00 CNY on 2026-01-10.
async fn fx_ledger(
    pool: &PgPool,
    cny_is_cash: bool,
    rates: &[(&str, &str)],
) -> (User, Value, Value) {
    let u = User::new(&state(pool).await, pool, "a@x.com").await;
    base_currency(&u, "KRW").await;
    let krw_bank = cash(&u, "krw", krw(1_000_000), "2026-01-01").await;
    let cny_body = json!({
        "name": "cny", "kind": "bank", "currency": "CNY", "is_cash": cny_is_cash,
        "opened_on": "2026-01-01", "opening_balance": money(200_000, "CNY"),
    });
    let cny_bank = u.create("/api/v1/accounts", cny_body).await;
    let swap = dated(
        "2026-01-10",
        event(
            "exchange",
            json!({
                "from": cny_bank, "from_amount": money(100_000, "CNY"),
                "to": krw_bank, "to_amount": krw(190_000), "fee": money(1_000, "CNY"),
            }),
        ),
    );
    u.saved(swap).await;
    for &(date, rate) in rates {
        own_rate(&u, date, "CNY", rate, "KRW").await;
    }
    (u, krw_bank, cny_bank)
}

#[sqlx::test]
async fn converted_cash_flow(pool: PgPool) {
    let (u, _, _) = fx_ledger(&pool, true, &[("2025-12-31", "190"), ("2026-01-31", "200")]).await;
    let report = cash_flow(&u, JAN).await;
    let c = &report["converted"];
    assert_eq!(c["opening"], krw(1_380_000));
    assert_eq!(c["accounts_added"], krw(0));
    assert_eq!(c["inflow"], krw(0));
    assert_eq!(c["outflow"], krw(2_000));
    assert_eq!(c["net"], krw(-2_000));
    assert_eq!(c["fx_effect"], krw(10_000));
    assert_eq!(c["closing"], krw(1_388_000));
    // Per-currency tables stay unchanged (decision 0003, Q7).
    let currencies = report["currencies"].as_array().unwrap();
    assert_eq!(currencies[0]["currency"], "KRW");
    assert_eq!(currencies[0]["inflow"], krw(190_000));
    assert_eq!(currencies[1]["currency"], "CNY");
    assert_eq!(currencies[1]["outflow"], money(101_000, "CNY"));
}

#[sqlx::test]
async fn no_rate_change_no_effect(pool: PgPool) {
    let (u, _, _) = fx_ledger(&pool, true, &[("2025-12-31", "190"), ("2026-01-31", "190")]).await;
    let c = &cash_flow(&u, JAN).await["converted"];
    assert_eq!(c["opening"], krw(1_380_000));
    assert_eq!(c["inflow"], krw(0));
    assert_eq!(c["outflow"], krw(1_900));
    assert_eq!(c["net"], krw(-1_900));
    assert_eq!(c["fx_effect"], krw(0));
    assert_eq!(c["closing"], krw(1_378_100));
}

#[sqlx::test]
async fn exchange_from_outside_cash_is_money_in(pool: PgPool) {
    let (u, _, _) = fx_ledger(
        &pool,
        false,
        &[("2025-12-31", "190"), ("2026-01-31", "200")],
    )
    .await;
    // A 0-balance managed-cash CNY account ensures CNY is in `currencies` and conversion runs.
    cash(&u, "cny wallet", money(0, "CNY"), "2026-01-01").await;
    let c = &cash_flow(&u, JAN).await["converted"];
    assert_eq!(c["opening"], krw(1_000_000));
    assert_eq!(c["inflow"], krw(190_000));
    assert_eq!(c["outflow"], krw(0));
    assert_eq!(c["net"], krw(190_000));
    assert_eq!(c["fx_effect"], krw(0));
    assert_eq!(c["closing"], krw(1_190_000));
}

#[sqlx::test]
async fn converted_months_carry_over(pool: PgPool) {
    let (u, _, _) = fx_ledger(
        &pool,
        true,
        &[
            ("2025-12-31", "190"),
            ("2026-01-31", "200"),
            ("2026-02-10", "210"),
        ],
    )
    .await;
    let jan = cash_flow(&u, JAN).await;
    let feb = cash_flow(&u, FEB).await;
    assert_eq!(feb["converted"]["opening"], jan["converted"]["closing"]);
    assert_eq!(feb["converted"]["opening"], krw(1_388_000));
    assert_eq!(feb["converted"]["closing"], krw(1_397_900));
    assert_eq!(feb["converted"]["fx_effect"], krw(9_900));
}

#[sqlx::test]
async fn converted_consumption(pool: PgPool) {
    let (u, _, _) = fx_ledger(&pool, true, &[("2025-12-31", "190"), ("2026-01-31", "200")]).await;
    let spent = consumption(&u, JAN).await;
    // Only CNY was spent in (the fee), and it still converts to KRW.
    assert_eq!(spent["currencies"].as_array().unwrap().len(), 1);
    assert_eq!(spent["currencies"][0]["currency"], "CNY");
    assert_eq!(spent["converted"]["total"], krw(2_000));
}

#[sqlx::test]
async fn converted_balance_sheet(pool: PgPool) {
    let (u, _, _) = fx_ledger(&pool, true, &[("2025-12-31", "190"), ("2026-01-31", "200")]).await;
    let sheet = balance_sheet(&u, "2026-01-31").await;
    assert_eq!(sheet["converted"]["assets"], krw(1_388_000));
    assert_eq!(sheet["converted"]["liabilities"], krw(0));
    assert_eq!(sheet["converted"]["net_worth"], krw(1_388_000));

    let card = json!({
        "name": "cny card", "kind": "credit_card", "currency": "CNY",
        "opened_on": "2026-01-01", "opening_balance": money(5_000, "CNY"),
    });
    u.create("/api/v1/accounts", card).await;
    let sheet = balance_sheet(&u, "2026-01-31").await;
    assert_eq!(sheet["converted"]["assets"], krw(1_388_000));
    assert_eq!(sheet["converted"]["liabilities"], krw(10_000));
    assert_eq!(sheet["converted"]["net_worth"], krw(1_378_000));
}

#[sqlx::test]
async fn base_currency_only_is_not_converted(pool: PgPool) {
    let u = User::new(&state(&pool).await, &pool, "a@x.com").await;
    base_currency(&u, "KRW").await;
    own_rate(&u, "2026-01-31", "CNY", "200", "KRW").await;
    assert_eq!(cash_flow(&u, JAN).await["converted"], Value::Null);
    assert_eq!(consumption(&u, JAN).await["converted"], Value::Null);
    assert_eq!(
        balance_sheet(&u, "2026-01-31").await["converted"],
        Value::Null
    );

    let bank = cash(&u, "krw", krw(10_000), "2026-01-01").await;
    u.saved(dated("2026-01-05", spend(&bank, "food", 1_000)))
        .await;
    assert_eq!(cash_flow(&u, JAN).await["converted"], Value::Null);
    assert_eq!(consumption(&u, JAN).await["converted"], Value::Null);
    assert_eq!(
        balance_sheet(&u, "2026-01-31").await["converted"],
        Value::Null
    );
}

#[sqlx::test]
async fn a_missing_rate_hides_only_the_total(pool: PgPool) {
    let (u, _, _) = fx_ledger(&pool, true, &[]).await;
    for report in [
        cash_flow(&u, JAN).await,
        consumption(&u, JAN).await,
        balance_sheet(&u, "2026-01-31").await,
    ] {
        assert!(!report["currencies"].as_array().unwrap().is_empty());
        assert_eq!(report["converted"], Value::Null);
    }

    // Overflow (> 10^15) also hides only `converted`.
    let huge = cash(&u, "usd", money(1_000_000_000_000_000, "USD"), "2026-01-01").await;
    assert!(huge.is_string());
    own_rate(&u, "2026-01-31", "CNY", "200", "KRW").await;
    own_rate(&u, "2026-01-31", "USD", "1000", "KRW").await;
    let sheet = balance_sheet(&u, "2026-01-31").await;
    assert!(!sheet["currencies"].as_array().unwrap().is_empty());
    assert_eq!(sheet["converted"], Value::Null);
}

#[sqlx::test]
async fn converted_names_its_rates(pool: PgPool) {
    let (u, _, _) = fx_ledger(&pool, true, &[("2025-12-31", "190"), ("2026-01-31", "200")]).await;
    let expected = json!([{
        "from": "CNY", "to": "KRW", "rate": "200", "date": "2026-01-31", "source": "user",
    }]);
    for report in [
        cash_flow(&u, JAN).await,
        consumption(&u, JAN).await,
        balance_sheet(&u, "2026-01-31").await,
    ] {
        assert_eq!(report["converted"]["rates"], expected);
    }

    // A daily rate from `fx_rates` reports `exchange_rate_api`.
    let mut conn = pool.acquire().await.unwrap();
    let rates = [
        ("KRW", "1400".parse().unwrap()),
        ("VND", "26000".parse().unwrap()),
        ("CNY", "7".parse().unwrap()),
    ];
    cashflow_api::db::fx::store(&mut conn, time::macros::date!(2026 - 02 - 01), &rates)
        .await
        .unwrap();
    let sheet = balance_sheet(&u, "2026-02-01").await;
    assert_eq!(
        sheet["converted"]["rates"],
        json!([{
            "from": "CNY", "to": "KRW", "rate": "200",
            "date": "2026-02-01", "source": "exchange_rate_api",
        }])
    );
}

#[sqlx::test]
async fn running_month_uses_todays_rate(pool: PgPool) {
    let s = state(&pool).await;
    let u = User::new(&s, &pool, "a@x.com").await;
    base_currency(&u, "KRW").await;
    let id: uuid::Uuid = u.get("/api/v1/me").await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let mut tx = cashflow_api::db::user_tx(&s.pool, id).await.unwrap();
    let today = cashflow_api::db::users::today(&mut tx, id).await.unwrap();
    drop(tx);
    let tomorrow = today.next_day().unwrap();
    let today_s = today.to_string();
    let tomorrow_s = tomorrow.to_string();

    cash(&u, "krw", krw(0), &today_s).await;
    let cny = cash(&u, "cny", money(10_000, "CNY"), &today_s).await;
    let meal = event(
        "expense",
        json!({"from": cny, "category": "food", "amount": money(1_000, "CNY")}),
    );
    u.saved(dated(&today_s, meal)).await;

    let mut conn = pool.acquire().await.unwrap();
    let today_rates = [
        ("KRW", "1330".parse().unwrap()),
        ("VND", "26000".parse().unwrap()),
        ("CNY", "7".parse().unwrap()),
    ];
    let tomorrow_rates = [
        ("KRW", "1400".parse().unwrap()),
        ("VND", "26000".parse().unwrap()),
        ("CNY", "7".parse().unwrap()),
    ];
    cashflow_api::db::fx::store(&mut conn, today, &today_rates)
        .await
        .unwrap();
    cashflow_api::db::fx::store(&mut conn, tomorrow, &tomorrow_rates)
        .await
        .unwrap();

    let period = format!("from={today_s}&to={tomorrow_s}");
    let cf = cash_flow(&u, &period).await;
    assert_eq!(cf["converted"]["rates"][0]["date"], today_s);
    assert_eq!(cf["converted"]["rates"][0]["rate"], "190");
    assert_eq!(cf["converted"]["closing"], krw(17_100));

    let spent = consumption(&u, &period).await;
    assert_eq!(spent["converted"]["rates"][0]["date"], today_s);
    assert_eq!(spent["converted"]["rates"][0]["rate"], "190");
    assert_eq!(spent["converted"]["total"], krw(1_900));
}
