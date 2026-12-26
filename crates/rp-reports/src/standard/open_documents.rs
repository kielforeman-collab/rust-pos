use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::customer_display_name;
use crate::csv::csv_field;
use crate::error::ReportError;
use crate::tz::{local_date, store_timezone};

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
