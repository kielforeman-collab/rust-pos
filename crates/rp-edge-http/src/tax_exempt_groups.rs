//! Tax-exempt group handlers (Wave 8 #23).
//!
//! * `GET /pos/tax-exempt-groups?include_inactive=` — group
//!   pick list (`PosCheckout`, like return reason codes).
//! * `POST /admin/tax-exempt-groups` +
//!   `POST /admin/tax-exempt-groups/{id}` — create / update /
//!   retire (Manager / Admin; `PricingManage`, like return
//!   reason codes and promotions).
//! * `POST /pos/customers/{id}/tax-exempt-group` — assign /
//!   clear membership (`CustomerManage`, with the other
//!   customer routes; a cashier can already set a customer's
//!   own cert). Returns the effective exemption.
//! * `GET /pos/customers/{id}/tax-exemption` — effective
//!   exemption today (own override vs group inheritance).
//! * `GET /bi/tax-exempt-expiry?as_of=&within_days=&format=`
//!   — expired / expiring cert warnings (`ReportView`).

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use chrono::NaiveDate;
use rp_auth_http::AuthSession;
use rp_db::audit::action;
use rp_db::{EffectiveTaxExemption, TaxExemptGroup};
use serde::Deserialize;
use uuid::Uuid;

use super::spiffs::IncludeInactiveQuery;
use super::{ErrorResponse, HandlerResult, audit, err_response};
use rp_edge::edge::Edge;
use rp_edge::tax_exempt_groups::{
    CreateTaxExemptGroupRequest, SetCustomerTaxExemptGroupRequest, UpdateTaxExemptGroupRequest,
};

pub(super) async fn list_tax_exempt_groups(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<TaxExemptGroup>> {
    edge.list_tax_exempt_groups(query.include_inactive.unwrap_or(false))
        .await
        .map(Json)
        .map_err(err_response)
}

fn group_audit_json(group: &TaxExemptGroup) -> serde_json::Value {
    serde_json::json!({
        "name": group.name,
        "cert_number": group.cert_number,
        "expires_on": group.expires_on.map(|d| d.to_string()),
        "active": group.active,
        "member_count": group.member_count,
    })
}

pub(super) async fn create_tax_exempt_group(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(req): Json<CreateTaxExemptGroupRequest>,
) -> HandlerResult<TaxExemptGroup> {
    let group = edge
        .create_tax_exempt_group(req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "tax_exempt_group",
            group.id.to_string(),
        )
        .reason("tax_exempt_group_create")
        .after(group_audit_json(&group)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(group))
}

pub(super) async fn update_tax_exempt_group(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateTaxExemptGroupRequest>,
) -> HandlerResult<TaxExemptGroup> {
    let group = edge
        .update_tax_exempt_group(id, req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "tax_exempt_group",
            group.id.to_string(),
        )
        .reason("tax_exempt_group_update")
        .after(group_audit_json(&group)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(group))
}

pub(super) async fn set_customer_tax_exempt_group(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<SetCustomerTaxExemptGroupRequest>,
) -> HandlerResult<EffectiveTaxExemption> {
    let effective = edge
        .set_customer_tax_exempt_group(id, req.tax_exempt_group_id)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::CUSTOMER_UPDATE,
            "customer",
            id.to_string(),
        )
        .reason("tax_exempt_group")
        .after(serde_json::json!({
            "tax_exempt_group_id": req.tax_exempt_group_id.map(|g| g.to_string()),
            "tax_exempt": effective.exempt,
            "tax_exempt_cert": effective.cert_number,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(effective))
}

pub(super) async fn get_customer_tax_exemption(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<EffectiveTaxExemption> {
    edge.customer_tax_exemption(id)
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct TaxExemptExpiryQuery {
    pub as_of: Option<String>,
    pub within_days: Option<i64>,
    pub format: Option<String>,
}

/// `GET /bi/tax-exempt-expiry` — expired / expiring cert
/// warnings. `as_of` defaults to today (UTC), `within_days`
/// to 90; malformed values are a 400.
pub(super) async fn bi_tax_exempt_expiry(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<TaxExemptExpiryQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let bad = |error: String| (StatusCode::BAD_REQUEST, Json(ErrorResponse { error }));
    let as_of = match &query.as_of {
        None => chrono::Utc::now().date_naive(),
        Some(text) => NaiveDate::from_str(text)
            .map_err(|_| bad(format!("as_of must be YYYY-MM-DD, got {text:?}")))?,
    };
    let within_days = query
        .within_days
        .unwrap_or(rp_reports::DEFAULT_EXPIRY_WARNING_DAYS);
    let report = edge
        .tax_exempt_expiry_report(as_of, within_days)
        .await
        .map_err(err_response)?;
    let (content_type, disposition, body) = if query.format.as_deref() == Some("csv") {
        (
            "text/csv",
            format!("attachment; filename=\"tax-exempt-expiry-{as_of}.csv\""),
            rp_reports::render_tax_exempt_expiry_csv(&report),
        )
    } else {
        (
            "application/json",
            String::new(),
            serde_json::to_string(&report).unwrap(),
        )
    };
    let mut builder = axum::response::Response::builder().header("content-type", content_type);
    if !disposition.is_empty() {
        builder = builder.header("content-disposition", disposition);
    }
    Ok(builder.body(axum::body::Body::from(body)).unwrap())
}
