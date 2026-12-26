//! Item prompts at the till (Wave 8 #28; migration
//! `0038_item_prompts`).
//!
//! Management half over `rp-db::item_prompts`: prompt
//! groups, their prompt definitions, and product/category
//! assignments. The till half is the modal on add-to-cart
//! (`GET /pos/item-prompts?product_id=`) plus enforcement
//! here: [`Edge::validate_prompt_answers`] runs before
//! pricing at checkout and layaway (required prompts block
//! completion until answered) and in record-only mode for
//! quotes. Holds park answers in the sale payload, so a
//! resumed hold does not re-prompt answered lines; the
//! completion check re-derives applicable prompts, so a
//! required prompt added while a hold was parked still
//! blocks checkout until answered.
//!
//! Answers snapshot onto the transaction line's existing
//! `prompts_json` as an array of `{prompt_id, group_id,
//! group_name, text, required, answer}` — the question as
//! asked at sale time, displayed on the invoice/ticket.

use std::collections::BTreeMap;

use chrono::Utc;
use rp_db::{ApplicableItemPrompt, ItemPrompt, PromptAssignment, PromptGroup};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;
use crate::types::SaleLineInput;

/// Longest prompt answer the edge accepts. An answer is a
/// colour/formula/note, not a document.
pub const MAX_PROMPT_ANSWER_CHARS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePromptGroupRequest {
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdatePromptGroupRequest {
    #[serde(default)]
    pub name: Option<String>,
    /// Retiring is `active: false`; there is no delete.
    #[serde(default)]
    pub active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateItemPromptRequest {
    pub text: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub sort_order: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateItemPromptRequest {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub required: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<i32>,
    /// Retiring is `active: false`; there is no delete.
    #[serde(default)]
    pub active: Option<bool>,
}

/// Assign a group to exactly one product or one free-text
/// category (matching `products.category`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CreatePromptAssignmentRequest {
    #[serde(default)]
    pub product_id: Option<Uuid>,
    #[serde(default)]
    pub category: Option<String>,
}

/// One group with its prompts and assignments — the
/// management screen's row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptGroupView {
    #[serde(flatten)]
    pub group: PromptGroup,
    pub prompts: Vec<ItemPrompt>,
    pub assignments: Vec<PromptAssignment>,
}

fn normalize_name(raw: &str) -> Result<String, EdgeError> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(EdgeError::InvalidInput(
            "prompt group name must not be blank".to_string(),
        ));
    }
    Ok(name)
}

fn normalize_text(raw: &str) -> Result<String, EdgeError> {
    let text = raw.trim().to_string();
    if text.is_empty() {
        return Err(EdgeError::InvalidInput(
            "prompt text must not be blank".to_string(),
        ));
    }
    Ok(text)
}

impl Edge {
    /// Groups with prompts + assignments, name order.
    /// `include_inactive` also lists retired groups
    /// (management screen).
    pub async fn list_prompt_group_views(
        &self,
        include_inactive: bool,
    ) -> Result<Vec<PromptGroupView>, EdgeError> {
        let groups =
            rp_db::list_prompt_groups(self.pool(), self.config().org_id, include_inactive).await?;
        let mut views = Vec::with_capacity(groups.len());
        for group in groups {
            views.push(self.prompt_group_view(group).await?);
        }
        Ok(views)
    }

    async fn prompt_group_view(&self, group: PromptGroup) -> Result<PromptGroupView, EdgeError> {
        let prompts = rp_db::list_item_prompts_for_group(self.pool(), group.id).await?;
        let assignments = rp_db::list_prompt_assignments_for_group(self.pool(), group.id).await?;
        Ok(PromptGroupView {
            group,
            prompts,
            assignments,
        })
    }

    async fn require_prompt_group(&self, id: Uuid) -> Result<PromptGroup, EdgeError> {
        let group = rp_db::get_prompt_group(self.pool(), id).await?;
        if group.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!("prompt group {id} not found")));
        }
        Ok(group)
    }

    async fn ensure_prompt_group_name_free(
        &self,
        name: &str,
        exclude_id: Option<Uuid>,
    ) -> Result<(), EdgeError> {
        let existing = rp_db::list_prompt_groups(self.pool(), self.config().org_id, true).await?;
        if existing
            .iter()
            .any(|g| Some(g.id) != exclude_id && g.name.eq_ignore_ascii_case(name))
        {
            return Err(EdgeError::InvalidInput(format!(
                "prompt group {name:?} already exists"
            )));
        }
        Ok(())
    }

    pub async fn create_prompt_group(
        &self,
        req: CreatePromptGroupRequest,
    ) -> Result<PromptGroupView, EdgeError> {
        let name = normalize_name(&req.name)?;
        self.ensure_prompt_group_name_free(&name, None).await?;
        let group = PromptGroup {
            id: rp_domain::new_id(),
            org_id: self.config().org_id,
            name,
            active: true,
            created_at: Utc::now(),
        };
        rp_db::insert_prompt_group(self.pool(), &group).await?;
        self.prompt_group_view(group).await
    }

    /// Update / retire a group in this org.
    pub async fn update_prompt_group(
        &self,
        id: Uuid,
        req: UpdatePromptGroupRequest,
    ) -> Result<PromptGroupView, EdgeError> {
        let mut group = self.require_prompt_group(id).await?;
        if let Some(name) = &req.name {
            group.name = normalize_name(name)?;
        }
        if let Some(active) = req.active {
            group.active = active;
        }
        self.ensure_prompt_group_name_free(&group.name, Some(group.id))
            .await?;
        rp_db::update_prompt_group(self.pool(), &group).await?;
        self.prompt_group_view(group).await
    }

    pub async fn create_item_prompt(
        &self,
        group_id: Uuid,
        req: CreateItemPromptRequest,
    ) -> Result<ItemPrompt, EdgeError> {
        self.require_prompt_group(group_id).await?;
        let prompt = ItemPrompt {
            id: rp_domain::new_id(),
            org_id: self.config().org_id,
            group_id,
            text: normalize_text(&req.text)?,
            required: req.required,
            sort_order: req.sort_order,
            active: true,
            created_at: Utc::now(),
        };
        rp_db::insert_item_prompt(self.pool(), &prompt).await?;
        Ok(prompt)
    }

    /// Update / retire one prompt in this org.
    pub async fn update_item_prompt(
        &self,
        id: Uuid,
        req: UpdateItemPromptRequest,
    ) -> Result<ItemPrompt, EdgeError> {
        let mut prompt = rp_db::get_item_prompt(self.pool(), id).await?;
        if prompt.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!("item prompt {id} not found")));
        }
        if let Some(text) = &req.text {
            prompt.text = normalize_text(text)?;
        }
        if let Some(required) = req.required {
            prompt.required = required;
        }
        if let Some(sort_order) = req.sort_order {
            prompt.sort_order = sort_order;
        }
        if let Some(active) = req.active {
            prompt.active = active;
        }
        rp_db::update_item_prompt(self.pool(), &prompt).await?;
        Ok(rp_db::get_item_prompt(self.pool(), id).await?)
    }

    pub async fn create_prompt_assignment(
        &self,
        group_id: Uuid,
        req: CreatePromptAssignmentRequest,
    ) -> Result<PromptAssignment, EdgeError> {
        self.require_prompt_group(group_id).await?;
        let category = req
            .category
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty());
        match (req.product_id, &category) {
            (Some(_), None) | (None, Some(_)) => {}
            _ => {
                return Err(EdgeError::InvalidInput(
                    "prompt assignment needs exactly one scope: product_id or category".to_string(),
                ));
            }
        }
        if let Some(product_id) = req.product_id {
            let product = rp_db::get_product(self.pool(), product_id)
                .await
                .map_err(|_| EdgeError::InvalidInput(format!("unknown product {product_id}")))?;
            if product.org_id != self.config().org_id {
                return Err(EdgeError::InvalidInput(format!(
                    "unknown product {product_id}"
                )));
            }
        }
        let existing = rp_db::list_prompt_assignments_for_group(self.pool(), group_id).await?;
        let duplicate = existing
            .iter()
            .any(|a| match (a.product_id, req.product_id) {
                (Some(existing), Some(new)) => existing == new,
                _ => match (&a.category, &category) {
                    (Some(existing), Some(new)) => existing.trim().eq_ignore_ascii_case(new),
                    _ => false,
                },
            });
        if duplicate {
            return Err(EdgeError::InvalidInput(
                "prompt group is already assigned there".to_string(),
            ));
        }
        let assignment = PromptAssignment {
            id: rp_domain::new_id(),
            org_id: self.config().org_id,
            group_id,
            product_id: req.product_id,
            category,
            created_at: Utc::now(),
        };
        rp_db::insert_prompt_assignment(self.pool(), &assignment).await?;
        Ok(assignment)
    }

    /// Unassign a group from a product/category (real
    /// delete; line answer snapshots are self-contained).
    pub async fn delete_prompt_assignment(&self, id: Uuid) -> Result<(), EdgeError> {
        let assignment = rp_db::get_prompt_assignment(self.pool(), id).await?;
        if assignment.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!(
                "prompt assignment {id} not found"
            )));
        }
        rp_db::delete_prompt_assignment(self.pool(), id).await?;
        Ok(())
    }

    /// Prompts that apply to one product — the till modal's
    /// questions on add-to-cart. An unknown product (manual
    /// entry with a synthetic id) has no category on file
    /// and prompts nothing.
    pub async fn applicable_item_prompts(
        &self,
        product_id: Uuid,
    ) -> Result<Vec<ApplicableItemPrompt>, EdgeError> {
        let product = match rp_db::get_product(self.pool(), product_id).await {
            Ok(product) if product.org_id == self.config().org_id => product,
            _ => return Ok(Vec::new()),
        };
        Ok(rp_db::list_applicable_item_prompts(
            self.pool(),
            self.config().org_id,
            product_id,
            product.category.as_deref(),
        )
        .await?)
    }

    /// Validate each line's prompt answers and build the
    /// `prompts_json` snapshot per line (answered prompts
    /// only, question text/group as asked now).
    ///
    /// `require_complete` (checkout, layaway): a required
    /// prompt with no non-blank answer is a clear error
    /// naming the prompt and line, before any pricing or
    /// authorization. Quotes pass `false` — a quote may be
    /// recorded with required prompts still open.
    ///
    /// Answers naming a prompt that no longer applies
    /// (retired/unassigned since the hold was parked) are
    /// dropped rather than blocking the sale; blank answers
    /// count as unanswered; a repeated prompt keeps the
    /// last answer. Over-long answers are rejected either
    /// way.
    pub async fn validate_prompt_answers(
        &self,
        lines: &[SaleLineInput],
        require_complete: bool,
    ) -> Result<Vec<serde_json::Value>, EdgeError> {
        let mut snapshots = Vec::with_capacity(lines.len());
        for line in lines {
            let applicable = self.applicable_item_prompts(line.product_id).await?;
            let mut answers: BTreeMap<Uuid, String> = BTreeMap::new();
            for answer in &line.prompt_answers {
                let text = answer.answer.trim().to_string();
                if text.chars().count() > MAX_PROMPT_ANSWER_CHARS {
                    return Err(EdgeError::InvalidInput(format!(
                        "prompt answer for {} must be at most {MAX_PROMPT_ANSWER_CHARS} characters",
                        line.sku
                    )));
                }
                if !text.is_empty() {
                    answers.insert(answer.prompt_id, text);
                }
            }
            let mut snapshot = Vec::new();
            for prompt in &applicable {
                match answers.get(&prompt.id) {
                    Some(answer) => snapshot.push(serde_json::json!({
                        "prompt_id": prompt.id.to_string(),
                        "group_id": prompt.group_id.to_string(),
                        "group_name": prompt.group_name,
                        "text": prompt.text,
                        "required": prompt.required,
                        "answer": answer,
                    })),
                    None if prompt.required && require_complete => {
                        return Err(EdgeError::InvalidInput(format!(
                            "item prompt required for {} ({}): {}",
                            line.sku, line.description, prompt.text
                        )));
                    }
                    None => {}
                }
            }
            snapshots.push(serde_json::Value::Array(snapshot));
        }
        Ok(snapshots)
    }
}
