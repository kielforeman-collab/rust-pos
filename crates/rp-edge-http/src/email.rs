//! In-app email handlers (Wave 8 #19): compose/queue, the
//! sent log, and send-queued. Gated `CustomerManage` or
//! `ArView` in the router (the invoice screen is a till /
//! customer screen; the statement screen is AR) — Warehouse,
//! Driver and portal sessions get 403.
//!
//! Queueing and send-queued are audited with the session
//! actor; the audit after-json records the recipient,
//! attachment type/ref and the row's real status after any
//! immediate attempt — never a claimed send.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Query, State};
use axum::http::StatusCode;
use rp_auth_http::AuthSession;
use rp_db::EmailLogEntry;
use rp_db::audit::action;
use rp_mail::EmailLogSendSummary;
use serde::Deserialize;
use uuid::Uuid;

use super::{ErrorResponse, HandlerResult, audit, err_response};
use rp_edge::edge::Edge;
use rp_edge::email::QueueEmailRequest;

/// `POST /pos/email/queue` — compose + queue one email.
/// Returns the sent-log row with its real status: `sent`
/// only when the transport accepted it, `failed` with the
/// reason, or `queued` with the SMTP-not-configured note.
pub(super) async fn queue_email(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(body): Json<QueueEmailRequest>,
) -> HandlerResult<EmailLogEntry> {
    let entry = edge
        .queue_email(body, auth.user_id)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::EMAIL_QUEUED,
            "email_sent_log",
            entry.id.to_string(),
        )
        .after(serde_json::json!({
            "recipient": entry.recipient,
            "subject": entry.subject,
            "customer_id": entry.customer_id,
            "transaction_id": entry.transaction_id,
            "attachment_type": entry.attachment_type,
            "attachment_ref": entry.attachment_ref,
            "attachment_file_name": entry.attachment_file_name,
            "status": entry.status,
            "error": entry.error,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(entry))
}

#[derive(Debug, Deserialize)]
pub struct EmailLogQuery {
    pub customer_id: Option<Uuid>,
    pub transaction_id: Option<Uuid>,
    pub limit: Option<i64>,
}

/// `GET /pos/email/log?customer_id=&transaction_id=&limit=`
/// — sent-log rows, newest first.
pub(super) async fn list_email_log(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<EmailLogQuery>,
) -> Result<Json<Vec<EmailLogEntry>>, (StatusCode, Json<ErrorResponse>)> {
    edge.list_email_log(query.customer_id, query.transaction_id, query.limit)
        .await
        .map(Json)
        .map_err(err_response)
}

/// `POST /pos/email/send-queued` — send/retry every queued
/// and failed sent-log row. With no SMTP configured the
/// summary reports `smtp_configured: false` and the queue
/// is left untouched.
pub(super) async fn send_queued_email_log(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
) -> HandlerResult<EmailLogSendSummary> {
    let summary = edge.send_queued_email_log().await.map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::EMAIL_SEND_QUEUED,
            "email_sent_log",
            edge.config().org_id.to_string(),
        )
        .after(serde_json::json!({
            "smtp_configured": summary.smtp_configured,
            "total": summary.total,
            "sent": summary.sent,
            "failed": summary.failed.len(),
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(summary))
}
