use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::check_range;
use crate::csv::csv_field;
use crate::error::ReportError;
use crate::tz::{local_date, local_date_range_utc, store_timezone};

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
