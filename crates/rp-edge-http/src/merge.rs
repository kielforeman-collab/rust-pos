//! Merge customers / merge inventory handlers (Wave 9 #12).
//!
//! Admin only (`SystemAdmin`, wired in `http/mod.rs` — Manager
//! and Cashier get 403): a merge rewrites historical ledger
//! references, so it sits with backups and the audit viewer, not
//! with Manager-level pricing edits.
//!
//! * `POST /admin/merge/customers/preview` — exact per-table
//!   counts + AR/invoice totals both sides, no writes.
//! * `POST /admin/merge/customers` — execute in one transaction.
//! * `POST /admin/merge/products/preview` / `POST
//!   /admin/merge/products` — same for inventory (on-hand).
//!
//! Body: `{survivor_id, duplicate_id}`. The actor recorded in
//! `merge_log` and the audit trail is the session user; the
//! merge writes its audit row inside the merge transaction
//! (`rp_db::merge`), so there is no post-commit audit hook here.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, State};
use rp_auth_http::AuthSession;
use rp_merge::{MergeOutcome, MergePreview};
use serde::Deserialize;
use uuid::Uuid;

use super::{HandlerResult, err_response};
use rp_edge::edge::Edge;

#[derive(Debug, Deserialize)]
pub struct MergeRequest {
    pub survivor_id: Uuid,
    pub duplicate_id: Uuid,
}

pub(super) async fn preview_customer_merge(
    State(edge): State<Arc<Edge>>,
    Json(req): Json<MergeRequest>,
) -> HandlerResult<MergePreview> {
    edge.preview_customer_merge(req.survivor_id, req.duplicate_id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn merge_customers(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(req): Json<MergeRequest>,
) -> HandlerResult<MergeOutcome> {
    edge.merge_customers(auth.user_id, req.survivor_id, req.duplicate_id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn preview_product_merge(
    State(edge): State<Arc<Edge>>,
    Json(req): Json<MergeRequest>,
) -> HandlerResult<MergePreview> {
    edge.preview_product_merge(req.survivor_id, req.duplicate_id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn merge_products(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(req): Json<MergeRequest>,
) -> HandlerResult<MergeOutcome> {
    edge.merge_products(auth.user_id, req.survivor_id, req.duplicate_id)
        .await
        .map(Json)
        .map_err(err_response)
}
