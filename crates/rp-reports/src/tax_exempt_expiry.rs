//! Tax-exempt certificate expiry warnings (Wave 8 #23).
//!
//! Lists every certificate that is already expired or expires
//! within a warning window, so staff can renew it before the
//! till starts taxing a customer who should be exempt:
//!
//! * one row per **group** (active groups only) whose cert is
//!   expired / expiring — even with no members yet;
//! * one row per **customer** whose *effective* cert (own
//!   override, else inherited group cert —
//!   `rp_db::effective_exemption`) is expired / expiring.
//!   A member inheriting a soon-to-expire group cert appears
//!   alongside the group row, so the report shows exactly who
//!   is affected; a customer whose own cert overrides the
//!   group is judged on the own cert only.
//!
//! Certs with no expiry never appear. Rows sort by expiry
//! date (most overdue first), then name.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;

/// Default warning window in days.
pub const DEFAULT_EXPIRY_WARNING_DAYS: i64 = 90;

/// One expiring / expired certificate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaxExemptExpiryRow {
    /// `group` or `customer`.
    pub entity_type: String,
    /// Group id or customer id, per `entity_type`.
    pub entity_id: Uuid,
    /// Group name, or customer company / person name.
    pub name: String,
    pub account_number: Option<String>,
    /// The customer's group, when the row is a customer in one.
    pub group_id: Option<Uuid>,
    pub group_name: Option<String>,
    /// `customer` (own cert) or `group` (inherited / the
    /// group's own row).
    pub source: String,
    pub cert_number: String,
    pub expires_on: NaiveDate,
    /// Negative when already expired.
    pub days_until_expiry: i64,
    /// `expired` or `expiring_soon`.
    pub status: String,
    /// Members affected; group rows only.
    pub member_count: Option<i64>,
}

/// Expiry warnings for an org as of a date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaxExemptExpiryReport {
    pub org_id: Uuid,
    pub as_of: NaiveDate,
    pub within_days: i64,
    pub rows: Vec<TaxExemptExpiryRow>,
    pub expired_count: usize,
    pub expiring_soon_count: usize,
}

impl TaxExemptExpiryReport {
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Tax-exempt expiry warnings — as of {} (within {} days): {} expired, {} expiring soon\n",
            self.as_of, self.within_days, self.expired_count, self.expiring_soon_count
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  [{}] {} cert {} expires {} ({} days)\n",
                row.status, row.name, row.cert_number, row.expires_on, row.days_until_expiry
            ));
        }
        out
    }
}

fn customer_name(customer: &rp_db::models::Customer) -> String {
    if let Some(company) = customer
        .company_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return company.to_string();
    }
    let person = format!(
        "{} {}",
        customer.first_name.as_deref().unwrap_or("").trim(),
        customer.last_name.as_deref().unwrap_or("").trim()
    )
    .trim()
    .to_string();
    if person.is_empty() {
        customer.account_number.clone()
    } else {
        person
    }
}

/// Build the expiry-warning report. `within_days` must be
/// 0..=3650; already-expired certs always appear.
pub async fn tax_exempt_expiry_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    as_of: NaiveDate,
    within_days: i64,
) -> Result<TaxExemptExpiryReport, ReportError> {
    if !(0..=3650).contains(&within_days) {
        return Err(ReportError::InvalidInput(format!(
            "within_days must be between 0 and 3650, got {within_days}"
        )));
    }
    let horizon = as_of + chrono::Duration::days(within_days);
    let groups = rp_db::list_tax_exempt_groups(pool, org_id, false).await?;
    let group_by_id: std::collections::BTreeMap<Uuid, rp_db::TaxExemptGroup> =
        groups.iter().map(|g| (g.id, g.clone())).collect();
    let memberships = rp_db::list_customer_tax_exempt_group_ids(pool, org_id).await?;
    let customers = rp_db::list_customers_for_org(pool, org_id).await?;

    let mut rows: Vec<TaxExemptExpiryRow> = Vec::new();
    for group in &groups {
        if let Some(expires_on) = group.expires_on.filter(|d| *d <= horizon) {
            rows.push(TaxExemptExpiryRow {
                entity_type: "group".to_string(),
                entity_id: group.id,
                name: group.name.clone(),
                account_number: None,
                group_id: Some(group.id),
                group_name: Some(group.name.clone()),
                source: "group".to_string(),
                cert_number: group.cert_number.clone(),
                expires_on,
                days_until_expiry: (expires_on - as_of).num_days(),
                status: if expires_on < as_of {
                    "expired".to_string()
                } else {
                    "expiring_soon".to_string()
                },
                member_count: Some(group.member_count),
            });
        }
    }
    for customer in &customers {
        // Retired / dangling groups are absent from
        // `group_by_id` (active-only list), so their members
        // resolve on the own cert alone — matching checkout,
        // where a retired group confers nothing.
        let group = memberships
            .get(&customer.id)
            .and_then(|id| group_by_id.get(id));
        let effective = rp_db::effective_exemption(
            Some(customer.id),
            customer.tax_exempt_cert.as_deref(),
            customer.tax_exempt_expires,
            group,
            as_of,
        );
        let (Some(cert_number), Some(expires_on)) =
            (effective.cert_number.clone(), effective.expires_on)
        else {
            continue;
        };
        if expires_on > horizon {
            continue;
        }
        rows.push(TaxExemptExpiryRow {
            entity_type: "customer".to_string(),
            entity_id: customer.id,
            name: customer_name(customer),
            account_number: Some(customer.account_number.clone()),
            group_id: effective.group_id,
            group_name: effective.group_name.clone(),
            source: match effective.source {
                rp_db::TaxExemptionSource::Customer => "customer".to_string(),
                rp_db::TaxExemptionSource::Group => "group".to_string(),
                rp_db::TaxExemptionSource::None => "none".to_string(),
            },
            cert_number,
            expires_on,
            days_until_expiry: (expires_on - as_of).num_days(),
            status: if expires_on < as_of {
                "expired".to_string()
            } else {
                "expiring_soon".to_string()
            },
            member_count: None,
        });
    }
    rows.sort_by(|a, b| {
        a.expires_on
            .cmp(&b.expires_on)
            .then(a.entity_type.cmp(&b.entity_type))
            .then(a.name.cmp(&b.name))
    });
    let expired_count = rows.iter().filter(|r| r.status == "expired").count();
    Ok(TaxExemptExpiryReport {
        org_id,
        as_of,
        within_days,
        expiring_soon_count: rows.len() - expired_count,
        expired_count,
        rows,
    })
}

/// CSV rendering (header + one row per warning).
pub fn render_tax_exempt_expiry_csv(report: &TaxExemptExpiryReport) -> String {
    fn field(value: &str) -> String {
        if value.contains(',') || value.contains('"') || value.contains('\n') {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_string()
        }
    }
    let mut out = String::from(
        "entity_type,name,account_number,group_name,source,cert_number,expires_on,days_until_expiry,status,member_count\n",
    );
    for row in &report.rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            field(&row.entity_type),
            field(&row.name),
            field(row.account_number.as_deref().unwrap_or("")),
            field(row.group_name.as_deref().unwrap_or("")),
            field(&row.source),
            field(&row.cert_number),
            row.expires_on,
            row.days_until_expiry,
            field(&row.status),
            row.member_count.map(|n| n.to_string()).unwrap_or_default()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::Utc;
    use rp_db::models::{Customer, Organization};
    use rust_decimal::Decimal;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn customer(
        org_id: Uuid,
        account: &str,
        cert: Option<&str>,
        expires: Option<NaiveDate>,
    ) -> Customer {
        Customer {
            id: rp_domain::new_id(),
            org_id,
            account_number: account.to_string(),
            customer_type: "commercial".to_string(),
            company_name: Some(format!("Co {account}")),
            first_name: None,
            last_name: None,
            email: None,
            phone: None,
            price_level_id: None,
            salesperson_id: None,
            tax_exempt_cert: cert.map(str::to_string),
            tax_exempt_expires: expires,
            charge_enabled: false,
            credit_limit: Decimal::ZERO,
            payment_terms: "NET30".to_string(),
            terms_days: None,
            finance_rate_pct_monthly: None,
            credit_hold: false,
            require_po_number: false,
            require_job_name: false,
            portal_enabled: false,
            address_line1: None,
            address_line2: None,
            city: None,
            province: None,
            postal_code: None,
            notes: None,
            ship_to_name: None,
            ship_to_address_line1: None,
            ship_to_address_line2: None,
            ship_to_city: None,
            ship_to_province: None,
            ship_to_postal_code: None,
            ship_to_phone: None,
            ship_to_instructions: None,
            tax_exempt_group_id: None,
            merged_into: None,
            merged_at: None,
        }
    }

    #[tokio::test]
    async fn expiry_report_flags_expired_inherited_and_override() {
        let pool = test_pool().await;
        let org_id = rp_domain::new_id();
        rp_db::insert_organization(
            &pool,
            &Organization {
                id: org_id,
                name: "Org".to_string(),
                default_currency: "CAD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        let as_of = date(2026, 12, 19);
        // Group expiring in 30 days, one inheriting member,
        // one member whose own cert overrides far into the
        // future (must NOT appear as a customer row).
        let group = rp_db::TaxExemptGroup {
            id: rp_domain::new_id(),
            org_id,
            name: "District".to_string(),
            cert_number: "GROUP-CERT".to_string(),
            expires_on: Some(date(2027, 1, 18)),
            active: true,
            created_at: Utc::now(),
            member_count: 0,
        };
        rp_db::insert_tax_exempt_group(&pool, &group).await.unwrap();
        let inheritor = customer(org_id, "C-1", None, None);
        let overrider = customer(org_id, "C-2", Some("OWN"), Some(date(2030, 1, 1)));
        let expired_own = customer(org_id, "C-3", Some("OLD"), Some(date(2026, 12, 1)));
        let no_expiry = customer(org_id, "C-4", Some("FOREVER"), None);
        for c in [&inheritor, &overrider, &expired_own, &no_expiry] {
            rp_db::insert_customer(&pool, c).await.unwrap();
        }
        rp_db::set_customer_tax_exempt_group(&pool, inheritor.id, Some(group.id))
            .await
            .unwrap();
        rp_db::set_customer_tax_exempt_group(&pool, overrider.id, Some(group.id))
            .await
            .unwrap();

        let report = tax_exempt_expiry_report(&pool, org_id, as_of, 90)
            .await
            .unwrap();
        // Group row + inheritor (group source) + expired own.
        assert_eq!(report.rows.len(), 3, "{:?}", report.rows);
        assert_eq!(report.expired_count, 1);
        assert_eq!(report.expiring_soon_count, 2);
        let expired = &report.rows[0];
        assert_eq!(expired.entity_id, expired_own.id);
        assert_eq!(expired.status, "expired");
        assert_eq!(expired.days_until_expiry, -18);
        assert!(
            report
                .rows
                .iter()
                .any(|r| { r.entity_type == "group" && r.member_count == Some(2) })
        );
        assert!(report.rows.iter().any(|r| {
            r.entity_id == inheritor.id && r.source == "group" && r.days_until_expiry == 30
        }));
        assert!(!report.rows.iter().any(|r| r.entity_id == overrider.id));
        assert!(!report.rows.iter().any(|r| r.entity_id == no_expiry.id));
        let csv = render_tax_exempt_expiry_csv(&report);
        assert!(csv.contains("GROUP-CERT"));
        assert_eq!(csv.lines().count(), 4);
        // Narrow window drops the expiring-soon rows only.
        let narrow = tax_exempt_expiry_report(&pool, org_id, as_of, 7)
            .await
            .unwrap();
        assert_eq!(narrow.rows.len(), 1);
        assert!(
            tax_exempt_expiry_report(&pool, org_id, as_of, -1)
                .await
                .is_err()
        );
    }
}
