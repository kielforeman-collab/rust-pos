//! Voided-orders and duplicate-invoice report rows (Wave 7
//! #27; legacy `FrmReportingVoidedOrders` /
//! `FrmReportingInvoiceDuplicates`).
//!
//! Read-only queries over `transactions`; the grouping and
//! summary math lives in `rp-reports`
//! (`voided_duplicates`). No migration of its own — the void
//! actor comes from the Wave 6 #22 audit trail (`audit_logs`,
//! action `void`, entity `transaction`), which is why #27
//! depended on #22.
//!
//! Money crosses as exact decimal strings like every other
//! repository here. Customer display name is the company name,
//! else "first last", else `None` for a walk-in — the same rule
//! as the invoice-history search rows.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::AnyPool;
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

fn customer_name(row: &sqlx::any::AnyRow) -> Result<Option<String>, DbError> {
    let company = opt_text_col(row, "customer_company_name")?;
    if let Some(company) = company.filter(|c| !c.trim().is_empty()) {
        return Ok(Some(company));
    }
    let first = opt_text_col(row, "customer_first_name")?.unwrap_or_default();
    let last = opt_text_col(row, "customer_last_name")?.unwrap_or_default();
    let person = format!("{} {}", first.trim(), last.trim());
    let person = person.trim().to_string();
    Ok(if person.is_empty() {
        None
    } else {
        Some(person)
    })
}

/// One voided transaction joined with its audit-trail void row.
/// A transaction voided more than once in the log (void, then a
/// second void attempt recorded) yields one row per audit row;
/// the caller keeps the latest `voided_at` per transaction.
/// Voids from before the audit writer existed have `voided_at` /
/// actor fields `None` — never invented.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoidedTransactionRow {
    pub transaction_id: Uuid,
    pub store_id: Uuid,
    pub doc_number: String,
    pub doc_type: String,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub cashier_id: Option<Uuid>,
    pub grand_total: Decimal,
    pub currency: String,
    /// When the transaction was created (the original sale time).
    pub created_at: DateTime<Utc>,
    /// When the audit trail recorded the void; `None` when no
    /// audit row exists (pre-Wave-6 void).
    pub voided_at: Option<DateTime<Utc>>,
    /// The session user who voided it, from `audit_logs`;
    /// `None` when no audit row exists.
    pub voided_by_user_id: Option<Uuid>,
    pub voided_by_name: Option<String>,
    pub voided_by_email: Option<String>,
    /// Manager/Admin approver recorded on the void, if any.
    pub approver_user_id: Option<Uuid>,
    pub approver_name: Option<String>,
}

/// Every voided transaction for one org (optionally one store),
/// joined with its `void` audit rows and the actor/approver
/// display fields. No date bound here: the report filters on the
/// effective void time (audit time, else creation time), which
/// only exists after the join — see `rp-reports`.
pub async fn list_voided_transactions(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
) -> Result<Vec<VoidedTransactionRow>, DbError> {
    let rows = sqlx::query(
        "SELECT t.id AS transaction_id, t.store_id, t.doc_number, t.doc_type, \
                t.customer_id, c.company_name AS customer_company_name, \
                c.first_name AS customer_first_name, \
                c.last_name AS customer_last_name, \
                t.cashier_id, t.grand_total, t.currency, t.created_at, \
                a.created_at AS voided_at, a.actor_user_id AS voided_by_user_id, \
                actor.display_name AS voided_by_name, \
                actor.email AS voided_by_email, \
                a.approver_user_id, approver.display_name AS approver_name \
         FROM transactions t \
         LEFT JOIN customers c ON c.id = t.customer_id \
         LEFT JOIN audit_logs a ON a.org_id = t.org_id \
              AND a.action = 'void' AND a.entity_type = 'transaction' \
              AND a.entity_id = t.id \
         LEFT JOIN users actor ON actor.id = a.actor_user_id \
         LEFT JOIN users approver ON approver.id = a.approver_user_id \
         WHERE t.org_id = $1 AND t.status = 'voided' \
           AND ($2 IS NULL OR t.store_id = $2) \
         ORDER BY t.created_at ASC, t.id ASC",
    )
    .bind(uuid_str(org_id))
    .bind(opt_uuid_str(store_id))
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(VoidedTransactionRow {
                transaction_id: uuid_col(row, "transaction_id")?,
                store_id: uuid_col(row, "store_id")?,
                doc_number: text_col(row, "doc_number")?,
                doc_type: text_col(row, "doc_type")?,
                customer_id: opt_uuid_col(row, "customer_id")?,
                customer_name: customer_name(row)?,
                cashier_id: opt_uuid_col(row, "cashier_id")?,
                grand_total: dec_col(row, "grand_total")?,
                currency: text_col(row, "currency")?,
                created_at: dt_col(row, "created_at")?,
                voided_at: opt_dt_col(row, "voided_at")?,
                voided_by_user_id: opt_uuid_col(row, "voided_by_user_id")?,
                voided_by_name: opt_text_col(row, "voided_by_name")?,
                voided_by_email: opt_text_col(row, "voided_by_email")?,
                approver_user_id: opt_uuid_col(row, "approver_user_id")?,
                approver_name: opt_text_col(row, "approver_name")?,
            })
        })
        .collect()
}

/// One completed sale considered by the duplicate-invoice
/// detector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuplicateCandidateRow {
    pub transaction_id: Uuid,
    pub store_id: Uuid,
    pub doc_number: String,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub cashier_id: Option<Uuid>,
    pub grand_total: Decimal,
    pub currency: String,
    pub created_at: DateTime<Utc>,
}

/// Completed sales for one org (optionally one store) with
/// `created_at` in `[from, to)` (RFC 3339 text bounds, the
/// convention the other reports use). Only `doc_type = 'sale'`
/// and `status = 'completed'`: a voided original plus its
/// re-ring is the legitimate correction flow, not a duplicate,
/// and returns/quotes/orders are not invoices.
pub async fn list_duplicate_candidates(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: &str,
    to: &str,
) -> Result<Vec<DuplicateCandidateRow>, DbError> {
    let rows = sqlx::query(
        "SELECT t.id AS transaction_id, t.store_id, t.doc_number, \
                t.customer_id, c.company_name AS customer_company_name, \
                c.first_name AS customer_first_name, \
                c.last_name AS customer_last_name, \
                t.cashier_id, t.grand_total, t.currency, t.created_at \
         FROM transactions t \
         LEFT JOIN customers c ON c.id = t.customer_id \
         WHERE t.org_id = $1 AND t.doc_type = 'sale' \
           AND t.status = 'completed' \
           AND ($2 IS NULL OR t.store_id = $2) \
           AND t.created_at >= $3 AND t.created_at < $4 \
         ORDER BY t.created_at ASC, t.id ASC",
    )
    .bind(uuid_str(org_id))
    .bind(opt_uuid_str(store_id))
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(DuplicateCandidateRow {
                transaction_id: uuid_col(row, "transaction_id")?,
                store_id: uuid_col(row, "store_id")?,
                doc_number: text_col(row, "doc_number")?,
                customer_id: opt_uuid_col(row, "customer_id")?,
                customer_name: customer_name(row)?,
                cashier_id: opt_uuid_col(row, "cashier_id")?,
                grand_total: dec_col(row, "grand_total")?,
                currency: text_col(row, "currency")?,
                created_at: dt_col(row, "created_at")?,
            })
        })
        .collect()
}
