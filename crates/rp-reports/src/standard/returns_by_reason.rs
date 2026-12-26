use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::check_range;
use crate::csv::csv_field;
use crate::error::ReportError;
use crate::tz::{local_date, local_date_range_utc, store_timezone};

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
