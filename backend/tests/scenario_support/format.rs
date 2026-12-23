//! The scenario file format, documented in `tests/scenarios/TEMPLATE.yaml`.

use std::collections::BTreeMap;
use std::fmt;

use cashflow_api::domain::Kind;
use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};
use time::Date;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    #[serde(skip)]
    pub file: String,
    #[allow(dead_code)] // for the reader of the file, never by a runner
    pub name: String,
    #[allow(dead_code)] // for the reader of the file, never by a runner
    pub description: String,
    pub start_date: Date,
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub people: Vec<Person>,
    pub events: Vec<Event>,
    pub expect: Vec<Expect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub alias: String,
    pub kind: AccountKind,
    pub currency: String,
    #[serde(default)]
    pub cash_scope: bool,
    pub opening_balance: Amount,
    /// Defaults to `start_date`.
    pub opened_on: Option<Date>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Bank,
    Cash,
    Wallet,
    Deposit,
    OtherAsset,
    CreditCard,
    Loan,
}

pub fn kind(kind: AccountKind) -> Kind {
    match kind {
        AccountKind::Bank => Kind::Bank,
        AccountKind::Cash => Kind::Cash,
        AccountKind::Wallet => Kind::Wallet,
        AccountKind::Deposit => Kind::Deposit,
        AccountKind::OtherAsset => Kind::OtherAsset,
        AccountKind::CreditCard => Kind::CreditCard,
        AccountKind::Loan => Kind::Loan,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Person {
    pub alias: String,
    pub owes_me: Option<Amount>,
    pub i_owe: Option<Amount>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Income {
        id: Option<String>,
        date: Date,
        amount: Amount,
        to: String,
        source: String,
    },
    Expense {
        id: Option<String>,
        date: Date,
        amount: Amount,
        /// Exactly one of `from`, `paid_by` and `forgiven`; the last two name a person, in KRW.
        from: Option<String>,
        paid_by: Option<String>,
        forgiven: Option<String>,
        /// None means "to confirm".
        category: Option<String>,
    },
    CardPayment {
        id: Option<String>,
        date: Date,
        amount: Amount,
        card: String,
        from: String,
    },
    CardFee {
        id: Option<String>,
        date: Date,
        amount: Amount,
        card: String,
    },
    Transfer {
        id: Option<String>,
        date: Date,
        amount: Amount,
        from: String,
        to: String,
        fee: Option<Amount>,
    },
    Lend {
        id: Option<String>,
        date: Date,
        amount: Amount,
        from: String,
        person: String,
    },
    Collect {
        id: Option<String>,
        date: Date,
        amount: Amount,
        to: String,
        person: String,
    },
    Borrow {
        id: Option<String>,
        date: Date,
        amount: Amount,
        to: String,
        person: Option<String>,
        loan: Option<String>,
    },
    Repay {
        id: Option<String>,
        date: Date,
        principal: Amount,
        interest: Option<Amount>,
        from: String,
        person: Option<String>,
        loan: Option<String>,
    },
    SharedExpense {
        id: Option<String>,
        date: Date,
        total: Amount,
        my_share: Amount,
        from: String,
        category: String,
        person: String,
    },
    PayFor {
        id: Option<String>,
        date: Date,
        amount: Amount,
        from: String,
        person: String,
    },
    Refund {
        id: Option<String>,
        date: Date,
        amount: Amount,
        to: String,
        refund_of: String,
        others_part: Option<Amount>,
        person: Option<String>,
    },
    DepositPaid {
        id: Option<String>,
        date: Date,
        amount: Amount,
        from: String,
        deposit: String,
    },
    DepositReturned {
        id: Option<String>,
        date: Date,
        amount: Amount,
        to: String,
        deposit: String,
    },
    Exchange {
        id: Option<String>,
        date: Date,
        from: String,
        from_amount: Amount,
        to: String,
        to_amount: Amount,
        fee: Option<Amount>,
    },
    Adjustment {
        id: Option<String>,
        date: Date,
        account: String,
        amount: Amount,
        #[allow(dead_code)] // for the reader: no figure depends on it
        reason: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Period {
    pub from: Date,
    pub to: Date,
}

fn krw() -> String {
    "KRW".into()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    pub period: Period,
    #[serde(default = "krw")]
    pub currency: String,
    #[serde(default)]
    pub balances: BTreeMap<String, Amount>,
    #[serde(default)]
    pub receivables: BTreeMap<String, Amount>,
    #[serde(default)]
    pub payables: BTreeMap<String, Amount>,
    pub opening_cash: Option<Amount>,
    pub accounts_added: Option<Amount>,
    pub cash_inflow: Option<Amount>,
    pub cash_outflow: Option<Amount>,
    pub net_cash_flow: Option<Amount>,
    pub closing_cash: Option<Amount>,
    /// Complete: a row that is not listed must not exist.
    pub cash_rows: Option<BTreeMap<String, Amount>>,
    pub income_total: Option<Amount>,
    pub consumption_total: Option<Amount>,
    #[serde(default)]
    pub consumption_by_category: BTreeMap<String, Amount>,
    pub net_worth: Option<Amount>,
    /// Explanation only; a number in the same block pins each line.
    #[serde(default)]
    #[allow(dead_code)]
    pub must_not: Vec<String>,
}

/// A YAML integer or quoted decimal. A float is a parse error.
pub struct Amount(String);

impl Amount {
    pub fn zero() -> Self {
        Self("0".into())
    }

    /// The value in the currency's minor unit.
    pub fn minor(&self, currency: &str) -> i64 {
        let decimals = match currency {
            "KRW" | "VND" => 0,
            "CNY" | "USD" => 2,
            _ => panic!("unknown currency {currency}"),
        };
        let (whole, fraction) = self.0.split_once('.').unwrap_or((&self.0, ""));
        assert!(
            fraction.len() <= decimals,
            "too many decimals for {currency}: {}",
            self.0
        );
        format!("{whole}{fraction:0<decimals$}")
            .parse()
            .unwrap_or_else(|_| panic!("bad {currency} amount {}", self.0))
    }
}

impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct AmountVisitor;

        impl Visitor<'_> for AmountVisitor {
            type Value = Amount;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an integer or a quoted decimal")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Amount, E> {
                Ok(Amount(v.to_string()))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Amount, E> {
                Ok(Amount(v.to_string()))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Amount, E> {
                let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
                let unsigned = v.strip_prefix('-').unwrap_or(v);
                let ok = match unsigned.split_once('.') {
                    Some((whole, fraction)) => digits(whole) && digits(fraction),
                    None => digits(unsigned),
                };
                if !ok {
                    return Err(E::invalid_value(de::Unexpected::Str(v), &self));
                }
                Ok(Amount(v.to_owned()))
            }
        }

        deserializer.deserialize_any(AmountVisitor)
    }
}

/// (file name, content) of every scenario except the template, sorted by name.
pub fn scenario_files() -> Vec<(String, String)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/scenarios");
    let mut files: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "yaml"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(path).unwrap())
        })
        .filter(|(name, _)| name != "TEMPLATE.yaml")
        .collect();
    files.sort();
    files
}

pub fn load_all() -> Vec<Scenario> {
    scenario_files()
        .into_iter()
        .map(|(file, content)| {
            let scenario: Scenario =
                serde_saphyr::from_str(&content).unwrap_or_else(|e| panic!("{file}: {e}"));
            Scenario { file, ..scenario }
        })
        .collect()
}
