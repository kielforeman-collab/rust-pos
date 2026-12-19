//! Return reason codes + voided/duplicate reports (Wave 7 #27;
//! migration `0033_return_reason_codes`).
//!
//! The management half over the `rp-db::return_reason_codes`
//! repositories: list (seeding the generic defaults for a fresh
//! org), create, and update/retire. The enforcement half is in
//! [`crate::edge`] `returns`: a return without a reason code, or
//! naming an unknown / other-org / retired code, is rejected
//! before any refund is issued.
//!
//! The two read-only reports delegate to `rp-reports`
//! (`voided_orders_report` / `duplicate_invoices_report`), like
//! the BI wrappers in [`crate::bi`]; they live here so the whole
//! #27 surface is one module.

use chrono::{NaiveDate, Utc};
use rp_db::ReturnReasonCode;
use rp_reports::{DuplicateInvoicesReport, VoidedOrdersReport};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateReturnReasonCodeRequest {
    /// Short stable key, unique per org. Stored upper-cased with
    /// spaces folded to `_` (e.g. `wrong item` → `WRONG_ITEM`).
    pub code: String,
    /// Till display label.
    pub name: String,
    /// Pick-list order; defaults to after the seeded defaults.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

/// Partial update: absent fields are left alone. Retiring a code
/// is `active: false`; there is no delete.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateReturnReasonCodeRequest {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub active: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<i32>,
}

/// Normalize a code key: trim, upper-case, fold runs of
/// whitespace / `-` to one `_`. The result must be non-empty and
/// use only `A-Z`, `0-9`, `_`.
fn normalize_code(raw: &str) -> Result<String, EdgeError> {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_whitespace() || ch == '-' {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
        } else {
            out.push(ch.to_ascii_uppercase());
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty()
        || !out
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(EdgeError::InvalidInput(format!(
            "return reason code must use letters, digits and underscores, got {raw:?}"
        )));
    }
    Ok(out)
}

fn normalize_name(raw: &str) -> Result<String, EdgeError> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(EdgeError::InvalidInput(
            "return reason code name must not be blank".to_string(),
        ));
    }
    Ok(name)
}

impl Edge {
    /// Codes for this org in pick-list order, seeding the
    /// generic defaults first when the org has none.
    /// `include_inactive` also lists retired codes (management
    /// screen); the till pick list passes `false`.
    pub async fn list_return_reason_codes(
        &self,
        include_inactive: bool,
    ) -> Result<Vec<ReturnReasonCode>, EdgeError> {
        rp_db::ensure_default_return_reason_codes(self.pool(), self.config().org_id).await?;
        Ok(
            rp_db::list_return_reason_codes(self.pool(), self.config().org_id, include_inactive)
                .await?,
        )
    }

    /// Create a code. A duplicate `code` in the org is refused
    /// with a plain message, not a raw constraint error.
    pub async fn create_return_reason_code(
        &self,
        req: CreateReturnReasonCodeRequest,
    ) -> Result<ReturnReasonCode, EdgeError> {
        let code = normalize_code(&req.code)?;
        let name = normalize_name(&req.name)?;
        rp_db::ensure_default_return_reason_codes(self.pool(), self.config().org_id).await?;
        let existing =
            rp_db::list_return_reason_codes(self.pool(), self.config().org_id, true).await?;
        if existing.iter().any(|c| c.code == code) {
            return Err(EdgeError::InvalidInput(format!(
                "return reason code {code} already exists"
            )));
        }
        let row = ReturnReasonCode {
            id: rp_domain::new_id(),
            org_id: self.config().org_id,
            code,
            name,
            active: true,
            sort_order: req.sort_order.unwrap_or(100),
            created_at: Utc::now(),
        };
        rp_db::insert_return_reason_code(self.pool(), &row).await?;
        Ok(row)
    }

    /// Update / retire a code in this org. Renaming onto another
    /// code's key is refused.
    pub async fn update_return_reason_code(
        &self,
        id: Uuid,
        req: UpdateReturnReasonCodeRequest,
    ) -> Result<ReturnReasonCode, EdgeError> {
        let mut row = rp_db::get_return_reason_code(self.pool(), id).await?;
        if row.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!(
                "return reason code {id} not found"
            )));
        }
        if let Some(code) = &req.code {
            row.code = normalize_code(code)?;
        }
        if let Some(name) = &req.name {
            row.name = normalize_name(name)?;
        }
        if let Some(active) = req.active {
            row.active = active;
        }
        if let Some(sort_order) = req.sort_order {
            row.sort_order = sort_order;
        }
        let existing =
            rp_db::list_return_reason_codes(self.pool(), self.config().org_id, true).await?;
        if existing
            .iter()
            .any(|c| c.id != row.id && c.code == row.code)
        {
            return Err(EdgeError::InvalidInput(format!(
                "return reason code {} already exists",
                row.code
            )));
        }
        rp_db::update_return_reason_code(self.pool(), &row).await?;
        Ok(row)
    }

    /// Validate the reason pick for a return: required, must
    /// exist in this org, and must be active. Called before any
    /// refund work so a rejected return moves no money. Seeds
    /// the defaults first, so a fresh org's till pick (which
    /// listed them) always resolves.
    pub(crate) async fn require_return_reason_code(
        &self,
        reason_code_id: Option<Uuid>,
    ) -> Result<ReturnReasonCode, EdgeError> {
        let Some(id) = reason_code_id else {
            return Err(EdgeError::InvalidInput(
                "return reason code is required".to_string(),
            ));
        };
        rp_db::ensure_default_return_reason_codes(self.pool(), self.config().org_id).await?;
        let row = rp_db::get_return_reason_code(self.pool(), id)
            .await
            .map_err(|_| EdgeError::InvalidInput(format!("unknown return reason code {id}")))?;
        if row.org_id != self.config().org_id {
            return Err(EdgeError::InvalidInput(format!(
                "unknown return reason code {id}"
            )));
        }
        if !row.active {
            return Err(EdgeError::InvalidInput(format!(
                "return reason code {} is inactive",
                row.code
            )));
        }
        Ok(row)
    }

    /// Voided transactions at one store over `[from, to]`, with
    /// the void actor from the audit trail (Wave 7 #27).
    pub async fn voided_orders_report(
        &self,
        store_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<VoidedOrdersReport, EdgeError> {
        Ok(rp_reports::voided_orders_report(
            self.pool(),
            self.config().org_id,
            Some(store_id),
            from,
            to,
            self.currency(),
        )
        .await?)
    }

    /// Suspected duplicate completed sales at one store over
    /// `[from, to]` (Wave 7 #27).
    pub async fn duplicate_invoices_report(
        &self,
        store_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<DuplicateInvoicesReport, EdgeError> {
        Ok(rp_reports::duplicate_invoices_report(
            self.pool(),
            self.config().org_id,
            Some(store_id),
            from,
            to,
            self.currency(),
        )
        .await?)
    }
}
