//! Ledger export formats (decision 0008): versioned JSON backup and read-only CSV.

use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

pub const EXPORT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportDocument {
    pub version: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub exported_at: OffsetDateTime,
    pub settings: ExportSettings,
    pub categories: Vec<ExportCategory>,
    pub counterparties: Vec<ExportCounterparty>,
    pub accounts: Vec<ExportAccount>,
    pub entries: Vec<ExportEntry>,
    pub fx_overrides: Vec<ExportFxOverride>,
    #[serde(default)]
    pub budgets: Vec<ExportBudget>,
    #[serde(default)]
    pub recurring_bills: Vec<ExportRecurringBill>,
    #[serde(default)]
    pub planned_cash_items: Vec<ExportPlannedCashItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSettings {
    pub display_name: String,
    pub locale: String,
    pub base_currency: String,
    pub timezone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportCategory {
    pub key: String,
    pub kind: String,
    pub parent_key: Option<String>,
    pub name: Option<String>,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportCounterparty {
    pub id: Uuid,
    pub name: String,
    pub note: Option<String>,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportAccount {
    pub id: Uuid,
    pub name: Option<String>,
    pub kind: String,
    pub category_key: Option<String>,
    pub parent_id: Option<Uuid>,
    pub currency: String,
    pub is_cash: bool,
    pub counterparty_id: Option<Uuid>,
    pub opened_on: Option<Date>,
    pub archived: bool,
    pub sort_order: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportEntry {
    pub id: Uuid,
    pub occurred_on: Date,
    pub event_type: String,
    pub description: String,
    pub status: String,
    pub postings: Vec<ExportPosting>,
    pub links: Vec<ExportEntryLink>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPosting {
    pub id: Uuid,
    pub account_id: Uuid,
    pub amount_minor: i64,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportEntryLink {
    pub to_entry_id: Uuid,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportFxOverride {
    pub id: Uuid,
    pub date: Date,
    pub from: String,
    pub to: String,
    pub rate: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportBudget {
    pub id: Uuid,
    pub category_key: String,
    pub currency: String,
    pub effective_month: Date,
    pub amount_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportBillOccurrence {
    pub id: Uuid,
    pub due_on: Date,
    pub status: String,
    pub entry_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub acted_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportRecurringBill {
    pub id: Uuid,
    pub name: String,
    pub category_key: String,
    pub account_id: Option<Uuid>,
    pub amount_minor: i64,
    pub currency: String,
    pub frequency: String,
    pub due_day: i16,
    pub next_due_on: Date,
    pub remind_days_before: i16,
    pub active: bool,
    pub note: Option<String>,
    #[serde(default)]
    pub occurrences: Vec<ExportBillOccurrence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPlannedCashItem {
    pub id: Uuid,
    pub name: String,
    pub direction: String,
    pub amount_minor: i64,
    pub currency: String,
    pub frequency: String,
    pub due_day: i16,
    pub next_on: Date,
    pub ends_on: Option<Date>,
    pub active: bool,
    pub note: Option<String>,
}

pub struct CsvRow {
    pub occurred_on: Date,
    pub entry_id: Uuid,
    pub event_type: String,
    pub status: String,
    pub description: String,
    pub account: String,
    pub account_kind: String,
    pub category_key: Option<String>,
    pub counterparty: Option<String>,
    pub currency: String,
    pub amount_minor: i64,
}

const CSV_HEADER: &str = "date,entry_id,event_type,status,description,account,account_kind,category_key,counterparty,currency,amount,amount_minor\r\n";

/// Integer minor units formatted as a plain decimal string without floating point.
pub fn format_amount_minor(amount_minor: i64, currency: &str) -> String {
    let units = super::fx::minor_unit(currency).unwrap_or(0);
    if units == 0 {
        return amount_minor.to_string();
    }
    let scale = 10_u64.pow(units);
    let abs = amount_minor.unsigned_abs();
    let sign = if amount_minor < 0 { "-" } else { "" };
    format!(
        "{sign}{}.{:0width$}",
        abs / scale,
        abs % scale,
        width = units as usize
    )
}

/// Neutralises spreadsheet formula injection and applies RFC 4180 quoting.
pub fn csv_escape_text(value: &str) -> String {
    let dangerous = ['=', '+', '-', '@', '\t', '\r'];
    let safe =
        if value.starts_with(dangerous) || value.trim_start_matches(' ').starts_with(dangerous) {
            format!("'{value}")
        } else {
            value.to_string()
        };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

/// Formats read-only spreadsheet rows as UTF-8 CSV with a BOM and CRLF line endings.
pub fn format_csv(rows: &[CsvRow]) -> String {
    let mut out = String::from('\u{FEFF}');
    out.push_str(CSV_HEADER);
    for row in rows {
        let amount = format_amount_minor(row.amount_minor, &row.currency);
        let amount_minor = row.amount_minor.to_string();
        let fields = [
            row.occurred_on.to_string(),
            row.entry_id.to_string(),
            csv_escape_text(&row.event_type),
            csv_escape_text(&row.status),
            csv_escape_text(&row.description),
            csv_escape_text(&row.account),
            csv_escape_text(&row.account_kind),
            csv_escape_text(row.category_key.as_deref().unwrap_or("")),
            csv_escape_text(row.counterparty.as_deref().unwrap_or("")),
            csv_escape_text(&row.currency),
            amount,
            amount_minor,
        ];
        out.push_str(&fields.join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn format_amount_minor_handles_zero_and_two_decimals() {
        assert_eq!(format_amount_minor(9_500, "KRW"), "9500");
        assert_eq!(format_amount_minor(-9_500, "VND"), "-9500");
        assert_eq!(format_amount_minor(1_250, "CNY"), "12.50");
        assert_eq!(format_amount_minor(-5, "USD"), "-0.05");
        assert_eq!(format_amount_minor(0, "USD"), "0.00");
        assert_eq!(format_amount_minor(i64::MIN, "KRW"), i64::MIN.to_string());
    }

    #[test]
    fn csv_escape_text_neutralizes_formulas_and_quotes_special_chars() {
        assert_eq!(csv_escape_text("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(csv_escape_text("+1+1"), "'+1+1");
        assert_eq!(csv_escape_text("-2+3"), "'-2+3");
        assert_eq!(csv_escape_text("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(csv_escape_text("\t=1"), "'\t=1");
        assert_eq!(csv_escape_text("\r=1"), "\"'\r=1\"");
        assert_eq!(csv_escape_text("  =1"), "'  =1");
        assert_eq!(csv_escape_text("a, \"b\"\nc"), "\"a, \"\"b\"\"\nc\"");
        assert_eq!(csv_escape_text("Lunch"), "Lunch");
    }

    #[test]
    fn format_csv_starts_with_bom_and_leaves_negative_numbers_unprefixed() {
        let entry_id = Uuid::nil();
        let csv = format_csv(&[CsvRow {
            occurred_on: date!(2026 - 03 - 05),
            entry_id,
            event_type: "expense".into(),
            status: "confirmed".into(),
            description: "=CMD|' /C calc'!A0".into(),
            account: "Main, Bank".into(),
            account_kind: "bank".into(),
            category_key: Some("food".into()),
            counterparty: Some("+Friend".into()),
            currency: "CNY".into(),
            amount_minor: -10_250,
        }]);
        assert!(csv.starts_with('\u{FEFF}'));
        let lines: Vec<&str> = csv.trim_start_matches('\u{FEFF}').split("\r\n").collect();
        assert_eq!(
            lines[0],
            "date,entry_id,event_type,status,description,account,account_kind,category_key,counterparty,currency,amount,amount_minor"
        );
        assert_eq!(
            lines[1],
            format!(
                "2026-03-05,{entry_id},expense,confirmed,'=CMD|' /C calc'!A0,\"Main, Bank\",bank,food,'+Friend,CNY,-102.50,-10250"
            )
        );
        assert_eq!(lines[2], "");
    }
}
