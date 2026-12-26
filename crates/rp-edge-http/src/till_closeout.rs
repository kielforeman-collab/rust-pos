//! Real till close-out handlers (idea #4, Dec 2, 2026).
//!
//! * `GET /pos/tills/current` — the open till for this store, if
//!   any (`PosTillManage`).
//! * `GET /pos/tills/payout-codes` — payout codes; the first list
//!   seeds the six standard codes for a store that has none
//!   (`PosTillManage`).
//! * `POST /pos/tills/payout-codes` — create a code
//!   (`PosTillManage`); `POST /pos/tills/payout-codes/{id}/active`
//!   — activate / deactivate one (`PosTillManage`).
//! * `GET /pos/tills/{id}/payouts` + `POST /pos/tills/{id}/payouts`
//!   — payouts from an open till (`PosTillManage`).
//! * `GET /pos/tills/{id}/petty-cash` +
//!   `POST /pos/tills/{id}/petty-cash` — the petty-cash ledger
//!   (`PosTillManage`).
//! * `GET /pos/tills/{id}/closeout` — the full close-out view for
//!   a closed till (`ReportView`).
//! * `GET /pos/tills/closeouts` — recent close-outs, newest first
//!   (`ReportView`).
//! * `GET /pos/tills/{id}/deposit-report` — the bank deposit
//!   report (`ReportView`; `?format=csv` downloads it).
//! * `GET /pos/tills/{id}/x-report` — the mid-shift X read:
//!   sales/tenders/tax/returns/voids/payouts/expected cash,
//!   non-resetting (`ReportView`; `?format=csv` downloads it).
//!   The close-out view likewise takes `?format=csv` (the Z).
//!
//! The close itself stays on `POST /pos/tills/{id}/close` (see
//! `pos.rs`): its body now also accepts an optional denomination
//! breakdown, retained float, and notes, and returns the full
//! close-out view instead of the bare Z-report.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use rp_auth_http::AuthSession;
use rp_db::{PayoutCode, PettyCashEntry, TillSession};
use rp_domain::Money;
use serde::Deserialize;
use uuid::Uuid;

use super::{HandlerResult, err_response, json_or_csv};
use rp_edge::edge::Edge;
use rp_edge::till_closeout::{
    BankDepositReport, CloseoutInput, TillCloseoutView, TillPayoutView, XReport,
};

#[derive(Debug, serde::Serialize)]
pub struct CurrentTillResponse {
    pub till: Option<TillSession>,
}

pub(super) async fn get_current_till(
    State(edge): State<Arc<Edge>>,
) -> HandlerResult<CurrentTillResponse> {
    let till = rp_db::open_till_for_store(edge.pool(), edge.config().store_id)
        .await
        .map_err(rp_edge::error::EdgeError::from)
        .map_err(err_response)?;
    Ok(Json(CurrentTillResponse { till }))
}

#[derive(Debug, Deserialize)]
pub struct IncludeInactiveQuery {
    pub include_inactive: Option<bool>,
}

pub(super) async fn list_payout_codes(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<PayoutCode>> {
    edge.list_payout_codes(query.include_inactive.unwrap_or(false))
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct CreatePayoutCodeRequest {
    pub code: String,
    pub description: String,
}

pub(super) async fn create_payout_code(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<CreatePayoutCodeRequest>,
) -> HandlerResult<PayoutCode> {
    edge.create_payout_code(body.code, body.description)
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct SetPayoutCodeActiveRequest {
    pub is_active: bool,
}

pub(super) async fn set_payout_code_active(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    Json(body): Json<SetPayoutCodeActiveRequest>,
) -> HandlerResult<PayoutCode> {
    edge.set_payout_code_active(id, body.is_active)
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, serde::Serialize)]
pub struct CashOnHandResponse {
    pub till_id: Uuid,
    pub cash_on_hand: Money,
}

pub(super) async fn get_cash_on_hand(
    State(edge): State<Arc<Edge>>,
    Path(till_id): Path<Uuid>,
) -> HandlerResult<CashOnHandResponse> {
    let cash_on_hand = edge.cash_on_hand(till_id).await.map_err(err_response)?;
    Ok(Json(CashOnHandResponse {
        till_id,
        cash_on_hand,
    }))
}

pub(super) async fn list_payouts(
    State(edge): State<Arc<Edge>>,
    Path(till_id): Path<Uuid>,
) -> HandlerResult<Vec<TillPayoutView>> {
    edge.list_till_payouts(till_id)
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct RecordPayoutRequest {
    pub payout_code_id: Uuid,
    pub amount: Money,
    pub payee: String,
    #[serde(default)]
    pub note: Option<String>,
}

pub(super) async fn record_payout(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(till_id): Path<Uuid>,
    Json(body): Json<RecordPayoutRequest>,
) -> HandlerResult<rp_db::TillPayout> {
    edge.record_payout(
        till_id,
        body.payout_code_id,
        body.amount,
        body.payee,
        body.note,
        auth.user_id,
    )
    .await
    .map(Json)
    .map_err(err_response)
}

pub(super) async fn list_petty_cash(
    State(edge): State<Arc<Edge>>,
    Path(till_id): Path<Uuid>,
) -> HandlerResult<Vec<PettyCashEntry>> {
    edge.list_petty_cash(till_id)
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct RecordPettyCashRequest {
    pub kind: String,
    pub amount: Money,
    pub description: String,
}

pub(super) async fn record_petty_cash(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(till_id): Path<Uuid>,
    Json(body): Json<RecordPettyCashRequest>,
) -> HandlerResult<PettyCashEntry> {
    edge.record_petty_cash(
        till_id,
        body.kind,
        body.amount,
        body.description,
        auth.user_id,
    )
    .await
    .map(Json)
    .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct FormatQuery {
    pub format: Option<String>,
}

/// The Z/close-out as CSV: metric rows plus payout and
/// petty-cash lines, with a `TOTAL` payouts row.
fn render_closeout_csv(view: &TillCloseoutView) -> String {
    let z = &view.z;
    let mut out = String::from("section,key,count,amount\n");
    let metric = |out: &mut String, key: &str, count: u32, amount: Money| {
        out.push_str(&format!("metric,{key},{count},{}\n", amount.amount()));
    };
    metric(&mut out, "sales", z.sale_count, z.gross_sales);
    metric(&mut out, "tax", z.sale_count, z.tax_total);
    metric(&mut out, "cash_sales", 0, z.cash_sales);
    metric(&mut out, "card_sales", 0, z.card_sales);
    metric(&mut out, "charge_sales", 0, z.charge_sales);
    metric(&mut out, "returns", z.return_count, z.return_total);
    metric(&mut out, "cash_returns", 0, z.cash_returns);
    metric(
        &mut out,
        "payouts",
        view.payouts.len() as u32,
        z.total_payouts,
    );
    metric(&mut out, "petty_cash_in", 0, z.total_petty_cash_in);
    metric(&mut out, "petty_cash_out", 0, z.total_petty_cash_out);
    metric(&mut out, "expected_cash", 0, z.expected_cash);
    metric(&mut out, "counted_cash", 0, z.counted_cash);
    metric(&mut out, "over_short", 0, z.over_short);
    metric(&mut out, "retained_float", 0, z.retained_float);
    metric(&mut out, "bank_deposit", 0, z.bank_deposit);
    for payout in &view.payouts {
        out.push_str(&format!(
            "payout,{},{},{}\n",
            rp_reports::csv_field(&format!("{} {}", payout.code, payout.payout.payee)),
            1,
            payout.payout.amount
        ));
    }
    out.push_str(&format!(
        "payout,TOTAL,{},{}\n",
        view.payouts.len(),
        z.total_payouts.amount()
    ));
    for entry in &view.petty_cash {
        out.push_str(&format!(
            "petty_cash,{},{},{}\n",
            rp_reports::csv_field(&format!("{} {}", entry.kind, entry.description)),
            1,
            entry.amount
        ));
    }
    for line in &view.denominations {
        out.push_str(&format!(
            "denomination,{},{},{}\n",
            line.denomination,
            line.count,
            line.denomination * rust_decimal::Decimal::from(line.count)
        ));
    }
    out
}

/// The bank deposit report as CSV: metric rows, payouts by
/// code with a `TOTAL` row, and the denomination breakdown.
fn render_deposit_csv(report: &BankDepositReport) -> String {
    let mut out = String::from("section,key,count,amount\n");
    let metric = |out: &mut String, key: &str, amount: Money| {
        out.push_str(&format!("metric,{key},0,{}\n", amount.amount()));
    };
    metric(&mut out, "opening_float", report.opening_float);
    metric(&mut out, "cash_sales", report.cash_sales);
    metric(&mut out, "cash_returns", report.cash_returns);
    metric(&mut out, "payouts", report.total_payouts);
    metric(&mut out, "petty_cash_in", report.total_petty_cash_in);
    metric(&mut out, "petty_cash_out", report.total_petty_cash_out);
    metric(&mut out, "expected_cash", report.expected_cash);
    metric(&mut out, "counted_cash", report.counted_cash);
    metric(&mut out, "over_short", report.over_short);
    metric(&mut out, "retained_float", report.retained_float);
    metric(&mut out, "bank_deposit", report.bank_deposit);
    let mut payout_count = 0u32;
    for row in &report.payouts_by_code {
        out.push_str(&format!(
            "payout_code,{},{},{}\n",
            rp_reports::csv_field(&format!("{} {}", row.code, row.description)),
            row.count,
            row.total.amount()
        ));
        payout_count += row.count;
    }
    out.push_str(&format!(
        "payout_code,TOTAL,{payout_count},{}\n",
        report.total_payouts.amount()
    ));
    for line in &report.denominations {
        out.push_str(&format!(
            "denomination,{},{},{}\n",
            line.denomination,
            line.count,
            line.denomination * rust_decimal::Decimal::from(line.count)
        ));
    }
    out
}

pub(super) async fn get_closeout(
    State(edge): State<Arc<Edge>>,
    Path(till_id): Path<Uuid>,
    Query(query): Query<FormatQuery>,
) -> Result<axum::response::Response, (axum::http::StatusCode, Json<super::ErrorResponse>)> {
    let view = edge
        .get_closeout_view(till_id)
        .await
        .map_err(err_response)?;
    json_or_csv(
        query.format.as_deref(),
        &view,
        format!("z-closeout-{till_id}.csv"),
        render_closeout_csv(&view),
    )
}

/// `GET /pos/tills/{id}/x-report` — mid-shift X read
/// (non-resetting; `ReportView` in the router).
pub(super) async fn get_x_report(
    State(edge): State<Arc<Edge>>,
    Path(till_id): Path<Uuid>,
    Query(query): Query<FormatQuery>,
) -> Result<axum::response::Response, (axum::http::StatusCode, Json<super::ErrorResponse>)> {
    let report: XReport = edge.x_report(till_id).await.map_err(err_response)?;
    json_or_csv(
        query.format.as_deref(),
        &report,
        format!("x-report-{till_id}.csv"),
        rp_edge::till_closeout::render_x_report_csv(&report),
    )
}

#[derive(Debug, Deserialize)]
pub struct CloseoutsQuery {
    pub limit: Option<i64>,
}

pub(super) async fn list_closeouts(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<CloseoutsQuery>,
) -> HandlerResult<Vec<TillCloseoutView>> {
    edge.list_closeout_views(query.limit.unwrap_or(20))
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn get_deposit_report(
    State(edge): State<Arc<Edge>>,
    Path(till_id): Path<Uuid>,
    Query(query): Query<FormatQuery>,
) -> Result<axum::response::Response, (axum::http::StatusCode, Json<super::ErrorResponse>)> {
    let report = edge
        .bank_deposit_report(till_id)
        .await
        .map_err(err_response)?;
    json_or_csv(
        query.format.as_deref(),
        &report,
        format!("bank-deposit-{till_id}.csv"),
        render_deposit_csv(&report),
    )
}

/// Build the domain close-out input from the HTTP close body,
/// which carries the optional close-out fields alongside
/// `counted_cash` (see `pos.rs`).
pub(super) fn closeout_input_from(body: super::pos::CloseTillRequest) -> CloseoutInput {
    CloseoutInput {
        counted_cash: body.counted_cash,
        denominations: body.denominations.unwrap_or_default(),
        retained_float: body.retained_float,
        notes: body.notes,
    }
}
