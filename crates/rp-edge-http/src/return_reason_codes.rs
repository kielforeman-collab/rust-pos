//! Return reason codes + voided/duplicate report handlers
//! (Wave 7 #27).
//!
//! * `GET /pos/return-reason-codes` — the till pick list
//!   (active codes; `?include_inactive=true` also lists retired
//!   ones for the management screen). `PosCheckout`, like the
//!   return endpoint itself. Listing seeds the generic defaults
//!   for a fresh org.
//! * `POST /admin/return-reason-codes` +
//!   `POST /admin/return-reason-codes/{id}` — create / update
//!   (retire is `active: false`; no delete). `PricingManage`
//!   (Manager / Admin), like promotions.
//! * `GET /bi/voided-orders?from=&to=&store_id=&format=json|csv`
//!   — voided transactions with the void actor from the audit
//!   trail. `ReportView`, with the other BI reports.
//! * `GET /bi/duplicate-invoices?from=&to=&store_id=&format=json|csv`
//!   — suspected duplicate completed sales (same doc number, or
//!   same customer/day/amount). `ReportView`.
//!
//! Report ranges default to month-to-date (UTC), like the sales
//! reports; a malformed or reversed range is a 400.

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use chrono::{Datelike, NaiveDate};
use rp_auth_http::AuthSession;
use rp_db::ReturnReasonCode;
use rp_db::audit::action;
use serde::Deserialize;
use uuid::Uuid;

use super::spiffs::IncludeInactiveQuery;
use super::{ErrorResponse, HandlerResult, audit, err_response, store_or_default};
use rp_edge::edge::Edge;
use rp_edge::return_reason_codes::{CreateReturnReasonCodeRequest, UpdateReturnReasonCodeRequest};

pub(super) async fn list_return_reason_codes(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<ReturnReasonCode>> {
    edge.list_return_reason_codes(query.include_inactive.unwrap_or(false))
        .await
        .map(Json)
        .map_err(err_response)
}

fn reason_code_audit_json(code: &ReturnReasonCode) -> serde_json::Value {
    serde_json::json!({
        "code": code.code,
        "name": code.name,
        "active": code.active,
        "sort_order": code.sort_order,
    })
}

pub(super) async fn create_return_reason_code(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(req): Json<CreateReturnReasonCodeRequest>,
) -> HandlerResult<ReturnReasonCode> {
    let code = edge
        .create_return_reason_code(req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "return_reason_code",
            code.id.to_string(),
        )
        .reason("return_reason_code_create")
        .after(reason_code_audit_json(&code)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(code))
}

pub(super) async fn update_return_reason_code(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateReturnReasonCodeRequest>,
) -> HandlerResult<ReturnReasonCode> {
    let code = edge
        .update_return_reason_code(id, req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "return_reason_code",
            code.id.to_string(),
        )
        .reason("return_reason_code_update")
        .after(reason_code_audit_json(&code)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(code))
}

#[derive(Debug, Deserialize)]
pub struct VoidedDuplicatesQuery {
    pub store_id: Option<Uuid>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub format: Option<String>,
}

fn bad_request(error: String) -> (StatusCode, Json<ErrorResponse>) {
    (StatusCode::BAD_REQUEST, Json(ErrorResponse { error }))
}

/// `?from=&to=` as `YYYY-MM-DD`, defaulting to month-to-date. A
/// malformed or reversed range is a 400, not a silent default.
fn report_range(
    query: &VoidedDuplicatesQuery,
) -> Result<(NaiveDate, NaiveDate), (StatusCode, Json<ErrorResponse>)> {
    let today = chrono::Utc::now().date_naive();
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let parse = |label: &str, text: &Option<String>, default: NaiveDate| match text {
        None => Ok(default),
        Some(text) => NaiveDate::from_str(text)
            .map_err(|_| bad_request(format!("{label} must be YYYY-MM-DD, got {text:?}"))),
    };
    let from = parse("from", &query.from, month_start)?;
    let to = parse("to", &query.to, today)?;
    if from > to {
        return Err(bad_request(format!("from {from} is after to {to}")));
    }
    Ok((from, to))
}

fn report_response(
    format: Option<&str>,
    csv_filename: String,
    csv: String,
    json_body: String,
) -> axum::response::Response {
    match format {
        Some("csv") => axum::response::Response::builder()
            .header("content-type", "text/csv")
            .header(
                "content-disposition",
                format!("attachment; filename=\"{csv_filename}\""),
            )
            .body(axum::body::Body::from(csv))
            .unwrap(),
        _ => axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(json_body))
            .unwrap(),
    }
}

/// `GET /bi/voided-orders?from=&to=&store_id=` — voided
/// transactions in the range with the void actor from the audit
/// trail (Wave 7 #27). `format=csv` downloads the list as CSV.
pub(super) async fn bi_voided_orders(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<VoidedDuplicatesQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let (from, to) = report_range(&query)?;
    let report = edge
        .voided_orders_report(store_or_default(&edge, query.store_id), from, to)
        .await
        .map_err(err_response)?;
    Ok(report_response(
        query.format.as_deref(),
        format!("voided-orders-{from}-{to}.csv"),
        rp_reports::render_voided_orders_csv(&report),
        serde_json::to_string(&report).unwrap(),
    ))
}

/// `GET /bi/duplicate-invoices?from=&to=&store_id=` — suspected
/// duplicate completed sales in the range (Wave 7 #27).
/// `format=csv` downloads one row per grouped transaction.
pub(super) async fn bi_duplicate_invoices(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<VoidedDuplicatesQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let (from, to) = report_range(&query)?;
    let report = edge
        .duplicate_invoices_report(store_or_default(&edge, query.store_id), from, to)
        .await
        .map_err(err_response)?;
    Ok(report_response(
        query.format.as_deref(),
        format!("duplicate-invoices-{from}-{to}.csv"),
        rp_reports::render_duplicate_invoices_csv(&report),
        serde_json::to_string(&report).unwrap(),
    ))
}
