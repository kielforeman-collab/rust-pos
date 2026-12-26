//! Order fulfilment queue + ship-to handlers (Wave 7 #21 + #26).
//!
//! * `GET /pos/fulfilment-queue?store_id=&today=YYYY-MM-DD` —
//!   the open queue (will-call / delivery / pickup, overdue →
//!   due-today → future → undated), each row bucketed against
//!   `today` (default: UTC today; the till sends its local
//!   date). Delivery gate (`PosCheckout` or `InventoryView`,
//!   like the dispatch board — cashier, sales, warehouse and
//!   driver all work the queue).
//! * `POST /pos/orders/{id}/mark-fulfilled` — leaves the
//!   queue; money untouched. Same gate; audited.
//! * `POST /pos/orders/{id}/fulfilment` — edit mode /
//!   required-by / temp ship-to on an existing order. Same
//!   gate; audited.
//! * `GET /pos/orders/{id}/packing-slip` — order packing slip
//!   / delivery paperwork with the effective ship-to as the
//!   printed destination (+ external directions link). Same
//!   gate.
//! * `GET|POST /pos/customers/{id}/ship-to` — the customer's
//!   saved ship-to (`CustomerManage`, like customer edit).
//!   POST body is a ship-to block, or `null` / all-blank to
//!   clear. Billing is never touched.

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use chrono::NaiveDate;
use rp_auth_http::AuthSession;
use rp_db::ShipToAddress;
use rp_db::audit::action;
use serde::Deserialize;
use uuid::Uuid;

use super::{HandlerResult, audit, err_response, store_or_default};
use rp_edge::edge::Edge;
use rp_edge::error::EdgeError;
use rp_edge::fulfilment::{
    FulfilmentQueueEntry, OrderFulfilmentView, OrderPackingSlipView, UpdateOrderFulfilmentRequest,
};

#[derive(Debug, Deserialize)]
pub struct FulfilmentQueueQuery {
    pub store_id: Option<Uuid>,
    pub today: Option<String>,
}

pub(super) async fn fulfilment_queue(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<FulfilmentQueueQuery>,
) -> HandlerResult<Vec<FulfilmentQueueEntry>> {
    let today = match &query.today {
        None => chrono::Utc::now().date_naive(),
        Some(text) => NaiveDate::from_str(text).map_err(|_| {
            err_response(EdgeError::InvalidInput(format!(
                "today must be YYYY-MM-DD, got {text:?}"
            )))
        })?,
    };
    edge.fulfilment_queue(store_or_default(&edge, query.store_id), today)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn mark_order_fulfilled(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
) -> HandlerResult<OrderFulfilmentView> {
    let view = edge.mark_order_fulfilled(id).await.map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::ORDER_FULFILLED,
            "transaction",
            id.to_string(),
        )
        .after(serde_json::json!({
            "doc_number": view.doc_number,
            "fulfilment_mode": view.fulfilment_mode,
            "required_by": view.required_by.map(|d| d.to_string()),
            "fulfilment_state": view.fulfilment_state,
            "grand_total": view.grand_total.to_string(),
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(view))
}

pub(super) async fn update_order_fulfilment(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateOrderFulfilmentRequest>,
) -> HandlerResult<OrderFulfilmentView> {
    let view = edge
        .update_order_fulfilment(id, req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::ORDER_FULFILMENT_UPDATE,
            "transaction",
            id.to_string(),
        )
        .after(serde_json::json!({
            "doc_number": view.doc_number,
            "fulfilment_mode": view.fulfilment_mode,
            "required_by": view.required_by.map(|d| d.to_string()),
            "fulfilment_state": view.fulfilment_state,
            "ship_to_source": view.ship_to_source,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(view))
}

pub(super) async fn order_packing_slip(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<OrderPackingSlipView> {
    edge.order_packing_slip(id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn get_customer_ship_to(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<Option<ShipToAddress>> {
    edge.customer_ship_to(id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn set_customer_ship_to(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(body): Json<Option<ShipToAddress>>,
) -> HandlerResult<Option<ShipToAddress>> {
    let saved = edge
        .set_customer_ship_to(id, body)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::CUSTOMER_SHIP_TO_UPDATE,
            "customer",
            id.to_string(),
        )
        .after(serde_json::json!({
            "ship_to_set": saved.is_some(),
            "ship_to_city": saved.as_ref().and_then(|s| s.city.clone()),
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(saved))
}
