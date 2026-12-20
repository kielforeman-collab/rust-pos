//! Voided-orders and duplicate-invoice reports (Wave 7 #27;
//! legacy `FrmReportingVoidedOrders` /
//! `FrmReportingInvoiceDuplicates`).
//!
//! **Voided orders** — every `status = 'voided'` transaction in
//! the range, with the actor who voided it taken from the Wave 6
//! #22 audit trail (`audit_logs`, action `void`). The range
//! applies to the effective void time: the audit row's time when
//! one exists, else the transaction's creation time (a
//! pre-audit-trail void still lists, with actor fields `None` —
//! never invented). When the log holds several void rows for one
//! transaction, the latest wins.
//!
//! **Duplicate invoices** — completed sales grouped two ways:
//!
//! * `duplicate_doc_number`: the same `doc_number` on two or more
//!   completed sales in the same store, whatever the customer or
//!   amount;
//! * `same_customer_date_amount`: the same customer, the same
//!   UTC calendar day (`created_at`), and the exact same
//!   `grand_total` in the same store.
//!
//! Deliberate false-positive guards: voided sales never count (a
//! void plus re-ring is the legitimate correction), walk-ins
//! (`customer_id` is `None`) never group by amount (two cash
//! sales of one gallon of paint are not duplicates), and a zero
//! total never groups by amount. A set of sales matching both
//! rules is one group carrying both reasons. This is a detector
//! for a human to review, not a proof of double-billing.
//!
//! All money is [`rp_domain::Money`] — never floats. Dates are
//! UTC calendar days, matching the other BI reports.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;

/// One voided transaction and who voided it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoidedOrderRow {
    pub transaction_id: Uuid,
    pub store_id: Uuid,
    pub doc_number: String,
    pub doc_type: String,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub cashier_id: Option<Uuid>,
    pub grand_total: Money,
    /// When the original transaction was created.
    pub created_at: DateTime<Utc>,
    /// When the audit trail recorded the void; `None` for a
    /// pre-Wave-6 void with no audit row.
    pub voided_at: Option<DateTime<Utc>>,
    /// Session user who voided it (audit trail); `None` when no
    /// audit row exists.
    pub voided_by_user_id: Option<Uuid>,
    pub voided_by_name: Option<String>,
    pub voided_by_email: Option<String>,
    pub approver_user_id: Option<Uuid>,
    pub approver_name: Option<String>,
}

/// Headline numbers for the voided-orders report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoidedOrdersSummary {
    pub count: u32,
    /// Sum of the voided transactions' grand totals.
    pub total_grand_total: Money,
}

/// Voided transactions for one org (optionally one store) whose
/// effective void time falls in `[from, to]` (UTC days,
/// inclusive), oldest void first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoidedOrdersReport {
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub voided: Vec<VoidedOrderRow>,
    pub summary: VoidedOrdersSummary,
}

impl VoidedOrdersReport {
    /// Plain-text rendering.
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Voided orders — org {} — {} to {}\n",
            self.org_id, self.from, self.to
        );
        out.push_str(&format!(
            "Summary: {} voided transaction(s), total {}\n",
            self.summary.count,
            self.summary.total_grand_total.amount(),
        ));
        if self.voided.is_empty() {
            out.push_str("  (none)\n");
        }
        for row in &self.voided {
            out.push_str(&format!(
                "  {} {} {} total {} voided by {}\n",
                row.voided_at
                    .map(|t| t.date_naive().to_string())
                    .unwrap_or_else(|| "—".to_string()),
                row.doc_number,
                row.doc_type,
                row.grand_total.amount(),
                row.voided_by_name.as_deref().unwrap_or("—"),
            ));
        }
        out
    }
}

/// One completed sale inside a duplicate group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuplicateInvoiceRow {
    pub transaction_id: Uuid,
    pub store_id: Uuid,
    pub doc_number: String,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub cashier_id: Option<Uuid>,
    pub grand_total: Money,
    pub created_at: DateTime<Utc>,
}

/// Why a group was flagged: `duplicate_doc_number` and/or
/// `same_customer_date_amount`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuplicateInvoiceGroup {
    pub reasons: Vec<String>,
    /// The shared doc number, when `duplicate_doc_number` is one
    /// of the reasons.
    pub doc_number: Option<String>,
    /// The shared customer, when `same_customer_date_amount` is
    /// one of the reasons.
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    /// The shared UTC day, when `same_customer_date_amount` is
    /// one of the reasons.
    pub date: Option<NaiveDate>,
    /// The shared grand total, when `same_customer_date_amount`
    /// is one of the reasons.
    pub grand_total: Option<Money>,
    /// The sales in the group, oldest first (always 2+).
    pub transactions: Vec<DuplicateInvoiceRow>,
}

/// Headline numbers for the duplicate-invoice report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuplicateInvoicesSummary {
    pub group_count: u32,
    /// Distinct sales appearing in any group.
    pub transaction_count: u32,
}

/// Suspected duplicate completed sales for one org (optionally
/// one store) created in `[from, to]` (UTC days, inclusive).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuplicateInvoicesReport {
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub groups: Vec<DuplicateInvoiceGroup>,
    pub summary: DuplicateInvoicesSummary,
}

impl DuplicateInvoicesReport {
    /// Plain-text rendering.
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Duplicate invoices — org {} — {} to {}\n",
            self.org_id, self.from, self.to
        );
        out.push_str(&format!(
            "Summary: {} group(s), {} transaction(s)\n",
            self.summary.group_count, self.summary.transaction_count,
        ));
        if self.groups.is_empty() {
            out.push_str("  (none)\n");
        }
        for group in &self.groups {
            out.push_str(&format!("  [{}]\n", group.reasons.join(", ")));
            for row in &group.transactions {
                out.push_str(&format!(
                    "    {} {} total {} customer {}\n",
                    row.created_at.date_naive(),
                    row.doc_number,
                    row.grand_total.amount(),
                    row.customer_name.as_deref().unwrap_or("—"),
                ));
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

/// The voided list as CSV: doc, type, customer, totals, and the
/// audit-trail void time / actor / approver.
pub fn render_voided_orders_csv(report: &VoidedOrdersReport) -> String {
    let mut out = String::from(
        "voided_at,doc_number,doc_type,store_id,customer_id,customer_name,cashier_id,grand_total,created_at,voided_by_user_id,voided_by_name,voided_by_email,approver_user_id,approver_name\n",
    );
    for row in &report.voided {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            row.voided_at.map(|t| t.to_rfc3339()).unwrap_or_default(),
            csv_field(&row.doc_number),
            csv_field(&row.doc_type),
            row.store_id,
            row.customer_id.map(|id| id.to_string()).unwrap_or_default(),
            csv_field(row.customer_name.as_deref().unwrap_or_default()),
            row.cashier_id.map(|id| id.to_string()).unwrap_or_default(),
            row.grand_total.amount(),
            row.created_at.to_rfc3339(),
            row.voided_by_user_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            csv_field(row.voided_by_name.as_deref().unwrap_or_default()),
            csv_field(row.voided_by_email.as_deref().unwrap_or_default()),
            row.approver_user_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            csv_field(row.approver_name.as_deref().unwrap_or_default()),
        ));
    }
    out
}

/// The duplicate groups as CSV: one row per transaction, with a
/// `group` number and the group's reasons on every row.
pub fn render_duplicate_invoices_csv(report: &DuplicateInvoicesReport) -> String {
    let mut out = String::from(
        "group,reasons,created_at,doc_number,store_id,customer_id,customer_name,cashier_id,grand_total,transaction_id\n",
    );
    for (index, group) in report.groups.iter().enumerate() {
        for row in &group.transactions {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{}\n",
                index + 1,
                csv_field(&group.reasons.join("+")),
                row.created_at.to_rfc3339(),
                csv_field(&row.doc_number),
                row.store_id,
                row.customer_id.map(|id| id.to_string()).unwrap_or_default(),
                csv_field(row.customer_name.as_deref().unwrap_or_default()),
                row.cashier_id.map(|id| id.to_string()).unwrap_or_default(),
                row.grand_total.amount(),
                row.transaction_id,
            ));
        }
    }
    out
}

fn check_range(from: NaiveDate, to: NaiveDate) -> Result<(), ReportError> {
    if from > to {
        return Err(ReportError::InvalidInput(format!(
            "from {from} is after to {to}"
        )));
    }
    Ok(())
}

/// Compute the voided-orders report for one org over `[from,
/// to]` (UTC calendar days, inclusive, on the effective void
/// time). `store_id` narrows to one store; `None` is every
/// store in the org. A reversed range is refused.
pub async fn voided_orders_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
    currency: Currency,
) -> Result<VoidedOrdersReport, ReportError> {
    check_range(from, to)?;
    let stored = rp_db::list_voided_transactions(pool, org_id, store_id).await?;

    // One row per transaction: the latest audit void wins; a
    // transaction with no audit row keeps its actor-less row.
    let mut by_tx: BTreeMap<Uuid, rp_db::VoidedTransactionRow> = BTreeMap::new();
    for row in stored {
        match by_tx.get(&row.transaction_id) {
            Some(existing)
                if existing.voided_at >= row.voided_at && existing.voided_at.is_some() =>
            {
                // Keep the later (or only) audit row already held.
            }
            _ => {
                by_tx.insert(row.transaction_id, row);
            }
        }
    }

    let mut total = Decimal::ZERO;
    let mut voided: Vec<VoidedOrderRow> = by_tx
        .into_values()
        .filter(|row| {
            let effective = row.voided_at.unwrap_or(row.created_at).date_naive();
            from <= effective && effective <= to
        })
        .map(|row| {
            total += row.grand_total;
            VoidedOrderRow {
                transaction_id: row.transaction_id,
                store_id: row.store_id,
                doc_number: row.doc_number,
                doc_type: row.doc_type,
                customer_id: row.customer_id,
                customer_name: row.customer_name,
                cashier_id: row.cashier_id,
                grand_total: Money::new(row.grand_total, currency),
                created_at: row.created_at,
                voided_at: row.voided_at,
                voided_by_user_id: row.voided_by_user_id,
                voided_by_name: row.voided_by_name,
                voided_by_email: row.voided_by_email,
                approver_user_id: row.approver_user_id,
                approver_name: row.approver_name,
            }
        })
        .collect();
    voided.sort_by_key(|row| (row.voided_at.unwrap_or(row.created_at), row.transaction_id));

    Ok(VoidedOrdersReport {
        org_id,
        store_id,
        from,
        to,
        summary: VoidedOrdersSummary {
            count: voided.len() as u32,
            total_grand_total: Money::new(total, currency),
        },
        voided,
    })
}

/// Compute the duplicate-invoice report for one org over
/// `[from, to]` (UTC calendar days, inclusive, on
/// `created_at`). `store_id` narrows to one store; `None` is
/// every store in the org (groups never span stores). A
/// reversed range is refused.
pub async fn duplicate_invoices_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
    currency: Currency,
) -> Result<DuplicateInvoicesReport, ReportError> {
    check_range(from, to)?;
    // RFC 3339 text bounds on `created_at`, like the other
    // reports: from = that day 00:00 UTC inclusive, to = the day
    // after 00:00 UTC exclusive.
    let from_bound = format!("{from}T00:00:00+00:00");
    let to_bound = format!(
        "{}T00:00:00+00:00",
        to.succ_opt()
            .ok_or_else(|| ReportError::InvalidInput(format!("to {to} has no following day")))?
    );
    let candidates =
        rp_db::list_duplicate_candidates(pool, org_id, store_id, &from_bound, &to_bound).await?;

    // Group member sets, keyed by the sorted transaction ids so a
    // set matching both rules merges into one group.
    let mut groups: BTreeMap<Vec<Uuid>, DuplicateInvoiceGroup> = BTreeMap::new();
    let mut add_group = |reasons: &[&str],
                         doc_number: Option<String>,
                         customer_id: Option<Uuid>,
                         customer_name: Option<String>,
                         date: Option<NaiveDate>,
                         grand_total: Option<Money>,
                         members: &[rp_db::DuplicateCandidateRow]| {
        let mut ids: Vec<Uuid> = members.iter().map(|m| m.transaction_id).collect();
        ids.sort();
        let entry = groups.entry(ids).or_insert_with(|| DuplicateInvoiceGroup {
            reasons: Vec::new(),
            doc_number: None,
            customer_id: None,
            customer_name: None,
            date: None,
            grand_total: None,
            transactions: members
                .iter()
                .map(|m| DuplicateInvoiceRow {
                    transaction_id: m.transaction_id,
                    store_id: m.store_id,
                    doc_number: m.doc_number.clone(),
                    customer_id: m.customer_id,
                    customer_name: m.customer_name.clone(),
                    cashier_id: m.cashier_id,
                    grand_total: Money::new(m.grand_total, currency),
                    created_at: m.created_at,
                })
                .collect(),
        });
        for reason in reasons {
            if !entry.reasons.iter().any(|r| r == reason) {
                entry.reasons.push(reason.to_string());
            }
        }
        if entry.doc_number.is_none() {
            entry.doc_number = doc_number;
        }
        if entry.customer_id.is_none() {
            entry.customer_id = customer_id;
            entry.customer_name = customer_name;
            entry.date = date;
            entry.grand_total = grand_total;
        }
    };

    // Rule 1: same doc_number within a store.
    let mut by_doc: BTreeMap<(Uuid, String), Vec<rp_db::DuplicateCandidateRow>> = BTreeMap::new();
    for candidate in &candidates {
        by_doc
            .entry((candidate.store_id, candidate.doc_number.clone()))
            .or_default()
            .push(candidate.clone());
    }
    for ((_, doc_number), members) in &by_doc {
        if members.len() >= 2 {
            add_group(
                &["duplicate_doc_number"],
                Some(doc_number.clone()),
                None,
                None,
                None,
                None,
                members,
            );
        }
    }

    // Rule 2: same customer + UTC day + exact grand_total within
    // a store. Walk-ins and zero totals never group (see module
    // docs). Decimal's string form is normalized so `90.0000`
    // and `90.00` share a key.
    let mut by_amount: BTreeMap<
        (Uuid, Uuid, NaiveDate, String),
        Vec<rp_db::DuplicateCandidateRow>,
    > = BTreeMap::new();
    for candidate in &candidates {
        let Some(customer_id) = candidate.customer_id else {
            continue;
        };
        if candidate.grand_total.is_zero() {
            continue;
        }
        by_amount
            .entry((
                candidate.store_id,
                customer_id,
                candidate.created_at.date_naive(),
                candidate.grand_total.normalize().to_string(),
            ))
            .or_default()
            .push(candidate.clone());
    }
    for ((_, customer_id, date, _), members) in &by_amount {
        if members.len() >= 2 {
            add_group(
                &["same_customer_date_amount"],
                None,
                Some(*customer_id),
                members[0].customer_name.clone(),
                Some(*date),
                Some(Money::new(members[0].grand_total, currency)),
                members,
            );
        }
    }

    let mut groups: Vec<DuplicateInvoiceGroup> = groups.into_values().collect();
    for group in &mut groups {
        group.reasons.sort();
        group
            .transactions
            .sort_by_key(|row| (row.created_at, row.transaction_id));
    }
    groups.sort_by_key(|group| {
        group
            .transactions
            .first()
            .map(|row| (row.created_at, row.transaction_id))
    });
    let transaction_count = groups
        .iter()
        .flat_map(|g| g.transactions.iter().map(|t| t.transaction_id))
        .collect::<std::collections::BTreeSet<_>>()
        .len() as u32;

    Ok(DuplicateInvoicesReport {
        org_id,
        store_id,
        from,
        to,
        summary: DuplicateInvoicesSummary {
            group_count: groups.len() as u32,
            transaction_count,
        },
        groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::TimeZone;
    use rp_db::models::{Customer, Organization, Store, Transaction, UserRow};
    use std::str::FromStr;

    fn dec(text: &str) -> Decimal {
        Decimal::from_str(text).unwrap()
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn at(day: NaiveDate, hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(day.year(), day.month(), day.day(), hour, 0, 0)
            .unwrap()
    }

    use chrono::Datelike;

    async fn seed_org_store(pool: &rp_db::AnyPool, org_id: Uuid, store_id: Uuid) {
        rp_db::insert_organization(
            pool,
            &Organization {
                id: org_id,
                name: "Voided Dup Test".to_string(),
                default_currency: "USD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: at(date(2026, 12, 1), 9),
            },
        )
        .await
        .unwrap();
        rp_db::insert_store(
            pool,
            &Store {
                id: store_id,
                org_id,
                code: format!("S{}", &store_id.to_string()[..4]),
                name: "Main".to_string(),
                country_code: "CA".to_string(),
                region_code: "BC".to_string(),
                postal_code: "V0N 0A0".to_string(),
                currency: "USD".to_string(),
                tax_zone_id: Uuid::now_v7(),
                timezone: "UTC".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
    }

    async fn seed_customer(pool: &rp_db::AnyPool, org_id: Uuid, company: &str) -> Uuid {
        let id = Uuid::now_v7();
        rp_db::insert_customer(
            pool,
            &Customer {
                id,
                org_id,
                account_number: format!("A-{id}"),
                customer_type: "contractor".to_string(),
                company_name: Some(company.to_string()),
                first_name: None,
                last_name: None,
                email: None,
                phone: None,
                price_level_id: None,
                salesperson_id: None,
                tax_exempt_cert: None,
                tax_exempt_expires: None,
                charge_enabled: true,
                credit_limit: dec("10000"),
                payment_terms: "NET30".to_string(),
                terms_days: None,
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
        id
    }

    #[allow(clippy::too_many_arguments)]
    async fn seed_tx(
        pool: &rp_db::AnyPool,
        org_id: Uuid,
        store_id: Uuid,
        doc: &str,
        status: &str,
        customer_id: Option<Uuid>,
        grand_total: &str,
        created: DateTime<Utc>,
    ) -> Uuid {
        let id = Uuid::now_v7();
        rp_db::insert_transaction(
            pool,
            &Transaction {
                id,
                org_id,
                store_id,
                till_session_id: None,
                doc_number: doc.to_string(),
                doc_type: "sale".to_string(),
                status: status.to_string(),
                customer_id,
                job_id: None,
                po_number: None,
                job_name: None,
                salesperson_id: None,
                cashier_id: None,
                currency: "USD".to_string(),
                subtotal: dec(grand_total),
                tax_total: Decimal::ZERO,
                eco_fee_total: Decimal::ZERO,
                pos_fee_total: Decimal::ZERO,
                grand_total: dec(grand_total),
                deposit_paid: Decimal::ZERO,
                fulfillment_mode: "counter".to_string(),
                scheduled_at: None,
                completed_at: Some(created),
                created_at: created,
            },
        )
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn voided_report_shows_audit_actor_and_filters_by_void_day() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        let store_id = Uuid::from_u128(0x1000);
        seed_org_store(&pool, org_id, store_id).await;
        let customer_id = seed_customer(&pool, org_id, "Acme Painting").await;

        let manager = UserRow {
            id: Uuid::now_v7(),
            org_id,
            email: "manager@example.invalid".to_string(),
            display_name: "Manny Manager".to_string(),
            password_hash: None,
            oidc_subject: None,
            counter_pin_hash: None,
            badge_token_hash: None,
            role_id: Uuid::now_v7(),
            portal_customer_id: None,
            active: true,
        };
        rp_db::insert_user(&pool, &manager).await.unwrap();

        // Voided in range, with an audit row naming the actor.
        let voided = seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000001",
            "voided",
            Some(customer_id),
            "112.0000",
            at(date(2026, 12, 10), 10),
        )
        .await;
        rp_db::record_audit_log(
            &pool,
            &rp_db::NewAuditLog::new(
                org_id,
                manager.id,
                rp_db::audit::action::VOID,
                "transaction",
                voided.to_string(),
            )
            .store(store_id),
        )
        .await
        .unwrap();
        // Voided with no audit row (pre-Wave-6): actor stays None.
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000002",
            "voided",
            None,
            "50.0000",
            at(date(2026, 12, 11), 10),
        )
        .await;
        // Completed sale: never in the voided report.
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000003",
            "completed",
            Some(customer_id),
            "75.0000",
            at(date(2026, 12, 11), 11),
        )
        .await;

        // The audit row is stamped "now" by the writer, so the
        // range must cover today for TX-000001 and Dec 11 for
        // TX-000002 (its creation day is the effective void day).
        let today = Utc::now().date_naive();
        let (from, to) = if today < date(2026, 12, 11) {
            (today, date(2026, 12, 11))
        } else {
            (date(2026, 12, 11), today)
        };
        let report = voided_orders_report(&pool, org_id, Some(store_id), from, to, Currency::Usd)
            .await
            .unwrap();
        assert_eq!(report.summary.count, 2);
        assert_eq!(report.summary.total_grand_total.amount(), dec("162.0000"));
        let with_actor = report
            .voided
            .iter()
            .find(|r| r.doc_number == "TX-000001")
            .unwrap();
        assert_eq!(with_actor.voided_by_user_id, Some(manager.id));
        assert_eq!(with_actor.voided_by_name.as_deref(), Some("Manny Manager"));
        assert_eq!(
            with_actor.voided_by_email.as_deref(),
            Some("manager@example.invalid")
        );
        assert_eq!(with_actor.customer_name.as_deref(), Some("Acme Painting"));
        assert!(with_actor.voided_at.is_some());
        let without_actor = report
            .voided
            .iter()
            .find(|r| r.doc_number == "TX-000002")
            .unwrap();
        assert_eq!(without_actor.voided_by_user_id, None);
        assert_eq!(without_actor.voided_at, None);

        let csv = render_voided_orders_csv(&report);
        assert!(csv.contains("TX-000001"));
        assert!(csv.contains("Manny Manager"));

        // A range excluding both effective void days is empty.
        let empty = voided_orders_report(
            &pool,
            org_id,
            Some(store_id),
            date(2020, 1, 1),
            date(2020, 1, 31),
            Currency::Usd,
        )
        .await
        .unwrap();
        assert_eq!(empty.summary.count, 0);
    }

    #[tokio::test]
    async fn duplicate_detector_catches_seeded_and_ignores_distinct() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        let store_id = Uuid::from_u128(0x1000);
        seed_org_store(&pool, org_id, store_id).await;
        let acme = seed_customer(&pool, org_id, "Acme Painting").await;
        let beta = seed_customer(&pool, org_id, "Beta Builders").await;
        let day = date(2026, 12, 10);

        // Seeded duplicate pair: same customer/day/amount
        // (different doc numbers, different decimal scales).
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000101",
            "completed",
            Some(acme),
            "90.0000",
            at(day, 10),
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000102",
            "completed",
            Some(acme),
            "90.00",
            at(day, 11),
        )
        .await;
        // Seeded duplicate doc number (different customers).
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000200",
            "completed",
            Some(acme),
            "40.0000",
            at(day, 12),
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000200",
            "completed",
            Some(beta),
            "55.0000",
            at(day, 13),
        )
        .await;

        // Distinct orders that must NOT flag:
        // same customer/day, different amount;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000103",
            "completed",
            Some(acme),
            "91.0000",
            at(day, 14),
        )
        .await;
        // same customer/amount, different day;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000104",
            "completed",
            Some(acme),
            "90.0000",
            at(date(2026, 12, 11), 10),
        )
        .await;
        // different customer, same day/amount as the pair;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000105",
            "completed",
            Some(beta),
            "90.0000",
            at(day, 15),
        )
        .await;
        // two walk-ins, same day/amount;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000106",
            "completed",
            None,
            "25.0000",
            at(day, 16),
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000107",
            "completed",
            None,
            "25.0000",
            at(day, 17),
        )
        .await;
        // voided original + completed re-ring, same
        // customer/day/amount: legitimate correction.
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000108",
            "voided",
            Some(beta),
            "60.0000",
            at(day, 18),
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-000109",
            "completed",
            Some(beta),
            "60.0000",
            at(day, 19),
        )
        .await;

        let report = duplicate_invoices_report(
            &pool,
            org_id,
            Some(store_id),
            date(2026, 12, 1),
            date(2026, 12, 31),
            Currency::Usd,
        )
        .await
        .unwrap();
        assert_eq!(report.summary.group_count, 2, "{report:#?}");
        assert_eq!(report.summary.transaction_count, 4);

        let amount_group = report
            .groups
            .iter()
            .find(|g| g.reasons == ["same_customer_date_amount"])
            .unwrap();
        assert_eq!(amount_group.customer_id, Some(acme));
        assert_eq!(amount_group.date, Some(day));
        assert_eq!(
            amount_group.grand_total.map(|m| m.amount()),
            Some(dec("90.0000"))
        );
        let docs: Vec<&str> = amount_group
            .transactions
            .iter()
            .map(|t| t.doc_number.as_str())
            .collect();
        assert_eq!(docs, ["TX-000101", "TX-000102"]);

        let doc_group = report
            .groups
            .iter()
            .find(|g| g.reasons == ["duplicate_doc_number"])
            .unwrap();
        assert_eq!(doc_group.doc_number.as_deref(), Some("TX-000200"));
        assert_eq!(doc_group.transactions.len(), 2);

        let csv = render_duplicate_invoices_csv(&report);
        assert!(csv.contains("same_customer_date_amount"));
        assert!(csv.contains("duplicate_doc_number"));
        assert!(!csv.contains("TX-000103"));
    }
}
