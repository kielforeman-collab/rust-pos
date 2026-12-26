//! Spiffs and commission handlers (idea #1, Dec 2, 2026).
//!
//! * `GET /pos/spiffs/salespeople` — active reps (till picker);
//!   `?include_inactive=true` lists everyone, Manager/Admin only.
//! * `POST /pos/spiffs/salespeople` + `POST
//!   /pos/spiffs/salespeople/{id}` — create / update a rep
//!   (`PricingManage`).
//! * `GET /pos/spiffs/rules` — spiff rules with participants;
//!   `?include_inactive=true` lists everyone.
//! * `POST /pos/spiffs/rules` + `POST /pos/spiffs/rules/{id}` —
//!   create / update a rule (`PricingManage`).
//! * `GET /pos/spiffs/accruals?salesperson_id=&status=` — the
//!   spiff inquiry list (`ReportView`).
//! * `GET /pos/commission/report?store_id=&start=&end=` — per-rep
//!   commission for a period (`ReportView`; defaults to the month
//!   to date).
//! * `POST /pos/commission/pay` — record a commission payment
//!   (`ArPayment`).

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{Datelike, NaiveDate, Utc};
use serde::Deserialize;
use uuid::Uuid;

use super::{ErrorResponse, HandlerResult, err_response, json_or_csv, store_or_default};
use rp_db::{Salesperson, SpiffAccrual};
use rp_edge::edge::Edge;
use rp_edge::spiffs::{
    CommissionReport, CreateSalespersonRequest, CreateSpiffRequest, PayCommissionRequest,
    PayCommissionResponse, SpiffRuleView, UpdateSalespersonRequest, UpdateSpiffRequest,
};

#[derive(Debug, Deserialize)]
pub struct IncludeInactiveQuery {
    pub include_inactive: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct AccrualsQuery {
    pub salesperson_id: Option<Uuid>,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CommissionReportQuery {
    pub store_id: Option<Uuid>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub format: Option<String>,
}

fn date_or_400(
    label: &str,
    text: &Option<String>,
    default: NaiveDate,
) -> Result<NaiveDate, (StatusCode, Json<ErrorResponse>)> {
    match text {
        None => Ok(default),
        Some(text) => NaiveDate::from_str(text).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: format!("{label} must be YYYY-MM-DD, got {text:?}"),
                }),
            )
        }),
    }
}

pub(super) async fn list_salespeople(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<Salesperson>> {
    let include_inactive = query.include_inactive.unwrap_or(false);
    edge.list_salespeople(include_inactive)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn create_salesperson(
    State(edge): State<Arc<Edge>>,
    Json(req): Json<CreateSalespersonRequest>,
) -> HandlerResult<Salesperson> {
    edge.create_salesperson(req)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn update_salesperson(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateSalespersonRequest>,
) -> HandlerResult<Salesperson> {
    edge.update_salesperson(id, req)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn list_spiffs(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<SpiffRuleView>> {
    let include_inactive = query.include_inactive.unwrap_or(false);
    edge.list_spiffs(include_inactive)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn create_spiff(
    State(edge): State<Arc<Edge>>,
    Json(req): Json<CreateSpiffRequest>,
) -> HandlerResult<SpiffRuleView> {
    edge.create_spiff(req).await.map(Json).map_err(err_response)
}

pub(super) async fn update_spiff(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateSpiffRequest>,
) -> HandlerResult<SpiffRuleView> {
    edge.update_spiff(id, req)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn list_accruals(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<AccrualsQuery>,
) -> HandlerResult<Vec<SpiffAccrual>> {
    if let Some(status) = &query.status {
        if !["accrued", "paid", "voided"].contains(&status.as_str()) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: format!("status must be accrued, paid or voided, got {status:?}"),
                }),
            ));
        }
    }
    edge.list_spiff_accruals(query.salesperson_id, query.status)
        .await
        .map(Json)
        .map_err(err_response)
}

/// Commission report as CSV: one row per rep plus a `TOTAL`
/// row; the by-customer detail stays in the JSON.
fn render_commission_csv(report: &CommissionReport) -> String {
    let mut out = String::from(
        "salesperson_id,display_name,commission_rate_pct,net_sales,commission_due,spiffs_accrued,spiffs_paid,paid_total,unpaid\n",
    );
    let mut totals = [rust_decimal::Decimal::ZERO; 6];
    for row in &report.rows {
        for (index, value) in [
            row.net_sales,
            row.commission_due,
            row.spiffs_accrued,
            row.spiffs_paid,
            row.paid_total,
            row.unpaid,
        ]
        .into_iter()
        .enumerate()
        {
            totals[index] += value;
        }
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            row.salesperson_id,
            rp_reports::csv_field(&row.display_name),
            row.commission_rate_pct,
            row.net_sales,
            row.commission_due,
            row.spiffs_accrued,
            row.spiffs_paid,
            row.paid_total,
            row.unpaid,
        ));
    }
    out.push_str(&format!(
        ",TOTAL,,{},{},{},{},{},{}\n",
        totals[0], totals[1], totals[2], totals[3], totals[4], totals[5]
    ));
    out
}

pub(super) async fn commission_report(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<CommissionReportQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = Utc::now().date_naive();
    let default_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let start = date_or_400("start", &query.start, default_start)?;
    let end = date_or_400("end", &query.end, today)?;
    let store_id = store_or_default(&edge, query.store_id);
    let report = edge
        .commission_report(store_id, start, end)
        .await
        .map_err(err_response)?;
    json_or_csv(
        query.format.as_deref(),
        &report,
        format!("commission-{start}-{end}.csv"),
        render_commission_csv(&report),
    )
}

pub(super) async fn pay_commission(
    State(edge): State<Arc<Edge>>,
    Json(req): Json<PayCommissionRequest>,
) -> HandlerResult<PayCommissionResponse> {
    edge.pay_commission(req)
        .await
        .map(Json)
        .map_err(err_response)
}
