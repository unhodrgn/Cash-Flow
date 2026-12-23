mod common;

use axum::http::StatusCode;
use common::{User, dated, event, krw, lunch, money, send, state};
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
    let before = cash_flow(&u, MAR).await;
    let entry = u.saved(lunch(&bank, krw(9500))).await;
    assert_eq!(cash_flow(&u, MAR).await[0]["outflow"], krw(9500));
    let (status, _) = u.void(&entry["id"]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cash_flow(&u, MAR).await, before);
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
    let uri = format!("/api/v1/reports/cash-flow?{JAN}");
    let (status, _, _) = send(&state, "GET", &uri, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
