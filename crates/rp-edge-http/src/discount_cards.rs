//! Discount / loyalty card handlers (Wave 8 #15).
//!
//! * `GET /pos/discount-cards/lookup?number=&customer_id=`
//!   — till scan/type lookup (`PosCheckout`): validates the
//!   card for this sale's customer and returns it, or a
//!   clear 400 (unknown / inactive / expired / belongs to
//!   another customer).
//! * `GET /admin/discount-cards?include_inactive=` +
//!   `POST /admin/discount-cards` +
//!   `POST /admin/discount-cards/{id}` — management list /
//!   create / update / retire (Manager / Admin;
//!   `PricingManage`, like promotions and tax-exempt
//!   groups). The list is management-only on purpose: the
//!   till looks cards up by exact number, it does not
//!   enumerate them.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use rp_auth_http::AuthSession;
use rp_db::DiscountCard;
use rp_db::audit::action;
use serde::Deserialize;
use uuid::Uuid;

use super::spiffs::IncludeInactiveQuery;
use super::{HandlerResult, audit, err_response};
use rp_edge::discount_cards::{CreateDiscountCardRequest, UpdateDiscountCardRequest};
use rp_edge::edge::Edge;

#[derive(Debug, Deserialize)]
pub struct DiscountCardLookupQuery {
    pub number: String,
    /// The sale's customer, when picked (bound-card check).
    pub customer_id: Option<Uuid>,
}

pub(super) async fn lookup_discount_card(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<DiscountCardLookupQuery>,
) -> HandlerResult<DiscountCard> {
    edge.lookup_discount_card(&query.number, query.customer_id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn list_discount_cards(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<DiscountCard>> {
    edge.list_discount_cards(query.include_inactive.unwrap_or(false))
        .await
        .map(Json)
        .map_err(err_response)
}

fn card_audit_json(card: &DiscountCard) -> serde_json::Value {
    serde_json::json!({
        "number": card.number,
        "name": card.name,
        "discount_pct": card.discount_pct.to_string(),
        "customer_id": card.customer_id.map(|id| id.to_string()),
        "active": card.active,
        "expires_on": card.expires_on.map(|d| d.to_string()),
    })
}

pub(super) async fn create_discount_card(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(req): Json<CreateDiscountCardRequest>,
) -> HandlerResult<DiscountCard> {
    let card = edge.create_discount_card(req).await.map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "discount_card",
            card.id.to_string(),
        )
        .reason("discount_card_create")
        .after(card_audit_json(&card)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(card))
}

pub(super) async fn update_discount_card(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateDiscountCardRequest>,
) -> HandlerResult<DiscountCard> {
    let card = edge
        .update_discount_card(id, req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "discount_card",
            card.id.to_string(),
        )
        .reason("discount_card_update")
        .after(card_audit_json(&card)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(card))
}
