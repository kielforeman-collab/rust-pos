//! Promotional pricing handlers (Wave 4 #5).
//!
//! * `GET /pricing/promotions` — promotions for the org;
//!   `?include_inactive=true` also lists ended ones (the management
//!   screen derives active / upcoming / expired from the dates).
//! * `POST /pricing/promotions` + `POST /pricing/promotions/{id}` —
//!   create / update a promotion.
//! * `POST /pricing/promotions/{id}/end` — end it now
//!   (`active = false`); pricing stops applying it immediately.
//!
//! All four are `PricingManage`, like `/pricing/rules`.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use uuid::Uuid;

use super::spiffs::IncludeInactiveQuery;
use super::{HandlerResult, audit, err_response};
use rp_auth_http::AuthSession;
use rp_db::Promotion;
use rp_db::audit::action;
use rp_edge::edge::Edge;
use rp_edge::promotions::{CreatePromotionRequest, UpdatePromotionRequest};

pub(super) async fn list_promotions(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<Promotion>> {
    let include_inactive = query.include_inactive.unwrap_or(false);
    edge.list_promotions(include_inactive)
        .await
        .map(Json)
        .map_err(err_response)
}

fn promotion_audit_json(promotion: &Promotion) -> serde_json::Value {
    serde_json::json!({
        "name": promotion.name,
        "product_id": promotion.product_id.map(|id| id.to_string()),
        "category": promotion.category,
        "promo_price": promotion.promo_price.map(|v| v.to_string()),
        "pct_off": promotion.pct_off.map(|v| v.to_string()),
        "active": promotion.active,
    })
}

pub(super) async fn create_promotion(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(req): Json<CreatePromotionRequest>,
) -> HandlerResult<Promotion> {
    let promotion = edge.create_promotion(req).await.map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "promotion",
            promotion.id.to_string(),
        )
        .reason("promotion_create")
        .after(promotion_audit_json(&promotion)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(promotion))
}

pub(super) async fn update_promotion(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdatePromotionRequest>,
) -> HandlerResult<Promotion> {
    let promotion = edge.update_promotion(id, req).await.map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "promotion",
            promotion.id.to_string(),
        )
        .reason("promotion_update")
        .after(promotion_audit_json(&promotion)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(promotion))
}

pub(super) async fn end_promotion(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
) -> HandlerResult<Promotion> {
    let promotion = edge.end_promotion(id).await.map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "promotion",
            promotion.id.to_string(),
        )
        .reason("promotion_end")
        .after(promotion_audit_json(&promotion)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(promotion))
}
