mod common;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Router, http::StatusCode, routing::get};
use cashflow_api::{
    db::{app_tx, fx, user_tx},
    domain::fx::CURRENCIES,
    fx::{fetch, update},
};
use common::{User, send, state, uuid};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, macros::date};

/// The provider's answer of 2026-12-23, shortened.
const ANSWER: &str = r#"{"result":"success","provider":"https://www.exchangerate-api.com",
    "time_last_update_unix":1797984151,"time_next_update_unix":1798071341,"base_code":"USD",
    "rates":{"USD":1,"AED":3.6725,"CNY":6.712404,"KRW":1337.544435,"VND":26071.876599}}"#;
const DAY: Date = date!(2026 - 12 - 23);

fn dec(s: &str) -> Decimal {
    s.parse().unwrap()
}

/// A provider that always gives this answer; returns its address and how often it was asked.
async fn provider(status: StatusCode, body: String) -> (String, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let router = Router::new().route(
        "/",
        get(move || async move {
            count.fetch_add(1, Ordering::SeqCst);
            (status, body)
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, asked)
}

async fn stored(owner: &PgPool) -> Vec<(Date, String, Decimal)> {
    sqlx::query_as("SELECT rate_date, currency::text, per_usd FROM fx_rates ORDER BY 1, 2")
        .fetch_all(owner)
        .await
        .unwrap()
}

/// Daily rates: KRW, VND and CNY per 1 USD.
async fn daily(owner: &PgPool, on: Date, [krw, vnd, cny]: [&str; 3]) {
    let mut conn = owner.acquire().await.unwrap();
    let rates = [("KRW", dec(krw)), ("VND", dec(vnd)), ("CNY", dec(cny))];
    fx::store(&mut conn, on, &rates).await.unwrap();
}

/// A rate of the user's own: 1 `base` = `rate` `quote`.
async fn own(owner: &PgPool, user: &User, on: Date, base: &str, rate: &str, quote: &str) {
    sqlx::query(
        "INSERT INTO fx_overrides (user_id, rate_date, base, quote, rate) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(uuid(&user.get("/api/v1/me").await["id"]))
    .bind(on)
    .bind(base)
    .bind(quote)
    .bind(dec(rate))
    .execute(owner)
    .await
    .unwrap();
}

/// The rate of a day as [rate, its date, its source].
async fn rate(user: &User, from: &str, to: &str, on: Date) -> Option<(Decimal, Date, Value)> {
    let id = uuid(&user.get("/api/v1/me").await["id"]);
    let mut tx = user_tx(&user.state.pool, id).await.unwrap();
    let rate = fx::rate_on(&mut tx, from, to, on).await.unwrap()?;
    assert_eq!((rate.from.as_str(), rate.to.as_str()), (from, to));
    Some((rate.rate, rate.date, json!(rate.source)))
}

#[tokio::test]
async fn fetch_reads_the_answer() {
    let (url, _) = provider(StatusCode::OK, ANSWER.into()).await;
    let (day, rates) = fetch(&reqwest::Client::new(), &url).await.unwrap();
    assert_eq!(day, DAY);
    assert_eq!(
        rates,
        [
            ("KRW", dec("1337.544435")),
            ("VND", dec("26071.876599")),
            ("CNY", dec("6.712404"))
        ]
    );
}

#[sqlx::test]
async fn a_bad_answer_stores_nothing(owner: PgPool) {
    let state = state(&owner).await;
    let bad = [
        (StatusCode::TOO_MANY_REQUESTS, ANSWER.to_string()),
        (StatusCode::OK, ANSWER.replace("success", "error")),
        (StatusCode::OK, "<html>Down for maintenance</html>".into()),
        (StatusCode::OK, ANSWER.replace("VND", "XXX")),
        (StatusCode::OK, ANSWER.replace("1337.544435", "0")),
        (StatusCode::OK, ANSWER.replace("1337.544435", "-1")),
        // Rounds to 0 in the table.
        (StatusCode::OK, ANSWER.replace("6.712404", "0.00000000001")),
    ];
    for (status, body) in bad {
        let (url, asked) = provider(status, body.clone()).await;
        let result = update(&state.pool, &state.http, &url, DAY).await;
        assert!(result.is_err(), "{body}");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert_eq!(stored(&owner).await, [], "{body}");
    }
}

#[sqlx::test]
async fn the_same_day_is_stored_once(owner: PgPool) {
    let state = state(&owner).await;
    let (url, asked) = provider(StatusCode::OK, ANSWER.into()).await;
    let ask = async |today| update(&state.pool, &state.http, &url, today).await.unwrap();
    assert!(ask(DAY).await);
    let first = stored(&owner).await;
    assert_eq!(first.len(), 3);
    assert_eq!(first[1], (DAY, "KRW".into(), dec("1337.544435")));
    // Today's rate is there: a restart does not ask again.
    assert!(ask(DAY).await);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    // The next day the provider still has yesterday's: nothing new, and it is worth asking again.
    assert!(!ask(date!(2026 - 12 - 24)).await);
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    assert_eq!(stored(&owner).await, first);
}

#[sqlx::test]
async fn newest_on_or_before(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    assert_eq!(rate(&a, "USD", "KRW", DAY).await, None);
    daily(&owner, date!(2026 - 12 - 20), ["1300", "26000", "7"]).await;
    daily(&owner, DAY, ["1400", "26000", "7"]).await;
    let expected = [
        (DAY, "1400", DAY),
        (date!(2027 - 05 - 01), "1400", DAY),
        (date!(2026 - 12 - 22), "1300", date!(2026 - 12 - 20)),
        // None before it: the first one after it.
        (date!(2026 - 12 - 19), "1300", date!(2026 - 12 - 20)),
        (date!(2020 - 01 - 01), "1300", date!(2026 - 12 - 20)),
    ];
    for (on, value, from_day) in expected {
        let found = rate(&a, "USD", "KRW", on).await;
        assert_eq!(
            found,
            Some((dec(value), from_day, json!("exchange_rate_api"))),
            "{on}"
        );
    }
}

#[sqlx::test]
async fn cross_rate(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    daily(&owner, DAY, ["1337.544435", "26071.876599", "6.712404"]).await;
    let of = async |from, to| rate(&a, from, to, DAY).await.unwrap().0;
    assert_eq!(of("CNY", "KRW").await, dec("1337.544435") / dec("6.712404"));
    assert_eq!(of("USD", "VND").await, dec("26071.876599"));
    assert_eq!(of("VND", "USD").await, dec("1") / dec("26071.876599"));
    // A day that lacks one of the two is no day for this pair.
    sqlx::query("INSERT INTO fx_rates VALUES ('2026-12-24', 'KRW', 1400, 'exchange_rate_api')")
        .execute(&owner)
        .await
        .unwrap();
    let next = date!(2026 - 12 - 24);
    assert_eq!(rate(&a, "CNY", "KRW", next).await.unwrap().1, DAY);
    assert_eq!(rate(&a, "USD", "KRW", next).await.unwrap().1, next);
}

#[sqlx::test]
async fn own_rate_holds_until_a_newer_one(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    let b = User::new(&state, &owner, "b@x.com").await;
    daily(&owner, date!(2026 - 12 - 20), ["1400", "26000", "7"]).await;
    daily(&owner, DAY, ["1400", "26000", "7"]).await;
    own(&owner, &a, date!(2026 - 11 - 30), "CNY", "190", "KRW").await;
    own(&owner, &a, date!(2026 - 12 - 20), "CNY", "195.5", "KRW").await;
    let expected = [
        (date!(2026 - 11 - 30), "190", "user"),
        // Better than the first daily one, which is later.
        (date!(2026 - 12 - 19), "190", "user"),
        (date!(2026 - 12 - 20), "195.5", "user"),
        (date!(2026 - 12 - 22), "195.5", "user"),
        (DAY, "200", "exchange_rate_api"),
    ];
    for (on, value, source) in expected {
        let (found, _, from) = rate(&a, "CNY", "KRW", on).await.unwrap();
        assert_eq!((found, from), (dec(value), json!(source)), "{on}");
    }
    // Only this pair, and only this user.
    let day = date!(2026 - 12 - 20);
    assert_eq!(rate(&a, "USD", "KRW", day).await.unwrap().0, dec("1400"));
    assert_eq!(rate(&b, "CNY", "KRW", day).await.unwrap().0, dec("200"));
}

#[sqlx::test]
async fn an_own_rate_works_both_ways(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    own(&owner, &a, DAY, "CNY", "200", "KRW").await;
    assert_eq!(rate(&a, "CNY", "KRW", DAY).await.unwrap().0, dec("200"));
    assert_eq!(rate(&a, "KRW", "CNY", DAY).await.unwrap().0, dec("0.005"));
    // So the day has room for one of them only.
    let err = sqlx::query(
        "INSERT INTO fx_overrides (user_id, rate_date, base, quote, rate)
         SELECT user_id, rate_date, quote, base, 1 FROM fx_overrides",
    )
    .execute(&owner)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("fx_overrides_pair_key"), "{err}");
}

const RATES: &str = "/api/v1/rates?on=2026-12-23";

async fn base_currency(user: &User, code: &str) {
    let body = Some(json!({ "base_currency": code }));
    let (status, res) = user.call("PATCH", "/api/v1/me", body).await;
    assert_eq!(status, StatusCode::OK, "{res}");
}

/// The rates are named in the direction in which they are 1 or more.
#[sqlx::test]
async fn shown_from_one_up(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    daily(&owner, DAY, ["1337.544435", "26071.876599", "6.712404"]).await;
    let view = |from: &str, to: &str, rate: &str| json!({"from": from, "to": to, "rate": rate, "date": "2026-12-23", "source": "exchange_rate_api"});
    base_currency(&a, "USD").await;
    assert_eq!(
        a.get(RATES).await,
        json!([
            view("USD", "KRW", "1337.544435"),
            view("USD", "VND", "26071.876599"),
            view("USD", "CNY", "6.712404"),
        ])
    );
    base_currency(&a, "KRW").await;
    own(&owner, &a, DAY, "CNY", "195.5", "KRW").await;
    assert_eq!(
        a.get(RATES).await,
        json!([
            view("KRW", "VND", "19.492344"),
            {"from": "CNY", "to": "KRW", "rate": "195.5", "date": "2026-12-23", "source": "user"},
            view("USD", "KRW", "1337.544435"),
        ])
    );
}

#[sqlx::test]
async fn no_rates_is_an_empty_list(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    assert_eq!(a.get(RATES).await, json!([]));
    for uri in ["/api/v1/rates", "/api/v1/rates?on=2026-02-30"] {
        let (status, res) = a.call("GET", uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(res["error"]["code"], "invalid_query", "{uri}");
    }
}

#[sqlx::test]
async fn rates_need_a_session(owner: PgPool) {
    let state = state(&owner).await;
    let (status, _, _) = send(&state, "GET", RATES, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// `domain/` cannot read the table, so it has a list of its own.
#[sqlx::test]
async fn the_currencies_are_those_of_the_table(owner: PgPool) {
    let mut table: Vec<(String, i16)> =
        sqlx::query_as("SELECT code::text, minor_unit FROM currencies")
            .fetch_all(&owner)
            .await
            .unwrap();
    let mut list = CURRENCIES.map(|(code, units)| (code.to_string(), units as i16));
    table.sort();
    list.sort();
    assert_eq!(table, list);
}

/// The API's own role stores the rates and can neither change nor delete one.
#[sqlx::test]
async fn stored_rates_do_not_change(owner: PgPool) {
    let state = state(&owner).await;
    daily(&owner, DAY, ["1400", "26000", "7"]).await;
    for sql in ["UPDATE fx_rates SET per_usd = 1", "DELETE FROM fx_rates"] {
        let mut tx = app_tx(&state.pool).await.unwrap();
        let err = sqlx::query(sql).execute(&mut *tx).await.unwrap_err();
        assert!(err.to_string().contains("permission denied"), "{sql} {err}");
    }
}

const OWN_RATES: &str = "/api/v1/rates/own";

#[sqlx::test]
async fn own_rate_is_saved_and_replaced(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    base_currency(&a, "KRW").await;
    assert_eq!(a.get(OWN_RATES).await, json!([]));

    let (status, first) = a
        .call(
            "PUT",
            OWN_RATES,
            Some(json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "190.5"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["date"], "2026-12-20");
    assert_eq!(first["from"], "CNY");
    assert_eq!(first["to"], "KRW");
    assert_eq!(first["rate"], "190.5");

    let (status, second) = a
        .call(
            "PUT",
            OWN_RATES,
            Some(json!({"date": "2026-12-23", "from": "USD", "to": "KRW", "rate": "1350"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(a.get(OWN_RATES).await, json!([second, first]));

    // Replacing the same date and pair in the reverse direction overwrites the row.
    let (status, replaced) = a
        .call(
            "PUT",
            OWN_RATES,
            Some(json!({"date": "2026-12-20", "from": "KRW", "to": "CNY", "rate": "0.005"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{replaced}");
    assert_eq!(replaced["from"], "KRW");
    assert_eq!(replaced["to"], "CNY");
    assert_eq!(replaced["rate"], "0.005");

    let list = a.get(OWN_RATES).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list, json!([second, replaced]));

    assert_eq!(
        a.get("/api/v1/rates?on=2026-12-20").await,
        json!([
            {"from": "CNY", "to": "KRW", "rate": "200", "date": "2026-12-20", "source": "user"},
            {"from": "USD", "to": "KRW", "rate": "1350", "date": "2026-12-23", "source": "user"},
        ])
    );
}

#[sqlx::test]
async fn own_rate_errors(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;

    // Unknown field -> 400 invalid_body.
    let (status, res) = a
        .call(
            "PUT",
            OWN_RATES,
            Some(json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "190", "extra": 1})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{res}");
    assert_eq!(res["error"]["code"], "invalid_body");

    let cases = [
        (
            json!({"date": "2099-01-01", "from": "CNY", "to": "KRW", "rate": "190"}),
            json!({"date": "in_future"}),
        ),
        (
            json!({"date": "1899-12-31", "from": "CNY", "to": "KRW", "rate": "190"}),
            json!({"date": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "JPY", "to": "KRW", "rate": "190"}),
            json!({"from": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "EUR", "rate": "190"}),
            json!({"to": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CN\0", "to": "KRW", "rate": "190"}),
            json!({"from": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "KRW", "to": "KRW", "rate": "1"}),
            json!({"to": "same_currency"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "1e3"}),
            json!({"rate": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "1,5"}),
            json!({"rate": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": ""}),
            json!({"rate": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "abc"}),
            json!({"rate": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "1.2.3"}),
            json!({"rate": "invalid"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "0"}),
            json!({"rate": "not_positive"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "-5"}),
            json!({"rate": "not_positive"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "1000000001"}),
            json!({"rate": "too_large"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "1000000000.01"}),
            json!({"rate": "too_large"}),
        ),
        (
            json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "0.00000000001"}),
            json!({"rate": "too_large"}),
        ),
    ];
    for (body, fields) in cases {
        let (status, res) = a.call("PUT", OWN_RATES, Some(body.clone())).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body} {res}");
        assert_eq!(res["error"]["code"], "validation", "{body}");
        assert_eq!(res["error"]["fields"], fields, "{body}");
    }

    // Unauthenticated access -> 401.
    let (status, _, _) = send(&state, "GET", OWN_RATES, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(
        &state,
        "PUT",
        OWN_RATES,
        Some(json!({"date": "2026-12-20", "from": "CNY", "to": "KRW", "rate": "190"})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(
        &state,
        "DELETE",
        "/api/v1/rates/own/00000000-0000-0000-0000-000000000000",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn delete_own_rate(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    let b = User::new(&state, &owner, "b@x.com").await;
    base_currency(&a, "KRW").await;
    daily(&owner, DAY, ["1400", "26000", "7"]).await;

    let (status, saved) = a
        .call(
            "PUT",
            OWN_RATES,
            Some(json!({"date": "2026-12-23", "from": "CNY", "to": "KRW", "rate": "195.5"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let id = saved["id"].as_str().unwrap();
    let delete_path = format!("{OWN_RATES}/{id}");

    let shown = a.get(RATES).await;
    let cny = shown
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["from"] == "CNY")
        .unwrap();
    assert_eq!(cny["source"], "user");
    assert_eq!(cny["rate"], "195.5");

    // User B cannot delete A's own rate.
    common::assert_not_found(b.call("DELETE", &delete_path, None).await);
    assert_eq!(a.get(OWN_RATES).await.as_array().unwrap().len(), 1);

    // Malformed UUID -> 404.
    common::assert_not_found(a.call("DELETE", "/api/v1/rates/own/not-a-uuid", None).await);

    let (status, _) = a.call("DELETE", &delete_path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(a.get(OWN_RATES).await, json!([]));

    // Falls back to the daily rate.
    let shown = a.get(RATES).await;
    let cny = shown
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["from"] == "CNY")
        .unwrap();
    assert_eq!(cny["source"], "exchange_rate_api");
    assert_eq!(cny["rate"], "200");

    // Deleting again -> 404.
    common::assert_not_found(a.call("DELETE", &delete_path, None).await);
}

#[sqlx::test]
async fn own_rates_are_isolated(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    let b = User::new(&state, &owner, "b@x.com").await;
    base_currency(&a, "KRW").await;
    base_currency(&b, "KRW").await;

    let (status, saved) = a
        .call(
            "PUT",
            OWN_RATES,
            Some(json!({"date": "2026-12-23", "from": "CNY", "to": "KRW", "rate": "195.5"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(b.get(OWN_RATES).await, json!([]));
    assert_eq!(b.get(RATES).await, json!([]));
}

#[sqlx::test]
async fn convert_endpoint(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;
    base_currency(&a, "KRW").await;

    let uri = "/api/v1/rates/convert?amount_minor=100000&from=CNY&to=KRW&on=2026-12-23";
    assert_eq!(a.get(uri).await, json!({"amount": null, "rate": null}));

    let (status, _) = a
        .call(
            "PUT",
            OWN_RATES,
            Some(json!({"date": "2026-12-23", "from": "CNY", "to": "KRW", "rate": "190"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        a.get(uri).await,
        json!({
            "amount": {"amount_minor": 190_000, "currency": "KRW"},
            "rate": {"from": "CNY", "to": "KRW", "rate": "190", "date": "2026-12-23", "source": "user"},
        })
    );

    // Reverse direction still displays the rate in the >= 1 direction.
    let reverse = "/api/v1/rates/convert?amount_minor=190000&from=KRW&to=CNY&on=2026-12-23";
    assert_eq!(
        a.get(reverse).await,
        json!({
            "amount": {"amount_minor": 100_000, "currency": "CNY"},
            "rate": {"from": "CNY", "to": "KRW", "rate": "190", "date": "2026-12-23", "source": "user"},
        })
    );

    // Daily rate source.
    daily(&owner, DAY, ["1337.544435", "26071.876599", "6.712404"]).await;
    assert_eq!(
        a.get("/api/v1/rates/convert?amount_minor=100&from=USD&to=VND&on=2026-12-23")
            .await,
        json!({
            "amount": {"amount_minor": 26_072, "currency": "VND"},
            "rate": {"from": "USD", "to": "VND", "rate": "26071.876599", "date": "2026-12-23", "source": "exchange_rate_api"},
        })
    );

    // Overflow (> 10^15) returns both null.
    assert_eq!(
        a.get("/api/v1/rates/convert?amount_minor=1000000000000000&from=USD&to=VND&on=2026-12-23")
            .await,
        json!({"amount": null, "rate": null})
    );
}

#[sqlx::test]
async fn convert_bad_queries(owner: PgPool) {
    let state = state(&owner).await;
    let a = User::new(&state, &owner, "a@x.com").await;

    let (status, _, _) = send(
        &state,
        "GET",
        "/api/v1/rates/convert?amount_minor=100&from=CNY&to=KRW&on=2026-12-23",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    for query in [
        "amount_minor=0&from=CNY&to=KRW&on=2026-12-23",
        "amount_minor=-100&from=CNY&to=KRW&on=2026-12-23",
        "amount_minor=100&from=JPY&to=KRW&on=2026-12-23",
        "amount_minor=100&from=CNY&to=EUR&on=2026-12-23",
        "amount_minor=100&from=KRW&to=KRW&on=2026-12-23",
        "amount_minor=100&from=CNY&to=KRW&on=2026-02-30",
        "from=CNY&to=KRW&on=2026-12-23",
        "amount_minor=100&from=CNY&to=KRW",
        "amount_minor=100&from=CNY&to=KRW&on=2026-12-23&extra=1",
    ] {
        let uri = format!("/api/v1/rates/convert?{query}");
        let (status, res) = a.call("GET", &uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query} {res}");
        assert_eq!(res["error"]["code"], "invalid_query", "{query}");
    }
}
