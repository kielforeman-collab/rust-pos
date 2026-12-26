//! Price-level discount editing.
//!
//! * `POST /pricing/levels/{id}` — update one level's
//!   `discount_pct` (a fraction, e.g. `"0.20"` = 20% off list).
//!   Manager / Admin (`PricingManage`, like promotions and
//!   return reason codes). The GET list stays on the checkout
//!   routes; an unknown or another-org id is a 404 and a
//!   fraction outside `0..=0.90` is a 400.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, State};
use rp_auth_http::AuthSession;
use rp_db::PriceLevel;
use rp_db::audit::action;
use rust_decimal::Decimal;
use serde::Deserialize;
use uuid::Uuid;

use super::{HandlerResult, audit, err_response};
use rp_edge::edge::Edge;

#[derive(Debug, Deserialize)]
pub struct UpdatePriceLevelRequest {
    /// Fraction off list, decimal-as-string (e.g. `"0.20"`).
    pub discount_pct: Decimal,
}

fn price_level_audit_json(level: &PriceLevel) -> serde_json::Value {
    serde_json::json!({
        "code": level.code,
        "name": level.name,
        "discount_pct": level.discount_pct.to_string(),
    })
}

pub(super) async fn update_price_level(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdatePriceLevelRequest>,
) -> HandlerResult<PriceLevel> {
    let level = edge
        .update_price_level_discount_pct(id, req.discount_pct)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "price_level",
            level.id.to_string(),
        )
        .reason("price_level_update")
        .after(price_level_audit_json(&level)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(level))
}
