//! BI & reporting handlers (Phase 6): KPIs, dashboards, eco remittance,
//! ad-hoc inquiries, and email outbox.

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use chrono::{Datelike, NaiveDate};
use rp_mail::SendQueuedSummary;
use rp_reports::{AdHocInquiry, DashboardAggregate, EmailDelivery, InquiryRow, KpiDashboard};
use serde::Deserialize;
use uuid::Uuid;

use super::{ErrorResponse, err_response, store_or_default};
use rp_edge::edge::Edge;

// --- BI (Phase 6) ------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct BiKpiQuery {
    pub store_id: Option<Uuid>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct BiEcoQuery {
    pub start: Option<String>,
    pub end: Option<String>,
    pub format: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct BiInquiryQuery {
    pub store_id: Option<Uuid>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub customer_id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    pub doc_type: Option<String>,
}

/// `?start=&end=` as `YYYY-MM-DD`, defaulting to `default_start`
/// / `default_end` when omitted. A malformed date is a 400, not a
/// silent default.
fn bi_date(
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

fn bi_range(
    start: &Option<String>,
    end: &Option<String>,
    default_start: NaiveDate,
    default_end: NaiveDate,
) -> Result<(NaiveDate, NaiveDate), (StatusCode, Json<ErrorResponse>)> {
    Ok((
        bi_date("start", start, default_start)?,
        bi_date("end", end, default_end)?,
    ))
}

/// Store-local today for BI date defaults (slice 21): the
/// reports bucket by store-local date, so a UTC default asked
/// for tomorrow every evening west of UTC. `store_id` is the
/// queried store, else this edge's store.
async fn bi_today(edge: &Edge, store_id: Option<Uuid>) -> NaiveDate {
    let store_id = store_or_default(edge, store_id);
    match rp_reports::store_timezone(edge.pool(), store_id).await {
        Ok((_, tz)) => rp_reports::local_today(tz),
        Err(_) => chrono::Utc::now().date_naive(),
    }
}

pub(super) async fn bi_kpi(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiKpiQuery>,
) -> Result<Json<KpiDashboard>, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let (start, end) = bi_range(&query.start, &query.end, today, today)?;
    let as_of = match &query.as_of {
        None => end,
        Some(text) => NaiveDate::from_str(text).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: format!("as_of must be YYYY-MM-DD, got {text:?}"),
                }),
            )
        })?,
    };
    edge.kpi_dashboard(store_or_default(&edge, query.store_id), start, end, as_of)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn bi_dashboard(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiKpiQuery>,
) -> Result<Json<DashboardAggregate>, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let (start, end) = bi_range(&query.start, &query.end, today, today)?;
    edge.dashboard_aggregate(store_or_default(&edge, query.store_id), start, end)
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct BiSlowStockQuery {
    pub store_id: Option<Uuid>,
    pub as_of: Option<String>,
    pub slow_months: Option<String>,
    pub dead_months: Option<String>,
    pub format: Option<String>,
}

/// Parse a `?slow_months=` / `?dead_months=` value: a whole number,
/// defaulting when omitted. A malformed value is a 400, not a
/// silent default.
fn bi_months(
    label: &str,
    text: &Option<String>,
    default: u32,
) -> Result<u32, (StatusCode, Json<ErrorResponse>)> {
    match text {
        None => Ok(default),
        Some(text) => text.parse::<u32>().map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: format!("{label} must be a whole number of months, got {text:?}"),
                }),
            )
        }),
    }
}

/// `GET /bi/slow-stock?store_id=&as_of=&slow_months=&dead_months=`
/// — slow-moving / dead stock plus per-line inventory turns for one
/// store as of `as_of` (defaults: today, slow 6 months, dead 12
/// months). `format=csv` downloads the slow-stock section as CSV
/// instead of JSON.
pub(super) async fn bi_slow_stock(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiSlowStockQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let as_of = bi_date("as_of", &query.as_of, today)?;
    let slow_months = bi_months("slow_months", &query.slow_months, 6)?;
    let dead_months = bi_months("dead_months", &query.dead_months, 12)?;
    if slow_months < 1 || slow_months >= dead_months || dead_months > 120 {
        return Err(bad_request(format!(
            "slow-moving stock needs 1 <= slow_months ({slow_months}) < dead_months ({dead_months}) <= 120"
        )));
    }
    let report = edge
        .slow_stock_report(
            store_or_default(&edge, query.store_id),
            as_of,
            slow_months,
            dead_months,
        )
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_slow_stock_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    format!("attachment; filename=\"slow-stock-{as_of}.csv\""),
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

#[derive(Debug, Deserialize)]
pub struct BiCreditHoldQuery {
    pub as_of: Option<String>,
    pub format: Option<String>,
}

/// `GET /bi/credit-hold?as_of=` — every customer on credit hold
/// as of `as_of` (default: today), ledger-sum balance plus
/// allocation-aware overdue / aging (Wave 4 #16). `format=csv`
/// downloads the held-customer list as CSV instead of JSON.
pub(super) async fn bi_credit_hold(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiCreditHoldQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, None).await;
    let as_of = bi_date("as_of", &query.as_of, today)?;
    let report = edge.credit_hold_report(as_of).await.map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_credit_hold_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    format!("attachment; filename=\"credit-hold-{as_of}.csv\""),
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

pub(super) async fn bi_eco(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiEcoQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, None).await;
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let (start, end) = bi_range(&query.start, &query.end, month_start, today)?;
    let report = edge
        .eco_remittance(start, end)
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_eco_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

/// `GET /bi/tax-remittance?start=&end=` — tax remittance by
/// jurisdiction/tax code (Wave 7 #24; defaults to the month to
/// date, like eco). `format=csv` downloads the same rows as CSV
/// with a `TOTAL` row instead of JSON. Gated `ReportView` with
/// the other BI reports in the router.
pub(super) async fn bi_tax_remittance(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiEcoQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, None).await;
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let (start, end) = bi_range(&query.start, &query.end, month_start, today)?;
    if start > end {
        return Err(bad_request(format!("start {start} is after end {end}")));
    }
    let report = edge
        .tax_remittance(start, end)
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_tax_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    format!("attachment; filename=\"tax-remittance-{start}-{end}.csv\""),
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

pub(super) async fn bi_inquiry(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiInquiryQuery>,
) -> Result<Json<Vec<InquiryRow>>, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let (start, end) = bi_range(&query.start, &query.end, today, today)?;
    let inquiry = AdHocInquiry {
        start,
        end,
        customer_id: query.customer_id,
        product_id: query.product_id,
        doc_type: query.doc_type,
    };
    edge.ad_hoc_inquiry(store_or_default(&edge, query.store_id), &inquiry)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn bi_email_outbox(
    State(edge): State<Arc<Edge>>,
) -> Result<Json<Vec<EmailDelivery>>, (StatusCode, Json<ErrorResponse>)> {
    edge.email_outbox().await.map(Json).map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct BiAccountingExportQuery {
    pub store_id: Option<Uuid>,
    pub journal: Option<String>,
    pub format: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
}

fn bad_request(error: String) -> (StatusCode, Json<ErrorResponse>) {
    (StatusCode::BAD_REQUEST, Json(ErrorResponse { error }))
}

/// `GET /bi/accounting-export?journal=&format=&store_id=&start=&end=`
/// — download one accounting journal (CSV or QuickBooks IIF) for
/// `[start, end]` (defaults: current month to date). `journal`
/// defaults to `daily-sales`, `format` to `csv`.
pub(super) async fn bi_accounting_export(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiAccountingExportQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let (start, end) = bi_range(&query.start, &query.end, month_start, today)?;
    let journal =
        rp_accounting::AccountingJournal::parse(query.journal.as_deref().unwrap_or("daily-sales"))
            .map_err(|err| bad_request(err.to_string()))?;
    let format = rp_accounting::ExportFormat::parse(query.format.as_deref().unwrap_or("csv"))
        .map_err(|err| bad_request(err.to_string()))?;
    let (file_name, content_type, body) = edge
        .accounting_export(
            store_or_default(&edge, query.store_id),
            journal,
            format,
            start,
            end,
        )
        .await
        .map_err(err_response)?;
    Ok(axum::response::Response::builder()
        .header("content-type", content_type)
        .header(
            "content-disposition",
            format!("attachment; filename=\"{file_name}\""),
        )
        .body(axum::body::Body::from(body))
        .unwrap())
}

/// `POST /bi/email-outbox/send` — deliver the outbox's queued
/// entries over SMTP when configured. Returns the send summary;
/// when SMTP is not configured the summary reports
/// `smtp_configured: false` and the queue is left untouched.
pub(super) async fn bi_send_queued_mail(
    State(edge): State<Arc<Edge>>,
) -> Result<Json<SendQueuedSummary>, (StatusCode, Json<ErrorResponse>)> {
    edge.send_queued_mail()
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct BiPriceExceptionsQuery {
    pub store_id: Option<Uuid>,
    pub date: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub format: Option<String>,
}

/// `GET /bi/price-exceptions?date=&from=&to=&store_id=` — manually
/// discounted sale lines (Wave 5 #18). `date` is the daily report
/// (that one UTC day); `from` / `to` are an inclusive range;
/// neither defaults to today. `date` combined with `from` / `to`
/// is a 400. `format=csv` downloads the exception list as CSV
/// instead of JSON.
pub(super) async fn bi_price_exceptions(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiPriceExceptionsQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let (from, to) = match &query.date {
        Some(_) if query.from.is_some() || query.to.is_some() => {
            return Err(bad_request(
                "date cannot be combined with from/to".to_string(),
            ));
        }
        Some(_) => {
            let day = bi_date("date", &query.date, today)?;
            (day, day)
        }
        None => (
            bi_date("from", &query.from, today)?,
            bi_date("to", &query.to, today)?,
        ),
    };
    if from > to {
        return Err(bad_request(format!("from {from} is after to {to}")));
    }
    let report = edge
        .price_exception_report(store_or_default(&edge, query.store_id), from, to)
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_price_exceptions_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    format!("attachment; filename=\"price-exceptions-{from}-{to}.csv\""),
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

#[derive(Debug, Deserialize)]
pub struct BiSalesReportsQuery {
    pub store_id: Option<Uuid>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub months: Option<String>,
    pub format: Option<String>,
}

/// `GET /bi/sales-reports?from=&to=&months=&store_id=` — sales by
/// rep, by UTC hour, top 50 customers, and lapsed customers
/// (Wave 5 #14; completed sales only, returns excluded, walk-ins
/// excluded from top customers). Defaults: month to date, lapsed
/// window 12 months ending at `to`. `format=csv` downloads all
/// four sections as one CSV (a `section` column) instead of JSON.
pub(super) async fn bi_sales_reports(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiSalesReportsQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let from = bi_date("from", &query.from, month_start)?;
    let to = bi_date("to", &query.to, today)?;
    if from > to {
        return Err(bad_request(format!("from {from} is after to {to}")));
    }
    let months = bi_months("months", &query.months, 12)?;
    if months == 0 || months > 120 {
        return Err(bad_request(format!(
            "months must be between 1 and 120: {months}"
        )));
    }
    let report = edge
        .sales_reports(store_or_default(&edge, query.store_id), from, to, months)
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_sales_reports_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    format!("attachment; filename=\"sales-reports-{from}-{to}.csv\""),
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

#[derive(Debug, Deserialize)]
pub struct InventoryHistoryQuery {
    pub store_id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub movement_type: Option<String>,
    pub format: Option<String>,
}

/// An optional `YYYY-MM-DD` query date: omitted stays omitted
/// (unbounded), malformed is a 400.
fn bi_optional_date(
    label: &str,
    text: &Option<String>,
) -> Result<Option<NaiveDate>, (StatusCode, Json<ErrorResponse>)> {
    match text {
        None => Ok(None),
        Some(text) => NaiveDate::from_str(text)
            .map(Some)
            .map_err(|_| bad_request(format!("{label} must be YYYY-MM-DD, got {text:?}"))),
    }
}

/// `GET /inventory/history?store_id=&product_id=&from=&to=&movement_type=`
/// — inventory transaction history (Wave 6 #20): every
/// append-only-ledger movement (receipt / sale / transfer /
/// adjustment, plus return / order / migration / other) with
/// clerk, reason, signed qty delta and the exact running
/// on-hand balance per (store, product), oldest first. All
/// filters optional: no `store_id` is every store, no dates is
/// the full history (the product drawer sends `product_id` +
/// `store_id` only; the Reports view sends a date range).
/// `movement_type` takes a category (`receipt`, `sale`,
/// `transfer`, `adjustment`, …) or a raw ledger `reason_type`
/// alias (`po_receive`, `count_adj`); unknown values are a 400.
/// `format=csv` downloads the same rows as CSV. Gated
/// `InventoryView` **or** `ReportView` in the router — the
/// drawer is an inventory screen, the report is a report.
pub(super) async fn inventory_history(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<InventoryHistoryQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let from = bi_optional_date("from", &query.from)?;
    let to = bi_optional_date("to", &query.to)?;
    if let (Some(from), Some(to)) = (from, to) {
        if from > to {
            return Err(bad_request(format!("from {from} is after to {to}")));
        }
    }
    let movement_type = match &query.movement_type {
        None => None,
        Some(text) => Some(
            rp_reports::InventoryMovementType::parse(text)
                .map_err(|err| bad_request(err.to_string()))?,
        ),
    };
    let report = edge
        .inventory_history_report(&rp_reports::InventoryHistoryFilter {
            store_id: query.store_id,
            product_id: query.product_id,
            from,
            to,
            movement_type,
        })
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_inventory_history_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    "attachment; filename=\"inventory-history.csv\"",
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

#[derive(Debug, Deserialize)]
pub struct BiInventoryValuationQuery {
    pub store_id: Option<Uuid>,
    pub format: Option<String>,
}

/// `GET /bi/inventory-valuation?store_id=` — inventory
/// valuation + stock status for one store (Wave 6 #25):
/// on-hand balances valued at cost (`avg_cost`) and at list
/// price, grouped by category/vendor, negative-stock lines
/// flagged, summary totals. `format=csv` downloads the listing
/// as CSV with a `TOTAL` row instead of JSON. Gated
/// `ReportView` with the other BI reports — valuation exposes
/// cost, so it is not an inventory-floor screen.
pub(super) async fn bi_inventory_valuation(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiInventoryValuationQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let report = edge
        .inventory_valuation_report(store_or_default(&edge, query.store_id))
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_inventory_valuation_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    "attachment; filename=\"inventory-valuation.csv\"",
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

#[derive(Debug, Deserialize)]
pub struct BiSameStoreQuery {
    pub store_id: Option<Uuid>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub format: Option<String>,
}

/// `GET /bi/same-store?from=&to=&store_id=` — YoY same-store
/// net sales against the same period twelve months earlier,
/// plus new accounts opened in the period and in the prior
/// 12 months (Wave 8 #29; defaults to the month to date, all
/// stores). A store with no prior-period activity reports
/// prior/change/percent as `null` (`N/A` in CSV and the UI),
/// never an invented zero; a zero-net prior period keeps its
/// zero with a `null` percent. `format=csv` downloads the
/// same sections as one CSV. Gated `ReportView` with the
/// other BI reports in the router.
pub(super) async fn bi_same_store(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiSameStoreQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let from = bi_date("from", &query.from, month_start)?;
    let to = bi_date("to", &query.to, today)?;
    if from > to {
        return Err(bad_request(format!("from {from} is after to {to}")));
    }
    let report = edge
        .same_store_report(query.store_id, from, to)
        .await
        .map_err(err_response)?;
    match query.format.as_deref() {
        Some("csv") => {
            let csv = rp_reports::render_same_store_csv(&report);
            Ok(axum::response::Response::builder()
                .header("content-type", "text/csv")
                .header(
                    "content-disposition",
                    format!("attachment; filename=\"same-store-{from}-{to}.csv\""),
                )
                .body(axum::body::Body::from(csv))
                .unwrap())
        }
        _ => Ok(axum::response::Response::builder()
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&report).unwrap(),
            ))
            .unwrap()),
    }
}

// --- standard reports -------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct BiStandardReportQuery {
    pub store_id: Option<Uuid>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub as_of: Option<String>,
    pub dimension: Option<String>,
    pub format: Option<String>,
}

/// Month-to-date `[from, to]` defaults shared by the standard
/// period reports; a reversed range is a 400.
async fn standard_range(
    edge: &Edge,
    query: &BiStandardReportQuery,
) -> Result<(NaiveDate, NaiveDate), (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(edge, query.store_id).await;
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let from = bi_date("from", &query.from, month_start)?;
    let to = bi_date("to", &query.to, today)?;
    if from > to {
        return Err(bad_request(format!("from {from} is after to {to}")));
    }
    Ok((from, to))
}

fn standard_dimension(
    query: &BiStandardReportQuery,
    default: rp_reports::SalesDimension,
) -> Result<rp_reports::SalesDimension, (StatusCode, Json<ErrorResponse>)> {
    match &query.dimension {
        None => Ok(default),
        Some(text) => {
            rp_reports::SalesDimension::parse(text).map_err(|err| bad_request(err.to_string()))
        }
    }
}

/// `GET /bi/sales-breakdown?from=&to=&store_id=&dimension=`
/// — net-of-returns sales by department / vendor / clerk /
/// price-list category (store-local days; defaults: month to
/// date, `category`). `format=csv` downloads the rows plus a
/// `TOTAL` row. Gated `ReportView` with the other BI reports.
pub(super) async fn bi_sales_breakdown(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiStandardReportQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let (from, to) = standard_range(&edge, &query).await?;
    let dimension = standard_dimension(&query, rp_reports::SalesDimension::Category)?;
    let report = edge
        .sales_breakdown_report(store_or_default(&edge, query.store_id), from, to, dimension)
        .await
        .map_err(err_response)?;
    super::json_or_csv(
        query.format.as_deref(),
        &report,
        format!("sales-by-{}-{from}-{to}.csv", dimension.as_str()),
        rp_reports::render_sales_breakdown_csv(&report),
    )
}

/// `GET /bi/gross-margin?from=&to=&store_id=&dimension=category|vendor`
/// — revenue / COGS / margin / percent by category (default) or
/// vendor, net of returns. `format=csv` as above.
pub(super) async fn bi_gross_margin(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiStandardReportQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let (from, to) = standard_range(&edge, &query).await?;
    let dimension = standard_dimension(&query, rp_reports::SalesDimension::Category)?;
    if !matches!(
        dimension,
        rp_reports::SalesDimension::Category | rp_reports::SalesDimension::Vendor
    ) {
        return Err(bad_request(format!(
            "gross margin dimension must be category or vendor, got {:?}",
            dimension.as_str()
        )));
    }
    let report = edge
        .gross_margin_report(store_or_default(&edge, query.store_id), from, to, dimension)
        .await
        .map_err(err_response)?;
    super::json_or_csv(
        query.format.as_deref(),
        &report,
        format!("gross-margin-by-{}-{from}-{to}.csv", dimension.as_str()),
        rp_reports::render_gross_margin_csv(&report),
    )
}

/// `GET /bi/returns-by-reason?from=&to=&store_id=` — completed
/// returns by reason code + clerk (count / qty / amount).
/// `format=csv` as above.
pub(super) async fn bi_returns_by_reason(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiStandardReportQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let (from, to) = standard_range(&edge, &query).await?;
    let report = edge
        .returns_by_reason_report(store_or_default(&edge, query.store_id), from, to)
        .await
        .map_err(err_response)?;
    super::json_or_csv(
        query.format.as_deref(),
        &report,
        format!("returns-by-reason-{from}-{to}.csv"),
        rp_reports::render_returns_by_reason_csv(&report),
    )
}

/// `GET /bi/open-documents?store_id=&as_of=` — open layaways /
/// quotes / parked holds with age buckets and balance owing
/// (defaults: this store, today). `format=csv` as above.
pub(super) async fn bi_open_documents(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiStandardReportQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let today = bi_today(&edge, query.store_id).await;
    let as_of = bi_date("as_of", &query.as_of, today)?;
    let report = edge
        .open_documents_aging_report(store_or_default(&edge, query.store_id), as_of)
        .await
        .map_err(err_response)?;
    super::json_or_csv(
        query.format.as_deref(),
        &report,
        format!("open-documents-{as_of}.csv"),
        rp_reports::render_open_documents_csv(&report),
    )
}

/// `GET /bi/shrinkage?from=&to=&store_id=` — period inventory
/// adjustments / count variance at cost by reason and store.
/// No `store_id` is every store in the org. `format=csv` as
/// above.
pub(super) async fn bi_shrinkage(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BiStandardReportQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let (from, to) = standard_range(&edge, &query).await?;
    let report = edge
        .shrinkage_report(query.store_id, from, to)
        .await
        .map_err(err_response)?;
    super::json_or_csv(
        query.format.as_deref(),
        &report,
        format!("shrinkage-{from}-{to}.csv"),
        rp_reports::render_shrinkage_csv(&report),
    )
}
