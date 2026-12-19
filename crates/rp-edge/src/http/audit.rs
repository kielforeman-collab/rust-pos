//! User log / audit trail (Wave 6 #22): the HTTP-side hook helper
//! plus the Admin-only viewer.
//!
//! Every POS choke point handler calls [`record`] after its
//! action succeeds, with the actor taken from the session
//! (`Extension<AuthSession>`) — never from the request body, so
//! a body-supplied `cashier_id` / `actor_user_id` cannot spoof
//! attribution. Login/logout/override are hooked one layer down
//! in `rp-db` (they funnel through the login services on both
//! the edge and HQ surfaces).
//!
//! An audit-write failure is returned as an error rather than
//! swallowed: a silently missing audit row is worse than a
//! visible failure. The underlying action has already applied
//! at that point (these handlers are not one DB transaction),
//! so a retry may repeat it — the same trade-off the existing
//! post-commit side effects (receipt print, sync outbox) make,
//! and the failure mode is a broken database, not a race.
//!
//! Viewer: `GET /admin/audit-logs?actor_user_id=&action=&
//! entity_type=&entity_id=&from=&to=&limit=` — Admin only
//! (`SystemAdmin`, wired in `http/mod.rs`); Cashier and Manager
//! both get 403. `from`/`to` accept `YYYY-MM-DD` (whole UTC
//! days, `to` inclusive) or a full RFC 3339 instant (`to`
//! exclusive at instant precision).

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use rp_auth_http::AuthSession;
use rp_db::{AuditLogEntry, AuditLogFilter, NewAuditLog};
use serde::Deserialize;
use uuid::Uuid;

use super::{ErrorResponse, HandlerResult, err_response};
use crate::edge::Edge;
use crate::error::EdgeError;

/// Append one audit row for a completed choke-point action.
/// `entry` is built by the caller with
/// [`NewAuditLog::new`]`(org, auth.user_id, …)` — use
/// [`entry`] below so the org/store/actor wiring cannot drift.
pub(super) async fn record(edge: &Edge, entry: NewAuditLog) -> Result<(), EdgeError> {
    rp_db::record_audit_log(edge.pool(), &entry).await?;
    Ok(())
}

/// Start an audit entry for this edge + session actor, stamped
/// with the edge's org and store.
pub(super) fn entry(
    edge: &Edge,
    auth: &AuthSession,
    action: &str,
    entity_type: &str,
    entity_id: impl Into<String>,
) -> NewAuditLog {
    NewAuditLog::new(
        edge.config().org_id,
        auth.user_id,
        action,
        entity_type,
        entity_id,
    )
    .store(edge.config().store_id)
}

/// Viewer query. All filters optional; unknown actions/entities
/// simply match nothing.
#[derive(Debug, Deserialize)]
pub struct AuditLogsQuery {
    pub actor_user_id: Option<Uuid>,
    pub action: Option<String>,
    pub entity_type: Option<String>,
    pub entity_id: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<i64>,
}

fn bad_request(error: String) -> (StatusCode, Json<ErrorResponse>) {
    (StatusCode::BAD_REQUEST, Json(ErrorResponse { error }))
}

/// Parse a `from`/`to` bound: `YYYY-MM-DD` expands to the UTC
/// day start (for `to`, the *next* day start, so the named day
/// is fully included); anything else must be RFC 3339.
fn parse_bound(
    text: &str,
    is_to: bool,
    field: &str,
) -> Result<DateTime<Utc>, (StatusCode, Json<ErrorResponse>)> {
    if let Ok(date) = NaiveDate::from_str(text) {
        let date = if is_to {
            date.succ_opt()
                .ok_or_else(|| bad_request(format!("{field} date out of range: {text:?}")))?
        } else {
            date
        };
        return Ok(Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).expect("midnight exists")));
    }
    DateTime::parse_from_rfc3339(text)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| {
            bad_request(format!(
                "{field} must be YYYY-MM-DD or RFC 3339, got {text:?}"
            ))
        })
}

pub(super) async fn list_audit_logs(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<AuditLogsQuery>,
) -> HandlerResult<Vec<AuditLogEntry>> {
    let filter = AuditLogFilter {
        actor_user_id: query.actor_user_id,
        action: query.action.filter(|a| !a.trim().is_empty()),
        entity_type: query.entity_type.filter(|e| !e.trim().is_empty()),
        entity_id: query.entity_id.filter(|e| !e.trim().is_empty()),
        from: query
            .from
            .as_deref()
            .map(|text| parse_bound(text, false, "from"))
            .transpose()?,
        to: query
            .to
            .as_deref()
            .map(|text| parse_bound(text, true, "to"))
            .transpose()?,
        limit: query.limit,
    };
    rp_db::list_audit_logs(edge.pool(), edge.config().org_id, &filter)
        .await
        .map(Json)
        .map_err(EdgeError::from)
        .map_err(err_response)
}
