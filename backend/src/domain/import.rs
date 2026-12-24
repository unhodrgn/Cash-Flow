//! Validation of a versioned JSON backup before importing it into a user's ledger.

use std::collections::{HashMap, HashSet};

use rust_decimal::Decimal;
use serde::Serialize;
use utoipa::ToSchema;

use super::{
    Kind, MAX_AMOUNT_MINOR, RuleError,
    bills::{BillFrequency, validate_bill_date},
    export::{
        EXPORT_VERSION, ExportAccount, ExportBudget, ExportCategory, ExportCounterparty,
        ExportDocument, ExportEntry, ExportFxOverride, ExportPlannedCashItem, ExportRecurringBill,
    },
    forecast::{PlannedDirection, PlannedFrequency},
    fx::{minor_unit, parse_rate},
};

const EVENT_TYPES: [&str; 17] = [
    "income",
    "expense",
    "card_payment",
    "card_fee",
    "transfer",
    "lend",
    "collect",
    "borrow",
    "repay",
    "shared_expense",
    "pay_for",
    "refund",
    "deposit_paid",
    "deposit_returned",
    "exchange",
    "opening_balance",
    "adjustment",
];

const ENTRY_STATUSES: [&str; 3] = ["confirmed", "to_confirm", "void"];

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, ToSchema)]
pub struct ImportCount {
    pub imported: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, ToSchema)]
pub struct ImportSummary {
    pub categories: ImportCount,
    pub counterparties: ImportCount,
    pub accounts: ImportCount,
    pub entries: ImportCount,
    pub fx_overrides: ImportCount,
    pub budgets: ImportCount,
    pub recurring_bills: ImportCount,
    pub planned_cash_items: ImportCount,
}

pub struct ValidatedFxOverride {
    pub raw: ExportFxOverride,
    pub rate: Decimal,
}

/// Validated and dependency-ordered backup data; `settings` is intentionally ignored on import.
pub struct ValidatedImport {
    pub categories: Vec<ExportCategory>,
    pub counterparties: Vec<ExportCounterparty>,
    pub accounts: Vec<ExportAccount>,
    pub entries: Vec<ExportEntry>,
    pub fx_overrides: Vec<ValidatedFxOverride>,
    pub budgets: Vec<ExportBudget>,
    pub recurring_bills: Vec<ExportRecurringBill>,
    pub planned_cash_items: Vec<ExportPlannedCashItem>,
}

fn err(field: &'static str, reason: &'static str) -> RuleError {
    RuleError { field, reason }
}

fn valid_text(value: &str, max_chars: usize) -> bool {
    !value.is_empty() && !value.contains('\0') && value.chars().count() <= max_chars
}

pub fn validate(doc: ExportDocument) -> Result<ValidatedImport, RuleError> {
    if doc.version != EXPORT_VERSION {
        return Err(err("version", "invalid"));
    }

    // Categories: unique keys, valid kind/name/parent, parents before children.
    let mut category_keys = HashSet::new();
    let mut categories = doc.categories;
    for cat in &categories {
        if !valid_text(&cat.key, 100) || !category_keys.insert(cat.key.clone()) {
            return Err(err("categories", "invalid"));
        }
        if !matches!(cat.kind.as_str(), "income" | "expense") {
            return Err(err("categories", "invalid"));
        }
        if let Some(name) = &cat.name
            && !valid_text(name, 50)
        {
            return Err(err("categories", "invalid"));
        }
        if let Some(parent_key) = &cat.parent_key
            && (parent_key.contains('\0') || cat.kind != "expense" || parent_key == &cat.key)
        {
            return Err(err("categories", "invalid"));
        }
    }
    categories.sort_by_key(|c| c.parent_key.is_some());

    // Counterparties: unique ids, trimmed non-empty name <= 50 chars, no NUL bytes.
    let mut counterparty_ids = HashSet::new();
    let mut counterparties = doc.counterparties;
    for cp in &mut counterparties {
        cp.name = cp.name.trim().to_string();
        if !counterparty_ids.insert(cp.id) || !valid_text(&cp.name, 50) {
            return Err(err("counterparties", "invalid"));
        }
        if let Some(note) = &cp.note
            && note.contains('\0')
        {
            return Err(err("counterparties", "invalid"));
        }
    }

    // Accounts: mirror DB check constraints from 0003_ledger.sql, parents before children.
    let mut account_ids = HashSet::new();
    let mut accounts = doc.accounts;
    for acc in &accounts {
        if !account_ids.insert(acc.id) {
            return Err(err("accounts", "invalid"));
        }
        let Some(kind) = Kind::parse(&acc.kind) else {
            return Err(err("accounts", "invalid"));
        };
        if minor_unit(&acc.currency).is_none() {
            return Err(err("accounts", "invalid"));
        }
        if kind.is_own() {
            let valid_name = acc.name.as_deref().is_some_and(|n| valid_text(n, 50));
            if !valid_name
                || acc.opened_on.is_none()
                || acc.category_key.is_some()
                || acc.counterparty_id.is_some()
                || acc.parent_id.is_some()
            {
                return Err(err("accounts", "invalid"));
            }
        } else if acc.opened_on.is_some() {
            return Err(err("accounts", "invalid"));
        }
        if acc.is_cash && !matches!(kind, Kind::Bank | Kind::Cash | Kind::Wallet) {
            return Err(err("accounts", "invalid"));
        }
        if acc.counterparty_id.is_some() != matches!(kind, Kind::Receivable | Kind::Payable) {
            return Err(err("accounts", "invalid"));
        }
        let needs_category = matches!(kind, Kind::Income | Kind::Expense | Kind::Equity);
        if acc.category_key.is_some() != needs_category {
            return Err(err("accounts", "invalid"));
        }
        if let Some(key) = &acc.category_key
            && !valid_text(key, 100)
        {
            return Err(err("accounts", "invalid"));
        }
        if let Some(name) = &acc.name
            && name.contains('\0')
        {
            return Err(err("accounts", "invalid"));
        }
        if acc.parent_id == Some(acc.id) {
            return Err(err("accounts", "invalid"));
        }
    }
    accounts.sort_by_key(|a| a.parent_id.is_some());

    // Entries: unique entry/posting ids, valid types/statuses, balanced per currency.
    let mut entry_ids = HashSet::new();
    let mut posting_ids = HashSet::new();
    for entry in &doc.entries {
        if !entry_ids.insert(entry.id)
            || !EVENT_TYPES.contains(&entry.event_type.as_str())
            || !ENTRY_STATUSES.contains(&entry.status.as_str())
            || entry.description.contains('\0')
            || entry.postings.len() < 2
            || entry.links.len() > 1
        {
            return Err(err("entries", "invalid"));
        }
        let mut sums: HashMap<&str, i128> = HashMap::new();
        for p in &entry.postings {
            if !posting_ids.insert(p.id)
                || p.amount_minor == 0
                || p.amount_minor.unsigned_abs() > MAX_AMOUNT_MINOR.unsigned_abs()
                || minor_unit(&p.currency).is_none()
            {
                return Err(err("entries", "invalid"));
            }
            *sums.entry(p.currency.as_str()).or_default() += i128::from(p.amount_minor);
        }
        if !sums.values().all(|&s| s == 0) {
            return Err(err("entries", "invalid"));
        }
        for link in &entry.links {
            if link.kind != "refund_of" || link.to_entry_id == entry.id {
                return Err(err("entries", "invalid"));
            }
        }
    }

    // FX overrides: unique ids, distinct known currencies, valid positive rate.
    let mut fx_ids = HashSet::new();
    let mut fx_overrides = Vec::with_capacity(doc.fx_overrides.len());
    for ov in doc.fx_overrides {
        if !fx_ids.insert(ov.id)
            || minor_unit(&ov.from).is_none()
            || minor_unit(&ov.to).is_none()
            || ov.from == ov.to
        {
            return Err(err("fx_overrides", "invalid"));
        }
        let rate = parse_rate(&ov.rate).map_err(|_| err("fx_overrides", "invalid"))?;
        fx_overrides.push(ValidatedFxOverride { raw: ov, rate });
    }

    // Budgets: unique ids, valid category key/currency, first day of month, 0..=MAX_AMOUNT_MINOR.
    let mut budget_ids = HashSet::new();
    for b in &doc.budgets {
        if !budget_ids.insert(b.id)
            || !valid_text(&b.category_key, 100)
            || minor_unit(&b.currency).is_none()
            || b.effective_month.day() != 1
            || !(0..=MAX_AMOUNT_MINOR).contains(&b.amount_minor)
        {
            return Err(err("budgets", "invalid"));
        }
    }

    // Recurring bills & nested occurrences.
    let mut bill_ids = HashSet::new();
    let mut occurrence_ids = HashSet::new();
    let mut recurring_bills = doc.recurring_bills;
    for bill in &mut recurring_bills {
        bill.name = bill.name.trim().to_string();
        if !bill_ids.insert(bill.id)
            || !valid_text(&bill.name, 50)
            || !valid_text(&bill.category_key, 100)
            || minor_unit(&bill.currency).is_none()
            || !(1..=MAX_AMOUNT_MINOR).contains(&bill.amount_minor)
            || BillFrequency::parse(&bill.frequency).is_none()
            || !(1..=31).contains(&bill.due_day)
            || !validate_bill_date(bill.next_due_on)
            || !(0..=30).contains(&bill.remind_days_before)
        {
            return Err(err("recurring_bills", "invalid"));
        }
        if let Some(note) = &bill.note
            && (note.contains('\0') || note.chars().count() > 200)
        {
            return Err(err("recurring_bills", "invalid"));
        }
        let mut due_dates = HashSet::new();
        for occ in &bill.occurrences {
            let valid_status = (occ.status == "paid" && occ.entry_id.is_some())
                || (occ.status == "skipped" && occ.entry_id.is_none());
            if !occurrence_ids.insert(occ.id) || !due_dates.insert(occ.due_on) || !valid_status {
                return Err(err("recurring_bills", "invalid"));
            }
        }
    }

    // Planned cash items for the forecast calendar.
    let mut planned_ids = HashSet::new();
    let mut planned_cash_items = doc.planned_cash_items;
    for item in &mut planned_cash_items {
        item.name = item.name.trim().to_string();
        let Some(freq) = PlannedFrequency::parse(&item.frequency) else {
            return Err(err("planned_cash_items", "invalid"));
        };
        if !planned_ids.insert(item.id)
            || !valid_text(&item.name, 50)
            || PlannedDirection::parse(&item.direction).is_none()
            || minor_unit(&item.currency).is_none()
            || !(1..=MAX_AMOUNT_MINOR).contains(&item.amount_minor)
            || !(1..=31).contains(&item.due_day)
            || !validate_bill_date(item.next_on)
        {
            return Err(err("planned_cash_items", "invalid"));
        }
        if freq == PlannedFrequency::Once {
            if item.ends_on.is_some() {
                return Err(err("planned_cash_items", "invalid"));
            }
        } else if let Some(ends_on) = item.ends_on
            && (!validate_bill_date(ends_on) || ends_on < item.next_on)
        {
            return Err(err("planned_cash_items", "invalid"));
        }
        if let Some(note) = &item.note
            && (note.contains('\0') || note.chars().count() > 200)
        {
            return Err(err("planned_cash_items", "invalid"));
        }
    }

    Ok(ValidatedImport {
        categories,
        counterparties,
        accounts,
        entries: doc.entries,
        fx_overrides,
        budgets: doc.budgets,
        recurring_bills,
        planned_cash_items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::export::{ExportEntryLink, ExportPosting, ExportSettings};
    use time::{OffsetDateTime, macros::date};
    use uuid::Uuid;

    fn sample_doc() -> ExportDocument {
        let bank_id = Uuid::from_u128(1);
        let food_id = Uuid::from_u128(2);
        ExportDocument {
            version: EXPORT_VERSION,
            exported_at: OffsetDateTime::UNIX_EPOCH,
            settings: ExportSettings {
                display_name: "Ann".into(),
                locale: "en".into(),
                base_currency: "KRW".into(),
                timezone: "Asia/Seoul".into(),
            },
            categories: vec![ExportCategory {
                key: "c_pets".into(),
                kind: "expense".into(),
                parent_key: None,
                name: Some("Pets".into()),
                archived: false,
            }],
            counterparties: vec![ExportCounterparty {
                id: Uuid::from_u128(10),
                name: "Minh".into(),
                note: None,
                archived: false,
            }],
            accounts: vec![
                ExportAccount {
                    id: bank_id,
                    name: Some("Woori".into()),
                    kind: "bank".into(),
                    category_key: None,
                    parent_id: None,
                    currency: "KRW".into(),
                    is_cash: true,
                    counterparty_id: None,
                    opened_on: Some(date!(2026 - 01 - 01)),
                    archived: false,
                    sort_order: 0,
                },
                ExportAccount {
                    id: food_id,
                    name: None,
                    kind: "expense".into(),
                    category_key: Some("food".into()),
                    parent_id: None,
                    currency: "KRW".into(),
                    is_cash: false,
                    counterparty_id: None,
                    opened_on: None,
                    archived: false,
                    sort_order: 0,
                },
            ],
            entries: vec![ExportEntry {
                id: Uuid::from_u128(20),
                occurred_on: date!(2026 - 03 - 05),
                event_type: "expense".into(),
                description: "Lunch".into(),
                status: "confirmed".into(),
                postings: vec![
                    ExportPosting {
                        id: Uuid::from_u128(30),
                        account_id: bank_id,
                        amount_minor: -9_500,
                        currency: "KRW".into(),
                    },
                    ExportPosting {
                        id: Uuid::from_u128(31),
                        account_id: food_id,
                        amount_minor: 9_500,
                        currency: "KRW".into(),
                    },
                ],
                links: vec![],
            }],
            fx_overrides: vec![ExportFxOverride {
                id: Uuid::from_u128(40),
                date: date!(2026 - 03 - 01),
                from: "CNY".into(),
                to: "KRW".into(),
                rate: "190.5".into(),
            }],
            budgets: vec![],
            recurring_bills: vec![],
            planned_cash_items: vec![],
        }
    }

    #[test]
    fn valid_document_passes() {
        let out = validate(sample_doc()).unwrap();
        assert_eq!(out.entries.len(), 1);
        assert_eq!(
            out.fx_overrides[0].rate,
            "190.5".parse::<Decimal>().unwrap()
        );
    }

    #[test]
    fn rejects_unsupported_version() {
        let mut doc = sample_doc();
        doc.version = 2;
        assert_eq!(validate(doc).err(), Some(err("version", "invalid")));
    }

    #[test]
    fn rejects_unbalanced_entry() {
        let mut doc = sample_doc();
        doc.entries[0].postings[1].amount_minor = 9_501;
        assert_eq!(validate(doc).err(), Some(err("entries", "invalid")));
    }

    #[test]
    fn rejects_zero_posting_and_unknown_currency() {
        let mut doc = sample_doc();
        doc.entries[0].postings[0].amount_minor = 0;
        assert_eq!(validate(doc).err(), Some(err("entries", "invalid")));

        let mut doc = sample_doc();
        doc.entries[0].postings[0].currency = "EUR".into();
        assert_eq!(validate(doc).err(), Some(err("entries", "invalid")));

        let mut doc = sample_doc();
        doc.entries[0].links = vec![ExportEntryLink {
            to_entry_id: doc.entries[0].id,
            kind: "refund_of".into(),
        }];
        assert_eq!(validate(doc).err(), Some(err("entries", "invalid")));
    }

    #[test]
    fn rejects_invalid_account_constraints() {
        let mut doc = sample_doc();
        doc.accounts[0].opened_on = None;
        assert_eq!(validate(doc).err(), Some(err("accounts", "invalid")));

        let mut doc = sample_doc();
        doc.accounts[1].is_cash = true;
        assert_eq!(validate(doc).err(), Some(err("accounts", "invalid")));

        let mut doc = sample_doc();
        doc.accounts[1].parent_id = Some(doc.accounts[1].id);
        assert_eq!(validate(doc).err(), Some(err("accounts", "invalid")));
    }

    #[test]
    fn rejects_bad_fx_override_rate() {
        let mut doc = sample_doc();
        doc.fx_overrides[0].rate = "-5".into();
        assert_eq!(validate(doc).err(), Some(err("fx_overrides", "invalid")));

        let mut doc = sample_doc();
        doc.fx_overrides[0].to = "CNY".into();
        assert_eq!(validate(doc).err(), Some(err("fx_overrides", "invalid")));
    }

    #[test]
    fn orders_parent_accounts_before_children() {
        let mut doc = sample_doc();
        let parent_id = doc.accounts[1].id;
        doc.accounts.push(ExportAccount {
            id: Uuid::from_u128(3),
            name: None,
            kind: "expense".into(),
            category_key: Some("coffee".into()),
            parent_id: Some(parent_id),
            currency: "KRW".into(),
            is_cash: false,
            counterparty_id: None,
            opened_on: None,
            archived: false,
            sort_order: 0,
        });
        doc.accounts.reverse();
        let out = validate(doc).unwrap();
        let child_idx = out
            .accounts
            .iter()
            .position(|a| a.parent_id.is_some())
            .unwrap();
        let parent_idx = out.accounts.iter().position(|a| a.id == parent_id).unwrap();
        assert!(parent_idx < child_idx);
    }

    #[test]
    fn legacy_v1_json_without_budgets_or_bills_validates() {
        let raw = r#"{
            "version": 1,
            "exported_at": "2026-03-01T00:00:00Z",
            "settings": { "display_name": "Ann", "locale": "en", "base_currency": "KRW", "timezone": "UTC" },
            "categories": [],
            "counterparties": [],
            "accounts": [],
            "entries": [],
            "fx_overrides": []
        }"#;
        let doc: ExportDocument = serde_json::from_str(raw).unwrap();
        let validated = validate(doc).unwrap();
        assert!(validated.budgets.is_empty());
        assert!(validated.recurring_bills.is_empty());
        assert!(validated.planned_cash_items.is_empty());
    }

    #[test]
    fn rejects_invalid_planned_cash_items() {
        let base_item = |id: u128| ExportPlannedCashItem {
            id: Uuid::from_u128(id),
            name: "Bonus".into(),
            direction: "inflow".into(),
            amount_minor: 10_000,
            currency: "KRW".into(),
            frequency: "once".into(),
            due_day: 10,
            next_on: date!(2026 - 12 - 10),
            ends_on: None,
            active: true,
            note: None,
        };

        let mut once_with_end = sample_doc();
        let mut bad = base_item(100);
        bad.ends_on = Some(date!(2026 - 12 - 20));
        once_with_end.planned_cash_items = vec![bad];
        assert_eq!(
            validate(once_with_end).err(),
            Some(err("planned_cash_items", "invalid"))
        );

        let mut end_before_start = sample_doc();
        let mut bad = base_item(101);
        bad.frequency = "monthly".into();
        bad.ends_on = Some(date!(2026 - 12 - 01));
        end_before_start.planned_cash_items = vec![bad];
        assert_eq!(
            validate(end_before_start).err(),
            Some(err("planned_cash_items", "invalid"))
        );

        let mut duplicate_id = sample_doc();
        duplicate_id.planned_cash_items = vec![base_item(102), base_item(102)];
        assert_eq!(
            validate(duplicate_id).err(),
            Some(err("planned_cash_items", "invalid"))
        );
    }
}
