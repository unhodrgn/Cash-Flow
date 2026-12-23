//! Replays a scenario through the HTTP API and reads the rows back from Postgres.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use axum::http::StatusCode;
use cashflow_api::{AppState, auth::rate_limit::RateLimiter, db::user_tx, domain::Kind};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::figures::{self, Row};
use super::format::{Amount, Event, Scenario, kind};
use crate::common::{money as minor, post_entry, send, signed_up};

fn money(amount: &Amount, currency: &str) -> Value {
    json!({ "amount_minor": amount.minor(currency), "currency": currency })
}

/// What a later refund needs to know about its purchase.
struct Purchase<'a> {
    id: Value,
    /// `pay_for`, by the friend: the whole refund is theirs.
    paid_for: Option<&'a str>,
    /// A shared bill: the refund must say what the friends get, even nothing.
    shared: bool,
}

struct Session {
    state: AppState,
    cookie: String,
    file: String,
    entries: usize,
}

impl Session {
    async fn get(&self, uri: &str) -> Value {
        let (status, _, body) = send(&self.state, "GET", uri, None, Some(&self.cookie)).await;
        assert_eq!(status, StatusCode::OK, "{}: {uri}", self.file);
        body
    }

    /// The new row's id.
    async fn create(&self, uri: &str, body: Value) -> Value {
        let (status, _, res) = send(&self.state, "POST", uri, Some(body), Some(&self.cookie)).await;
        assert_eq!(status, StatusCode::CREATED, "{}: {uri} {res}", self.file);
        res["id"].clone()
    }

    async fn entry(&mut self, body: Value) -> Value {
        self.entries += 1;
        let key = self.entries.to_string();
        let (status, res) = post_entry(&self.state, &self.cookie, Some(&key), &body).await;
        assert_eq!(status, StatusCode::CREATED, "{}: {body} {res}", self.file);
        res["id"].clone()
    }
}

/// One user per scenario; also checks the balances of `GET /accounts`, which are all-time.
pub async fn rows(state: &AppState, owner: &PgPool, scenario: &Scenario) -> Vec<Row> {
    // Sign-up allows 10 per hour.
    let state = AppState {
        rate_limiter: Arc::new(RateLimiter::default()),
        ..state.clone()
    };
    let email = format!("{}@x.com", scenario.file.trim_end_matches(".yaml"));
    let cookie = signed_up(&state, owner, &email).await;
    let mut api = Session {
        state,
        cookie,
        file: scenario.file.clone(),
        entries: 0,
    };

    // (id, currency) by alias.
    let mut own = HashMap::<&str, (Value, &str)>::new();
    for a in &scenario.accounts {
        let body = json!({
            "name": a.alias, "kind": kind(a.kind).as_str(), "currency": a.currency,
            "is_cash": a.cash_scope, "opened_on": a.opened_on.unwrap_or(scenario.start_date),
            "opening_balance": money(&a.opening_balance, &a.currency),
        });
        let id = api.create("/api/v1/accounts", body).await;
        own.insert(&a.alias, (id, &a.currency));
    }
    let mut people = HashMap::<&str, Value>::new();
    for p in &scenario.people {
        let body = json!({ "name": p.alias });
        let id = api.create("/api/v1/counterparties", body).await;
        for (direction, amount) in [("owed_to_me", &p.owes_me), ("owed_by_me", &p.i_owe)] {
            let Some(amount) = amount.as_ref().filter(|a| a.minor("KRW") != 0) else {
                continue;
            };
            api.entry(json!({
                "type": "opening_balance", "occurred_on": scenario.start_date,
                "counterparty_id": id, "direction": direction, "amount": money(amount, "KRW"),
            }))
            .await;
        }
        people.insert(&p.alias, id);
    }

    let mut purchases = HashMap::<&str, Purchase>::new();
    for event in &scenario.events {
        let acc = |alias: &String| own[alias.as_str()].0.clone();
        let of = |alias: &String, amount: &Amount| money(amount, own[alias.as_str()].1);
        let who = |alias: &String| people[alias.as_str()].clone();
        let fee = |alias: &String, amount: &Option<Amount>| {
            amount.as_ref().map(|amount| of(alias, amount))
        };
        // Set when a later refund may name this event.
        let mut purchase = None;
        let (date, mut body): (&Date, Value) = match event {
            Event::Income {
                date,
                amount,
                to,
                source,
                ..
            } => (
                date,
                json!({"type": "income", "to": acc(to), "source": source, "amount": of(to, amount)}),
            ),
            Event::Expense {
                id,
                date,
                amount,
                from,
                paid_by,
                forgiven,
                category,
            } => {
                purchase = id.as_deref().map(|id| (id, None, false));
                let currency = from.as_ref().map_or("KRW", |from| own[from.as_str()].1);
                let body = json!({
                    "type": "expense", "from": from.as_ref().map(acc),
                    "paid_by": paid_by.as_ref().map(who), "forgiven": forgiven.as_ref().map(who),
                    "category": category, "amount": money(amount, currency),
                });
                (date, body)
            }
            Event::CardPayment {
                date,
                amount,
                card,
                from,
                ..
            } => {
                let body = json!({
                    "type": "card_payment", "card": acc(card), "from": acc(from),
                    "amount": of(card, amount),
                });
                (date, body)
            }
            Event::CardFee {
                date, amount, card, ..
            } => (
                date,
                json!({"type": "card_fee", "card": acc(card), "amount": of(card, amount)}),
            ),
            Event::Transfer {
                date,
                amount,
                from,
                to,
                fee: f,
                ..
            } => {
                let body = json!({
                    "type": "transfer", "from": acc(from), "to": acc(to),
                    "amount": of(from, amount), "fee": fee(from, f),
                });
                (date, body)
            }
            Event::Lend {
                date,
                amount,
                from,
                person,
                ..
            } => {
                let body = json!({
                    "type": "lend", "from": acc(from), "counterparty_id": who(person),
                    "amount": of(from, amount),
                });
                (date, body)
            }
            Event::Collect {
                date,
                amount,
                to,
                person,
                ..
            } => {
                let body = json!({
                    "type": "collect", "to": acc(to), "counterparty_id": who(person),
                    "amount": of(to, amount),
                });
                (date, body)
            }
            Event::Borrow {
                date,
                amount,
                to,
                person,
                loan,
                ..
            } => {
                let body = json!({
                    "type": "borrow", "to": acc(to), "amount": of(to, amount),
                    "counterparty_id": person.as_ref().map(who), "loan": loan.as_ref().map(acc),
                });
                (date, body)
            }
            Event::Repay {
                date,
                principal,
                interest,
                from,
                person,
                loan,
                ..
            } => {
                let body = json!({
                    "type": "repay", "from": acc(from), "principal": of(from, principal),
                    "interest": fee(from, interest),
                    "counterparty_id": person.as_ref().map(who), "loan": loan.as_ref().map(acc),
                });
                (date, body)
            }
            Event::SharedExpense {
                id,
                date,
                total,
                my_share,
                from,
                category,
                person,
            } => {
                purchase = id.as_deref().map(|id| (id, None, true));
                let currency = own[from.as_str()].1;
                let theirs = total.minor(currency) - my_share.minor(currency);
                let body = json!({
                    "type": "shared_expense", "from": acc(from), "category": category,
                    "amount": of(from, total),
                    "others": [{
                        "counterparty_id": who(person),
                        "amount": {"amount_minor": theirs, "currency": currency},
                    }],
                });
                (date, body)
            }
            Event::PayFor {
                id,
                date,
                amount,
                from,
                person,
            } => {
                purchase = id.as_deref().map(|id| (id, Some(person.as_str()), false));
                let body = json!({
                    "type": "pay_for", "from": acc(from), "counterparty_id": who(person),
                    "amount": of(from, amount),
                });
                (date, body)
            }
            Event::Refund {
                date,
                amount,
                to,
                refund_of,
                others_part,
                person,
                ..
            } => {
                let bought = &purchases[refund_of.as_str()];
                let share = |person: &str, amount: &Amount| json!([{"counterparty_id": people[person], "amount": of(to, amount)}]);
                let others = match (bought.paid_for, others_part, person) {
                    (Some(friend), None, None) => Some(share(friend, amount)),
                    (None, Some(part), Some(person)) => Some(share(person, part)),
                    (None, None, None) => bought.shared.then(|| json!([])),
                    _ => panic!("{}: bad refund of {refund_of}", scenario.file),
                };
                let body = json!({
                    "type": "refund", "to": acc(to), "amount": of(to, amount),
                    "refund_of": bought.id, "others": others,
                });
                (date, body)
            }
            Event::DepositPaid {
                date,
                amount,
                from,
                deposit,
                ..
            } => {
                let body = json!({
                    "type": "deposit_paid", "from": acc(from), "deposit": acc(deposit),
                    "amount": of(from, amount),
                });
                (date, body)
            }
            Event::DepositReturned {
                date,
                amount,
                to,
                deposit,
                ..
            } => {
                let body = json!({
                    "type": "deposit_returned", "to": acc(to), "deposit": acc(deposit),
                    "amount": of(to, amount),
                });
                (date, body)
            }
            Event::Exchange {
                date,
                from,
                from_amount,
                to,
                to_amount,
                fee: f,
                ..
            } => {
                let body = json!({
                    "type": "exchange", "from": acc(from), "from_amount": of(from, from_amount),
                    "to": acc(to), "to_amount": of(to, to_amount), "fee": fee(from, f),
                });
                (date, body)
            }
            Event::Adjustment {
                date,
                account,
                amount,
                reason,
                ..
            } => {
                let body = json!({
                    "type": "adjustment", "account": acc(account),
                    "amount": of(account, amount), "description": reason,
                });
                (date, body)
            }
        };
        body["occurred_on"] = json!(date);
        let entry = api.entry(body).await;
        if let Some((id, paid_for, shared)) = purchase {
            let bought = Purchase {
                id: entry,
                paid_for,
                shared,
            };
            purchases.insert(id, bought);
        }
    }

    let rows = stored(&api, scenario).await;
    check_balances(&api, scenario, &rows).await;
    check_reports(&api, scenario, &rows).await;
    rows
}

/// Every figure of the reports against `figures.rs`, for the period of each block, also figures that
/// the block does not list.
async fn check_reports(api: &Session, scenario: &Scenario, rows: &[Row]) {
    for block in &scenario.expect {
        let (from, to) = (block.period.from, block.period.to);
        let at = format!("{}: {from}..{to}", scenario.file);
        let uri = format!("/api/v1/reports/cash-flow?from={from}&to={to}");
        let reports = api.get(&uri).await;
        let reports = reports["currencies"].as_array().unwrap();
        let shown: BTreeSet<&str> = reports
            .iter()
            .map(|r| r["currency"].as_str().unwrap())
            .collect();
        let cash_accounts = scenario.accounts.iter().filter(|a| a.cash_scope);
        let currencies: BTreeSet<&str> = cash_accounts.map(|a| a.currency.as_str()).collect();
        assert_eq!(shown, currencies, "{at}");
        assert_eq!(shown.len(), reports.len(), "{at}: a currency twice");
        for report in reports {
            let currency = report["currency"].as_str().unwrap();
            let c = figures::cash(rows, from, to, currency);
            for (field, expected) in [
                ("opening", c.opening),
                ("accounts_added", c.added),
                ("inflow", c.inflow),
                ("outflow", c.outflow),
                ("net", c.inflow - c.outflow),
                ("closing", c.closing),
            ] {
                assert_eq!(report[field], minor(expected, currency), "{at} {field}");
            }
            let mut table = BTreeMap::new();
            for row in report["rows"].as_array().unwrap() {
                let name = [&row["row"], &row["category_key"]]
                    .into_iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(".");
                assert_eq!(row["amount"]["currency"], currency, "{at} {name}");
                let amount = row["amount"]["amount_minor"].as_i64().unwrap();
                let twice = table.insert(name, amount);
                assert_eq!(twice, None, "{at}: a row twice in {table:?}");
            }
            let expected = figures::cash_rows(rows, from, to, currency);
            assert_eq!(table, expected, "{at} {currency}");
        }
        check_consumption(api, from, to, rows, &at).await;
        check_balance_sheet(api, to, rows, &at).await;
    }
}

/// The amount, which must be in the report's currency.
fn amount(money: &Value, currency: &str) -> i64 {
    assert_eq!(money["currency"], currency);
    money["amount_minor"].as_i64().unwrap()
}

/// A report by currency; none may be there twice.
async fn by_currency(api: &Session, uri: &str) -> BTreeMap<String, Value> {
    let reports = api.get(uri).await;
    let reports = reports["currencies"].as_array().unwrap();
    let map: BTreeMap<String, Value> = reports
        .iter()
        .map(|r| (r["currency"].as_str().unwrap().into(), r.clone()))
        .collect();
    assert_eq!(map.len(), reports.len(), "{uri}: a currency twice");
    map
}

async fn check_consumption(api: &Session, from: Date, to: Date, rows: &[Row], at: &str) {
    let uri = format!("/api/v1/reports/consumption?from={from}&to={to}");
    let reports = by_currency(api, &uri).await;
    for currency in ["KRW", "VND", "CNY", "USD"] {
        let expected = figures::consumption(rows, from, to, currency);
        let Some(report) = reports.get(currency) else {
            assert!(expected.is_empty(), "{at}: no consumption in {currency}");
            continue;
        };
        let mut direct = BTreeMap::new();
        let mut sum = 0;
        for c in report["categories"].as_array().unwrap() {
            let key = c["key"].as_str().unwrap();
            assert!(!figures::LIVING.contains(&key), "{at}: {key} at the top");
            let mut total = amount(&c["own"], currency);
            direct.insert(key.to_owned(), total);
            for child in c["children"].as_array().unwrap() {
                let child_key = child["key"].as_str().unwrap();
                assert!(key == "living" && figures::LIVING.contains(&child_key));
                direct.insert(child_key.into(), amount(&child["total"], currency));
                total += amount(&child["total"], currency);
            }
            assert_eq!(amount(&c["total"], currency), total, "{at} {key}");
            sum += total;
        }
        assert_eq!(amount(&report["total"], currency), sum, "{at} {currency}");
        direct.retain(|_, amount| *amount != 0);
        assert_eq!(direct, expected, "{at} {currency}");
    }
}

async fn check_balance_sheet(api: &Session, on: Date, rows: &[Row], at: &str) {
    let uri = format!("/api/v1/reports/balance-sheet?on={on}");
    let reports = by_currency(api, &uri).await;
    for currency in ["KRW", "VND", "CNY", "USD"] {
        let expected = figures::balance_lines(rows, on, currency);
        let Some(report) = reports.get(currency) else {
            assert!(expected.is_empty(), "{at}: no balance sheet in {currency}");
            continue;
        };
        let mut lines = BTreeMap::new();
        let (mut assets, mut liabilities) = (0, 0);
        for g in report["groups"].as_array().unwrap() {
            let group = g["group"].as_str().unwrap();
            let mut total = 0;
            for line in g["lines"].as_array().unwrap() {
                let name = line["name"].as_str().unwrap();
                total += amount(&line["amount"], currency);
                let key = (group.to_owned(), name.to_owned());
                let twice = lines.insert(key, amount(&line["amount"], currency));
                assert_eq!(twice, None, "{at}: {group} {name} twice");
            }
            assert_eq!(amount(&g["total"], currency), total, "{at} {group}");
            match group {
                "cards" | "loans" | "payables" => liabilities += total,
                _ => assets += total,
            }
        }
        assert_eq!(lines, expected, "{at} {currency}");
        let net_worth = figures::net_worth(rows, on, currency);
        for (field, expected) in [
            ("assets", assets),
            ("liabilities", liabilities),
            ("net_worth", net_worth),
        ] {
            let actual = amount(&report[field], currency);
            assert_eq!(actual, expected, "{at} {currency} {field}");
        }
        assert_eq!(assets - liabilities, net_worth, "{at} {currency}");
    }
}

/// Every posting of the user that is not void, as written: API responses are not trusted here.
async fn stored(api: &Session, scenario: &Scenario) -> Vec<Row> {
    let me = api.get("/api/v1/me").await;
    let user: Uuid = me["id"].as_str().unwrap().parse().unwrap();
    let mut tx = user_tx(&api.state.pool, user).await.unwrap();
    type Stored = (
        Uuid,
        String,
        Date,
        String,
        String,
        bool,
        Option<String>,
        String,
        i64,
    );
    let stored: Vec<Stored> = sqlx::query_as(
        "SELECT e.id, e.event_type, e.occurred_on, COALESCE(a.name, c.name, a.category_key),
                a.kind, a.is_cash, a.category_key, p.currency::text, p.amount_minor
         FROM postings p
         JOIN entries e ON e.id = p.entry_id
         JOIN accounts a ON a.id = p.account_id
         LEFT JOIN counterparties c ON c.id = a.counterparty_id
         WHERE e.status <> 'void'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert!(!stored.is_empty(), "{}: nothing stored", scenario.file);

    let mut entries = HashMap::new();
    stored
        .into_iter()
        .map(
            |(id, event_type, date, account, kind, is_cash, key, currency, amount_minor)| {
                let next = entries.len();
                let kind = Kind::parse(&kind).unwrap();
                Row {
                    entry: *entries.entry(id).or_insert(next),
                    event_type,
                    date,
                    account,
                    kind,
                    is_cash,
                    category_key: key.filter(|_| matches!(kind, Kind::Income | Kind::Expense)),
                    currency,
                    amount_minor,
                }
            },
        )
        .collect()
}

/// `GET /accounts` against the blocks whose period ends last.
async fn check_balances(api: &Session, scenario: &Scenario, rows: &[Row]) {
    let file = &scenario.file;
    let last = scenario.expect.iter().map(|b| b.period.to).max().unwrap();
    assert!(
        rows.iter().all(|r| r.date <= last),
        "{file}: an event is dated after the last period"
    );
    let list = api.get("/api/v1/accounts").await;
    let mut compared = 0;
    for block in scenario.expect.iter().filter(|b| b.period.to == last) {
        for (alias, expected) in &block.balances {
            let account = list
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["name"] == alias.as_str())
                .unwrap_or_else(|| panic!("{file}: no account {alias}"));
            let currency = account["currency"].as_str().unwrap();
            assert_eq!(
                account["balance"],
                money(expected, currency),
                "{file}: GET /accounts {alias}"
            );
            compared += 1;
        }
    }
    assert!(
        compared > 0 || scenario.expect.iter().all(|b| b.balances.is_empty()),
        "{file}: no balance in the last period"
    );
}
