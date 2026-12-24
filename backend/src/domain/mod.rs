//! The ledger rules: one event in, one balanced entry out. No I/O, clock or randomness.

pub mod bills;
pub mod budgets;
pub mod categories;
pub mod email;
pub mod events;
pub mod export;
pub mod forecast;
pub mod fx;
pub mod import;
pub mod input;
pub mod nl_parser;
pub mod notifications;
pub mod receipt;
pub mod splits;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Largest absolute amount in minor units; below JavaScript's 2^53.
pub const MAX_AMOUNT_MINOR: i64 = 1_000_000_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Money {
    pub amount_minor: i64,
    pub currency: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bank,
    Cash,
    Wallet,
    Deposit,
    OtherAsset,
    CreditCard,
    Loan,
    Receivable,
    Payable,
    Income,
    Expense,
    Equity,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bank => "bank",
            Self::Cash => "cash",
            Self::Wallet => "wallet",
            Self::Deposit => "deposit",
            Self::OtherAsset => "other_asset",
            Self::CreditCard => "credit_card",
            Self::Loan => "loan",
            Self::Receivable => "receivable",
            Self::Payable => "payable",
            Self::Income => "income",
            Self::Expense => "expense",
            Self::Equity => "equity",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        use Kind::*;
        [
            Bank, Cash, Wallet, Deposit, OtherAsset, CreditCard, Loan, Receivable, Payable, Income,
            Expense, Equity,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == s)
    }

    pub fn is_asset(self) -> bool {
        matches!(
            self,
            Self::Bank | Self::Cash | Self::Wallet | Self::Deposit | Self::OtherAsset
        )
    }

    pub fn is_debt(self) -> bool {
        matches!(self, Self::CreditCard | Self::Loan | Self::Payable)
    }

    pub fn is_own(self) -> bool {
        self.is_asset() || matches!(self, Self::CreditCard | Self::Loan)
    }
}

#[derive(Debug, Clone)]
pub struct Account {
    pub id: Uuid,
    pub kind: Kind,
    pub currency: String,
}

/// One line of an entry: debit positive, credit negative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posting {
    pub account_id: Uuid,
    pub amount_minor: i64,
    pub currency: String,
}

/// Only the constructors in [`events`] build one, so it always balances per currency.
#[derive(Debug, Clone)]
pub struct Entry {
    event_type: &'static str,
    postings: Vec<Posting>,
}

impl Entry {
    // Private to `domain`: outside it, only the constructors in `events` can make an entry.
    fn new(event_type: &'static str, mut postings: Vec<Posting>) -> Self {
        postings.retain(|p| p.amount_minor != 0);
        let mut sums = HashMap::<&str, i128>::new();
        for p in &postings {
            *sums.entry(p.currency.as_str()).or_default() += i128::from(p.amount_minor);
        }
        // No amounts in the message: a panic is logged.
        assert!(
            sums.values().all(|&sum| sum == 0),
            "unbalanced {event_type} entry"
        );
        Self {
            event_type,
            postings,
        }
    }

    pub fn event_type(&self) -> &'static str {
        self.event_type
    }

    pub fn postings(&self) -> &[Posting] {
        &self.postings
    }
}

/// A rejected input: the constructor's parameter name and a snake_case reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleError {
    pub field: &'static str,
    pub reason: &'static str,
}

/// A friend's part of a shared amount, or a fee or interest with its category.
#[derive(Debug, Clone, Copy)]
pub struct Share<'a> {
    pub account: &'a Account,
    pub amount: &'a Money,
}
