//! Pure linked-split proposal mapping and change detection rules (decision 0012).
//! No I/O, clock, randomness, or database access.

use serde::{Deserialize, Serialize};
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use super::input::EventInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProposedKind {
    ExpensePaidByFriend,
    Borrow,
    Lend,
    Collect,
    Repay,
}

impl ProposedKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExpensePaidByFriend => "expense_paid_by_friend",
            Self::Borrow => "borrow",
            Self::Lend => "lend",
            Self::Collect => "collect",
            Self::Repay => "repay",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        use ProposedKind::*;
        [ExpensePaidByFriend, Borrow, Lend, Collect, Repay]
            .into_iter()
            .find(|k| k.as_str() == s)
    }

    /// True for debt/settlement events where the recipient must choose an own asset account.
    pub fn needs_account(self) -> bool {
        !matches!(self, Self::ExpensePaidByFriend)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Declined,
    Cancelled,
    SenderUpdated,
    SenderVoided,
}

impl ProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Declined => "declined",
            Self::Cancelled => "cancelled",
            Self::SenderUpdated => "sender_updated",
            Self::SenderVoided => "sender_voided",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        use ProposalStatus::*;
        [
            Pending,
            Accepted,
            Declined,
            Cancelled,
            SenderUpdated,
            SenderVoided,
        ]
        .into_iter()
        .find(|st| st.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalCandidate {
    pub counterparty_id: Uuid,
    pub kind: ProposedKind,
    pub amount_minor: i64,
    pub currency: String,
}

/// Extracts outgoing peer proposals from a sender's saved entry event.
/// Excludes `expense(paid_by)` and bank `loan` borrowings/repayments; `repay` sends `principal` only.
pub fn extract_proposals(event: &EventInput) -> Vec<ProposalCandidate> {
    match event {
        EventInput::SharedExpense { others, .. } => {
            let mut out: Vec<ProposalCandidate> = Vec::new();
            for share in others {
                if share.amount.amount_minor <= 0 {
                    continue;
                }
                if let Some(existing) = out.iter_mut().find(|c| {
                    c.counterparty_id == share.counterparty_id
                        && c.currency == share.amount.currency
                }) {
                    if let Some(sum) = existing.amount_minor.checked_add(share.amount.amount_minor)
                    {
                        existing.amount_minor = sum;
                    }
                } else {
                    out.push(ProposalCandidate {
                        counterparty_id: share.counterparty_id,
                        kind: ProposedKind::ExpensePaidByFriend,
                        amount_minor: share.amount.amount_minor,
                        currency: share.amount.currency.clone(),
                    });
                }
            }
            out
        }
        EventInput::PayFor {
            counterparty_id,
            amount,
            ..
        } if amount.amount_minor > 0 => vec![ProposalCandidate {
            counterparty_id: *counterparty_id,
            kind: ProposedKind::ExpensePaidByFriend,
            amount_minor: amount.amount_minor,
            currency: amount.currency.clone(),
        }],
        EventInput::Lend {
            counterparty_id,
            amount,
            ..
        } if amount.amount_minor > 0 => vec![ProposalCandidate {
            counterparty_id: *counterparty_id,
            kind: ProposedKind::Borrow,
            amount_minor: amount.amount_minor,
            currency: amount.currency.clone(),
        }],
        EventInput::Borrow {
            counterparty_id: Some(cp),
            loan: None,
            amount,
            ..
        } if amount.amount_minor > 0 => vec![ProposalCandidate {
            counterparty_id: *cp,
            kind: ProposedKind::Lend,
            amount_minor: amount.amount_minor,
            currency: amount.currency.clone(),
        }],
        EventInput::Repay {
            counterparty_id: Some(cp),
            loan: None,
            principal,
            ..
        } if principal.amount_minor > 0 => vec![ProposalCandidate {
            counterparty_id: *cp,
            kind: ProposedKind::Collect,
            amount_minor: principal.amount_minor,
            currency: principal.currency.clone(),
        }],
        EventInput::Collect {
            counterparty_id,
            amount,
            ..
        } if amount.amount_minor > 0 => vec![ProposalCandidate {
            counterparty_id: *counterparty_id,
            kind: ProposedKind::Repay,
            amount_minor: amount.amount_minor,
            currency: amount.currency.clone(),
        }],
        _ => Vec::new(),
    }
}

/// True when kind, amount, currency, or date changed (description-only edits are not material).
#[allow(clippy::too_many_arguments)]
pub fn is_material_change(
    old_kind: ProposedKind,
    old_amount: i64,
    old_currency: &str,
    old_date: Date,
    new_kind: ProposedKind,
    new_amount: i64,
    new_currency: &str,
    new_date: Date,
) -> bool {
    old_kind != new_kind
        || old_amount != new_amount
        || old_currency != new_currency
        || old_date != new_date
}

/// Clamps a sender's date so a recipient in an earlier time zone never hits `in_future`.
pub fn clamp_date(occurred_on: Date, recipient_today: Date) -> Date {
    occurred_on.min(recipient_today)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Money, input::OtherShare};
    use time::macros::date;

    fn money(amount_minor: i64, currency: &str) -> Money {
        Money {
            amount_minor,
            currency: currency.into(),
        }
    }

    #[test]
    fn round_trips_kind_and_status_strings() {
        for kind in [
            ProposedKind::ExpensePaidByFriend,
            ProposedKind::Borrow,
            ProposedKind::Lend,
            ProposedKind::Collect,
            ProposedKind::Repay,
        ] {
            assert_eq!(ProposedKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(ProposedKind::parse("invalid"), None);
        assert!(!ProposedKind::ExpensePaidByFriend.needs_account());
        assert!(ProposedKind::Collect.needs_account());

        for status in [
            ProposalStatus::Pending,
            ProposalStatus::Accepted,
            ProposalStatus::Declined,
            ProposalStatus::Cancelled,
            ProposalStatus::SenderUpdated,
            ProposalStatus::SenderVoided,
        ] {
            assert_eq!(ProposalStatus::parse(status.as_str()), Some(status));
        }
        assert_eq!(ProposalStatus::parse("unknown"), None);
    }

    #[test]
    fn extracts_all_six_event_mappings_and_excludes_non_peer_events() {
        let acct = Uuid::from_u128(1);
        let loan = Uuid::from_u128(2);
        let minh = Uuid::from_u128(10);
        let lan = Uuid::from_u128(11);

        let shared = EventInput::SharedExpense {
            from: acct,
            category: Some("food".into()),
            amount: money(90_000, "KRW"),
            others: vec![
                OtherShare {
                    counterparty_id: minh,
                    amount: money(30_000, "KRW"),
                },
                OtherShare {
                    counterparty_id: lan,
                    amount: money(20_000, "KRW"),
                },
            ],
        };
        assert_eq!(
            extract_proposals(&shared),
            vec![
                ProposalCandidate {
                    counterparty_id: minh,
                    kind: ProposedKind::ExpensePaidByFriend,
                    amount_minor: 30_000,
                    currency: "KRW".into(),
                },
                ProposalCandidate {
                    counterparty_id: lan,
                    kind: ProposedKind::ExpensePaidByFriend,
                    amount_minor: 20_000,
                    currency: "KRW".into(),
                },
            ]
        );

        assert_eq!(
            extract_proposals(&EventInput::PayFor {
                from: acct,
                counterparty_id: minh,
                amount: money(15_000, "KRW"),
            }),
            vec![ProposalCandidate {
                counterparty_id: minh,
                kind: ProposedKind::ExpensePaidByFriend,
                amount_minor: 15_000,
                currency: "KRW".into(),
            }]
        );

        assert_eq!(
            extract_proposals(&EventInput::Lend {
                from: acct,
                counterparty_id: minh,
                amount: money(50_000, "KRW"),
            })[0]
                .kind,
            ProposedKind::Borrow
        );

        assert_eq!(
            extract_proposals(&EventInput::Borrow {
                to: acct,
                counterparty_id: Some(minh),
                loan: None,
                amount: money(50_000, "KRW"),
            })[0]
                .kind,
            ProposedKind::Lend
        );

        // Bank loan excluded.
        assert!(
            extract_proposals(&EventInput::Borrow {
                to: acct,
                counterparty_id: None,
                loan: Some(loan),
                amount: money(500_000, "KRW"),
            })
            .is_empty()
        );

        // Repay with interest sends ONLY principal as collect.
        assert_eq!(
            extract_proposals(&EventInput::Repay {
                from: acct,
                counterparty_id: Some(minh),
                loan: None,
                principal: money(100_000, "KRW"),
                interest: Some(money(5_000, "KRW")),
            }),
            vec![ProposalCandidate {
                counterparty_id: minh,
                kind: ProposedKind::Collect,
                amount_minor: 100_000,
                currency: "KRW".into(),
            }]
        );

        // Bank loan repay excluded.
        assert!(
            extract_proposals(&EventInput::Repay {
                from: acct,
                counterparty_id: None,
                loan: Some(loan),
                principal: money(100_000, "KRW"),
                interest: Some(money(5_000, "KRW")),
            })
            .is_empty()
        );

        assert_eq!(
            extract_proposals(&EventInput::Collect {
                to: acct,
                counterparty_id: minh,
                amount: money(25_000, "KRW"),
            })[0]
                .kind,
            ProposedKind::Repay
        );

        // expense(paid_by) never emits a reverse proposal.
        assert!(
            extract_proposals(&EventInput::Expense {
                from: None,
                paid_by: Some(minh),
                forgiven: None,
                category: Some("food".into()),
                amount: money(30_000, "KRW"),
            })
            .is_empty()
        );
    }

    #[test]
    fn checks_material_change_and_clamps_future_date() {
        let d1 = date!(2026 - 12 - 24);
        let d2 = date!(2026 - 12 - 23);
        assert!(!is_material_change(
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "KRW",
            d1,
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "KRW",
            d1,
        ));
        assert!(is_material_change(
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "KRW",
            d1,
            ProposedKind::ExpensePaidByFriend,
            35_000,
            "KRW",
            d1,
        ));
        assert!(is_material_change(
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "KRW",
            d1,
            ProposedKind::Borrow,
            30_000,
            "KRW",
            d1,
        ));
        assert!(is_material_change(
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "KRW",
            d1,
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "USD",
            d1,
        ));
        assert!(is_material_change(
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "KRW",
            d1,
            ProposedKind::ExpensePaidByFriend,
            30_000,
            "KRW",
            d2,
        ));

        assert_eq!(clamp_date(d1, d2), d2);
        assert_eq!(clamp_date(d2, d1), d2);
    }
}
