//! In-app email sent log (Wave 8 #19; migration
//! `0039_email_sent_log`).
//!
//! One row per email composed in the app (invoice / customer
//! screens). The row is the honest record of the send:
//! `queued` until a sender (`rp-mail`) really tries,
//! `sent` only after the SMTP transport accepts the message
//! (`sent_at` set, `error` cleared), `failed` with the real
//! reason otherwise. With no SMTP configured the row stays
//! `queued` and `error` carries the not-configured note —
//! nothing here ever marks a message sent that was not.
//!
//! `attachment_type` is `invoice` / `statement` / `none` as
//! chosen in the compose dialog; `attachment_ref` is the
//! invoice doc number or the statement period (`YYYY-MM`).
//! `attachment_file_name` is set only when a file was
//! actually attached at send time (the statement PDF; there
//! is no invoice PDF renderer, so invoice mail is body-only
//! and the UI labels that).
//!
//! Validation (recipient shape, org ownership, attachment
//! consistency) lives in the edge service; this module is
//! storage plus the status transitions the sender drives.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// One composed email and its real delivery status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmailLogEntry {
    pub id: Uuid,
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    pub transaction_id: Option<Uuid>,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    /// `invoice`, `statement` or `none`.
    pub attachment_type: String,
    /// Invoice doc number, or statement period `YYYY-MM`.
    pub attachment_ref: Option<String>,
    /// File actually attached at send time (statement PDF);
    /// `None` when nothing was attached.
    pub attachment_file_name: Option<String>,
    /// `queued`, `sent` or `failed` — never faked.
    pub status: String,
    /// Failure reason, or the queued-because-unconfigured
    /// note; cleared on a real send.
    pub error: Option<String>,
    /// Real send attempts so far.
    pub attempts: i64,
    /// Session user who queued it (never body-supplied).
    pub queued_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub sent_at: Option<DateTime<Utc>>,
}

fn entry_from_row(row: &sqlx::any::AnyRow) -> Result<EmailLogEntry, DbError> {
    Ok(EmailLogEntry {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: opt_uuid_col(row, "store_id")?,
        customer_id: opt_uuid_col(row, "customer_id")?,
        transaction_id: opt_uuid_col(row, "transaction_id")?,
        recipient: text_col(row, "recipient")?,
        subject: text_col(row, "subject")?,
        body: text_col(row, "body")?,
        attachment_type: text_col(row, "attachment_type")?,
        attachment_ref: opt_text_col(row, "attachment_ref")?,
        attachment_file_name: opt_text_col(row, "attachment_file_name")?,
        status: text_col(row, "status")?,
        error: opt_text_col(row, "error")?,
        attempts: i64_col(row, "attempts")?,
        queued_by: opt_uuid_col(row, "queued_by")?,
        created_at: dt_col(row, "created_at")?,
        last_attempt_at: opt_dt_col(row, "last_attempt_at")?,
        sent_at: opt_dt_col(row, "sent_at")?,
    })
}

pub async fn insert_email_log<'e, E>(executor: E, entry: &EmailLogEntry) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO email_sent_log (id, org_id, store_id, customer_id, transaction_id, recipient, subject, body, attachment_type, attachment_ref, attachment_file_name, status, error, attempts, queued_by, created_at, last_attempt_at, sent_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)",
    )
    .bind(uuid_str(entry.id))
    .bind(uuid_str(entry.org_id))
    .bind(opt_uuid_str(entry.store_id))
    .bind(opt_uuid_str(entry.customer_id))
    .bind(opt_uuid_str(entry.transaction_id))
    .bind(&entry.recipient)
    .bind(&entry.subject)
    .bind(&entry.body)
    .bind(&entry.attachment_type)
    .bind(&entry.attachment_ref)
    .bind(&entry.attachment_file_name)
    .bind(&entry.status)
    .bind(&entry.error)
    .bind(entry.attempts)
    .bind(opt_uuid_str(entry.queued_by))
    .bind(dt_str(entry.created_at))
    .bind(opt_dt_str(entry.last_attempt_at))
    .bind(opt_dt_str(entry.sent_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_email_log(pool: &AnyPool, id: Uuid) -> Result<EmailLogEntry, DbError> {
    let row = sqlx::query("SELECT * FROM email_sent_log WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found("email log entry"))?;
    entry_from_row(&row)
}

/// Sent-log rows for one org, newest first. The customer /
/// transaction filters are optional and combine with AND
/// (the `($n IS NULL OR col = $n)` shape keeps one SQL text
/// for both dialects). `limit` is clamped to 1..=500.
pub async fn list_email_log(
    pool: &AnyPool,
    org_id: Uuid,
    customer_id: Option<Uuid>,
    transaction_id: Option<Uuid>,
    limit: Option<i64>,
) -> Result<Vec<EmailLogEntry>, DbError> {
    let limit = limit.unwrap_or(100).clamp(1, 500);
    let rows = sqlx::query(
        "SELECT * FROM email_sent_log WHERE org_id = $1 \
         AND ($2 IS NULL OR customer_id = $2) \
         AND ($3 IS NULL OR transaction_id = $3) \
         ORDER BY created_at DESC, id DESC LIMIT $4",
    )
    .bind(uuid_str(org_id))
    .bind(opt_uuid_str(customer_id))
    .bind(opt_uuid_str(transaction_id))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(entry_from_row).collect()
}

/// Rows a sender should try now: `queued` plus `failed`
/// (a transient outage marks rows failed; the next run
/// retries them — same rule as the file outbox), oldest
/// first so the queue drains in compose order.
///
/// Store-scoped since merge-sync: the sent log now syncs
/// between edges through HQ, so an org-wide queue would
/// let every store send every other store's mail. Only
/// the composing store sends its rows (`store_id` match);
/// rows composed without a store (`store_id IS NULL` —
/// legacy/manual) are deliverable only to a sender that
/// passes `None`.
pub async fn list_deliverable_email_log(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
) -> Result<Vec<EmailLogEntry>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM email_sent_log WHERE org_id = $1 \
         AND status IN ('queued', 'failed') \
         AND (($2 IS NULL AND store_id IS NULL) OR store_id = $2) \
         ORDER BY created_at ASC, id ASC",
    )
    .bind(uuid_str(org_id))
    .bind(opt_uuid_str(store_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(entry_from_row).collect()
}

/// Record a transport-accepted send: `sent`, `sent_at` now,
/// error cleared, attempt counted, attached file named.
/// Called only after the transport returns success.
pub async fn mark_email_log_sent(
    pool: &AnyPool,
    id: Uuid,
    attachment_file_name: Option<&str>,
) -> Result<EmailLogEntry, DbError> {
    let now = dt_str(Utc::now());
    sqlx::query(
        "UPDATE email_sent_log SET status = 'sent', error = NULL, \
         attempts = attempts + 1, last_attempt_at = $1, sent_at = $1, \
         attachment_file_name = $2 WHERE id = $3",
    )
    .bind(&now)
    .bind(attachment_file_name)
    .bind(uuid_str(id))
    .execute(pool)
    .await?;
    get_email_log(pool, id).await
}

/// Record a failed send attempt with its real reason:
/// `failed`, `sent_at` cleared, attempt counted. The row
/// stays deliverable — the next sender run retries it.
pub async fn mark_email_log_failed(
    pool: &AnyPool,
    id: Uuid,
    error: &str,
) -> Result<EmailLogEntry, DbError> {
    sqlx::query(
        "UPDATE email_sent_log SET status = 'failed', error = $1, \
         attempts = attempts + 1, last_attempt_at = $2, sent_at = NULL \
         WHERE id = $3",
    )
    .bind(error)
    .bind(dt_str(Utc::now()))
    .bind(uuid_str(id))
    .execute(pool)
    .await?;
    get_email_log(pool, id).await
}

/// Note why a row is still `queued` without counting a send
/// attempt (SMTP not configured): the status stays `queued`
/// — not sent, not failed — and the note is visible in the
/// sent log so nobody mistakes it for delivered mail.
pub async fn note_email_log_queued(
    pool: &AnyPool,
    id: Uuid,
    note: &str,
) -> Result<EmailLogEntry, DbError> {
    sqlx::query("UPDATE email_sent_log SET status = 'queued', error = $1 WHERE id = $2")
        .bind(note)
        .bind(uuid_str(id))
        .execute(pool)
        .await?;
    get_email_log(pool, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dialect, connect, migrate};

    fn entry(org_id: Uuid, recipient: &str) -> EmailLogEntry {
        EmailLogEntry {
            id: Uuid::now_v7(),
            org_id,
            store_id: None,
            customer_id: None,
            transaction_id: None,
            recipient: recipient.to_string(),
            subject: "Invoice INV-1".to_string(),
            body: "Total due: $10.00".to_string(),
            attachment_type: "invoice".to_string(),
            attachment_ref: Some("INV-1".to_string()),
            attachment_file_name: None,
            status: "queued".to_string(),
            error: None,
            attempts: 0,
            queued_by: None,
            created_at: Utc::now(),
            last_attempt_at: None,
            sent_at: None,
        }
    }

    #[tokio::test]
    async fn log_round_trips_and_status_transitions_are_real() {
        let pool = connect("sqlite::memory:").await.unwrap();
        migrate(&pool, Dialect::Sqlite).await.unwrap();
        let org_id = Uuid::now_v7();
        let other_org = Uuid::now_v7();
        let mut first = entry(org_id, "a@example.com");
        first.customer_id = Some(Uuid::now_v7());
        let second = entry(org_id, "b@example.com");
        let foreign = entry(other_org, "c@example.com");
        for e in [&first, &second, &foreign] {
            insert_email_log(&pool, e).await.unwrap();
        }
        // Org-scoped, newest first; customer filter narrows.
        let listed = list_email_log(&pool, org_id, None, None, None)
            .await
            .unwrap();
        assert_eq!(listed.len(), 2);
        let by_customer = list_email_log(&pool, org_id, first.customer_id, None, None)
            .await
            .unwrap();
        assert_eq!(by_customer.len(), 1);
        assert_eq!(by_customer[0].id, first.id);
        assert_eq!(
            list_deliverable_email_log(&pool, org_id, None)
                .await
                .unwrap()
                .len(),
            2
        );

        // Queued note: still queued, no attempt counted.
        let noted = note_email_log_queued(&pool, first.id, "SMTP not configured")
            .await
            .unwrap();
        assert_eq!(noted.status, "queued");
        assert_eq!(noted.attempts, 0);
        assert_eq!(noted.error.as_deref(), Some("SMTP not configured"));
        assert_eq!(noted.sent_at, None);

        // Failed attempt: reason recorded, still deliverable.
        let failed = mark_email_log_failed(&pool, first.id, "550 relay refused")
            .await
            .unwrap();
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.attempts, 1);
        assert!(failed.last_attempt_at.is_some());
        assert_eq!(failed.sent_at, None);
        assert_eq!(
            list_deliverable_email_log(&pool, org_id, None)
                .await
                .unwrap()
                .len(),
            2
        );

        // Sent: error cleared, sent_at set, no longer deliverable.
        let sent = mark_email_log_sent(&pool, first.id, Some("stmt.pdf"))
            .await
            .unwrap();
        assert_eq!(sent.status, "sent");
        assert_eq!(sent.attempts, 2);
        assert_eq!(sent.error, None);
        assert!(sent.sent_at.is_some());
        assert_eq!(sent.attachment_file_name.as_deref(), Some("stmt.pdf"));
        let deliverable = list_deliverable_email_log(&pool, org_id, None)
            .await
            .unwrap();
        assert_eq!(deliverable.len(), 1);
        assert_eq!(deliverable[0].id, second.id);
    }
}
