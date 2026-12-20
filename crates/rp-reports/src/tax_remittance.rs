//! Tax remittance report (Wave 7 #24; old app
//! `FrmReportingTaxRemittance`), mirroring [`crate::eco`].
//!
//! Tax is collected per transaction line
//! (`transaction_lines.tax_amount`, computed at checkout from the
//! `rp-domain` tax presets for the store's country/region, on
//! `line_total + eco_fee_amount`) and summed into
//! `transactions.tax_total`. The schema stores **one blended
//! amount per line** — there is no per-component (GST/PST/…)
//! column and no jurisdiction or tax code on the transaction —
//! so this report derives both, exactly as the invoice renderer
//! already splits BC tax:
//!
//! * **Jurisdiction** is the store's `(country_code, region_code)`
//!   (the store row is the authority for where the sale happened,
//!   same as eco remittance).
//! * **Tax code** rows split each line's stored `tax_amount`
//!   across the preset components for that jurisdiction
//!   (GST/PST in BC, HST in ON, SALES in US states, …) in
//!   proportion to the preset rates. Every component but the
//!   last is rounded to scale 4 and the last takes the remainder,
//!   so the component rows always sum back to the stored line
//!   tax to the exact decimal — the stored amount is
//!   authoritative, the split never invents or loses tax.
//! * A jurisdiction with no preset (or an unknown country) keeps
//!   its full stored tax under `UNSPECIFIED` with no rate; a
//!   preset with no components (e.g. Oregon) reports under
//!   `NONE` at rate zero. Nothing is dropped.
//! * **Tax-exempt customers** (effective cert valid on the
//!   transaction date: own cert overriding, else the active
//!   tax-exempt group's cert inherited — Wave 8 #23,
//!   `rp_db::effective_exemption`) report under an `EXEMPT`
//!   row: their sales base is shown separately and their tax is
//!   whatever was actually stored (expected `0.0000`). Stored tax
//!   is never zeroed out here — if tax was collected from an
//!   exempt customer, the row shows it and the total still
//!   reconciles, rather than hiding collected money.
//!
//! Only completed `sale` / `return` transactions in
//! `[start, end]` count; returns carry negative line totals and
//! tax, so totals are completed sales less returns. Zero-tax
//! lines are included (unlike eco, which skips zero fees) so
//! exempt and zero-rated sales bases are visible for filing.
//!
//! The preset rates are **sample values, unverified** against
//! official schedules (see `rp-domain` tax module docs), and the
//! BC eco-fee preset is likewise unverified; both warnings ride
//! on every report in `notes` / `preset_rates_unverified` so the
//! UI and any filing consumer see them. All money is
//! `rust_decimal::Decimal` — never floats.

use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use rp_domain::tax::{Country, TaxComponent, find_tax_rule, tax_presets};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;

/// Tax code for sales to tax-exempt customers.
pub const TAX_CODE_EXEMPT: &str = "EXEMPT";
/// Tax code when no preset covers the store's jurisdiction.
pub const TAX_CODE_UNSPECIFIED: &str = "UNSPECIFIED";
/// Tax code when the preset has no components (zero-rated).
pub const TAX_CODE_NONE: &str = "NONE";

/// Warnings carried on every report (filing honesty).
fn report_notes() -> Vec<String> {
    vec![
        "Tax codes and rates are derived from the sample tax presets in rp-domain, \
         which are unverified against official schedules; the stored per-line \
         tax_amount is authoritative and component splits are proportional to \
         preset rates. Verify presets before filing."
            .to_string(),
        "BC eco-fee preset is unverified against the official BC schedule; \
         verify it before filing eco-fee remittance."
            .to_string(),
    ]
}

/// Tax collected in one jurisdiction under one tax code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaxJurisdictionRow {
    pub country_code: String,
    pub region_code: String,
    pub store_id: Uuid,
    pub store_code: String,
    /// Preset component code (`GST`, `PST`, `HST`, `QST`,
    /// `SALES`), or `EXEMPT` / `NONE` / `UNSPECIFIED` (see
    /// module docs).
    pub tax_code: String,
    /// Preset rate as a fraction (`0.05` = 5%); `None` only for
    /// `UNSPECIFIED`. Sample preset value — unverified.
    pub rate: Option<Decimal>,
    /// Distinct completed transactions contributing to this row.
    /// A multi-component sale counts once in each component row.
    pub transaction_count: u32,
    /// Lines contributing to this row (likewise per component).
    pub line_count: u32,
    /// Sales base the tax was computed on
    /// (`line_total + eco_fee_amount`, signed). For `EXEMPT`
    /// rows this is the exempt sales base. The same base repeats
    /// across a jurisdiction's component rows, so bases must not
    /// be summed across codes — use the report's
    /// `taxable_sales_total` / `exempt_sales_total` instead.
    pub base_amount: Money,
    /// Stored tax allocated to this code (signed; returns
    /// reduce it). `EXEMPT` rows are expected to be `0.0000`.
    pub tax_collected: Money,
}

/// Tax remittance for an org over `[start, end]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaxRemittanceReport {
    pub org_id: Uuid,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub currency: Currency,
    /// Sorted by country, region, store, then tax code
    /// (`EXEMPT` / `UNSPECIFIED` last within a store).
    pub rows: Vec<TaxJurisdictionRow>,
    /// Unique taxable sales base (non-exempt lines, counted
    /// once regardless of component count), signed.
    pub taxable_sales_total: Money,
    /// Unique exempt sales base, signed.
    pub exempt_sales_total: Money,
    /// Tax stored on exempt-customer lines (expected zero;
    /// non-zero means tax was collected from an exempt customer
    /// and is included in `total`, never hidden).
    pub exempt_tax_total: Money,
    /// Total tax collected: the exact sum of the rows, equal to
    /// the stored line tax of completed sales less returns.
    pub total: Money,
    /// Always `true` today: preset rates (and the BC eco-fee
    /// preset) are sample values, not verified schedules.
    pub preset_rates_unverified: bool,
    /// Filing warnings; see module docs.
    pub notes: Vec<String>,
}

impl TaxRemittanceReport {
    /// Plain-text rendering (one line per jurisdiction/code row).
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Tax remittance — {} to {} — total {}\n",
            self.start,
            self.end,
            self.total.amount()
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {}-{} {} ({}): {} transaction(s), {} line(s), base {}, tax {}\n",
                row.country_code,
                row.region_code,
                row.store_code,
                row.tax_code,
                row.transaction_count,
                row.line_count,
                row.base_amount.amount(),
                row.tax_collected.amount()
            ));
        }
        for note in &self.notes {
            out.push_str(&format!("  Note: {note}\n"));
        }
        out
    }
}

/// Split one line's stored tax across preset components in
/// proportion to their rates. All but the last component are
/// rounded to scale 4; the last takes the remainder, so the
/// parts sum to `tax_amount` exactly (sign included).
fn split_tax(
    tax_amount: Decimal,
    components: &[TaxComponent],
) -> Vec<(String, Option<Decimal>, Decimal)> {
    let total_rate: Decimal = components.iter().map(|c| c.rate).sum();
    if components.is_empty() || total_rate == Decimal::ZERO {
        return vec![(TAX_CODE_NONE.to_string(), Some(Decimal::ZERO), tax_amount)];
    }
    let mut parts = Vec::with_capacity(components.len());
    let mut allocated = Decimal::ZERO;
    for (index, component) in components.iter().enumerate() {
        let amount = if index + 1 == components.len() {
            tax_amount - allocated
        } else {
            (tax_amount * component.rate / total_rate).round_dp(4)
        };
        allocated += amount;
        parts.push((
            component.kind.code().to_string(),
            Some(component.rate),
            amount,
        ));
    }
    parts
}

/// The `(tax_code, rate, amount)` parts for one line at a store,
/// or the single `EXEMPT` part for an exempt customer.
fn line_parts(
    country_code: &str,
    region_code: &str,
    exempt: bool,
    tax_amount: Decimal,
) -> Vec<(String, Option<Decimal>, Decimal)> {
    if exempt {
        return vec![(TAX_CODE_EXEMPT.to_string(), Some(Decimal::ZERO), tax_amount)];
    }
    let country = match country_code {
        "US" => Some(Country::Us),
        "CA" => Some(Country::Ca),
        _ => None,
    };
    match country.and_then(|c| find_tax_rule(&tax_presets(), c, region_code).cloned()) {
        Some(rule) => split_tax(tax_amount, &rule.components),
        None => vec![(TAX_CODE_UNSPECIFIED.to_string(), None, tax_amount)],
    }
}

/// Is this customer tax-exempt on `date`? Effective cert
/// (own override, else inherited active-group cert) present
/// and not expired — the shared Wave 8 #23 resolver.
fn is_exempt(
    customer: Option<&rp_db::models::Customer>,
    group: Option<&rp_db::TaxExemptGroup>,
    date: NaiveDate,
) -> bool {
    match customer {
        Some(customer) => {
            rp_db::effective_exemption(
                Some(customer.id),
                customer.tax_exempt_cert.as_deref(),
                customer.tax_exempt_expires,
                group,
                date,
            )
            .exempt
        }
        None => false,
    }
}

struct Accumulator {
    row: TaxJurisdictionRow,
    transactions: HashSet<Uuid>,
}

/// Build the tax remittance report for an org over
/// `[start, end]`, mirroring [`crate::eco::eco_remittance_report`].
pub async fn tax_remittance_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    start: NaiveDate,
    end: NaiveDate,
    currency: Currency,
) -> Result<TaxRemittanceReport, ReportError> {
    if end < start {
        return Err(ReportError::InvalidInput(format!(
            "remittance end {end} precedes start {start}"
        )));
    }
    let zero = Money::zero(currency);
    let customers: BTreeMap<Uuid, rp_db::models::Customer> =
        rp_db::list_customers_for_org(pool, org_id)
            .await?
            .into_iter()
            .map(|customer| (customer.id, customer))
            .collect();
    // Wave 8 #23: active groups + memberships, so inherited
    // exemption classifies EXEMPT exactly as checkout taxed
    // it. Retired groups are absent here, matching checkout.
    let groups: BTreeMap<Uuid, rp_db::TaxExemptGroup> =
        rp_db::list_tax_exempt_groups(pool, org_id, false)
            .await?
            .into_iter()
            .map(|group| (group.id, group))
            .collect();
    let memberships = rp_db::list_customer_tax_exempt_group_ids(pool, org_id).await?;
    let stores = rp_db::list_stores_for_org(pool, org_id).await?;
    let mut rows: BTreeMap<(String, String, Uuid, String), Accumulator> = BTreeMap::new();
    let mut taxable_sales_total = zero;
    let mut exempt_sales_total = zero;
    let mut exempt_tax_total = zero;
    let mut total = zero;
    for store in &stores {
        let transactions = rp_db::list_transactions_for_store(pool, store.id).await?;
        for tx in &transactions {
            let date = tx.created_at.date_naive();
            if date < start
                || date > end
                || tx.status != "completed"
                || (tx.doc_type != "sale" && tx.doc_type != "return")
            {
                continue;
            }
            let group = tx
                .customer_id
                .and_then(|id| memberships.get(&id))
                .and_then(|group_id| groups.get(group_id));
            let exempt = is_exempt(
                tx.customer_id.and_then(|id| customers.get(&id)),
                group,
                date,
            );
            for line in rp_db::list_transaction_lines(pool, tx.id).await? {
                // Checkout taxes line_total + eco fee (eco fees
                // are taxable in the shipped presets), so that
                // sum is the filing base; both are signed on
                // returns.
                let base = line.line_total + line.eco_fee_amount;
                if exempt {
                    exempt_sales_total =
                        exempt_sales_total.checked_add(Money::new(base, currency))?;
                    exempt_tax_total =
                        exempt_tax_total.checked_add(Money::new(line.tax_amount, currency))?;
                } else {
                    taxable_sales_total =
                        taxable_sales_total.checked_add(Money::new(base, currency))?;
                }
                total = total.checked_add(Money::new(line.tax_amount, currency))?;
                for (tax_code, rate, amount) in line_parts(
                    &store.country_code,
                    &store.region_code,
                    exempt,
                    line.tax_amount,
                ) {
                    let key = (
                        store.country_code.clone(),
                        store.region_code.clone(),
                        store.id,
                        tax_code.clone(),
                    );
                    let acc = rows.entry(key).or_insert_with(|| Accumulator {
                        row: TaxJurisdictionRow {
                            country_code: store.country_code.clone(),
                            region_code: store.region_code.clone(),
                            store_id: store.id,
                            store_code: store.code.clone(),
                            tax_code,
                            rate,
                            transaction_count: 0,
                            line_count: 0,
                            base_amount: zero,
                            tax_collected: zero,
                        },
                        transactions: HashSet::new(),
                    });
                    acc.transactions.insert(tx.id);
                    acc.row.line_count += 1;
                    acc.row.base_amount = acc
                        .row
                        .base_amount
                        .checked_add(Money::new(base, currency))?;
                    acc.row.tax_collected = acc
                        .row
                        .tax_collected
                        .checked_add(Money::new(amount, currency))?;
                }
            }
        }
    }
    let mut rows: Vec<TaxJurisdictionRow> = rows
        .into_values()
        .map(|mut acc| {
            acc.row.transaction_count = acc.transactions.len() as u32;
            acc.row
        })
        .collect();
    fn code_rank(code: &str) -> u8 {
        match code {
            TAX_CODE_EXEMPT => 1,
            TAX_CODE_UNSPECIFIED => 2,
            _ => 0,
        }
    }
    rows.sort_by(|a, b| {
        a.country_code
            .cmp(&b.country_code)
            .then(a.region_code.cmp(&b.region_code))
            .then(a.store_code.cmp(&b.store_code))
            .then(code_rank(&a.tax_code).cmp(&code_rank(&b.tax_code)))
            .then(a.tax_code.cmp(&b.tax_code))
    });
    Ok(TaxRemittanceReport {
        org_id,
        start,
        end,
        currency,
        rows,
        taxable_sales_total,
        exempt_sales_total,
        exempt_tax_total,
        total,
        preset_rates_unverified: true,
        notes: report_notes(),
    })
}

/// Render a remittance report as CSV (header + one row per
/// jurisdiction/code + a `TOTAL` row). The `TOTAL` row's
/// `base_amount` is the unique taxable + exempt base (component
/// bases repeat, so they are not summed) and its
/// `tax_collected` is the report total — both match the JSON.
pub fn render_tax_csv(report: &TaxRemittanceReport) -> String {
    fn field(value: &str) -> String {
        if value.contains(',') || value.contains('"') || value.contains('\n') {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_string()
        }
    }
    let mut out = String::from(
        "country_code,region_code,store_code,tax_code,rate,transaction_count,line_count,base_amount,tax_collected\n",
    );
    for row in &report.rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            field(&row.country_code),
            field(&row.region_code),
            field(&row.store_code),
            field(&row.tax_code),
            row.rate.map(|rate| rate.to_string()).unwrap_or_default(),
            row.transaction_count,
            row.line_count,
            row.base_amount.amount(),
            row.tax_collected.amount()
        ));
    }
    let base_total = report.taxable_sales_total.amount() + report.exempt_sales_total.amount();
    out.push_str(&format!(
        "TOTAL,,,,,,,{},{}\n",
        base_total,
        report.total.amount()
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::{TimeZone, Utc};
    use rp_db::models::{Customer, Organization, Product, Store, Transaction, TransactionLine};
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn at(year: i32, month: u32, day: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
    }

    async fn seed_org_store_product(pool: &rp_db::AnyPool) -> (Uuid, Uuid, Uuid) {
        let org_id = Uuid::from_u128(0x2000);
        rp_db::insert_organization(
            pool,
            &Organization {
                id: org_id,
                name: "Test Paint Co".to_string(),
                default_currency: "CAD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        let store_id = Uuid::from_u128(0x1000);
        rp_db::insert_store(
            pool,
            &Store {
                id: store_id,
                org_id,
                code: "MAIN".to_string(),
                name: "Main".to_string(),
                country_code: "CA".to_string(),
                region_code: "BC".to_string(),
                postal_code: "V0V 0V0".to_string(),
                currency: "CAD".to_string(),
                tax_zone_id: Uuid::now_v7(),
                timezone: "UTC".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
        let product_id = Uuid::from_u128(0x3000);
        rp_db::insert_product(
            pool,
            &Product {
                id: product_id,
                org_id,
                sku: "A-1G".to_string(),
                manufacturer_code: None,
                name: "A-1G".to_string(),
                department_id: Uuid::now_v7(),
                class_id: None,
                product_line_id: None,
                primary_vendor_id: None,
                product_type: "paint_base".to_string(),
                base_uom: "gal".to_string(),
                list_price: dec("100.0000"),
                standard_cost: dec("50.0000"),
                avg_cost: dec("50.0000"),
                min_margin_pct: None,
                sheen: None,
                paint_base_code: None,
                container_volume_ml: Some(3785),
                eco_fee_category: Some("architectural_paint".to_string()),
                tax_class_id: Uuid::now_v7(),
                prompt_template_id: None,
                upc: None,
                category: None,
                line_code: None,
                color_name: None,
                size_code: None,
                source_metadata: None,
                is_active: true,
                map: None,
                msrp: None,
                merged_into: None,
                merged_at: None,
            },
        )
        .await
        .unwrap();
        (org_id, store_id, product_id)
    }

    async fn seed_customer(
        pool: &rp_db::AnyPool,
        org_id: Uuid,
        id: u128,
        cert: Option<&str>,
        expires: Option<NaiveDate>,
    ) -> Uuid {
        let customer_id = Uuid::from_u128(id);
        rp_db::insert_customer(
            pool,
            &Customer {
                id: customer_id,
                org_id,
                account_number: format!("C-{id}"),
                customer_type: "contractor".to_string(),
                company_name: Some("Exempt Painting".to_string()),
                first_name: None,
                last_name: None,
                email: None,
                phone: None,
                price_level_id: None,
                salesperson_id: None,
                tax_exempt_cert: cert.map(str::to_string),
                tax_exempt_expires: expires,
                charge_enabled: true,
                credit_limit: dec("5000.0000"),
                payment_terms: "NET30".to_string(),
                terms_days: Some(30),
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
            },
        )
        .await
        .unwrap();
        customer_id
    }

    #[allow(clippy::too_many_arguments)]
    fn tx(
        org_id: Uuid,
        store_id: Uuid,
        doc_type: &str,
        status: &str,
        customer_id: Option<Uuid>,
        tax: &str,
        when: chrono::DateTime<Utc>,
    ) -> Transaction {
        Transaction {
            id: Uuid::now_v7(),
            org_id,
            store_id,
            till_session_id: None,
            doc_number: format!("TX-{}", Uuid::now_v7()),
            doc_type: doc_type.to_string(),
            status: status.to_string(),
            customer_id,
            job_id: None,
            po_number: None,
            salesperson_id: None,
            cashier_id: None,
            currency: "CAD".to_string(),
            subtotal: Decimal::ZERO,
            tax_total: dec(tax),
            eco_fee_total: Decimal::ZERO,
            pos_fee_total: Decimal::ZERO,
            grand_total: Decimal::ZERO,
            deposit_paid: Decimal::ZERO,
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: Some(when),
            created_at: when,
            job_name: None,
        }
    }

    fn line(
        tx_id: Uuid,
        product_id: Uuid,
        qty: &str,
        line_total: &str,
        eco: &str,
        tax: &str,
    ) -> TransactionLine {
        TransactionLine {
            id: Uuid::now_v7(),
            transaction_id: tx_id,
            line_no: 1,
            product_id,
            description: "line".to_string(),
            qty: dec(qty),
            uom_code: "gal".to_string(),
            unit_price: dec("100.0000"),
            base_unit_cost: dec("50.0000"),
            tint_unit_cost: Decimal::ZERO,
            discount_amount: Decimal::ZERO,
            tax_amount: dec(tax),
            eco_fee_amount: dec(eco),
            line_total: dec(line_total),
            tint_formula_id: None,
            prompts_json: serde_json::json!({}),
            vertical_spec_json: serde_json::json!({}),
            linked_po_line_id: None,
            fulfilled_qty: dec(qty),
        }
    }

    async fn insert(pool: &rp_db::AnyPool, transaction: Transaction, lines: Vec<TransactionLine>) {
        rp_db::insert_transaction(pool, &transaction).await.unwrap();
        for line in &lines {
            rp_db::insert_transaction_line(pool, line).await.unwrap();
        }
    }

    #[tokio::test]
    async fn tax_remittance_reconciles_sales_returns_and_exempt() {
        let pool = test_pool().await;
        let (org_id, store_id, product_id) = seed_org_store_product(&pool).await;
        let exempt_id = seed_customer(
            &pool,
            org_id,
            0x4000,
            Some("CERT-1"),
            Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
        )
        .await;
        let expired_id = seed_customer(
            &pool,
            org_id,
            0x4001,
            Some("CERT-2"),
            Some(NaiveDate::from_ymd_opt(2026, 1, 31).unwrap()),
        )
        .await;
        let start = NaiveDate::from_ymd_opt(2026, 2, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2026, 2, 28).unwrap();

        // BC sale Feb 3 (walk-in): base 100 + 1 eco = 101,
        // stored tax 12.12 (GST 5.05 + PST 7.07 at preset rates).
        let sale = tx(
            org_id,
            store_id,
            "sale",
            "completed",
            None,
            "12.1200",
            at(2026, 2, 3),
        );
        let sale_line = line(sale.id, product_id, "1", "100.0000", "1.0000", "12.1200");
        insert(&pool, sale, vec![sale_line]).await;
        // Return Feb 10: base -49 - 1 eco = -50, tax -6.00
        // (GST -2.50 + PST -3.50).
        let ret = tx(
            org_id,
            store_id,
            "return",
            "completed",
            None,
            "-6.0000",
            at(2026, 2, 10),
        );
        let ret_line = line(ret.id, product_id, "-1", "-49.0000", "-1.0000", "-6.0000");
        insert(&pool, ret, vec![ret_line]).await;
        // Exempt sale Feb 5: base 200 + 2 eco = 202, tax 0.
        let exempt_sale = tx(
            org_id,
            store_id,
            "sale",
            "completed",
            Some(exempt_id),
            "0.0000",
            at(2026, 2, 5),
        );
        let exempt_line = line(
            exempt_sale.id,
            product_id,
            "2",
            "200.0000",
            "2.0000",
            "0.0000",
        );
        insert(&pool, exempt_sale, vec![exempt_line]).await;
        // Expired-cert sale Feb 6 is taxed normally: base 10,
        // tax 1.20 (GST 0.50 + PST 0.70).
        let expired_sale = tx(
            org_id,
            store_id,
            "sale",
            "completed",
            Some(expired_id),
            "1.2000",
            at(2026, 2, 6),
        );
        let expired_line = line(
            expired_sale.id,
            product_id,
            "1",
            "10.0000",
            "0.0000",
            "1.2000",
        );
        insert(&pool, expired_sale, vec![expired_line]).await;
        // Excluded: out of period, voided, and a completed order.
        for (doc_type, status, when) in [
            ("sale", "completed", at(2026, 3, 2)),
            ("sale", "voided", at(2026, 2, 7)),
            ("order", "completed", at(2026, 2, 8)),
        ] {
            let excluded = tx(org_id, store_id, doc_type, status, None, "99.0000", when);
            let excluded_line = line(
                excluded.id,
                product_id,
                "1",
                "825.0000",
                "0.0000",
                "99.0000",
            );
            insert(&pool, excluded, vec![excluded_line]).await;
        }

        let report = tax_remittance_report(&pool, org_id, start, end, Currency::Cad)
            .await
            .unwrap();
        // GST 5.05 - 2.50 + 0.50 = 3.05; PST 7.07 - 3.50 + 0.70
        // = 4.27; EXEMPT 0. Total 7.32, which is also the sum of
        // the stored header tax_totals (12.12 - 6.00 + 0 + 1.20):
        // completed sales less returns.
        assert_eq!(report.rows.len(), 3);
        assert_eq!(report.total.amount(), dec("7.3200"));
        assert_eq!(report.taxable_sales_total.amount(), dec("61.0000"));
        assert_eq!(report.exempt_sales_total.amount(), dec("202.0000"));
        assert_eq!(report.exempt_tax_total.amount(), dec("0.0000"));
        let row = |code: &str| report.rows.iter().find(|r| r.tax_code == code).unwrap();
        let gst = row("GST");
        assert_eq!(gst.country_code, "CA");
        assert_eq!(gst.region_code, "BC");
        assert_eq!(gst.rate, Some(dec("0.05")));
        assert_eq!(gst.tax_collected.amount(), dec("3.0500"));
        assert_eq!(gst.base_amount.amount(), dec("61.0000"));
        assert_eq!(gst.transaction_count, 3);
        assert_eq!(gst.line_count, 3);
        let pst = row("PST");
        assert_eq!(pst.rate, Some(dec("0.07")));
        assert_eq!(pst.tax_collected.amount(), dec("4.2700"));
        let exempt = row("EXEMPT");
        assert_eq!(exempt.tax_collected.amount(), dec("0.0000"));
        assert_eq!(exempt.base_amount.amount(), dec("202.0000"));
        assert_eq!(exempt.transaction_count, 1);
        // Component rows sum back to the total exactly.
        let rows_sum: Decimal = report.rows.iter().map(|r| r.tax_collected.amount()).sum();
        assert_eq!(rows_sum, report.total.amount());
        assert!(report.preset_rates_unverified);
        assert!(
            report
                .notes
                .iter()
                .any(|note| note.contains("BC eco-fee preset is unverified"))
        );

        // CSV matches JSON, TOTAL row included.
        let csv = render_tax_csv(&report);
        assert!(csv.starts_with(
            "country_code,region_code,store_code,tax_code,rate,transaction_count,line_count,base_amount,tax_collected\n"
        ));
        assert!(
            csv.contains("CA,BC,MAIN,GST,0.05,3,3,61.0000,3.0500\n"),
            "{csv}"
        );
        assert!(
            csv.contains("CA,BC,MAIN,PST,0.07,3,3,61.0000,4.2700\n"),
            "{csv}"
        );
        assert!(
            csv.contains("CA,BC,MAIN,EXEMPT,0,1,1,202.0000,0.0000\n"),
            "{csv}"
        );
        assert!(csv.ends_with("TOTAL,,,,,,,263.0000,7.3200\n"), "{csv}");
        assert!(report.render_text().contains("total 7.3200"));
    }

    #[test]
    fn split_tax_parts_sum_to_stored_tax_exactly() {
        let presets = tax_presets();
        let bc = find_tax_rule(&presets, Country::Ca, "BC").unwrap();
        // 10.0001 x 5/12 = 4.166708.. rounds to 4.1667; PST
        // takes the remainder 5.8334. Sum is the stored tax.
        let parts = split_tax(dec("10.0001"), &bc.components);
        assert_eq!(parts[0].0, "GST");
        assert_eq!(parts[0].2, dec("4.1667"));
        assert_eq!(parts[1].0, "PST");
        assert_eq!(parts[1].2, dec("5.8334"));
        let negative = split_tax(dec("-10.0001"), &bc.components);
        assert_eq!(
            negative.iter().map(|p| p.2).sum::<Decimal>(),
            dec("-10.0001")
        );
        // Unknown jurisdiction and zero-rated preset keep the
        // full stored amount under their own codes.
        assert_eq!(
            line_parts("CA", "MB", false, dec("1.0000")),
            vec![(TAX_CODE_UNSPECIFIED.to_string(), None, dec("1.0000"))]
        );
        assert_eq!(
            line_parts("US", "OR", false, dec("0.0000"))[0].0,
            TAX_CODE_NONE
        );
    }

    #[tokio::test]
    async fn tax_remittance_empty_org_reports_zero_and_rejects_reversed_range() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        rp_db::insert_organization(
            &pool,
            &Organization {
                id: org_id,
                name: "Empty Co".to_string(),
                default_currency: "CAD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        let start = NaiveDate::from_ymd_opt(2026, 2, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2026, 2, 28).unwrap();
        let report = tax_remittance_report(&pool, org_id, start, end, Currency::Cad)
            .await
            .unwrap();
        assert!(report.rows.is_empty());
        assert_eq!(report.total.amount(), Decimal::ZERO);
        assert_eq!(
            render_tax_csv(&report),
            "country_code,region_code,store_code,tax_code,rate,transaction_count,line_count,base_amount,tax_collected\nTOTAL,,,,,,,0.0000,0.0000\n"
        );
        assert!(
            tax_remittance_report(&pool, org_id, end, start, Currency::Cad)
                .await
                .is_err()
        );
    }
}
