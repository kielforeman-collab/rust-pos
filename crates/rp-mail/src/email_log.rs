//! Sending the in-app email sent log (Wave 8 #19;
//! `rp_db::EmailLogEntry`, migration `0039`).
//!
//! The DB counterpart of [`crate::send_queued_mail`] (the
//! file outbox for scheduled reports): every `queued` row
//! is sent and every `failed` row retried through a
//! [`MailTransport`], and the row's status is updated to
//! the real outcome — `sent` only after the transport
//! accepts the message, `failed` with the reason otherwise.
//! Nothing is marked sent that was not sent.
//!
//! Attachment bytes are resolved by the caller per row
//! (the statement PDF renders through `rp-reports`'
//! frozen-statement infra; an invoice email has no PDF
//! renderer and resolves to no attachment — the compose UI
//! labels that limit). A resolver failure marks the row
//! `failed` with the reason rather than sending the email
//! silently without its attachment.
//!
//! Callers: the edge compose/send-queued endpoints and the
//! `rp-jobs` `send-queued-mail` job. When SMTP is not
//! configured the caller does not call this at all — rows
//! stay `queued` with the not-configured note
//! (`rp_db::note_email_log_queued`).

use serde::Serialize;
use uuid::Uuid;

use crate::{MailAttachment, MailError, MailTransport, OutgoingMail};

/// One sent-log delivery that failed in this run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedEmailLogDelivery {
    pub id: Uuid,
    pub recipient: String,
    pub reason: String,
}

/// The outcome of one [`send_queued_email_log`] run over
/// the deliverable (`queued` + `failed`) rows.
/// `smtp_configured` mirrors the file-outbox summary: a
/// caller with no SMTP reports `false` with the queue
/// untouched instead of calling the sender.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmailLogSendSummary {
    pub smtp_configured: bool,
    pub total: usize,
    pub sent: usize,
    pub failed: Vec<FailedEmailLogDelivery>,
}

/// Resolve one row's attachment bytes at send time — the
/// resolver both senders (edge endpoint, `rp-jobs` job)
/// pass to [`send_queued_email_log`]:
///
/// * `statement` — the frozen statement PDF for
///   `attachment_ref` (`YYYY-MM`), rendered through the
///   existing Typst infra (`rp_reports::frozen_statement_pdf`,
///   the same document the download endpoint serves). A
///   missing frozen statement or Typst binary is an error,
///   so the row is marked `failed` with the reason instead
///   of going out without its statement.
/// * `invoice` / `none` — no attachment. There is no
///   invoice PDF renderer; the invoice details ride in the
///   composed body and the UI labels that limit.
pub async fn resolve_email_log_attachment(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    currency: rp_domain::Currency,
    fallback_name: &str,
    entry: &rp_db::EmailLogEntry,
) -> Result<Option<MailAttachment>, String> {
    match entry.attachment_type.as_str() {
        "statement" => {
            let customer_id = entry
                .customer_id
                .ok_or_else(|| "statement email has no customer".to_string())?;
            let period = entry
                .attachment_ref
                .as_deref()
                .ok_or_else(|| "statement email has no statement period".to_string())?;
            let (bytes, _sha256, file_name) = rp_reports::frozen_statement_pdf(
                pool,
                org_id,
                store_id,
                customer_id,
                period,
                currency,
                fallback_name,
            )
            .await
            .map_err(|err| format!("statement PDF attachment failed: {err}"))?;
            Ok(Some(MailAttachment {
                content_type: MailAttachment::content_type_for(&file_name),
                file_name,
                bytes,
            }))
        }
        "invoice" | "none" => Ok(None),
        other => Err(format!("unknown attachment_type {other:?}")),
    }
}

/// Send one sent-log row through `transport` with the
/// already-resolved attachment (if any) and record the real
/// outcome on the row, returning the updated row. A
/// transport failure marks the row `failed` with the reason
/// and still returns `Ok` — the failure is the row's
/// status, not the caller's error. Only a failure to record
/// the outcome is an `Err` (the send may have happened
/// unrecorded; silently continuing would risk a double-send
/// on retry).
pub async fn send_email_log_entry(
    pool: &rp_db::AnyPool,
    entry: &rp_db::EmailLogEntry,
    transport: &impl MailTransport,
    attachment: Option<MailAttachment>,
) -> Result<rp_db::EmailLogEntry, MailError> {
    let attachment_file_name = attachment.as_ref().map(|a| a.file_name.clone());
    let mail = OutgoingMail {
        to: entry.recipient.clone(),
        subject: entry.subject.clone(),
        body: entry.body.clone(),
        attachments: attachment.into_iter().collect(),
    };
    match transport.send(&mail).await {
        Ok(()) => {
            Ok(rp_db::mark_email_log_sent(pool, entry.id, attachment_file_name.as_deref()).await?)
        }
        Err(err) => Ok(rp_db::mark_email_log_failed(pool, entry.id, &err.to_string()).await?),
    }
}

/// Send every deliverable (`queued` + `failed`) sent-log
/// row for one store (the sent log syncs between stores;
/// only the composing store sends — see
/// `rp_db::list_deliverable_email_log`), oldest first,
/// resolving each row's
/// attachment through `resolve_attachment`. A resolver
/// error marks that row `failed` with the reason and the
/// run continues; a failure to record an outcome aborts
/// the run (see [`send_email_log_entry`]).
pub async fn send_queued_email_log<F, Fut>(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    transport: &impl MailTransport,
    resolve_attachment: F,
) -> Result<EmailLogSendSummary, MailError>
where
    F: Fn(&rp_db::EmailLogEntry) -> Fut,
    Fut: std::future::Future<Output = Result<Option<MailAttachment>, String>>,
{
    let deliverable = rp_db::list_deliverable_email_log(pool, org_id, store_id).await?;
    let mut summary = EmailLogSendSummary {
        smtp_configured: true,
        total: deliverable.len(),
        sent: 0,
        failed: Vec::new(),
    };
    for entry in &deliverable {
        let attachment = match resolve_attachment(entry).await {
            Ok(attachment) => attachment,
            Err(reason) => {
                rp_db::mark_email_log_failed(pool, entry.id, &reason).await?;
                summary.failed.push(FailedEmailLogDelivery {
                    id: entry.id,
                    recipient: entry.recipient.clone(),
                    reason,
                });
                continue;
            }
        };
        let updated = send_email_log_entry(pool, entry, transport, attachment).await?;
        if updated.status == "sent" {
            summary.sent += 1;
        } else {
            summary.failed.push(FailedEmailLogDelivery {
                id: entry.id,
                recipient: entry.recipient.clone(),
                reason: updated.error.clone().unwrap_or_default(),
            });
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Default)]
    struct StubTransport {
        sent: Arc<Mutex<Vec<OutgoingMail>>>,
        fail_with: Option<String>,
    }

    impl MailTransport for StubTransport {
        async fn send(&self, mail: &OutgoingMail) -> Result<(), MailError> {
            if let Some(reason) = &self.fail_with {
                return Err(MailError::Transport(reason.clone()));
            }
            self.sent.lock().unwrap().push(mail.clone());
            Ok(())
        }
    }

    async fn test_pool() -> rp_db::AnyPool {
        let pool = rp_db::connect("sqlite::memory:").await.unwrap();
        rp_db::migrate(&pool, rp_db::Dialect::Sqlite).await.unwrap();
        pool
    }

    fn entry(org_id: Uuid, recipient: &str, attachment_type: &str) -> rp_db::EmailLogEntry {
        rp_db::EmailLogEntry {
            id: Uuid::now_v7(),
            org_id,
            store_id: None,
            customer_id: None,
            transaction_id: None,
            recipient: recipient.to_string(),
            subject: "Statement 2026-11".to_string(),
            body: "Closing balance: $10.00".to_string(),
            attachment_type: attachment_type.to_string(),
            attachment_ref: Some("2026-11".to_string()),
            attachment_file_name: None,
            status: "queued".to_string(),
            error: None,
            attempts: 0,
            queued_by: None,
            created_at: chrono::Utc::now(),
            last_attempt_at: None,
            sent_at: None,
        }
    }

    #[tokio::test]
    async fn queued_rows_send_with_attachment_and_mark_sent() {
        let pool = test_pool().await;
        let org_id = Uuid::now_v7();
        let stmt = entry(org_id, "a@example.com", "statement");
        let plain = entry(org_id, "b@example.com", "none");
        for e in [&stmt, &plain] {
            rp_db::insert_email_log(&pool, e).await.unwrap();
        }
        let stub = StubTransport::default();
        let summary = send_queued_email_log(&pool, org_id, None, &stub, |entry| {
            let attachment = (entry.attachment_type == "statement").then(|| MailAttachment {
                file_name: "CUST-1-2026-11.pdf".to_string(),
                content_type: "application/pdf",
                bytes: b"%PDF-1.4 fake".to_vec(),
            });
            async move { Ok(attachment) }
        })
        .await
        .unwrap();
        assert_eq!(summary.total, 2);
        assert_eq!(summary.sent, 2);
        assert!(summary.failed.is_empty());
        {
            let sent = stub.sent.lock().unwrap();
            assert_eq!(sent.len(), 2);
            assert_eq!(sent[0].attachments.len(), 1);
            assert_eq!(sent[0].attachments[0].file_name, "CUST-1-2026-11.pdf");
            assert!(sent[1].attachments.is_empty());
        }
        let logged = rp_db::get_email_log(&pool, stmt.id).await.unwrap();
        assert_eq!(logged.status, "sent");
        assert!(logged.sent_at.is_some());
        assert_eq!(
            logged.attachment_file_name.as_deref(),
            Some("CUST-1-2026-11.pdf")
        );
        // A second run has nothing deliverable — no double-send.
        let summary = send_queued_email_log(&pool, org_id, None, &stub, |_| async { Ok(None) })
            .await
            .unwrap();
        assert_eq!(summary.total, 0);
        assert_eq!(stub.sent.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn failures_mark_failed_with_reason_and_retry() {
        let pool = test_pool().await;
        let org_id = Uuid::now_v7();
        let row = entry(org_id, "a@example.com", "statement");
        rp_db::insert_email_log(&pool, &row).await.unwrap();

        // Attachment resolution failure: failed, never sent
        // without its attachment.
        let stub = StubTransport::default();
        let summary = send_queued_email_log(&pool, org_id, None, &stub, |_| async {
            Err("no typst binary found".to_string())
        })
        .await
        .unwrap();
        assert_eq!(summary.sent, 0);
        assert_eq!(summary.failed.len(), 1);
        assert!(summary.failed[0].reason.contains("typst"));
        assert!(stub.sent.lock().unwrap().is_empty());
        let logged = rp_db::get_email_log(&pool, row.id).await.unwrap();
        assert_eq!(logged.status, "failed");
        assert_eq!(logged.attempts, 1);
        assert_eq!(logged.sent_at, None);

        // Transport failure on retry: still failed, reason kept.
        let refusing = StubTransport {
            fail_with: Some("550 relay refused".to_string()),
            ..Default::default()
        };
        let summary = send_queued_email_log(&pool, org_id, None, &refusing, |_| async { Ok(None) })
            .await
            .unwrap();
        assert_eq!(summary.failed.len(), 1);
        let logged = rp_db::get_email_log(&pool, row.id).await.unwrap();
        assert_eq!(logged.status, "failed");
        assert_eq!(logged.attempts, 2);
        assert!(
            logged
                .error
                .as_deref()
                .unwrap()
                .contains("550 relay refused")
        );

        // Working transport on the next retry: sent.
        let summary = send_queued_email_log(&pool, org_id, None, &stub, |_| async { Ok(None) })
            .await
            .unwrap();
        assert_eq!(summary.sent, 1);
        let logged = rp_db::get_email_log(&pool, row.id).await.unwrap();
        assert_eq!(logged.status, "sent");
        assert_eq!(logged.attempts, 3);
        assert_eq!(logged.error, None);
    }

    #[tokio::test]
    async fn other_stores_synced_rows_are_not_sent_here() {
        // The sent log syncs between edges through HQ; only
        // the composing store may send its rows, or every
        // store would mail every other store's queue.
        let pool = test_pool().await;
        let org_id = Uuid::now_v7();
        let mine = Uuid::now_v7();
        let theirs = Uuid::now_v7();
        let mut own = entry(org_id, "own@example.com", "none");
        own.store_id = Some(mine);
        let mut foreign = entry(org_id, "foreign@example.com", "none");
        foreign.store_id = Some(theirs);
        for e in [&own, &foreign] {
            rp_db::insert_email_log(&pool, e).await.unwrap();
        }
        let stub = StubTransport::default();
        let summary =
            send_queued_email_log(&pool, org_id, Some(mine), &stub, |_| async { Ok(None) })
                .await
                .unwrap();
        assert_eq!(summary.total, 1);
        assert_eq!(summary.sent, 1);
        assert_eq!(stub.sent.lock().unwrap().len(), 1);
        assert_eq!(
            rp_db::get_email_log(&pool, foreign.id)
                .await
                .unwrap()
                .status,
            "queued",
            "the other store's row stays queued for its own sender"
        );
    }
}
