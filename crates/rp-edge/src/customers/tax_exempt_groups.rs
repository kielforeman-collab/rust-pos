//! Tax-exempt groups (Wave 8 #23; migration
//! `0036_tax_exempt_groups`).
//!
//! Management half over `rp-db::tax_exempt_groups`: list,
//! create, update/retire, membership assign/clear, the
//! effective-exemption view for one customer, and the expiry
//! warning report (delegated to `rp-reports`). The enforcement
//! half is pricing: `price_lines` resolves the customer's
//! effective exemption (own cert overrides, else inherit the
//! active group's) and zeroes tax only when it is valid;
//! expired taxes and warns on the preview/completed sale.

use chrono::{NaiveDate, Utc};
use rp_db::{EffectiveTaxExemption, TaxExemptGroup};
use rp_reports::TaxExemptExpiryReport;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTaxExemptGroupRequest {
    pub name: String,
    pub cert_number: String,
    /// `None` / omitted = cert does not expire.
    #[serde(default)]
    pub expires_on: Option<NaiveDate>,
}

/// Partial update: absent fields are left alone; explicit
/// `expires_on: null` clears the expiry (cert no longer
/// expires). Retiring is `active: false`; there is no delete.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateTaxExemptGroupRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub cert_number: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub expires_on: Option<Option<NaiveDate>>,
    #[serde(default)]
    pub active: Option<bool>,
}

/// Membership assign/clear body: `null` removes the customer
/// from any group.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetCustomerTaxExemptGroupRequest {
    #[serde(default)]
    pub tax_exempt_group_id: Option<Uuid>,
}

/// Distinguish absent (`None` = leave) from explicit `null`
/// (`Some(None)` = clear), as in the finance-charge settings.
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

fn normalize_name(raw: &str) -> Result<String, EdgeError> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(EdgeError::InvalidInput(
            "tax-exempt group name must not be blank".to_string(),
        ));
    }
    Ok(name)
}

fn normalize_cert(raw: &str) -> Result<String, EdgeError> {
    let cert = raw.trim().to_string();
    if cert.is_empty() {
        return Err(EdgeError::InvalidInput(
            "tax-exempt group cert number must not be blank".to_string(),
        ));
    }
    Ok(cert)
}

impl Edge {
    /// Groups for this org, name order. `include_inactive`
    /// also lists retired groups (management screen).
    pub async fn list_tax_exempt_groups(
        &self,
        include_inactive: bool,
    ) -> Result<Vec<TaxExemptGroup>, EdgeError> {
        Ok(
            rp_db::list_tax_exempt_groups(self.pool(), self.config().org_id, include_inactive)
                .await?,
        )
    }

    async fn ensure_group_name_free(
        &self,
        name: &str,
        exclude_id: Option<Uuid>,
    ) -> Result<(), EdgeError> {
        let existing =
            rp_db::list_tax_exempt_groups(self.pool(), self.config().org_id, true).await?;
        if existing
            .iter()
            .any(|g| Some(g.id) != exclude_id && g.name.eq_ignore_ascii_case(name))
        {
            return Err(EdgeError::InvalidInput(format!(
                "tax-exempt group {name:?} already exists"
            )));
        }
        Ok(())
    }

    pub async fn create_tax_exempt_group(
        &self,
        req: CreateTaxExemptGroupRequest,
    ) -> Result<TaxExemptGroup, EdgeError> {
        let name = normalize_name(&req.name)?;
        let cert_number = normalize_cert(&req.cert_number)?;
        self.ensure_group_name_free(&name, None).await?;
        let row = TaxExemptGroup {
            id: rp_domain::new_id(),
            org_id: self.config().org_id,
            name,
            cert_number,
            expires_on: req.expires_on,
            active: true,
            created_at: Utc::now(),
            member_count: 0,
        };
        rp_db::insert_tax_exempt_group(self.pool(), &row).await?;
        Ok(row)
    }

    /// Update / retire a group in this org.
    pub async fn update_tax_exempt_group(
        &self,
        id: Uuid,
        req: UpdateTaxExemptGroupRequest,
    ) -> Result<TaxExemptGroup, EdgeError> {
        let mut row = rp_db::get_tax_exempt_group(self.pool(), id).await?;
        if row.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!(
                "tax-exempt group {id} not found"
            )));
        }
        if let Some(name) = &req.name {
            row.name = normalize_name(name)?;
        }
        if let Some(cert) = &req.cert_number {
            row.cert_number = normalize_cert(cert)?;
        }
        if let Some(expires_on) = req.expires_on {
            row.expires_on = expires_on;
        }
        if let Some(active) = req.active {
            row.active = active;
        }
        self.ensure_group_name_free(&row.name, Some(row.id)).await?;
        rp_db::update_tax_exempt_group(self.pool(), &row).await?;
        Ok(rp_db::get_tax_exempt_group(self.pool(), id).await?)
    }

    /// Validate a group reference for membership: must exist,
    /// belong to this org, and be active (assigning into a
    /// retired group would silently confer nothing).
    pub(crate) async fn require_active_tax_exempt_group(
        &self,
        group_id: Uuid,
    ) -> Result<TaxExemptGroup, EdgeError> {
        let group = rp_db::get_tax_exempt_group(self.pool(), group_id)
            .await
            .map_err(|_| EdgeError::InvalidInput(format!("unknown tax-exempt group {group_id}")))?;
        if group.org_id != self.config().org_id {
            return Err(EdgeError::InvalidInput(format!(
                "unknown tax-exempt group {group_id}"
            )));
        }
        if !group.active {
            return Err(EdgeError::InvalidInput(format!(
                "tax-exempt group {} is retired",
                group.name
            )));
        }
        Ok(group)
    }

    /// Assign a customer to a group, or clear membership with
    /// `None`. Returns the customer's effective exemption
    /// after the change.
    pub async fn set_customer_tax_exempt_group(
        &self,
        customer_id: Uuid,
        group_id: Option<Uuid>,
    ) -> Result<EffectiveTaxExemption, EdgeError> {
        let customer = rp_db::get_customer(self.pool(), customer_id).await?;
        if customer.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!("customer {customer_id}")));
        }
        if let Some(group_id) = group_id {
            self.require_active_tax_exempt_group(group_id).await?;
        }
        rp_db::set_customer_tax_exempt_group(self.pool(), customer_id, group_id).await?;
        self.customer_tax_exemption(customer_id).await
    }

    /// One customer's effective exemption today (own override
    /// vs group inheritance, expiry, retired-group flag).
    pub async fn customer_tax_exemption(
        &self,
        customer_id: Uuid,
    ) -> Result<EffectiveTaxExemption, EdgeError> {
        let customer = rp_db::get_customer(self.pool(), customer_id).await?;
        if customer.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!("customer {customer_id}")));
        }
        Ok(rp_db::resolve_tax_exemption(
            self.pool(),
            self.config().org_id,
            Some(customer_id),
            Utc::now().date_naive(),
        )
        .await?)
    }

    /// Expired / expiring cert warnings (groups + customers).
    pub async fn tax_exempt_expiry_report(
        &self,
        as_of: NaiveDate,
        within_days: i64,
    ) -> Result<TaxExemptExpiryReport, EdgeError> {
        Ok(rp_reports::tax_exempt_expiry_report(
            self.pool(),
            self.config().org_id,
            as_of,
            within_days,
        )
        .await?)
    }
}
