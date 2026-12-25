//! Daily price exception report (Wave 5 #18): every manually
//! discounted sale line in a date range, from the
//! `price_exceptions` rows checkout records in the same
//! transaction as the sale (migration `0032`).
//!
//! A row exists only when the clerk applied a manual discount at
//! the till (`manual_discount_pct > 0` on the sale line) — matrix
//! / level / promotion pricing on its own is not an exception.
//! Each row carries the clerk (cashier id + display-name snapshot,
//! either may be `None` when the cashier could not be resolved),
//! the product, and the three unit prices that tell the story:
//! `original` (pre-discount list), `edited` (after the clerk's
//! discount), `final` (what pricing actually charged — a promo or
//! level price may have moved it further). `margin_amount` is per
//! unit (`final - cost`); `margin_pct` is `margin / final * 100`,
//! `None` when the final price is zero.
//!
//! The summary's `total_discount_amount` is
//! `sum((original - edited) * qty)` — what the clerks' manual
//! edits gave away, before any matrix / promo movement. Rows are
//! oldest first. Empty comes back as `[]` / zeros, never `null`.
//! All money is [`rp_domain::Money`] — never floats. Dates are
//! UTC calendar days, matching the other BI reports.

use chrono::{DateTime, NaiveDate, Utc};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;

/// One manually discounted sale line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceExceptionRow {
    pub id: Uuid,
    pub store_id: Uuid,
    pub transaction_id: Uuid,
    pub doc_number: String,
    /// The sale's stamped cashier; `None` when neither a session
    /// user nor an open till named one.
    pub cashier_id: Option<Uuid>,
    /// Display-name snapshot from sale time; `None` when the
    /// cashier could not be resolved then.
    pub cashier_name: Option<String>,
    pub product_id: Uuid,
    pub sku: String,
    pub description: String,
    pub qty: Decimal,
    /// Pre-discount list unit price the till reported.
    pub original_unit_price: Money,
    /// Unit price after the clerk's manual discount.
    pub edited_unit_price: Money,
    /// Unit price actually charged (matrix / promo may differ).
    pub final_unit_price: Money,
    pub unit_cost: Money,
    /// Per unit: `final_unit_price - unit_cost`.
    pub margin_amount: Money,
    /// `margin_amount / final_unit_price * 100`; `None` when the
    /// final price is zero.
    pub margin_pct: Option<Decimal>,
    /// The manual discount percent the clerk applied (10 = 10%).
    pub discount_pct: Decimal,
    /// What this line's manual edit gave away:
    /// `(original - edited) * qty`.
    pub discount_amount: Money,
    /// Clerk-entered reason (slice 21); `None` from older tills.
    #[serde(default)]
    pub reason: Option<String>,
    /// Manager/Admin whose override PIN approved the price
    /// (slice 21), validated at checkout; `None` when no
    /// approval was needed/given.
    #[serde(default)]
    pub approved_by_user_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

/// Headline numbers for the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceExceptionSummary {
    /// Manually discounted lines in the range.
    pub count: u32,
    /// `sum((original - edited) * qty)` over the rows.
    pub total_discount_amount: Money,
}

/// Every price exception for one org (optionally one store) over
/// `[from, to]` (UTC calendar days, inclusive).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceExceptionReport {
    pub org_id: Uuid,
    /// The store the report was narrowed to; `None` is every
    /// store in the org.
    pub store_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Exception lines, oldest first.
    pub exceptions: Vec<PriceExceptionRow>,
    pub summary: PriceExceptionSummary,
}

impl PriceExceptionReport {
    /// Plain-text rendering.
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Price exceptions — org {} — {} to {}\n",
            self.org_id, self.from, self.to
        );
        out.push_str(&format!(
            "Summary: {} manually discounted line(s), total discount {}\n",
            self.summary.count,
            self.summary.total_discount_amount.amount(),
        ));
        if self.exceptions.is_empty() {
            out.push_str("  (none)\n");
        }
        for row in &self.exceptions {
            out.push_str(&format!(
                "  {} {} {} x{}: {} -> edited {} -> final {} ({}% off, margin {} / {}), clerk {}\n",
                row.created_at.date_naive(),
                row.doc_number,
                row.sku,
                row.qty,
                row.original_unit_price.amount(),
                row.edited_unit_price.amount(),
                row.final_unit_price.amount(),
                row.discount_pct,
                row.margin_amount.amount(),
                match row.margin_pct {
                    Some(pct) => format!("{pct}%"),
                    None => "—".to_string(),
                },
                row.cashier_name.as_deref().unwrap_or("—"),
            ));
            if let Some(reason) = &row.reason {
                out.push_str(&format!("    reason: {reason}\n"));
            }
        }
        out
    }
}

/// One CSV field: quote when it contains a comma, quote, or newline.
fn csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// The exception list as CSV: when, doc, clerk, product, qty, the
/// three unit prices, cost, margin, discount percent and amount.
pub fn render_price_exceptions_csv(report: &PriceExceptionReport) -> String {
    let mut out = String::from(
        "created_at,doc_number,cashier_id,cashier_name,sku,description,qty,original_unit_price,edited_unit_price,final_unit_price,unit_cost,margin_amount,margin_pct,discount_pct,discount_amount,reason,approved_by_user_id\n",
    );
    for row in &report.exceptions {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            row.created_at.to_rfc3339(),
            csv_field(&row.doc_number),
            row.cashier_id.map(|id| id.to_string()).unwrap_or_default(),
            csv_field(row.cashier_name.as_deref().unwrap_or_default()),
            csv_field(&row.sku),
            csv_field(&row.description),
            row.qty,
            row.original_unit_price.amount(),
            row.edited_unit_price.amount(),
            row.final_unit_price.amount(),
            row.unit_cost.amount(),
            row.margin_amount.amount(),
            match row.margin_pct {
                Some(pct) => pct.to_string(),
                None => String::new(),
            },
            row.discount_pct,
            row.discount_amount.amount(),
            csv_field(row.reason.as_deref().unwrap_or_default()),
            row.approved_by_user_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
        ));
    }
    out
}

/// Compute the price exception report for one org over
/// `[from, to]` (UTC calendar days, inclusive). `store_id`
/// narrows to one store; `None` is every store in the org. A
/// reversed range is refused, not reported empty.
pub async fn price_exception_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
    currency: Currency,
) -> Result<PriceExceptionReport, ReportError> {
    if from > to {
        return Err(ReportError::InvalidInput(format!(
            "from {from} is after to {to}"
        )));
    }
    // RFC 3339 text bounds on `created_at` (stored as RFC 3339
    // text in both dialects): from = that day 00:00 UTC inclusive,
    // to = the day after 00:00 UTC exclusive.
    let from_bound = format!("{from}T00:00:00+00:00");
    let to_bound = format!(
        "{}T00:00:00+00:00",
        to.succ_opt().ok_or_else(|| {
            ReportError::InvalidInput(format!("to {to} has no following day"))
        })?
    );
    let stored =
        rp_db::list_price_exceptions(pool, org_id, store_id, &from_bound, &to_bound).await?;

    let mut total_discount = Decimal::ZERO;
    let exceptions: Vec<PriceExceptionRow> = stored
        .into_iter()
        .map(|row| {
            let discount_amount = (row.original_unit_price - row.edited_unit_price) * row.qty;
            total_discount += discount_amount;
            PriceExceptionRow {
                id: row.id,
                store_id: row.store_id,
                transaction_id: row.transaction_id,
                doc_number: row.doc_number,
                cashier_id: row.cashier_id,
                cashier_name: row.cashier_name,
                product_id: row.product_id,
                sku: row.sku,
                description: row.description,
                qty: row.qty,
                original_unit_price: Money::new(row.original_unit_price, currency),
                edited_unit_price: Money::new(row.edited_unit_price, currency),
                final_unit_price: Money::new(row.final_unit_price, currency),
                unit_cost: Money::new(row.unit_cost, currency),
                margin_amount: Money::new(row.margin_amount, currency),
                margin_pct: row.margin_pct,
                discount_pct: row.discount_pct,
                discount_amount: Money::new(discount_amount, currency),
                reason: row.reason,
                approved_by_user_id: row.approved_by_user_id,
                created_at: row.created_at,
            }
        })
        .collect();

    Ok(PriceExceptionReport {
        org_id,
        store_id,
        from,
        to,
        summary: PriceExceptionSummary {
            count: exceptions.len() as u32,
            total_discount_amount: Money::new(total_discount, currency),
        },
        exceptions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::{Datelike, TimeZone};
    use rp_db::models::{Organization, PriceException, Store, Transaction};
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    async fn seed_org_store(pool: &rp_db::AnyPool, org_id: Uuid, store_id: Uuid) {
        rp_db::insert_organization(
            pool,
            &Organization {
                id: org_id,
                name: "Test Paint Co".to_string(),
                default_currency: "USD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        rp_db::insert_store(
            pool,
            &Store {
                id: store_id,
                org_id,
                code: format!("MAIN-{}", org_id.as_u128() & 0xffff),
                name: "Main Store".to_string(),
                country_code: "US".to_string(),
                region_code: "CA".to_string(),
                postal_code: "90210".to_string(),
                currency: "USD".to_string(),
                tax_zone_id: Uuid::now_v7(),
                timezone: "America/Los_Angeles".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
    }

    /// Insert the parent transaction (the FK target) and one
    /// exception row on it, created at noon UTC on `day`.
    #[allow(clippy::too_many_arguments)]
    async fn seed_exception(
        pool: &rp_db::AnyPool,
        org_id: Uuid,
        store_id: Uuid,
        doc: &str,
        day: NaiveDate,
        qty: &str,
        original: &str,
        edited: &str,
        final_price: &str,
        cost: &str,
        discount_pct: &str,
    ) {
        let created = Utc
            .with_ymd_and_hms(day.year(), day.month(), day.day(), 12, 0, 0)
            .unwrap();
        let tx_id = Uuid::now_v7();
        rp_db::insert_transaction(
            pool,
            &Transaction {
                id: tx_id,
                org_id,
                store_id,
                till_session_id: None,
                doc_number: doc.to_string(),
                doc_type: "sale".to_string(),
                status: "completed".to_string(),
                customer_id: None,
                job_id: None,
                po_number: None,
                job_name: None,
                salesperson_id: None,
                cashier_id: Some(Uuid::from_u128(0x5000)),
                currency: "USD".to_string(),
                subtotal: dec("90.0000"),
                tax_total: Decimal::ZERO,
                eco_fee_total: Decimal::ZERO,
                pos_fee_total: Decimal::ZERO,
                grand_total: dec("90.0000"),
                deposit_paid: Decimal::ZERO,
                fulfillment_mode: "counter".to_string(),
                scheduled_at: None,
                completed_at: Some(created),
                created_at: created,
            },
        )
        .await
        .unwrap();
        let final_dec = dec(final_price);
        let margin = final_dec - dec(cost);
        rp_db::insert_price_exception_exec(
            pool,
            &PriceException {
                id: Uuid::now_v7(),
                org_id,
                store_id,
                transaction_id: tx_id,
                doc_number: doc.to_string(),
                cashier_id: Some(Uuid::from_u128(0x5000)),
                cashier_name: Some("Casey Clerk".to_string()),
                product_id: Uuid::from_u128(0x3000),
                sku: "BM-REGAL-1G".to_string(),
                description: "Regal Select Interior Gallon".to_string(),
                qty: dec(qty),
                original_unit_price: dec(original),
                edited_unit_price: dec(edited),
                final_unit_price: final_dec,
                unit_cost: dec(cost),
                margin_amount: margin,
                margin_pct: if final_dec.is_zero() {
                    None
                } else {
                    Some((margin / final_dec * Decimal::from(100)).round_dp(4))
                },
                discount_pct: dec(discount_pct),
                reason: None,
                approved_by_user_id: None,
                created_at: created,
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn price_exceptions_filter_by_date_and_total_the_discount() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        let store_id = Uuid::from_u128(0x1000);
        let other_store_id = Uuid::from_u128(0x1001);
        seed_org_store(&pool, org_id, store_id).await;
        seed_org_store(&pool, Uuid::from_u128(0x2001), other_store_id).await;

        // In range: 2 x (100 -> 90), final 90, cost 50.
        seed_exception(
            &pool,
            org_id,
            store_id,
            "TX-000001",
            date(2026, 12, 10),
            "2",
            "100.0000",
            "90.0000",
            "90.0000",
            "50.0000",
            "10",
        )
        .await;
        // In range, promo moved the final price below the edit:
        // 1 x (40 -> 36 edited, 30 final), cost 30, zero margin.
        seed_exception(
            &pool,
            org_id,
            store_id,
            "TX-000002",
            date(2026, 12, 11),
            "1",
            "40.0000",
            "36.0000",
            "30.0000",
            "30.0000",
            "10",
        )
        .await;
        // Other days: excluded by the date filter.
        seed_exception(
            &pool,
            org_id,
            store_id,
            "TX-000003",
            date(2026, 12, 9),
            "1",
            "100.0000",
            "50.0000",
            "50.0000",
            "50.0000",
            "50",
        )
        .await;
        seed_exception(
            &pool,
            org_id,
            store_id,
            "TX-000004",
            date(2026, 12, 12),
            "1",
            "100.0000",
            "50.0000",
            "50.0000",
            "50.0000",
            "50",
        )
        .await;

        let report = price_exception_report(
            &pool,
            org_id,
            Some(store_id),
            date(2026, 12, 10),
            date(2026, 12, 11),
            Currency::Usd,
        )
        .await
        .unwrap();
        assert_eq!(report.summary.count, 2);
        // (100-90)*2 + (40-36)*1 = 24.
        assert_eq!(report.summary.total_discount_amount.amount(), dec("24"));
        let docs: Vec<&str> = report
            .exceptions
            .iter()
            .map(|r| r.doc_number.as_str())
            .collect();
        assert_eq!(docs, ["TX-000001", "TX-000002"]);
        let first = &report.exceptions[0];
        assert_eq!(first.cashier_name.as_deref(), Some("Casey Clerk"));
        assert_eq!(first.original_unit_price.amount(), dec("100.0000"));
        assert_eq!(first.edited_unit_price.amount(), dec("90.0000"));
        assert_eq!(first.final_unit_price.amount(), dec("90.0000"));
        assert_eq!(first.margin_amount.amount(), dec("40.0000"));
        assert_eq!(first.margin_pct, Some(dec("44.4444")));
        assert_eq!(first.discount_amount.amount(), dec("20"));
        let second = &report.exceptions[1];
        assert_eq!(second.final_unit_price.amount(), dec("30.0000"));
        assert_eq!(second.margin_amount.amount(), Decimal::ZERO);
        assert_eq!(second.margin_pct, Some(Decimal::ZERO));

        // A single day (the daily report) sees only that day.
        let daily = price_exception_report(
            &pool,
            org_id,
            Some(store_id),
            date(2026, 12, 10),
            date(2026, 12, 10),
            Currency::Usd,
        )
        .await
        .unwrap();
        assert_eq!(daily.summary.count, 1);
        assert_eq!(daily.exceptions[0].doc_number, "TX-000001");

        let csv = render_price_exceptions_csv(&report);
        assert!(csv.starts_with("created_at,doc_number,"));
        assert!(csv.contains("TX-000001"));
        assert!(csv.contains("Casey Clerk"));
        assert!(!csv.contains("TX-000003"));
        assert!(report.render_text().contains("TX-000002"));
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["summary"]["count"], 2);
        assert_eq!(json["exceptions"][0]["discount_pct"], "10");
    }

    #[tokio::test]
    async fn price_exceptions_empty_and_reversed_range() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        seed_org_store(&pool, org_id, Uuid::from_u128(0x1000)).await;
        let report = price_exception_report(
            &pool,
            org_id,
            None,
            date(2026, 12, 10),
            date(2026, 12, 10),
            Currency::Usd,
        )
        .await
        .unwrap();
        assert!(report.exceptions.is_empty());
        assert_eq!(report.summary.count, 0);
        assert_eq!(report.summary.total_discount_amount.amount(), Decimal::ZERO);
        assert!(report.render_text().contains("(none)"));

        let reversed = price_exception_report(
            &pool,
            org_id,
            None,
            date(2026, 12, 11),
            date(2026, 12, 10),
            Currency::Usd,
        )
        .await;
        assert!(matches!(reversed, Err(ReportError::InvalidInput(_))));
    }
}
