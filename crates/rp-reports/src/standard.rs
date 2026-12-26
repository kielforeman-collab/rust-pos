//! Standard reports set: sales breakdown, gross margin,
//! returns by reason, open-document aging, and shrinkage /
//! adjustments summary.
//!
//! Basis, stated plainly:
//!
//! * **Sales breakdown / gross margin** — completed `sale` and
//!   `return` documents in the period, netted: return lines carry
//!   negative quantities and totals, so they reduce revenue and
//!   COGS with the correct sign (the KPI margin definition:
//!   revenue is `line_total - discount_amount`, COGS is
//!   `(base_unit_cost + tint_unit_cost) * qty`, tax/eco excluded).
//!   Dimensions: `department` (the product's `department_id` —
//!   the schema has no department name table, so the id is both
//!   key and label, never an invented name), `vendor`
//!   (`primary_vendor_id`, named from `vendors`), `category`
//!   (the price-list `products.category`, not `product_type`),
//!   and `clerk` (the transaction's `cashier_id`, named from
//!   `users`). Missing vendor/category/clerk land in an explicit
//!   unassigned/uncategorized bucket, never dropped; a line
//!   whose product row has not synced lands in `unknown_product`
//!   for product dimensions (clerk still attributes it).
//! * **Returns by reason** — completed `return` documents grouped
//!   by the stamped return reason code and the clerk; amounts are
//!   positive magnitudes. Returns recorded before reason codes
//!   existed group under `NO_REASON`.
//! * **Open-document aging** — open `layaway` / `quote`
//!   transactions plus parked counter holds (`pos_holds`), with
//!   age buckets, balance owing (layaway deposits/payments
//!   applied), customer, and expiry (`required_by`, else the
//!   scheduled date) when one is recorded. A hold's total is the
//!   parked lines at their parked unit prices (pre-tax — a hold
//!   is not priced until checkout, and the report says so via
//!   `total_is_estimate`).
//! * **Shrinkage / adjustments** — period `inventory_ledger`
//!   entries that are adjustments (`count_adj` plus any reason
//!   that is not a sale/return/receipt/transfer/order/migration),
//!   valued at cost (`delta_on_hand * unit_cost`, signed), grouped
//!   by store, ledger reason, and the count line's reason note
//!   when one was recorded.
//!
//! Period dates are **store-local calendar days** (the store
//! row's IANA `timezone`); every report carries the timezone it
//! bucketed by. A store row that is missing or carries an
//! unparseable timezone falls back to UTC and labels itself
//! `UTC` — the label always names the zone actually used.
//! All money is [`rp_domain::Money`] / exact [`Decimal`] —
//! percentages are `Decimal`, never binary approximations.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, LocalResult, NaiveDate, TimeZone, Timelike, Utc};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;

// --- store timezone ---------------------------------------------------------

/// The timezone a store's reports bucket by: the store row's
/// IANA name parsed, or UTC when the store row is absent or the
/// name does not parse. Returns `(label, zone)` where the label
/// always names the zone actually used.
pub async fn store_timezone(
    pool: &rp_db::AnyPool,
    store_id: Uuid,
) -> Result<(String, chrono_tz::Tz), ReportError> {
    match rp_db::get_store(pool, store_id).await {
        Ok(store) => Ok(parse_timezone(&store.timezone)),
        Err(rp_db::DbError::NotFound(_)) => Ok(("UTC".to_string(), chrono_tz::Tz::UTC)),
        Err(err) => Err(err.into()),
    }
}

/// Parse an IANA timezone name, falling back to UTC (labelled
/// `UTC`) for blank/unparseable values.
pub fn parse_timezone(name: &str) -> (String, chrono_tz::Tz) {
    let trimmed = name.trim();
    match trimmed.parse::<chrono_tz::Tz>() {
        Ok(tz) if !trimmed.is_empty() => (trimmed.to_string(), tz),
        _ => ("UTC".to_string(), chrono_tz::Tz::UTC),
    }
}

/// The store-local calendar date of a UTC instant.
pub fn local_date(at: DateTime<Utc>, tz: chrono_tz::Tz) -> NaiveDate {
    at.with_timezone(&tz).date_naive()
}

/// The store-local hour (0–23) of a UTC instant.
pub fn local_hour(at: DateTime<Utc>, tz: chrono_tz::Tz) -> u32 {
    at.with_timezone(&tz).hour()
}

/// Today's store-local calendar date.
pub fn local_today(tz: chrono_tz::Tz) -> NaiveDate {
    local_date(Utc::now(), tz)
}

/// UTC instant bounds `[from, to)` covering the store-local
/// calendar days `[from, to]` inclusive, for SQL date-window
/// filtering (audit P2): local midnight at `from` through
/// local midnight after `to`. A local midnight that falls in
/// a DST gap widens that bound by two days instead of
/// guessing, so the SQL window is always a superset and the
/// exact local-date check in Rust stays the truth.
pub fn local_date_range_utc(
    from: NaiveDate,
    to: NaiveDate,
    tz: chrono_tz::Tz,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = local_midnight_utc(from, tz).unwrap_or_else(|| {
        from.and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc()
            - chrono::Duration::days(2)
    });
    let end_date = to.succ_opt().unwrap_or(to);
    let end = local_midnight_utc(end_date, tz).unwrap_or_else(|| {
        end_date
            .and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc()
            + chrono::Duration::days(2)
    });
    (start, end)
}

fn local_midnight_utc(date: NaiveDate, tz: chrono_tz::Tz) -> Option<DateTime<Utc>> {
    match tz.from_local_datetime(&date.and_hms_opt(0, 0, 0)?) {
        LocalResult::Single(at) => Some(at.with_timezone(&Utc)),
        // Fall-back repeats midnight: the day starts at the
        // first occurrence, and the exclusive end of the
        // previous day is that same first occurrence.
        LocalResult::Ambiguous(earliest, _) => Some(earliest.with_timezone(&Utc)),
        LocalResult::None => None,
    }
}

/// UTC bounds `[from, to)` for an inclusive UTC calendar-day
/// range `[from, to]` — reports that bucket by UTC date.
pub fn utc_date_range(from: NaiveDate, to: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    (
        from.and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc(),
        to.succ_opt()
            .unwrap_or(to)
            .and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc(),
    )
}

fn check_range(from: NaiveDate, to: NaiveDate) -> Result<(), ReportError> {
    if from > to {
        return Err(ReportError::InvalidInput(format!(
            "from {from} is after to {to}"
        )));
    }
    Ok(())
}

/// True for a plain decimal number (`-12.3400`, `+3`, `-.5`,
/// `1e3`): spreadsheet-safe as-is even though it may start with
/// `+`/`-`, so [`csv_field`] must not mangle money/qty columns.
fn is_plain_number(field: &str) -> bool {
    let bytes = field.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return false;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == bytes.len()
}

/// One CSV field, safe to open in Excel / LibreOffice Calc
/// (audit S6): quote when it contains a comma, quote, or newline
/// (RFC 4180), and neutralize spreadsheet formula injection — a
/// field whose first non-blank character is `=`, `+`, `-`, `@`,
/// tab, or CR is prefixed with a single quote so the spreadsheet
/// treats it as text, never a formula. Plain numbers are exempt
/// (a `-12.3400` amount stays numeric). This is the one shared
/// helper for every report CSV; do not copy it per module.
pub fn csv_field(field: &str) -> String {
    let trimmed = field.trim_start_matches([' ', '\t', '\r', '\n']);
    let formula_risk = matches!(
        trimmed.chars().next(),
        Some('=' | '+' | '-' | '@' | '\t' | '\r' | '|' | '%')
    ) && !is_plain_number(trimmed);
    let safe = if formula_risk {
        format!("'{field}")
    } else {
        field.to_string()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

#[cfg(test)]
mod csv_field_tests {
    use super::csv_field;

    #[test]
    fn csv_field_neutralizes_formula_prefixes() {
        for raw in [
            "=2+5",
            "=cmd|' /C calc'!A0",
            "+2+5",
            "-2+5",
            "@SUM(A1:A10)",
            "\t=2+5",
            "\r=2+5",
            "  =2+5",
            "|calc",
            "%calc",
        ] {
            let out = csv_field(raw);
            let unquoted = out.trim_matches('"');
            assert!(
                unquoted.starts_with('\''),
                "{raw:?} must be quote-prefixed, got {out:?}"
            );
        }
        // Formula + comma: prefixed, then RFC-quoted.
        assert_eq!(csv_field("=a,b"), "\"'=a,b\"");
    }

    #[test]
    fn csv_field_leaves_numbers_and_plain_text_alone() {
        for raw in [
            "-12.3400",
            "+3",
            "-.5",
            "1e3",
            "2026-12-25",
            "Regal Select",
            "",
        ] {
            assert_eq!(csv_field(raw), raw, "{raw:?} unchanged");
        }
        // RFC 4180 quoting still applies.
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line1\nline2"), "\"line1\nline2\"");
        // A phone number is not a plain number: prefixed (shows a
        // leading quote in the spreadsheet — accepted trade-off).
        assert_eq!(csv_field("+1-604-555-0100"), "'+1-604-555-0100");
    }
}

fn customer_display_name(customer: &rp_db::models::Customer) -> String {
    if let Some(company) = customer
        .company_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        return company.to_string();
    }
    let person = [
        customer.first_name.as_deref(),
        customer.last_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|s| !s.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if person.is_empty() {
        customer.account_number.clone()
    } else {
        person
    }
}

// --- sales breakdown + gross margin -----------------------------------------

/// The grouping dimension for [`sales_breakdown_report`] /
/// [`gross_margin_report`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SalesDimension {
    Department,
    Vendor,
    Clerk,
    Category,
}

impl SalesDimension {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Department => "department",
            Self::Vendor => "vendor",
            Self::Clerk => "clerk",
            Self::Category => "category",
        }
    }

    pub fn parse(text: &str) -> Result<Self, ReportError> {
        Ok(match text {
            "department" => Self::Department,
            "vendor" => Self::Vendor,
            "clerk" => Self::Clerk,
            "category" => Self::Category,
            _ => {
                return Err(ReportError::InvalidInput(format!(
                    "dimension must be department, vendor, clerk or category, got {text:?}"
                )));
            }
        })
    }
}

/// One breakdown/margin row: net of returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SalesBreakdownRow {
    /// Stable grouping key (id or category string; empty for the
    /// unassigned bucket).
    pub key: String,
    pub label: String,
    /// Distinct completed sale/return documents touching the row.
    pub transaction_count: u32,
    pub line_count: u32,
    /// Net quantity (returns negative).
    pub qty: Decimal,
    pub revenue: Money,
    pub cogs: Money,
    pub margin: Money,
    /// `margin / revenue * 100`; `None` when revenue is zero.
    pub margin_pct: Option<Decimal>,
}

fn margin_pct(revenue: Decimal, margin: Decimal) -> Option<Decimal> {
    if revenue.is_zero() {
        None
    } else {
        margin
            .checked_div(revenue)
            .map(|ratio| (ratio * Decimal::from(100)).round_dp(4).normalize())
    }
}

#[derive(Default)]
struct BreakdownAcc {
    label: String,
    transactions: BTreeSet<Uuid>,
    line_count: u32,
    qty: Decimal,
    revenue: Decimal,
    cogs: Decimal,
}

/// Sales breakdown for one store over `[from, to]` (store-local
/// days) by `dimension`, net of returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SalesBreakdownReport {
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub timezone: String,
    pub dimension: SalesDimension,
    /// Largest revenue first.
    pub rows: Vec<SalesBreakdownRow>,
    pub total: SalesBreakdownRow,
}

impl SalesBreakdownReport {
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Sales by {} — store {} — {} to {} ({})\n",
            self.dimension.as_str(),
            self.store_id,
            self.from,
            self.to,
            self.timezone
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {}: {} doc(s), qty {}, revenue {}, margin {}\n",
                row.label,
                row.transaction_count,
                row.qty,
                row.revenue.amount(),
                row.margin.amount()
            ));
        }
        out.push_str(&format!(
            "  TOTAL: revenue {}, margin {}\n",
            self.total.revenue.amount(),
            self.total.margin.amount()
        ));
        out
    }
}

/// Gross margin by category or vendor (the margin view of the
/// same net-of-returns line aggregation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrossMarginReport {
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub timezone: String,
    pub dimension: SalesDimension,
    /// Largest margin first.
    pub rows: Vec<SalesBreakdownRow>,
    pub total: SalesBreakdownRow,
}

impl GrossMarginReport {
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Gross margin by {} — store {} — {} to {} ({})\n",
            self.dimension.as_str(),
            self.store_id,
            self.from,
            self.to,
            self.timezone
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {}: revenue {}, COGS {}, margin {} ({}%)\n",
                row.label,
                row.revenue.amount(),
                row.cogs.amount(),
                row.margin.amount(),
                row.margin_pct
                    .map(|pct| pct.to_string())
                    .unwrap_or_else(|| "n/a".to_string())
            ));
        }
        out
    }
}

async fn breakdown_rows(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    dimension: SalesDimension,
    currency: Currency,
) -> Result<(String, Vec<SalesBreakdownRow>, SalesBreakdownRow), ReportError> {
    check_range(from, to)?;
    let (timezone, tz) = store_timezone(pool, store_id).await?;
    let products = rp_db::list_products_for_org(pool, org_id).await?;
    let product_by_id: HashMap<Uuid, &rp_db::models::Product> =
        products.iter().map(|p| (p.id, p)).collect();
    let vendor_names: HashMap<Uuid, String> = rp_db::list_vendors_for_org(pool, org_id)
        .await?
        .into_iter()
        .map(|v| {
            let label = v
                .display_name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| v.name.clone());
            (v.id, label)
        })
        .collect();
    let user_names: HashMap<Uuid, String> = rp_db::list_users_for_org(pool, org_id)
        .await?
        .into_iter()
        .map(|u| (u.id, u.display_name))
        .collect();

    let mut accs: BTreeMap<String, BreakdownAcc> = BTreeMap::new();
    let (window_from, window_to) = local_date_range_utc(from, to, tz);
    let transactions =
        rp_db::list_transactions_for_store_range(pool, store_id, window_from, window_to).await?;
    for tx in &transactions {
        if tx.status != "completed" || !matches!(tx.doc_type.as_str(), "sale" | "return") {
            continue;
        }
        let day = local_date(tx.created_at, tz);
        if day < from || day > to {
            continue;
        }
        for line in rp_db::list_transaction_lines(pool, tx.id).await? {
            let product = product_by_id.get(&line.product_id).copied();
            let (key, label) = match dimension {
                SalesDimension::Department => match product {
                    Some(p) => (p.department_id.to_string(), p.department_id.to_string()),
                    None => ("unknown_product".to_string(), "Unknown product".to_string()),
                },
                SalesDimension::Vendor => match product {
                    Some(p) => match p.primary_vendor_id {
                        Some(vendor_id) => (
                            vendor_id.to_string(),
                            vendor_names
                                .get(&vendor_id)
                                .cloned()
                                .unwrap_or_else(|| "Unknown vendor".to_string()),
                        ),
                        None => (String::new(), "Unassigned vendor".to_string()),
                    },
                    None => ("unknown_product".to_string(), "Unknown product".to_string()),
                },
                SalesDimension::Category => match product {
                    Some(p) => match p
                        .category
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        Some(category) => (category.to_string(), category.to_string()),
                        None => (String::new(), "Uncategorized".to_string()),
                    },
                    None => ("unknown_product".to_string(), "Unknown product".to_string()),
                },
                SalesDimension::Clerk => match tx.cashier_id {
                    Some(clerk_id) => (
                        clerk_id.to_string(),
                        user_names
                            .get(&clerk_id)
                            .cloned()
                            .unwrap_or_else(|| "Unknown clerk".to_string()),
                    ),
                    None => (String::new(), "Unassigned clerk".to_string()),
                },
            };
            let acc = accs.entry(key).or_default();
            if acc.label.is_empty() {
                acc.label = label;
            }
            acc.transactions.insert(tx.id);
            acc.line_count += 1;
            acc.qty += line.qty;
            acc.revenue += line.line_total - line.discount_amount;
            acc.cogs += (line.base_unit_cost + line.tint_unit_cost) * line.qty;
        }
    }

    let mut total_acc = BreakdownAcc {
        label: "TOTAL".to_string(),
        ..Default::default()
    };
    let mut rows: Vec<SalesBreakdownRow> = Vec::with_capacity(accs.len());
    for (key, acc) in accs {
        total_acc
            .transactions
            .extend(acc.transactions.iter().copied());
        total_acc.line_count += acc.line_count;
        total_acc.qty += acc.qty;
        total_acc.revenue += acc.revenue;
        total_acc.cogs += acc.cogs;
        rows.push(row_from_acc(key, acc, currency));
    }
    let total = row_from_acc("TOTAL".to_string(), total_acc, currency);
    Ok((timezone, rows, total))
}

fn row_from_acc(key: String, acc: BreakdownAcc, currency: Currency) -> SalesBreakdownRow {
    let margin = acc.revenue - acc.cogs;
    SalesBreakdownRow {
        key,
        label: acc.label,
        transaction_count: acc.transactions.len() as u32,
        line_count: acc.line_count,
        qty: acc.qty,
        revenue: Money::new(acc.revenue, currency),
        cogs: Money::new(acc.cogs, currency),
        margin: Money::new(margin, currency),
        margin_pct: margin_pct(acc.revenue, margin),
    }
}

pub async fn sales_breakdown_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    dimension: SalesDimension,
    currency: Currency,
) -> Result<SalesBreakdownReport, ReportError> {
    let (timezone, mut rows, total) =
        breakdown_rows(pool, org_id, store_id, from, to, dimension, currency).await?;
    rows.sort_by(|a, b| {
        b.revenue
            .amount()
            .cmp(&a.revenue.amount())
            .then(a.label.cmp(&b.label))
    });
    Ok(SalesBreakdownReport {
        org_id,
        store_id,
        from,
        to,
        timezone,
        dimension,
        rows,
        total,
    })
}

pub async fn gross_margin_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    dimension: SalesDimension,
    currency: Currency,
) -> Result<GrossMarginReport, ReportError> {
    if !matches!(dimension, SalesDimension::Category | SalesDimension::Vendor) {
        return Err(ReportError::InvalidInput(format!(
            "gross margin dimension must be category or vendor, got {:?}",
            dimension.as_str()
        )));
    }
    let (timezone, mut rows, total) =
        breakdown_rows(pool, org_id, store_id, from, to, dimension, currency).await?;
    rows.sort_by(|a, b| {
        b.margin
            .amount()
            .cmp(&a.margin.amount())
            .then(a.label.cmp(&b.label))
    });
    Ok(GrossMarginReport {
        org_id,
        store_id,
        from,
        to,
        timezone,
        dimension,
        rows,
        total,
    })
}

fn breakdown_csv(rows: &[SalesBreakdownRow], total: &SalesBreakdownRow) -> String {
    let mut out =
        String::from("key,label,transaction_count,line_count,qty,revenue,cogs,margin,margin_pct\n");
    for row in rows.iter().chain(std::iter::once(total)) {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            csv_field(&row.key),
            csv_field(&row.label),
            row.transaction_count,
            row.line_count,
            row.qty,
            row.revenue.amount(),
            row.cogs.amount(),
            row.margin.amount(),
            row.margin_pct
                .map(|pct| pct.to_string())
                .unwrap_or_default(),
        ));
    }
    out
}

pub fn render_sales_breakdown_csv(report: &SalesBreakdownReport) -> String {
    breakdown_csv(&report.rows, &report.total)
}

pub fn render_gross_margin_csv(report: &GrossMarginReport) -> String {
    breakdown_csv(&report.rows, &report.total)
}

// --- returns by reason ------------------------------------------------------

/// One (reason code, clerk) group of completed returns.
/// Amounts are positive magnitudes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnsByReasonRow {
    pub reason_code_id: Option<Uuid>,
    /// Stable code (`DAMAGED`, …); `NO_REASON` when none was stamped.
    pub reason_code: String,
    pub reason_name: String,
    pub clerk_id: Option<Uuid>,
    pub clerk_name: String,
    pub return_count: u32,
    /// Units returned (positive).
    pub qty: Decimal,
    /// Merchandise amount returned (subtotal magnitude, pre-tax).
    pub amount: Money,
    /// Grand-total magnitude (with tax/fees as stored).
    pub grand_amount: Money,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnsByReasonReport {
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub timezone: String,
    /// Largest amount first.
    pub rows: Vec<ReturnsByReasonRow>,
    pub total: ReturnsByReasonRow,
}

impl ReturnsByReasonReport {
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Returns by reason — store {} — {} to {} ({})\n",
            self.store_id, self.from, self.to, self.timezone
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {} ({}) / {}: {} return(s), qty {}, {}\n",
                row.reason_code,
                row.reason_name,
                row.clerk_name,
                row.return_count,
                row.qty,
                row.amount.amount()
            ));
        }
        out.push_str(&format!(
            "  TOTAL: {} return(s), {}\n",
            self.total.return_count,
            self.total.amount.amount()
        ));
        out
    }
}

pub async fn returns_by_reason_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    currency: Currency,
) -> Result<ReturnsByReasonReport, ReportError> {
    check_range(from, to)?;
    let (timezone, tz) = store_timezone(pool, store_id).await?;
    let codes: HashMap<Uuid, (String, String)> =
        rp_db::list_return_reason_codes(pool, org_id, true)
            .await?
            .into_iter()
            .map(|c| (c.id, (c.code, c.name)))
            .collect();
    let user_names: HashMap<Uuid, String> = rp_db::list_users_for_org(pool, org_id)
        .await?
        .into_iter()
        .map(|u| (u.id, u.display_name))
        .collect();

    #[derive(Default)]
    struct Acc {
        count: u32,
        qty: Decimal,
        amount: Decimal,
        grand: Decimal,
    }
    let mut accs: BTreeMap<(Option<Uuid>, Option<Uuid>), Acc> = BTreeMap::new();
    let (window_from, window_to) = local_date_range_utc(from, to, tz);
    let transactions =
        rp_db::list_transactions_for_store_range(pool, store_id, window_from, window_to).await?;
    for tx in &transactions {
        if tx.status != "completed" || tx.doc_type != "return" {
            continue;
        }
        let day = local_date(tx.created_at, tz);
        if day < from || day > to {
            continue;
        }
        let reason_id = rp_db::get_transaction_return_reason_code_id(pool, tx.id).await?;
        let qty: Decimal = rp_db::list_transaction_lines(pool, tx.id)
            .await?
            .iter()
            .map(|line| -line.qty)
            .sum();
        let acc = accs.entry((reason_id, tx.cashier_id)).or_default();
        acc.count += 1;
        acc.qty += qty;
        acc.amount += -tx.subtotal;
        acc.grand += -tx.grand_total;
    }

    let mut total = ReturnsByReasonRow {
        reason_code_id: None,
        reason_code: "TOTAL".to_string(),
        reason_name: "TOTAL".to_string(),
        clerk_id: None,
        clerk_name: String::new(),
        return_count: 0,
        qty: Decimal::ZERO,
        amount: Money::zero(currency),
        grand_amount: Money::zero(currency),
    };
    let mut rows = Vec::with_capacity(accs.len());
    for ((reason_id, clerk_id), acc) in accs {
        let (reason_code, reason_name) = match reason_id {
            Some(id) => codes
                .get(&id)
                .cloned()
                .unwrap_or_else(|| ("UNKNOWN".to_string(), "Unknown reason".to_string())),
            None => ("NO_REASON".to_string(), "No reason recorded".to_string()),
        };
        total.return_count += acc.count;
        total.qty += acc.qty;
        total.amount = Money::new(total.amount.amount() + acc.amount, currency);
        total.grand_amount = Money::new(total.grand_amount.amount() + acc.grand, currency);
        rows.push(ReturnsByReasonRow {
            reason_code_id: reason_id,
            reason_code,
            reason_name,
            clerk_id,
            clerk_name: match clerk_id {
                Some(id) => user_names
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "Unknown clerk".to_string()),
                None => "Unassigned clerk".to_string(),
            },
            return_count: acc.count,
            qty: acc.qty,
            amount: Money::new(acc.amount, currency),
            grand_amount: Money::new(acc.grand, currency),
        });
    }
    rows.sort_by(|a, b| {
        b.amount
            .amount()
            .cmp(&a.amount.amount())
            .then(a.reason_code.cmp(&b.reason_code))
            .then(a.clerk_name.cmp(&b.clerk_name))
    });
    Ok(ReturnsByReasonReport {
        org_id,
        store_id,
        from,
        to,
        timezone,
        rows,
        total,
    })
}

pub fn render_returns_by_reason_csv(report: &ReturnsByReasonReport) -> String {
    let mut out = String::from(
        "reason_code_id,reason_code,reason_name,clerk_id,clerk_name,return_count,qty,amount,grand_amount\n",
    );
    for row in report.rows.iter().chain(std::iter::once(&report.total)) {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            row.reason_code_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            csv_field(&row.reason_code),
            csv_field(&row.reason_name),
            row.clerk_id.map(|id| id.to_string()).unwrap_or_default(),
            csv_field(&row.clerk_name),
            row.return_count,
            row.qty,
            row.amount.amount(),
            row.grand_amount.amount(),
        ));
    }
    out
}

// --- open-document aging ----------------------------------------------------

/// Age bucket labels, in order.
pub const AGE_BUCKETS: [&str; 5] = ["0-7", "8-30", "31-60", "61-90", "90+"];

fn age_bucket(age_days: i64) -> &'static str {
    match age_days {
        i64::MIN..=7 => AGE_BUCKETS[0],
        8..=30 => AGE_BUCKETS[1],
        31..=60 => AGE_BUCKETS[2],
        61..=90 => AGE_BUCKETS[3],
        _ => AGE_BUCKETS[4],
    }
}

/// One open layaway / quote / parked hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenDocumentRow {
    /// `layaway` | `quote` | `hold`.
    pub kind: String,
    pub id: Uuid,
    /// Document number; holds have none (empty).
    pub doc_number: String,
    pub customer_id: Option<Uuid>,
    pub customer_name: String,
    pub created_at: DateTime<Utc>,
    pub age_days: i64,
    pub bucket: String,
    pub total: Money,
    /// True for holds: the parked lines at parked prices,
    /// pre-tax, not yet priced by checkout.
    pub total_is_estimate: bool,
    /// Layaway deposits/payments applied so far.
    pub deposits_applied: Money,
    pub balance_owing: Money,
    /// `required_by` when recorded, else the scheduled date.
    pub expiry: Option<NaiveDate>,
}

/// One age bucket's totals (all five always present).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgeBucketRow {
    pub bucket: String,
    pub count: u32,
    pub balance_owing: Money,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenDocumentsAgingReport {
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub as_of: NaiveDate,
    pub timezone: String,
    /// Oldest first.
    pub rows: Vec<OpenDocumentRow>,
    pub buckets: Vec<AgeBucketRow>,
    pub total_count: u32,
    pub total_balance_owing: Money,
}

impl OpenDocumentsAgingReport {
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Open layaways/holds/quotes — store {} — as of {} ({})\n",
            self.store_id, self.as_of, self.timezone
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {} {} {}: {} day(s) [{}], balance {}\n",
                row.kind,
                row.doc_number,
                row.customer_name,
                row.age_days,
                row.bucket,
                row.balance_owing.amount()
            ));
        }
        out.push_str(&format!(
            "  TOTAL: {} document(s), balance {}\n",
            self.total_count,
            self.total_balance_owing.amount()
        ));
        out
    }
}

/// A parked hold's customer + pre-tax line total from its
/// payload JSON. Unparseable payloads report no customer and a
/// zero total rather than failing the whole report — the hold
/// still ages visibly.
fn hold_facts(payload_json: &str) -> (Option<Uuid>, Decimal) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload_json) else {
        return (None, Decimal::ZERO);
    };
    let customer_id = value
        .get("customer_id")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<Uuid>().ok());
    let mut total = Decimal::ZERO;
    if let Some(lines) = value.get("lines").and_then(|v| v.as_array()) {
        for line in lines {
            let qty = line
                .get("qty")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<Decimal>().ok())
                .unwrap_or(Decimal::ZERO);
            let unit_price = line
                .get("unit_price")
                .and_then(|v| v.get("amount"))
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<Decimal>().ok())
                .unwrap_or(Decimal::ZERO);
            total += qty * unit_price;
        }
    }
    (customer_id, total)
}

pub async fn open_documents_aging_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    as_of: NaiveDate,
    currency: Currency,
) -> Result<OpenDocumentsAgingReport, ReportError> {
    let (timezone, tz) = store_timezone(pool, store_id).await?;
    let customers: HashMap<Uuid, String> = rp_db::list_customers_for_org(pool, org_id)
        .await?
        .into_iter()
        .map(|c| (c.id, customer_display_name(&c)))
        .collect();
    let name_for = |customer_id: Option<Uuid>| match customer_id {
        Some(id) => customers
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "Unknown customer".to_string()),
        None => "Walk-in".to_string(),
    };

    let mut rows: Vec<OpenDocumentRow> = Vec::new();
    // Open documents age from whenever they were created, so
    // this is a status/doc-type filter in SQL, not a window.
    let transactions = rp_db::list_transactions_for_store_filtered(
        pool,
        store_id,
        &rp_db::TransactionFilter {
            status: Some("open"),
            doc_types: &["layaway", "quote"],
            ..Default::default()
        },
    )
    .await?;
    for tx in &transactions {
        if tx.status != "open" || !matches!(tx.doc_type.as_str(), "layaway" | "quote") {
            continue;
        }
        let age_days = (as_of - local_date(tx.created_at, tz)).num_days();
        let deposits = if tx.doc_type == "layaway" {
            let payments = rp_db::list_payments_for_transaction(pool, tx.id).await?;
            if payments.is_empty() {
                tx.deposit_paid
            } else {
                payments.iter().map(|p| p.amount).sum()
            }
        } else {
            Decimal::ZERO
        };
        let balance = (tx.grand_total - deposits).max(Decimal::ZERO);
        let expiry = match rp_db::get_transaction_fulfilment(pool, tx.id).await {
            Ok(fulfilment) => fulfilment
                .required_by
                .or_else(|| tx.scheduled_at.map(|at| local_date(at, tz))),
            Err(_) => tx.scheduled_at.map(|at| local_date(at, tz)),
        };
        rows.push(OpenDocumentRow {
            kind: tx.doc_type.clone(),
            id: tx.id,
            doc_number: tx.doc_number.clone(),
            customer_id: tx.customer_id,
            customer_name: name_for(tx.customer_id),
            created_at: tx.created_at,
            age_days,
            bucket: age_bucket(age_days).to_string(),
            total: Money::new(tx.grand_total, currency),
            total_is_estimate: false,
            deposits_applied: Money::new(deposits, currency),
            balance_owing: Money::new(balance, currency),
            expiry,
        });
    }
    for hold in rp_db::list_pos_holds(pool, store_id).await? {
        let (customer_id, total) = hold_facts(&hold.payload_json);
        let age_days = (as_of - local_date(hold.created_at, tz)).num_days();
        rows.push(OpenDocumentRow {
            kind: "hold".to_string(),
            id: hold.id,
            doc_number: String::new(),
            customer_id,
            customer_name: name_for(customer_id),
            created_at: hold.created_at,
            age_days,
            bucket: age_bucket(age_days).to_string(),
            total: Money::new(total, currency),
            total_is_estimate: true,
            deposits_applied: Money::zero(currency),
            balance_owing: Money::new(total, currency),
            expiry: None,
        });
    }
    rows.sort_by(|a, b| {
        b.age_days
            .cmp(&a.age_days)
            .then(a.kind.cmp(&b.kind))
            .then(a.doc_number.cmp(&b.doc_number))
    });

    let mut buckets: Vec<AgeBucketRow> = AGE_BUCKETS
        .iter()
        .map(|bucket| AgeBucketRow {
            bucket: bucket.to_string(),
            count: 0,
            balance_owing: Money::zero(currency),
        })
        .collect();
    let mut total_balance = Decimal::ZERO;
    for row in &rows {
        total_balance += row.balance_owing.amount();
        if let Some(bucket) = buckets.iter_mut().find(|b| b.bucket == row.bucket) {
            bucket.count += 1;
            bucket.balance_owing = Money::new(
                bucket.balance_owing.amount() + row.balance_owing.amount(),
                currency,
            );
        }
    }
    Ok(OpenDocumentsAgingReport {
        org_id,
        store_id,
        as_of,
        timezone,
        total_count: rows.len() as u32,
        rows,
        buckets,
        total_balance_owing: Money::new(total_balance, currency),
    })
}

pub fn render_open_documents_csv(report: &OpenDocumentsAgingReport) -> String {
    let mut out = String::from(
        "kind,id,doc_number,customer_id,customer_name,created_at,age_days,bucket,total,total_is_estimate,deposits_applied,balance_owing,expiry\n",
    );
    for row in &report.rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            row.kind,
            row.id,
            csv_field(&row.doc_number),
            row.customer_id.map(|id| id.to_string()).unwrap_or_default(),
            csv_field(&row.customer_name),
            row.created_at.to_rfc3339(),
            row.age_days,
            row.bucket,
            row.total.amount(),
            row.total_is_estimate,
            row.deposits_applied.amount(),
            row.balance_owing.amount(),
            row.expiry.map(|d| d.to_string()).unwrap_or_default(),
        ));
    }
    out.push_str(&format!(
        "TOTAL,,,,,,{count},,,,{balance},\n",
        count = report.total_count,
        balance = report.total_balance_owing.amount(),
    ));
    out
}

// --- shrinkage / adjustments ------------------------------------------------

/// Ledger reasons that are not adjustments.
const NON_ADJUSTMENT_REASONS: [&str; 9] = [
    "sale",
    "return",
    "po_receive",
    "receipt",
    "receive",
    "transfer",
    "order",
    "migration",
    "merge",
];

/// One (store, ledger reason, count-line reason) group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShrinkageRow {
    pub store_id: Uuid,
    pub store_code: String,
    /// Raw ledger `reason_type` (`count_adj`, …).
    pub reason_type: String,
    /// Count line's reason note when recorded, else empty.
    pub reason: String,
    pub entry_count: u32,
    /// Signed net quantity delta.
    pub qty_delta: Decimal,
    /// Signed value at cost (`delta * unit_cost` summed).
    pub value_at_cost: Money,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShrinkageReport {
    pub org_id: Uuid,
    /// `None` is every store in the org.
    pub store_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub timezone: String,
    /// Largest loss (most negative value) first.
    pub rows: Vec<ShrinkageRow>,
    pub total: ShrinkageRow,
}

impl ShrinkageReport {
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Shrinkage / adjustments — {} to {} ({})\n",
            self.from, self.to, self.timezone
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {} {} {}: {} entr(ies), qty {}, value {}\n",
                row.store_code,
                row.reason_type,
                row.reason,
                row.entry_count,
                row.qty_delta,
                row.value_at_cost.amount()
            ));
        }
        out.push_str(&format!(
            "  TOTAL: qty {}, value {}\n",
            self.total.qty_delta,
            self.total.value_at_cost.amount()
        ));
        out
    }
}

pub async fn shrinkage_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
    currency: Currency,
) -> Result<ShrinkageReport, ReportError> {
    check_range(from, to)?;
    let (timezone, tz) = match store_id {
        Some(id) => store_timezone(pool, id).await?,
        None => ("UTC".to_string(), chrono_tz::Tz::UTC),
    };
    let movements = rp_db::list_inventory_movements(
        pool,
        &rp_db::InventoryMovementFilter {
            org_id,
            store_id,
            product_id: None,
            from: None,
            to: None,
        },
    )
    .await?;

    #[derive(Default)]
    struct Acc {
        store_code: String,
        count: u32,
        qty: Decimal,
        value: Decimal,
    }
    let mut accs: BTreeMap<(Uuid, String, String), Acc> = BTreeMap::new();
    for movement in &movements {
        if NON_ADJUSTMENT_REASONS.contains(&movement.reason_type.as_str()) {
            continue;
        }
        let day = local_date(movement.created_at, tz);
        if day < from || day > to {
            continue;
        }
        let reason = movement
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_default()
            .to_string();
        let acc = accs
            .entry((movement.store_id, movement.reason_type.clone(), reason))
            .or_default();
        if acc.store_code.is_empty() {
            acc.store_code = movement.store_code.clone().unwrap_or_default();
        }
        acc.count += 1;
        acc.qty += movement.delta_on_hand;
        acc.value += movement.delta_on_hand * movement.unit_cost;
    }

    let mut total = ShrinkageRow {
        store_id: store_id.unwrap_or(Uuid::nil()),
        store_code: "TOTAL".to_string(),
        reason_type: String::new(),
        reason: String::new(),
        entry_count: 0,
        qty_delta: Decimal::ZERO,
        value_at_cost: Money::zero(currency),
    };
    let mut rows = Vec::with_capacity(accs.len());
    for ((row_store_id, reason_type, reason), acc) in accs {
        total.entry_count += acc.count;
        total.qty_delta += acc.qty;
        total.value_at_cost = Money::new(total.value_at_cost.amount() + acc.value, currency);
        rows.push(ShrinkageRow {
            store_id: row_store_id,
            store_code: acc.store_code,
            reason_type,
            reason,
            entry_count: acc.count,
            qty_delta: acc.qty,
            value_at_cost: Money::new(acc.value, currency),
        });
    }
    rows.sort_by(|a, b| {
        a.value_at_cost
            .amount()
            .cmp(&b.value_at_cost.amount())
            .then(a.store_code.cmp(&b.store_code))
            .then(a.reason_type.cmp(&b.reason_type))
            .then(a.reason.cmp(&b.reason))
    });
    Ok(ShrinkageReport {
        org_id,
        store_id,
        from,
        to,
        timezone,
        rows,
        total,
    })
}

pub fn render_shrinkage_csv(report: &ShrinkageReport) -> String {
    let mut out = String::from(
        "store_id,store_code,reason_type,reason,entry_count,qty_delta,value_at_cost\n",
    );
    for row in report.rows.iter().chain(std::iter::once(&report.total)) {
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            if row.store_code == "TOTAL" {
                String::new()
            } else {
                row.store_id.to_string()
            },
            csv_field(&row.store_code),
            csv_field(&row.reason_type),
            csv_field(&row.reason),
            row.entry_count,
            row.qty_delta,
            row.value_at_cost.amount(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::TimeZone;
    use rp_db::models::{
        Customer, InventoryLedgerEntry, Organization, PaymentRow, Product, Store, Transaction,
        TransactionLine, UserRow, Vendor,
    };
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    #[test]
    fn local_date_range_utc_bounds_cover_local_days_across_dst() {
        let tz: chrono_tz::Tz = "America/Vancouver".parse().unwrap();
        // Winter (PST, UTC-8): local Dec 24 starts 08:00Z.
        let (from, to) = local_date_range_utc(date(2026, 12, 24), date(2026, 12, 24), tz);
        assert_eq!(from, at(2026, 12, 24, 8));
        assert_eq!(to, at(2026, 12, 25, 8));
        // Spring forward 2026-03-08 (PST -> PDT): the local
        // day is 23 hours, 08:00Z to next-day 07:00Z.
        let (from, to) = local_date_range_utc(date(2026, 3, 8), date(2026, 3, 8), tz);
        assert_eq!(from, at(2026, 3, 8, 8));
        assert_eq!(to, at(2026, 3, 9, 7));
        // UTC range is plain midnights, end exclusive.
        let (from, to) = utc_date_range(date(2026, 12, 24), date(2026, 12, 25));
        assert_eq!(from, at(2026, 12, 24, 0));
        assert_eq!(to, at(2026, 12, 26, 0));
    }

    const ORG: u128 = 0x2000;
    const STORE: u128 = 0x1000;
    const DEPT_A: u128 = 0xa1;
    const DEPT_B: u128 = 0xa2;
    const VENDOR: u128 = 0xb1;
    const CLERK: u128 = 0xc1;
    const CUSTOMER: u128 = 0xd1;
    const P1: u128 = 0xe1;
    const P2: u128 = 0xe2;
    const P3: u128 = 0xe3;

    fn product(
        id: u128,
        dept: u128,
        vendor: Option<u128>,
        category: Option<&str>,
        cost: &str,
    ) -> Product {
        Product {
            id: Uuid::from_u128(id),
            org_id: Uuid::from_u128(ORG),
            sku: format!("SKU-{id:x}"),
            manufacturer_code: None,
            name: format!("Product {id:x}"),
            department_id: Uuid::from_u128(dept),
            class_id: None,
            product_line_id: None,
            primary_vendor_id: vendor.map(Uuid::from_u128),
            product_type: "stock".to_string(),
            base_uom: "ea".to_string(),
            list_price: dec("100.0000"),
            standard_cost: dec(cost),
            avg_cost: dec(cost),
            msrp: None,
            map: None,
            min_margin_pct: None,
            sheen: None,
            paint_base_code: None,
            container_volume_ml: None,
            eco_fee_category: None,
            tax_class_id: Uuid::now_v7(),
            prompt_template_id: None,
            upc: None,
            category: category.map(str::to_string),
            line_code: None,
            color_name: None,
            size_code: None,
            source_metadata: None,
            is_active: true,
            merged_into: None,
            merged_at: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn seed_tx(
        pool: &rp_db::AnyPool,
        doc: &str,
        doc_type: &str,
        status: &str,
        created_at: DateTime<Utc>,
        subtotal: &str,
        grand_total: &str,
        clerk: Option<u128>,
        customer: Option<u128>,
        deposit_paid: &str,
        lines: &[(u128, &str, &str, &str)], // product, qty, unit price, unit cost
    ) -> Uuid {
        let tx_id = Uuid::now_v7();
        rp_db::insert_transaction(
            pool,
            &Transaction {
                id: tx_id,
                org_id: Uuid::from_u128(ORG),
                store_id: Uuid::from_u128(STORE),
                till_session_id: None,
                doc_number: doc.to_string(),
                doc_type: doc_type.to_string(),
                status: status.to_string(),
                customer_id: customer.map(Uuid::from_u128),
                job_id: None,
                po_number: None,
                job_name: None,
                salesperson_id: None,
                cashier_id: clerk.map(Uuid::from_u128),
                currency: "CAD".to_string(),
                subtotal: dec(subtotal),
                tax_total: dec(grand_total) - dec(subtotal),
                eco_fee_total: Decimal::ZERO,
                pos_fee_total: Decimal::ZERO,
                grand_total: dec(grand_total),
                deposit_paid: dec(deposit_paid),
                fulfillment_mode: "counter".to_string(),
                scheduled_at: None,
                completed_at: (status == "completed").then_some(created_at),
                created_at,
            },
        )
        .await
        .unwrap();
        for (index, (product_id, qty, unit_price, unit_cost)) in lines.iter().enumerate() {
            rp_db::insert_transaction_line(
                pool,
                &TransactionLine {
                    id: Uuid::now_v7(),
                    transaction_id: tx_id,
                    line_no: (index + 1) as i32,
                    product_id: Uuid::from_u128(*product_id),
                    description: "line".to_string(),
                    qty: dec(qty),
                    uom_code: "ea".to_string(),
                    unit_price: dec(unit_price),
                    base_unit_cost: dec(unit_cost),
                    tint_unit_cost: Decimal::ZERO,
                    discount_amount: Decimal::ZERO,
                    tax_amount: Decimal::ZERO,
                    eco_fee_amount: Decimal::ZERO,
                    line_total: dec(qty) * dec(unit_price),
                    tint_formula_id: None,
                    prompts_json: serde_json::json!({}),
                    vertical_spec_json: serde_json::json!({}),
                    linked_po_line_id: None,
                    fulfilled_qty: Decimal::ZERO,
                },
            )
            .await
            .unwrap();
        }
        tx_id
    }

    async fn seed() -> rp_db::AnyPool {
        let pool = test_pool().await;
        rp_db::insert_organization(
            &pool,
            &Organization {
                id: Uuid::from_u128(ORG),
                name: "Test Paint Co".to_string(),
                default_currency: "CAD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        rp_db::insert_store(
            &pool,
            &Store {
                id: Uuid::from_u128(STORE),
                org_id: Uuid::from_u128(ORG),
                code: "MAIN".to_string(),
                name: "Main".to_string(),
                country_code: "CA".to_string(),
                region_code: "BC".to_string(),
                postal_code: "V6B 1A1".to_string(),
                currency: "CAD".to_string(),
                tax_zone_id: Uuid::now_v7(),
                timezone: "America/Vancouver".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
        rp_db::insert_vendor(
            &pool,
            &Vendor {
                id: Uuid::from_u128(VENDOR),
                org_id: Uuid::from_u128(ORG),
                name: "BENNETT".to_string(),
                display_name: Some("Bennett".to_string()),
                contact_name: None,
                email: None,
                phone: None,
                edi_enabled: false,
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        rp_db::insert_user(
            &pool,
            &UserRow {
                id: Uuid::from_u128(CLERK),
                org_id: Uuid::from_u128(ORG),
                email: "clerk@example.invalid".to_string(),
                display_name: "Casey Clerk".to_string(),
                password_hash: None,
                oidc_subject: None,
                counter_pin_hash: None,
                badge_token_hash: None,
                role_id: Uuid::now_v7(),
                portal_customer_id: None,
                active: true,
            },
        )
        .await
        .unwrap();
        rp_db::insert_customer(
            &pool,
            &Customer {
                id: Uuid::from_u128(CUSTOMER),
                org_id: Uuid::from_u128(ORG),
                account_number: "CUST-1".to_string(),
                customer_type: "contractor".to_string(),
                company_name: Some("Cust One Painting".to_string()),
                first_name: None,
                last_name: None,
                email: None,
                phone: None,
                price_level_id: None,
                salesperson_id: None,
                tax_exempt_cert: None,
                tax_exempt_expires: None,
                charge_enabled: true,
                credit_limit: dec("5000"),
                payment_terms: "NET30".to_string(),
                terms_days: Some(30),
                finance_rate_pct_monthly: None,
                credit_hold: false,
                require_po_number: false,
                require_job_name: false,
                portal_enabled: false,
                address_line1: None,
                address_line2: None,
                city: None,
                province: None,
                postal_code: None,
                notes: None,
                ship_to_name: None,
                ship_to_address_line1: None,
                ship_to_address_line2: None,
                ship_to_city: None,
                ship_to_province: None,
                ship_to_postal_code: None,
                ship_to_phone: None,
                ship_to_instructions: None,
                tax_exempt_group_id: None,
                merged_into: None,
                merged_at: None,
            },
        )
        .await
        .unwrap();
        for p in [
            product(P1, DEPT_A, Some(VENDOR), Some("INTERIOR"), "40.0000"),
            product(P2, DEPT_B, None, None, "10.0000"),
            product(P3, DEPT_A, Some(VENDOR), Some("EXTERIOR"), "25.0000"),
        ] {
            rp_db::insert_product(&pool, &p).await.unwrap();
        }
        // Sale 1: Dec 10 noon Vancouver (20:00 UTC).
        seed_tx(
            &pool,
            "TX-1",
            "sale",
            "completed",
            at(2026, 12, 10, 20),
            "230.0000",
            "230.0000",
            Some(CLERK),
            Some(CUSTOMER),
            "0",
            &[
                (P1, "2", "100.0000", "40.0000"),
                (P2, "1", "30.0000", "10.0000"),
            ],
        )
        .await;
        // Sale 2: Dec 11 04:00 UTC is still Dec 10 in Vancouver.
        seed_tx(
            &pool,
            "TX-2",
            "sale",
            "completed",
            at(2026, 12, 11, 4),
            "50.0000",
            "50.0000",
            None,
            None,
            "0",
            &[(P3, "1", "50.0000", "25.0000")],
        )
        .await;
        // Return of one P1, reason DAMAGED.
        let return_id = seed_tx(
            &pool,
            "TX-3",
            "return",
            "completed",
            at(2026, 12, 12, 20),
            "-100.0000",
            "-112.0000",
            Some(CLERK),
            Some(CUSTOMER),
            "0",
            &[(P1, "-1", "100.0000", "40.0000")],
        )
        .await;
        rp_db::ensure_default_return_reason_codes(&pool, Uuid::from_u128(ORG))
            .await
            .unwrap();
        let damaged = rp_db::list_return_reason_codes(&pool, Uuid::from_u128(ORG), true)
            .await
            .unwrap()
            .into_iter()
            .find(|c| c.code == "DAMAGED")
            .unwrap();
        rp_db::set_transaction_return_reason_code(&pool, return_id, damaged.id)
            .await
            .unwrap();
        pool
    }

    #[tokio::test]
    async fn breakdown_dimensions_net_returns_and_bucket_store_local_days() {
        let pool = seed().await;
        let (org, store) = (Uuid::from_u128(ORG), Uuid::from_u128(STORE));
        let from = date(2026, 12, 1);
        let to = date(2026, 12, 31);

        let by_category = sales_breakdown_report(
            &pool,
            org,
            store,
            from,
            to,
            SalesDimension::Category,
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(by_category.timezone, "America/Vancouver");
        let rows: Vec<(&str, Decimal, Decimal)> = by_category
            .rows
            .iter()
            .map(|r| (r.label.as_str(), r.revenue.amount(), r.margin.amount()))
            .collect();
        assert_eq!(
            rows,
            [
                ("INTERIOR", dec("100.0000"), dec("60.0000")),
                ("EXTERIOR", dec("50.0000"), dec("25.0000")),
                ("Uncategorized", dec("30.0000"), dec("20.0000")),
            ]
        );
        assert_eq!(by_category.total.revenue.amount(), dec("180.0000"));
        assert_eq!(by_category.total.cogs.amount(), dec("75.0000"));
        assert_eq!(by_category.total.margin.amount(), dec("105.0000"));
        assert_eq!(by_category.rows[0].margin_pct, Some(dec("60")));
        assert!(render_sales_breakdown_csv(&by_category).contains("TOTAL,TOTAL,"));

        for (dimension, expected) in [
            (
                SalesDimension::Vendor,
                vec![
                    ("Bennett", dec("150.0000")),
                    ("Unassigned vendor", dec("30.0000")),
                ],
            ),
            (
                SalesDimension::Clerk,
                vec![
                    ("Casey Clerk", dec("130.0000")),
                    ("Unassigned clerk", dec("50.0000")),
                ],
            ),
        ] {
            let report =
                sales_breakdown_report(&pool, org, store, from, to, dimension, Currency::Cad)
                    .await
                    .unwrap();
            let got: Vec<(&str, Decimal)> = report
                .rows
                .iter()
                .map(|r| (r.label.as_str(), r.revenue.amount()))
                .collect();
            assert_eq!(got, expected, "{dimension:?}");
            assert_eq!(report.total.revenue.amount(), dec("180.0000"));
        }
        let by_dept = sales_breakdown_report(
            &pool,
            org,
            store,
            from,
            to,
            SalesDimension::Department,
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(by_dept.rows.len(), 2);
        assert_eq!(by_dept.rows[0].key, Uuid::from_u128(DEPT_A).to_string());
        assert_eq!(by_dept.rows[0].revenue.amount(), dec("150.0000"));

        // Store-local day: both sales are Dec 10 in Vancouver.
        let one_day = sales_breakdown_report(
            &pool,
            org,
            store,
            date(2026, 12, 10),
            date(2026, 12, 10),
            SalesDimension::Category,
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(one_day.total.revenue.amount(), dec("280.0000"));

        // Margin view sorts by margin and refuses clerk/department.
        let margin = gross_margin_report(
            &pool,
            org,
            store,
            from,
            to,
            SalesDimension::Category,
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(margin.rows[0].label, "INTERIOR");
        assert_eq!(margin.total.margin.amount(), dec("105.0000"));
        assert!(
            gross_margin_report(
                &pool,
                org,
                store,
                from,
                to,
                SalesDimension::Clerk,
                Currency::Cad,
            )
            .await
            .is_err()
        );
        assert!(render_gross_margin_csv(&margin).contains("INTERIOR"));
    }

    #[tokio::test]
    async fn returns_by_reason_reconciles() {
        let pool = seed().await;
        let report = returns_by_reason_report(
            &pool,
            Uuid::from_u128(ORG),
            Uuid::from_u128(STORE),
            date(2026, 12, 1),
            date(2026, 12, 31),
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(report.rows.len(), 1);
        let row = &report.rows[0];
        assert_eq!(row.reason_code, "DAMAGED");
        assert_eq!(row.clerk_name, "Casey Clerk");
        assert_eq!(row.return_count, 1);
        assert_eq!(row.qty, dec("1"));
        assert_eq!(row.amount.amount(), dec("100.0000"));
        assert_eq!(row.grand_amount.amount(), dec("112.0000"));
        assert_eq!(report.total.amount.amount(), dec("100.0000"));
        assert!(render_returns_by_reason_csv(&report).contains("TOTAL"));
    }

    #[tokio::test]
    async fn open_documents_aging_buckets_and_balances() {
        let pool = seed().await;
        let layaway = seed_tx(
            &pool,
            "TX-L",
            "layaway",
            "open",
            at(2026, 12, 1, 20),
            "200.0000",
            "224.0000",
            Some(CLERK),
            Some(CUSTOMER),
            "50.0000",
            &[(P1, "2", "100.0000", "40.0000")],
        )
        .await;
        rp_db::insert_payment(
            &pool,
            &PaymentRow {
                id: Uuid::now_v7(),
                transaction_id: layaway,
                tender: "cash".to_string(),
                amount: dec("50.0000"),
                reference: "CASH".to_string(),
                authorization: None,
                created_at: at(2026, 12, 1, 20),
            },
        )
        .await
        .unwrap();
        rp_db::set_transaction_fulfilment_exec(
            &pool,
            layaway,
            Some(date(2027, 1, 15)),
            "open",
            None,
            None,
        )
        .await
        .unwrap();
        seed_tx(
            &pool,
            "TX-Q",
            "quote",
            "open",
            at(2026, 10, 1, 20),
            "100.0000",
            "100.0000",
            None,
            Some(CUSTOMER),
            "0",
            &[(P1, "1", "100.0000", "40.0000")],
        )
        .await;
        rp_db::insert_pos_hold(
            &pool,
            &rp_db::PosHoldRow {
                id: Uuid::now_v7(),
                store_id: Uuid::from_u128(STORE),
                cashier_id: Some(Uuid::from_u128(CLERK)),
                payload_json: serde_json::json!({
                    "customer_id": Uuid::from_u128(CUSTOMER).to_string(),
                    "lines": [{"qty": "2", "unit_price": {"amount": "10.0000", "currency": "Cad"}}]
                })
                .to_string(),
                created_at: at(2026, 12, 29, 20),
            },
        )
        .await
        .unwrap();

        let report = open_documents_aging_report(
            &pool,
            Uuid::from_u128(ORG),
            Uuid::from_u128(STORE),
            date(2026, 12, 31),
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(report.total_count, 3);
        // Oldest first: quote (91d, 90+), layaway (30d, 8-30), hold (2d, 0-7).
        let kinds: Vec<(&str, i64, &str, Decimal)> = report
            .rows
            .iter()
            .map(|r| {
                (
                    r.kind.as_str(),
                    r.age_days,
                    r.bucket.as_str(),
                    r.balance_owing.amount(),
                )
            })
            .collect();
        assert_eq!(
            kinds,
            [
                ("quote", 91, "90+", dec("100.0000")),
                ("layaway", 30, "8-30", dec("174.0000")),
                ("hold", 2, "0-7", dec("20.0000")),
            ]
        );
        assert_eq!(report.rows[1].deposits_applied.amount(), dec("50.0000"));
        assert_eq!(report.rows[1].expiry, Some(date(2027, 1, 15)));
        assert_eq!(report.rows[1].customer_name, "Cust One Painting");
        assert!(report.rows[2].total_is_estimate);
        assert_eq!(report.total_balance_owing.amount(), dec("294.0000"));
        assert_eq!(report.buckets.len(), 5);
        assert_eq!(report.buckets[4].balance_owing.amount(), dec("100.0000"));
        assert!(render_open_documents_csv(&report).contains("TOTAL"));
    }

    #[tokio::test]
    async fn shrinkage_values_adjustments_at_cost_by_reason() {
        let pool = seed().await;
        let count_id = Uuid::now_v7();
        rp_db::insert_physical_count(
            &pool,
            &rp_db::models::PhysicalCount {
                id: count_id,
                store_id: Uuid::from_u128(STORE),
                status: "reconciled".to_string(),
                counted_at: Some(at(2026, 12, 15, 20)),
                created_at: at(2026, 12, 15, 18),
                name: None,
                filter_category: None,
                filter_line: None,
                filter_vendor_id: None,
            },
        )
        .await
        .unwrap();
        rp_db::insert_count_line(
            &pool,
            &rp_db::models::CountLine {
                id: Uuid::now_v7(),
                count_id,
                product_id: Uuid::from_u128(P1),
                counted_qty: dec("8"),
                system_qty: dec("10"),
                variance_qty: dec("-2"),
                unit_cost: dec("40.0000"),
                reason: Some("damaged".to_string()),
            },
        )
        .await
        .unwrap();
        for (reason_type, delta, cost, reference, day) in [
            ("count_adj", "-2", "40.0000", count_id, 15),
            ("damage_writeoff", "-1", "10.0000", Uuid::now_v7(), 16),
            ("sale", "-5", "40.0000", Uuid::now_v7(), 16),
        ] {
            rp_db::insert_inventory_delta(
                &pool,
                &InventoryLedgerEntry {
                    id: Uuid::now_v7(),
                    org_id: Uuid::from_u128(ORG),
                    store_id: Uuid::from_u128(STORE),
                    product_id: Uuid::from_u128(P1),
                    lot_number: None,
                    delta_on_hand: dec(delta),
                    delta_committed: Decimal::ZERO,
                    delta_on_order: Decimal::ZERO,
                    delta_in_transit: Decimal::ZERO,
                    unit_cost: dec(cost),
                    reason_type: reason_type.to_string(),
                    reference_id: reference,
                    created_at: at(2026, 12, day, 20),
                },
            )
            .await
            .unwrap();
        }
        let report = shrinkage_report(
            &pool,
            Uuid::from_u128(ORG),
            Some(Uuid::from_u128(STORE)),
            date(2026, 12, 1),
            date(2026, 12, 31),
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(report.rows.len(), 2);
        assert_eq!(report.rows[0].reason_type, "count_adj");
        assert_eq!(report.rows[0].reason, "damaged");
        assert_eq!(report.rows[0].value_at_cost.amount(), dec("-80.0000"));
        assert_eq!(report.rows[1].value_at_cost.amount(), dec("-10.0000"));
        assert_eq!(report.total.qty_delta, dec("-3"));
        assert_eq!(report.total.value_at_cost.amount(), dec("-90.0000"));
        assert!(render_shrinkage_csv(&report).contains("TOTAL"));
    }
}
