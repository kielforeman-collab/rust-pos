//! Tax-exempt groups (Wave 8 #23; migration
//! `0036_tax_exempt_groups`).
//!
//! Customers sharing one exemption certificate join a group
//! (`customers.tax_exempt_group_id`, one group per customer)
//! instead of each carrying a copy of the cert. The group row
//! carries the cert number + expiry; retiring a group is
//! `active = false` (members stop being exempt; no delete, so
//! membership stays readable).
//!
//! Effective exemption ([`effective_exemption`], the one place
//! the precedence lives — checkout, returns, the expiry report
//! and tax remittance all call it):
//!
//! * A customer's own non-blank `tax_exempt_cert` **overrides**
//!   the group as a pair with its own `tax_exempt_expires`
//!   (`None` expiry = does not expire, the pre-#23 meaning).
//!   An expired own cert taxes even when the group cert is
//!   still valid — the override is authoritative, so staff fix
//!   or clear the own cert to fall back to the group.
//! * With no own cert, the customer **inherits** the active
//!   group's cert + expiry.
//! * Expired (expiry before the sale date) = taxed, flagged
//!   `expired` so the till and the expiry report can warn.
//!   Expiry on the sale date itself is still valid.
//! * A retired, dangling or other-org group confers nothing.
//!
//! The `Customer` model deliberately does not carry
//! `tax_exempt_group_id` (same side-column pattern as the
//! Wave 7 ship-to fields): membership is read/written here so
//! the customer insert/update/sync column lists stay untouched
//! and an update that knows nothing about groups cannot clear
//! membership by accident. Consequence, stated plainly:
//! reference-snapshot sync does not propagate group membership
//! or group rows yet (like saved customer ship-to).
//!
//! Write functions are generic over any sqlx executor, like
//! `return_reason_codes.rs`. Read functions take `&AnyPool`.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// One tax-exempt group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaxExemptGroup {
    pub id: Uuid,
    pub org_id: Uuid,
    /// Display name, unique per org (e.g. `School District 44`).
    pub name: String,
    /// The group's exemption certificate number.
    pub cert_number: String,
    /// Cert expiry; `None` = does not expire.
    pub expires_on: Option<NaiveDate>,
    /// Retired groups confer no exemption; members keep
    /// pointing at the row so history stays readable.
    pub active: bool,
    pub created_at: DateTime<Utc>,
    /// Customers currently in the group (computed on read;
    /// ignored on insert/update).
    #[serde(default)]
    pub member_count: i64,
}

/// Where a customer's effective exemption came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaxExemptionSource {
    /// The customer's own cert (override).
    Customer,
    /// Inherited from the customer's group.
    Group,
    /// No cert anywhere.
    None,
}

/// A customer's resolved tax exemption on one date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveTaxExemption {
    pub customer_id: Option<Uuid>,
    /// Group the customer belongs to, when the group row
    /// exists in the org (even if the own cert overrides it
    /// or the group is retired).
    pub group_id: Option<Uuid>,
    pub group_name: Option<String>,
    pub source: TaxExemptionSource,
    /// Effective cert number (own or inherited), if any.
    pub cert_number: Option<String>,
    /// Effective expiry; `None` with a cert = does not expire.
    pub expires_on: Option<NaiveDate>,
    /// True only when a cert is present and not expired on
    /// the resolution date — this is what zeroes tax.
    pub exempt: bool,
    /// A cert exists but expired before the resolution date:
    /// tax applies and the till/report should warn.
    pub expired: bool,
    /// The customer is in a retired group and has no own
    /// cert: tax applies; warn so staff can reactivate or
    /// move the customer.
    pub group_inactive: bool,
}

impl EffectiveTaxExemption {
    /// No customer / no cert: taxed, nothing to warn about.
    pub fn none(customer_id: Option<Uuid>) -> Self {
        Self {
            customer_id,
            group_id: None,
            group_name: None,
            source: TaxExemptionSource::None,
            cert_number: None,
            expires_on: None,
            exempt: false,
            expired: false,
            group_inactive: false,
        }
    }

    /// Human warning for the till when tax applies despite a
    /// cert on file, else `None`.
    pub fn warning(&self) -> Option<String> {
        if self.expired {
            let cert = self.cert_number.as_deref().unwrap_or("");
            let expires = self.expires_on.map(|d| d.to_string()).unwrap_or_default();
            Some(format!(
                "Tax-exempt certificate {cert} expired {expires} — tax applies."
            ))
        } else if self.group_inactive {
            Some(format!(
                "Tax-exempt group {} is retired — tax applies.",
                self.group_name.as_deref().unwrap_or("")
            ))
        } else {
            None
        }
    }
}

/// Resolve the effective exemption from the customer's own
/// cert pair and their group (already org-checked by the
/// caller; `None` = no group / dangling / other org).
/// Pure: the single precedence rule for every consumer.
pub fn effective_exemption(
    customer_id: Option<Uuid>,
    own_cert: Option<&str>,
    own_expires: Option<NaiveDate>,
    group: Option<&TaxExemptGroup>,
    on: NaiveDate,
) -> EffectiveTaxExemption {
    let mut out = EffectiveTaxExemption::none(customer_id);
    if let Some(group) = group {
        out.group_id = Some(group.id);
        out.group_name = Some(group.name.clone());
    }
    let own_cert = own_cert.map(str::trim).filter(|c| !c.is_empty());
    let (source, cert, expires) = if let Some(cert) = own_cert {
        (
            TaxExemptionSource::Customer,
            Some(cert.to_string()),
            own_expires,
        )
    } else if let Some(group) = group {
        if !group.active {
            out.group_inactive = true;
            return out;
        }
        let cert = group.cert_number.trim();
        if cert.is_empty() {
            return out;
        }
        (
            TaxExemptionSource::Group,
            Some(cert.to_string()),
            group.expires_on,
        )
    } else {
        return out;
    };
    out.source = source;
    out.cert_number = cert;
    out.expires_on = expires;
    out.expired = expires.is_some_and(|expires| expires < on);
    out.exempt = !out.expired;
    out
}

fn group_from_row(row: &sqlx::any::AnyRow) -> Result<TaxExemptGroup, DbError> {
    Ok(TaxExemptGroup {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        name: text_col(row, "name")?,
        cert_number: text_col(row, "cert_number")?,
        expires_on: opt_date_col(row, "expires_on")?,
        active: bool_col(row, "active")?,
        created_at: dt_col(row, "created_at")?,
        // Present on the list/get selects (subquery); absent
        // rows (plain `SELECT *` in tests) read as zero.
        member_count: i64_col(row, "member_count").unwrap_or(0),
    })
}

const GROUP_SELECT: &str = "SELECT g.*, \
    (SELECT COUNT(*) FROM customers c WHERE c.tax_exempt_group_id = g.id) AS member_count \
    FROM tax_exempt_groups g";

pub async fn insert_tax_exempt_group<'e, E>(
    executor: E,
    group: &TaxExemptGroup,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO tax_exempt_groups (id, org_id, name, cert_number, expires_on, active, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(uuid_str(group.id))
    .bind(uuid_str(group.org_id))
    .bind(&group.name)
    .bind(&group.cert_number)
    .bind(opt_date_str(group.expires_on))
    .bind(group.active)
    .bind(dt_str(group.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_tax_exempt_group(pool: &AnyPool, id: Uuid) -> Result<TaxExemptGroup, DbError> {
    let row = sqlx::query(&format!("{GROUP_SELECT} WHERE g.id = $1"))
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found("tax-exempt group"))?;
    group_from_row(&row)
}

/// All groups for the org, name order. Retired rows included
/// only when `include_inactive` (management screen); the
/// customer-form pick list wants active only.
pub async fn list_tax_exempt_groups(
    pool: &AnyPool,
    org_id: Uuid,
    include_inactive: bool,
) -> Result<Vec<TaxExemptGroup>, DbError> {
    let sql = if include_inactive {
        format!("{GROUP_SELECT} WHERE g.org_id = $1 ORDER BY g.name ASC")
    } else {
        format!("{GROUP_SELECT} WHERE g.org_id = $1 AND g.active = $2 ORDER BY g.name ASC")
    };
    let mut query = sqlx::query(&sql).bind(uuid_str(org_id));
    if !include_inactive {
        query = query.bind(true);
    }
    let rows = query.fetch_all(pool).await?;
    rows.iter().map(group_from_row).collect()
}

/// Rewrite a group's editable fields (everything but `id`,
/// `org_id`, `created_at`). Retiring is `active = false`.
pub async fn update_tax_exempt_group<'e, E>(
    executor: E,
    group: &TaxExemptGroup,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE tax_exempt_groups SET name = $1, cert_number = $2, expires_on = $3, active = $4 WHERE id = $5",
    )
    .bind(&group.name)
    .bind(&group.cert_number)
    .bind(opt_date_str(group.expires_on))
    .bind(group.active)
    .bind(uuid_str(group.id))
    .execute(executor)
    .await?;
    Ok(())
}

/// The group a customer belongs to (`None` = no group, or the
/// customer row does not exist).
pub async fn get_customer_tax_exempt_group_id(
    pool: &AnyPool,
    customer_id: Uuid,
) -> Result<Option<Uuid>, DbError> {
    let row = sqlx::query("SELECT tax_exempt_group_id FROM customers WHERE id = $1")
        .bind(uuid_str(customer_id))
        .fetch_optional(pool)
        .await?;
    match row {
        Some(row) => opt_uuid_col(&row, "tax_exempt_group_id"),
        None => Ok(None),
    }
}

/// Membership map for an org: customer id → group id, only
/// for customers in a group. One query for DTO enrichment
/// and reports instead of a lookup per customer.
pub async fn list_customer_tax_exempt_group_ids(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<BTreeMap<Uuid, Uuid>, DbError> {
    let rows = sqlx::query(
        "SELECT id, tax_exempt_group_id FROM customers \
         WHERE org_id = $1 AND tax_exempt_group_id IS NOT NULL",
    )
    .bind(uuid_str(org_id))
    .fetch_all(pool)
    .await?;
    let mut out = BTreeMap::new();
    for row in &rows {
        if let Some(group_id) = opt_uuid_col(row, "tax_exempt_group_id")? {
            out.insert(uuid_col(row, "id")?, group_id);
        }
    }
    Ok(out)
}

/// Set or clear a customer's group membership. Validation
/// (both rows exist, same org) is the caller's job, like the
/// ship-to setter.
pub async fn set_customer_tax_exempt_group<'e, E>(
    executor: E,
    customer_id: Uuid,
    group_id: Option<Uuid>,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE customers SET tax_exempt_group_id = $1 WHERE id = $2")
        .bind(opt_uuid_str(group_id))
        .bind(uuid_str(customer_id))
        .execute(executor)
        .await?;
    Ok(())
}

/// Resolve one customer's effective exemption on `on`.
/// Unknown / other-org customer, dangling or other-org group:
/// not exempt (the till must keep selling; a bad reference
/// never zeroes tax and never fails the sale).
pub async fn resolve_tax_exemption(
    pool: &AnyPool,
    org_id: Uuid,
    customer_id: Option<Uuid>,
    on: NaiveDate,
) -> Result<EffectiveTaxExemption, DbError> {
    let Some(customer_id) = customer_id else {
        return Ok(EffectiveTaxExemption::none(None));
    };
    let customer = match crate::get_customer(pool, customer_id).await {
        Ok(customer) if customer.org_id == org_id => customer,
        _ => return Ok(EffectiveTaxExemption::none(Some(customer_id))),
    };
    let group = match get_customer_tax_exempt_group_id(pool, customer_id).await? {
        Some(group_id) => match get_tax_exempt_group(pool, group_id).await {
            Ok(group) if group.org_id == org_id => Some(group),
            _ => None,
        },
        None => None,
    };
    Ok(effective_exemption(
        Some(customer_id),
        customer.tax_exempt_cert.as_deref(),
        customer.tax_exempt_expires,
        group.as_ref(),
        on,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(active: bool, expires_on: Option<NaiveDate>) -> TaxExemptGroup {
        TaxExemptGroup {
            id: Uuid::from_u128(0x61),
            org_id: Uuid::from_u128(0x62),
            name: "District".to_string(),
            cert_number: "GROUP-CERT".to_string(),
            expires_on,
            active,
            created_at: Utc::now(),
            member_count: 0,
        }
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn inheritance_override_and_expiry_precedence() {
        let on = date(2026, 12, 19);
        let valid_group = group(true, Some(date(2027, 1, 31)));
        // Inherit: no own cert, group cert valid.
        let eff = effective_exemption(None, None, None, Some(&valid_group), on);
        assert!(eff.exempt && !eff.expired);
        assert_eq!(eff.source, TaxExemptionSource::Group);
        assert_eq!(eff.cert_number.as_deref(), Some("GROUP-CERT"));
        // Override valid own cert wins over an expired group.
        let expired_group = group(true, Some(date(2026, 1, 1)));
        let eff = effective_exemption(
            None,
            Some("OWN-CERT"),
            Some(date(2028, 1, 1)),
            Some(&expired_group),
            on,
        );
        assert!(eff.exempt);
        assert_eq!(eff.source, TaxExemptionSource::Customer);
        // Override expired own cert taxes even though the
        // group cert is valid (override is authoritative).
        let eff = effective_exemption(
            None,
            Some("OWN-CERT"),
            Some(date(2026, 12, 18)),
            Some(&valid_group),
            on,
        );
        assert!(!eff.exempt && eff.expired);
        assert!(eff.warning().unwrap().contains("OWN-CERT"));
        // Own cert with no expiry never expires, group or not.
        let eff = effective_exemption(None, Some("OWN-CERT"), None, Some(&expired_group), on);
        assert!(eff.exempt && eff.expires_on.is_none());
        // Inherited expired group cert: taxed + warned.
        let eff = effective_exemption(None, None, None, Some(&expired_group), on);
        assert!(!eff.exempt && eff.expired);
        // Expiry on the day itself is still valid.
        let eff = effective_exemption(None, Some("C"), Some(on), None, on);
        assert!(eff.exempt);
        // Retired group confers nothing, flagged separately.
        let retired = group(false, Some(date(2027, 1, 31)));
        let eff = effective_exemption(None, None, None, Some(&retired), on);
        assert!(!eff.exempt && !eff.expired && eff.group_inactive);
        // Blank own cert counts as no cert: inherit.
        let eff = effective_exemption(None, Some("  "), None, Some(&valid_group), on);
        assert!(eff.exempt && eff.source == TaxExemptionSource::Group);
        // Nothing anywhere.
        let eff = effective_exemption(None, None, None, None, on);
        assert!(!eff.exempt && eff.warning().is_none());
    }
}
