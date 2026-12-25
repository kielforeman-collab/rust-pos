//! In-app email (Wave 8 #19; migration
//! `0039_email_sent_log`).
//!
//! The compose dialog on the invoice / customer screens
//! queues one `email_sent_log` row through
//! [`Edge::queue_email`]; the row is the honest record —
//! `queued` / `sent` / `failed`, never a fake `sent`:
//!
//! * SMTP configured (`RP_SMTP_*`, see `rp-mail`): queueing
//!   attempts the send immediately and the returned row
//!   carries the real outcome. A failure stays deliverable
//!   for [`Edge::send_queued_email_log`] and the daily
//!   `send-queued-mail` job, which retry `queued` + `failed`
//!   rows through the same `rp-mail` sender.
//! * SMTP not configured (the default — live send is
//!   unverified until credentials are supplied): the row
//!   stays `queued` with [`SMTP_NOT_CONFIGURED_NOTE`] in
//!   its error field, visible in the sent log. Queue + log
//!   work fully without credentials; nothing claims to
//!   have been delivered.
//!
//! Attachment types: `statement` attaches the frozen
//! statement PDF at send time (existing Typst infra, the
//! same document as the download endpoint); `invoice`
//! records the doc number but attaches no file — there is
//! no invoice PDF renderer, the invoice details ride in
//! the composed body, and the UI labels that limit;
//! `none` is a plain customer email.
//!
//! The recipient defaults to the customer's email on file
//! and can be overridden in the dialog; either way it is
//! validated here. `queued_by` comes from the session
//! (HTTP layer), never the request body.

use chrono::Utc;
use rp_db::EmailLogEntry;
use rp_mail::EmailLogSendSummary;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;

/// Longest subject the compose dialog may queue.
pub const MAX_EMAIL_SUBJECT_CHARS: usize = 200;
/// Longest body the compose dialog may queue.
pub const MAX_EMAIL_BODY_CHARS: usize = 10_000;
/// The note a row carries while it waits for SMTP
/// configuration: queued, explicitly not sent.
pub const SMTP_NOT_CONFIGURED_NOTE: &str =
    "SMTP not configured (RP_SMTP_HOST unset) — queued, not sent";

/// Body of `POST /pos/email/queue` (the compose dialog).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueEmailRequest {
    /// Recipient; blank/omitted = the customer's email on
    /// file (an error when neither exists).
    pub recipient: Option<String>,
    pub subject: String,
    pub body: String,
    pub customer_id: Option<Uuid>,
    pub transaction_id: Option<Uuid>,
    /// `invoice`, `statement` or `none` (default).
    pub attachment_type: Option<String>,
    /// Statement period `YYYY-MM` (required for
    /// `statement`); for `invoice` it must match the
    /// transaction's doc number when given.
    pub attachment_ref: Option<String>,
}

/// One recipient address, shape-checked: exactly one `@`,
/// non-empty local part, dotted domain, no whitespace.
/// Deliverability is the SMTP server's verdict, recorded
/// on the row — this only keeps obvious non-addresses out
/// of the queue.
fn validate_recipient(raw: &str) -> Result<String, EdgeError> {
    let recipient = raw.trim().to_string();
    let invalid = || {
        EdgeError::InvalidInput(format!(
            "recipient must be an email address, got {recipient:?}"
        ))
    };
    if recipient.is_empty()
        || recipient.chars().count() > 254
        || recipient.chars().any(char::is_whitespace)
    {
        return Err(invalid());
    }
    let Some((local, domain)) = recipient.split_once('@') else {
        return Err(invalid());
    };
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return Err(invalid());
    }
    Ok(recipient)
}

impl Edge {
    /// Queue one composed email and, when SMTP is
    /// configured, attempt the send immediately. Returns
    /// the sent-log row with its real status (`queued`
    /// with the not-configured note, `sent`, or `failed`
    /// with the reason). Validation failures queue nothing.
    pub async fn queue_email(
        &self,
        request: QueueEmailRequest,
        queued_by: Uuid,
    ) -> Result<EmailLogEntry, EdgeError> {
        let org_id = self.config().org_id;
        let subject = request.subject.trim().to_string();
        if subject.is_empty() || subject.chars().count() > MAX_EMAIL_SUBJECT_CHARS {
            return Err(EdgeError::InvalidInput(format!(
                "subject must be 1..={MAX_EMAIL_SUBJECT_CHARS} characters"
            )));
        }
        let body = request.body.trim().to_string();
        if body.is_empty() || body.chars().count() > MAX_EMAIL_BODY_CHARS {
            return Err(EdgeError::InvalidInput(format!(
                "body must be 1..={MAX_EMAIL_BODY_CHARS} characters"
            )));
        }
        let attachment_type = request
            .attachment_type
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or("none")
            .to_ascii_lowercase();
        if !matches!(attachment_type.as_str(), "invoice" | "statement" | "none") {
            return Err(EdgeError::InvalidInput(format!(
                "attachment_type must be invoice, statement or none, got {attachment_type:?}"
            )));
        }
        let mut attachment_ref = request
            .attachment_ref
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_string);
        let mut customer_id = request.customer_id;
        let transaction_id = request.transaction_id;

        // Transaction context: org-checked, and the customer
        // (when both are named) must be the transaction's.
        if let Some(tx_id) = transaction_id {
            let tx = rp_db::get_transaction(self.pool(), tx_id).await?;
            if tx.org_id != org_id {
                return Err(EdgeError::NotFound(format!("transaction {tx_id}")));
            }
            match (customer_id, tx.customer_id) {
                (Some(named), Some(actual)) if named != actual => {
                    return Err(EdgeError::InvalidInput(
                        "customer_id does not match the transaction's customer".to_string(),
                    ));
                }
                (None, actual) => customer_id = actual,
                _ => {}
            }
            if attachment_type == "invoice" {
                match &attachment_ref {
                    Some(named) if *named != tx.doc_number => {
                        return Err(EdgeError::InvalidInput(format!(
                            "attachment_ref {named:?} does not match invoice {}",
                            tx.doc_number
                        )));
                    }
                    _ => attachment_ref = Some(tx.doc_number.clone()),
                }
            }
        }
        if attachment_type == "invoice" && transaction_id.is_none() {
            return Err(EdgeError::InvalidInput(
                "an invoice email needs transaction_id".to_string(),
            ));
        }

        // Customer context: org-checked; the recipient
        // defaults to the email on file.
        let customer = match customer_id {
            Some(id) => Some(self.customer_in_org(id).await?),
            None => None,
        };
        if attachment_type == "statement" {
            let Some(customer) = &customer else {
                return Err(EdgeError::InvalidInput(
                    "a statement email needs customer_id".to_string(),
                ));
            };
            let Some(period) = attachment_ref.as_deref() else {
                return Err(EdgeError::InvalidInput(
                    "a statement email needs attachment_ref (statement period YYYY-MM)".to_string(),
                ));
            };
            let (start, end) = rp_reports::parse_statement_period(period).map_err(|_| {
                EdgeError::InvalidInput(format!(
                    "attachment_ref must be a statement period YYYY-MM, got {period:?}"
                ))
            })?;
            // Queue only a statement that exists: a missing
            // frozen row would fail every send attempt.
            if rp_db::get_statement(self.pool(), customer.id, start, end)
                .await?
                .is_none()
            {
                return Err(EdgeError::InvalidInput(format!(
                    "no statement for this customer in period {period} — run the batch first"
                )));
            }
        }
        if attachment_type == "none" && attachment_ref.is_some() {
            return Err(EdgeError::InvalidInput(
                "attachment_ref needs an attachment_type of invoice or statement".to_string(),
            ));
        }

        let recipient = match request
            .recipient
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            Some(named) => validate_recipient(named)?,
            None => match customer
                .as_ref()
                .and_then(|c| c.email.as_deref())
                .map(str::trim)
                .filter(|e| !e.is_empty())
            {
                Some(on_file) => validate_recipient(on_file)?,
                None => {
                    return Err(EdgeError::InvalidInput(
                        "no recipient given and no email address on file for this customer"
                            .to_string(),
                    ));
                }
            },
        };

        let entry = EmailLogEntry {
            id: Uuid::now_v7(),
            org_id,
            store_id: Some(self.config().store_id),
            customer_id,
            transaction_id,
            recipient,
            subject,
            body,
            attachment_type,
            attachment_ref,
            attachment_file_name: None,
            status: "queued".to_string(),
            error: None,
            attempts: 0,
            queued_by: Some(queued_by),
            created_at: Utc::now(),
            last_attempt_at: None,
            sent_at: None,
        };
        rp_db::insert_email_log(self.pool(), &entry).await?;

        // Immediate attempt when SMTP is configured; the
        // row carries the real outcome either way.
        let Some(config) = self.smtp_config().await? else {
            return Ok(rp_db::note_email_log_queued(
                self.pool(),
                entry.id,
                SMTP_NOT_CONFIGURED_NOTE,
            )
            .await?);
        };
        let transport = match rp_mail::LettreTransport::new(&config) {
            Ok(transport) => transport,
            Err(err) => {
                return Ok(
                    rp_db::mark_email_log_failed(self.pool(), entry.id, &err.to_string()).await?,
                );
            }
        };
        let attachment = match rp_mail::resolve_email_log_attachment(
            self.pool(),
            org_id,
            self.config().store_id,
            self.currency(),
            &self.config().store_name,
            &entry,
        )
        .await
        {
            Ok(attachment) => attachment,
            Err(reason) => {
                return Ok(rp_db::mark_email_log_failed(self.pool(), entry.id, &reason).await?);
            }
        };
        Ok(rp_mail::send_email_log_entry(self.pool(), &entry, &transport, attachment).await?)
    }

    /// Sent-log rows for this org, newest first, optionally
    /// narrowed to one customer / transaction.
    pub async fn list_email_log(
        &self,
        customer_id: Option<Uuid>,
        transaction_id: Option<Uuid>,
        limit: Option<i64>,
    ) -> Result<Vec<EmailLogEntry>, EdgeError> {
        Ok(rp_db::list_email_log(
            self.pool(),
            self.config().org_id,
            customer_id,
            transaction_id,
            limit,
        )
        .await?)
    }

    /// Send every deliverable (`queued` + `failed`) sent-log
    /// row now. With no SMTP configured the summary reports
    /// `smtp_configured: false` and the queue is left
    /// untouched (queued rows get the not-configured note;
    /// failed rows keep their real failure reason) — the
    /// same contract as the file-outbox send.
    pub async fn send_queued_email_log(&self) -> Result<EmailLogSendSummary, EdgeError> {
        let org_id = self.config().org_id;
        let Some(config) = self.smtp_config().await? else {
            let deliverable = rp_db::list_deliverable_email_log(
                self.pool(),
                org_id,
                Some(self.config().store_id),
            )
            .await?;
            for entry in deliverable.iter().filter(|e| e.status == "queued") {
                rp_db::note_email_log_queued(self.pool(), entry.id, SMTP_NOT_CONFIGURED_NOTE)
                    .await?;
            }
            return Ok(EmailLogSendSummary {
                smtp_configured: false,
                total: deliverable.len(),
                sent: 0,
                failed: Vec::new(),
            });
        };
        let transport = rp_mail::LettreTransport::new(&config)?;
        let pool = self.pool().clone();
        let store_id = self.config().store_id;
        let currency = self.currency();
        let store_name = self.config().store_name.clone();
        Ok(rp_mail::send_queued_email_log(
            self.pool(),
            org_id,
            Some(store_id),
            &transport,
            |entry| {
                let pool = pool.clone();
                let store_name = store_name.clone();
                let entry = entry.clone();
                async move {
                    rp_mail::resolve_email_log_attachment(
                        &pool,
                        org_id,
                        store_id,
                        currency,
                        &store_name,
                        &entry,
                    )
                    .await
                }
            },
        )
        .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipient_shape_is_checked() {
        assert_eq!(
            validate_recipient("  a@example.com ").unwrap(),
            "a@example.com"
        );
        for bad in [
            "",
            "not-an-email",
            "a@b",
            "a b@example.com",
            "@example.com",
            "a@.example.com",
            "a@example.com.",
            "a@b@example.com",
        ] {
            assert!(validate_recipient(bad).is_err(), "{bad}");
        }
    }
}
