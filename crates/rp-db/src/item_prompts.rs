//! Item prompts at the till (Wave 8 #28; migration
//! `0038_item_prompts`).
//!
//! Prompt groups are assigned to products and/or free-text
//! product categories; adding a prompted item to the cart
//! opens a till modal asking the group's questions. A
//! `required` prompt blocks checkout (and layaway) until
//! answered — enforcement lives in the edge service, which
//! also snapshots answers onto the transaction line's
//! existing `prompts_json` column. This module is storage
//! plus [`list_applicable_item_prompts`], the one resolver
//! the till modal and checkout validation share.
//!
//! Write functions are generic over any sqlx executor, like
//! `tax_exempt_groups.rs`. Read functions take `&AnyPool`.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// One prompt group (e.g. `Tintable bases`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptGroup {
    pub id: Uuid,
    pub org_id: Uuid,
    /// Display name, unique per org.
    pub name: String,
    /// Retired groups stop firing; no delete, so line
    /// snapshots stay readable.
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

/// One prompt definition inside a group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemPrompt {
    pub id: Uuid,
    pub org_id: Uuid,
    pub group_id: Uuid,
    /// The question the till modal asks.
    pub text: String,
    /// Required prompts block checkout/layaway until
    /// answered with non-blank text.
    pub required: bool,
    /// Modal order within the group (then text).
    pub sort_order: i32,
    /// Retired prompts stop firing without retiring the
    /// whole group.
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

/// A group attached to exactly one product or one free-text
/// product category (matching `products.category` trimmed
/// and case-insensitively, like promotions).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptAssignment {
    pub id: Uuid,
    pub org_id: Uuid,
    pub group_id: Uuid,
    pub product_id: Option<Uuid>,
    pub category: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// One prompt that applies to a product, with its group
/// named — what the till modal renders and checkout
/// validates against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplicableItemPrompt {
    pub id: Uuid,
    pub group_id: Uuid,
    pub group_name: String,
    pub text: String,
    pub required: bool,
    pub sort_order: i32,
}

fn group_from_row(row: &sqlx::any::AnyRow) -> Result<PromptGroup, DbError> {
    Ok(PromptGroup {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        name: text_col(row, "name")?,
        active: bool_col(row, "active")?,
        created_at: dt_col(row, "created_at")?,
    })
}

fn prompt_from_row(row: &sqlx::any::AnyRow) -> Result<ItemPrompt, DbError> {
    Ok(ItemPrompt {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        group_id: uuid_col(row, "group_id")?,
        text: text_col(row, "text")?,
        required: bool_col(row, "required")?,
        sort_order: i32_col(row, "sort_order")?,
        active: bool_col(row, "active")?,
        created_at: dt_col(row, "created_at")?,
    })
}

fn assignment_from_row(row: &sqlx::any::AnyRow) -> Result<PromptAssignment, DbError> {
    Ok(PromptAssignment {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        group_id: uuid_col(row, "group_id")?,
        product_id: opt_uuid_col(row, "product_id")?,
        category: opt_text_col(row, "category")?,
        created_at: dt_col(row, "created_at")?,
    })
}

pub async fn insert_prompt_group<'e, E>(executor: E, group: &PromptGroup) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO prompt_groups (id, org_id, name, active, created_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(uuid_str(group.id))
    .bind(uuid_str(group.org_id))
    .bind(&group.name)
    .bind(group.active)
    .bind(dt_str(group.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_prompt_group(pool: &AnyPool, id: Uuid) -> Result<PromptGroup, DbError> {
    let row = sqlx::query("SELECT * FROM prompt_groups WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found("prompt group"))?;
    group_from_row(&row)
}

/// All groups for the org, name order. Retired rows are
/// included only when `include_inactive` (management
/// screen).
pub async fn list_prompt_groups(
    pool: &AnyPool,
    org_id: Uuid,
    include_inactive: bool,
) -> Result<Vec<PromptGroup>, DbError> {
    let sql = if include_inactive {
        "SELECT * FROM prompt_groups WHERE org_id = $1 ORDER BY name ASC"
    } else {
        "SELECT * FROM prompt_groups WHERE org_id = $1 AND active = $2 ORDER BY name ASC"
    };
    let mut query = sqlx::query(sql).bind(uuid_str(org_id));
    if !include_inactive {
        query = query.bind(true);
    }
    let rows = query.fetch_all(pool).await?;
    rows.iter().map(group_from_row).collect()
}

/// Rewrite a group's editable fields (name / active).
/// Retiring is `active = false`.
pub async fn update_prompt_group<'e, E>(executor: E, group: &PromptGroup) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE prompt_groups SET name = $1, active = $2 WHERE id = $3")
        .bind(&group.name)
        .bind(group.active)
        .bind(uuid_str(group.id))
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn insert_item_prompt<'e, E>(executor: E, prompt: &ItemPrompt) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO item_prompts (id, org_id, group_id, text, required, sort_order, active, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(uuid_str(prompt.id))
    .bind(uuid_str(prompt.org_id))
    .bind(uuid_str(prompt.group_id))
    .bind(&prompt.text)
    .bind(prompt.required)
    .bind(prompt.sort_order)
    .bind(prompt.active)
    .bind(dt_str(prompt.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_item_prompt(pool: &AnyPool, id: Uuid) -> Result<ItemPrompt, DbError> {
    let row = sqlx::query("SELECT * FROM item_prompts WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found("item prompt"))?;
    prompt_from_row(&row)
}

/// One group's prompts in modal order, retired included
/// (management screen shows them; the resolver filters).
pub async fn list_item_prompts_for_group(
    pool: &AnyPool,
    group_id: Uuid,
) -> Result<Vec<ItemPrompt>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM item_prompts WHERE group_id = $1 ORDER BY sort_order ASC, text ASC",
    )
    .bind(uuid_str(group_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(prompt_from_row).collect()
}

/// Rewrite a prompt's editable fields (text / required /
/// sort order / active). Retiring is `active = false`.
pub async fn update_item_prompt<'e, E>(executor: E, prompt: &ItemPrompt) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE item_prompts SET text = $1, required = $2, sort_order = $3, active = $4 WHERE id = $5",
    )
    .bind(&prompt.text)
    .bind(prompt.required)
    .bind(prompt.sort_order)
    .bind(prompt.active)
    .bind(uuid_str(prompt.id))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_prompt_assignment<'e, E>(
    executor: E,
    assignment: &PromptAssignment,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO prompt_assignments (id, org_id, group_id, product_id, category, created_at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(uuid_str(assignment.id))
    .bind(uuid_str(assignment.org_id))
    .bind(uuid_str(assignment.group_id))
    .bind(opt_uuid_str(assignment.product_id))
    .bind(&assignment.category)
    .bind(dt_str(assignment.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_prompt_assignment(pool: &AnyPool, id: Uuid) -> Result<PromptAssignment, DbError> {
    let row = sqlx::query("SELECT * FROM prompt_assignments WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found("prompt assignment"))?;
    assignment_from_row(&row)
}

/// One group's assignments, oldest first (management
/// screen).
pub async fn list_prompt_assignments_for_group(
    pool: &AnyPool,
    group_id: Uuid,
) -> Result<Vec<PromptAssignment>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM prompt_assignments WHERE group_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(uuid_str(group_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(assignment_from_row).collect()
}

/// Remove one assignment (unassigning is a real delete —
/// unlike groups/prompts there is no history to keep; line
/// answer snapshots are self-contained).
pub async fn delete_prompt_assignment<'e, E>(executor: E, id: Uuid) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("DELETE FROM prompt_assignments WHERE id = $1")
        .bind(uuid_str(id))
        .execute(executor)
        .await?;
    Ok(())
}

/// The prompts that apply to one product: active prompts in
/// active groups assigned to the product itself or to its
/// category (trimmed, case-insensitive). A group assigned
/// both ways contributes each prompt once. Ordered by group
/// name, then modal order. Dangling / other-org rows never
/// match (every table is org-checked in the join).
pub async fn list_applicable_item_prompts(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
    category: Option<&str>,
) -> Result<Vec<ApplicableItemPrompt>, DbError> {
    let rows = sqlx::query(
        "SELECT p.id AS id, p.group_id AS group_id, g.name AS group_name, \
                p.text AS text, p.required AS required, p.sort_order AS sort_order \
         FROM prompt_assignments a \
         JOIN prompt_groups g ON g.id = a.group_id AND g.org_id = a.org_id \
         JOIN item_prompts p ON p.group_id = g.id AND p.org_id = a.org_id \
         WHERE a.org_id = $1 AND g.active = $2 AND p.active = $2 \
           AND (a.product_id = $3 \
                OR ($4 IS NOT NULL AND a.category IS NOT NULL \
                    AND UPPER(TRIM(a.category)) = UPPER(TRIM($4)))) \
         ORDER BY g.name ASC, p.sort_order ASC, p.text ASC",
    )
    .bind(uuid_str(org_id))
    .bind(true)
    .bind(uuid_str(product_id))
    .bind(category)
    .fetch_all(pool)
    .await?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for row in &rows {
        let id = uuid_col(row, "id")?;
        if !seen.insert(id) {
            continue;
        }
        out.push(ApplicableItemPrompt {
            id,
            group_id: uuid_col(row, "group_id")?,
            group_name: text_col(row, "group_name")?,
            text: text_col(row, "text")?,
            required: bool_col(row, "required")?,
            sort_order: i32_col(row, "sort_order")?,
        });
    }
    Ok(out)
}
