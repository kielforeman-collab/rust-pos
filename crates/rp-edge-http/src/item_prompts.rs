//! Item prompt handlers (Wave 8 #28).
//!
//! * `GET /pos/item-prompts?product_id=` — prompts that
//!   apply to one product, for the till modal on
//!   add-to-cart (`PosCheckout`).
//! * `GET /admin/item-prompt-groups?include_inactive=` +
//!   `POST /admin/item-prompt-groups` +
//!   `POST /admin/item-prompt-groups/{id}` — group list
//!   (with prompts + assignments) / create / update /
//!   retire (Manager / Admin; `PricingManage`, like
//!   promotions).
//! * `POST /admin/item-prompt-groups/{id}/prompts` +
//!   `POST /admin/item-prompts/{id}` — add / update /
//!   retire a prompt definition.
//! * `POST /admin/item-prompt-groups/{id}/assignments` +
//!   `POST /admin/item-prompt-assignments/{id}/delete` —
//!   assign a group to a product/category, or unassign.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use rp_auth_http::AuthSession;
use rp_db::audit::action;
use rp_db::{ApplicableItemPrompt, ItemPrompt, PromptAssignment};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::spiffs::IncludeInactiveQuery;
use super::{HandlerResult, audit, err_response};
use rp_edge::edge::Edge;
use rp_edge::item_prompts::{
    CreateItemPromptRequest, CreatePromptAssignmentRequest, CreatePromptGroupRequest,
    PromptGroupView, UpdateItemPromptRequest, UpdatePromptGroupRequest,
};

#[derive(Debug, Deserialize)]
pub struct ApplicablePromptsQuery {
    pub product_id: Uuid,
}

pub(super) async fn applicable_item_prompts(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<ApplicablePromptsQuery>,
) -> HandlerResult<Vec<ApplicableItemPrompt>> {
    edge.applicable_item_prompts(query.product_id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn list_prompt_groups(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<IncludeInactiveQuery>,
) -> HandlerResult<Vec<PromptGroupView>> {
    edge.list_prompt_group_views(query.include_inactive.unwrap_or(false))
        .await
        .map(Json)
        .map_err(err_response)
}

async fn audit_group(
    edge: &Edge,
    auth: &AuthSession,
    reason: &str,
    view: &PromptGroupView,
) -> Result<(), (axum::http::StatusCode, Json<super::ErrorResponse>)> {
    audit::record(
        edge,
        audit::entry(
            edge,
            auth,
            action::PRICE_EDIT,
            "item_prompt_group",
            view.group.id.to_string(),
        )
        .reason(reason)
        .after(serde_json::json!({
            "name": view.group.name,
            "active": view.group.active,
            "prompt_count": view.prompts.len(),
            "assignment_count": view.assignments.len(),
        })),
    )
    .await
    .map_err(err_response)
}

pub(super) async fn create_prompt_group(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(req): Json<CreatePromptGroupRequest>,
) -> HandlerResult<PromptGroupView> {
    let view = edge.create_prompt_group(req).await.map_err(err_response)?;
    audit_group(&edge, &auth, "item_prompt_group_create", &view).await?;
    Ok(Json(view))
}

pub(super) async fn update_prompt_group(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdatePromptGroupRequest>,
) -> HandlerResult<PromptGroupView> {
    let view = edge
        .update_prompt_group(id, req)
        .await
        .map_err(err_response)?;
    audit_group(&edge, &auth, "item_prompt_group_update", &view).await?;
    Ok(Json(view))
}

pub(super) async fn create_item_prompt(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(group_id): Path<Uuid>,
    Json(req): Json<CreateItemPromptRequest>,
) -> HandlerResult<ItemPrompt> {
    let prompt = edge
        .create_item_prompt(group_id, req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "item_prompt",
            prompt.id.to_string(),
        )
        .reason("item_prompt_create")
        .after(serde_json::json!({
            "group_id": prompt.group_id.to_string(),
            "text": prompt.text,
            "required": prompt.required,
            "active": prompt.active,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(prompt))
}

pub(super) async fn update_item_prompt(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateItemPromptRequest>,
) -> HandlerResult<ItemPrompt> {
    let prompt = edge
        .update_item_prompt(id, req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "item_prompt",
            prompt.id.to_string(),
        )
        .reason("item_prompt_update")
        .after(serde_json::json!({
            "group_id": prompt.group_id.to_string(),
            "text": prompt.text,
            "required": prompt.required,
            "active": prompt.active,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(prompt))
}

pub(super) async fn create_prompt_assignment(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(group_id): Path<Uuid>,
    Json(req): Json<CreatePromptAssignmentRequest>,
) -> HandlerResult<PromptAssignment> {
    let assignment = edge
        .create_prompt_assignment(group_id, req)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "item_prompt_assignment",
            assignment.id.to_string(),
        )
        .reason("item_prompt_assignment_create")
        .after(serde_json::json!({
            "group_id": assignment.group_id.to_string(),
            "product_id": assignment.product_id.map(|id| id.to_string()),
            "category": assignment.category,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(assignment))
}

#[derive(Debug, Serialize)]
pub struct DeletedAssignmentResponse {
    pub deleted: bool,
}

pub(super) async fn delete_prompt_assignment(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
) -> HandlerResult<DeletedAssignmentResponse> {
    edge.delete_prompt_assignment(id)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "item_prompt_assignment",
            id.to_string(),
        )
        .reason("item_prompt_assignment_delete"),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(DeletedAssignmentResponse { deleted: true }))
}
