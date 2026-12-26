//! Shared sale-pricing math for checkout, price preview, quotes and
//! returns.
//!
//! One function prices lines: matrix pricing from `rp-db` rules
//! (falling back to the line's `unit_price` when no rule matches),
//! then promotional pricing (migration `0030`): the final unit
//! price is `min(matrix price, promo candidate)`, where the
//! candidate is the promotion's fixed `promo_price` or
//! `list price x (1 - pct_off/100)`. A promotion therefore never
//! raises a price above the customer's level price, and the lowest
//! candidate wins when several active promotions match a line
//! (product scope and/or category scope). A discount / loyalty
//! card (Wave 8 #15, migration `0037`) adds one more candidate,
//! `entered price x (1 - discount_pct/100)`, so the final price
//! is `min(level, promo, card)` — the card never stacks with a
//! level or promotion, never raises a price, and never logs a
//! #18 price exception (non-manual). A customer with a
//! valid tax-exempt cert — own cert overriding, else the
//! active tax-exempt group's cert inherited (Wave 8 #23) —
//! pays zero tax; an expired cert taxes and carries a
//! warning on the priced sale for the till. Eco fees still
//! apply to exempt sales (the exemption is from tax, not
//! the eco levy). Tax comes from the store's edited rate rows
//! (slice 26, migration `0048`) when present, else the
//! `rp-domain` sample presets for the store's country/region
//! (UNVERIFIED — including the BC EHF table); eco fees likewise
//! from edited rows or presets, by product category + volume. Tax
//! is computed per line on `line_total + eco_fee` (eco fees are
//! taxable in the shipped presets) and summed, so the tax total is
//! exactly the sum of the line taxes. All money is `Decimal`.
//!
//! Card surcharge is NOT computed here: it comes from the store's
//! [`crate::types::EdgeConfig::surcharge_rules`] via
//! `rp_payments::compute_surcharge` in [`crate::edge`] (default: 3%
//! on card tenders only).

use chrono::Utc;
use rp_db::AnyPool;
use rp_db::models::Product;
use rp_domain::pricing::{PricingInput, evaluate_price};
use rp_domain::tax::{
    Country, EcoFeeCategory, EcoFeeRule, TaxComponent, TaxRule, compute_tax, eco_fee_presets,
    find_tax_rule, tax_presets,
};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::error::EdgeError;
use crate::types::SaleLineInput;

/// Store tax/eco context, loaded once per pricing run.
#[derive(Debug, Clone)]
pub struct PricingContext {
    pub org_id: Uuid,
    pub store_id: Uuid,
    /// Edited tax components for the store's jurisdiction
    /// (slice 26); empty means "use the shipped sample presets".
    pub tax_rate_overrides: Vec<rp_db::StoreTaxRate>,
    /// Edited eco-fee bands for the store's jurisdiction
    /// (slice 26); empty means "use the shipped sample presets".
    pub eco_fee_overrides: Vec<rp_db::StoreEcoFeeRate>,
    pub currency: Currency,
    pub country: Option<Country>,
    pub region: Option<String>,
    pub rules: Vec<rp_domain::pricing::PricingRule>,
    /// Promotions in force today (active + date window), loaded
    /// with the rules so pricing needs no extra query per line.
    pub promotions: Vec<rp_db::Promotion>,
}

impl PricingContext {
    /// Load the store row (country/region) and the org's pricing
    /// rules. A missing store row means "no tax, no eco fees" rather
    /// than a failed sale — the edge must keep selling offline with
    /// whatever data it has.
    pub async fn load(pool: &AnyPool, org_id: Uuid, store_id: Uuid, currency: Currency) -> Self {
        let (country, region, country_code) = match rp_db::get_store(pool, store_id).await {
            Ok(store) => (
                match store.country_code.trim().to_ascii_uppercase().as_str() {
                    "US" => Some(Country::Us),
                    "CA" => Some(Country::Ca),
                    _ => None,
                },
                Some(store.region_code.clone()),
                store.country_code,
            ),
            Err(_) => (None, None, String::new()),
        };
        // Edited rates (slice 26) override the sample presets.
        // Same offline-tolerant posture as rules/promotions: a
        // failed lookup prices on presets rather than failing.
        let (tax_rate_overrides, eco_fee_overrides) = match &region {
            Some(region) => (
                rp_db::list_store_tax_rates(pool, org_id, store_id, &country_code, region)
                    .await
                    .unwrap_or_default(),
                rp_db::list_store_eco_fee_rates(pool, org_id, store_id, &country_code, region)
                    .await
                    .unwrap_or_default(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let rules = rp_db::list_pricing_rules(pool, org_id)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter_map(|row| row.to_domain().ok())
            .collect();
        // Same offline-tolerant posture as the rules: a failed
        // promotion lookup prices without promotions rather than
        // failing the sale.
        let promotions = rp_db::list_active_promotions(pool, org_id, Utc::now().date_naive())
            .await
            .unwrap_or_default();
        Self {
            org_id,
            store_id,
            tax_rate_overrides,
            eco_fee_overrides,
            currency,
            country,
            region,
            rules,
            promotions,
        }
    }
}

/// One priced line.
#[derive(Debug, Clone, PartialEq)]
pub struct PricedLine {
    pub product_id: Uuid,
    pub sku: String,
    pub description: String,
    pub qty: Decimal,
    pub uom: String,
    /// Slice 27: base units this line moves (qty * factor,
    /// exact; signed on returns). Stock/eco/spiff use this.
    pub base_qty: Decimal,
    /// Conversion factor of the sold UOM to base (1 = base).
    pub to_base_factor: Decimal,
    pub unit_price: Money,
    pub unit_cost: Money,
    pub line_total: Money,
    pub tax_amount: Money,
    pub eco_fee_amount: Money,
    pub rule_id: Option<Uuid>,
    /// The promotion that set this line's price, when a promo
    /// candidate beat the matrix/level price.
    pub promotion_id: Option<Uuid>,
    pub promotion_name: Option<String>,
    /// True when the discount-card candidate beat the
    /// matrix/level and promo prices on this line.
    pub discount_card_applied: bool,
    /// True when an explicit manual unit price (slice 21) set
    /// this line, replacing matrix/promo/card pricing.
    pub manual_price_applied: bool,
}

/// Priced lines plus the pre-surcharge totals.
#[derive(Debug, Clone, PartialEq)]
pub struct PricedSale {
    pub lines: Vec<PricedLine>,
    pub subtotal: Money,
    pub tax_total: Money,
    pub eco_fee_total: Money,
    /// Resolved exemption for the sale's customer (Wave 8
    /// #23): `exempt` zeroed the tax; `expired` /
    /// `group_inactive` carry the till warning.
    pub tax_exemption: rp_db::EffectiveTaxExemption,
    /// The validated discount card presented for this sale
    /// (Wave 8 #15), when one was entered — named on the
    /// preview whether or not it won any line.
    pub discount_card: Option<rp_db::DiscountCard>,
    /// True when the card candidate set at least one line's
    /// price; only then is the card stamped on the
    /// transaction / named on the invoice.
    pub discount_card_applied: bool,
}

fn eco_category(text: Option<&str>) -> EcoFeeCategory {
    match text {
        Some("architectural_paint") => EcoFeeCategory::ArchitecturalPaint,
        Some("stain") => EcoFeeCategory::Stain,
        Some("aerosol") => EcoFeeCategory::Aerosol,
        _ => EcoFeeCategory::None,
    }
}

/// Tax + eco fee for one line, given its signed extended total and
/// quantity. Shared by sales (via [`price_lines`]) and returns
/// (which reuse the original unit price, never matrix pricing).
pub async fn tax_and_eco_for(
    pool: &AnyPool,
    ctx: &PricingContext,
    product_id: Uuid,
    line_total: Money,
    qty: Decimal,
    tax_exempt: bool,
) -> Result<(Money, Money), EdgeError> {
    let product: Option<Product> = rp_db::get_product(pool, product_id).await.ok();
    tax_and_eco_with_product(ctx, product.as_ref(), line_total, qty, tax_exempt)
}

/// [`tax_and_eco_for`] with the product already loaded — sale
/// pricing loads it once per line (it also needs the category for
/// promotion matching) instead of querying twice.
fn tax_and_eco_with_product(
    ctx: &PricingContext,
    product: Option<&Product>,
    line_total: Money,
    qty: Decimal,
    tax_exempt: bool,
) -> Result<(Money, Money), EdgeError> {
    let currency = ctx.currency;
    let today = Utc::now().date_naive();
    // Effective eco rules: edited store rows when present, else
    // the shipped sample presets (UNVERIFIED, incl. BC EHF).
    let eco_rules: Vec<EcoFeeRule> = if ctx.eco_fee_overrides.is_empty() {
        eco_fee_presets()
    } else {
        ctx.eco_fee_overrides
            .iter()
            .filter_map(|row| {
                let country = match row.country_code.trim().to_ascii_uppercase().as_str() {
                    "US" => Country::Us,
                    "CA" => Country::Ca,
                    _ => return None,
                };
                let fee_currency = match country {
                    Country::Us => Currency::Usd,
                    Country::Ca => Currency::Cad,
                };
                Some(EcoFeeRule {
                    country,
                    region: row.region_code.clone(),
                    category: eco_category(Some(&row.category)),
                    min_volume_ml: u32::try_from(row.min_volume_ml).ok()?,
                    max_volume_ml: u32::try_from(row.max_volume_ml).ok()?,
                    fee: Money::new(row.fee, fee_currency),
                    is_taxable: row.is_taxable,
                    effective_from: row.effective_from,
                    effective_to: row.effective_to,
                })
            })
            .collect()
    };
    let (eco_fee, eco_taxable) = match (&ctx.country, &ctx.region, product) {
        (Some(country), Some(region), Some(product)) => {
            let category = eco_category(product.eco_fee_category.as_deref());
            let volume_ml = product.container_volume_ml.unwrap_or(0) as u32;
            match eco_rules
                .iter()
                .find(|rule| rule.applies(*country, region, category, volume_ml, today))
            {
                // A fee priced in another currency than the sale's
                // is not convertible here — treat it as no fee
                // rather than failing the sale (store jurisdiction
                // and till currency can disagree).
                Some(rule) if rule.fee.currency() == currency => {
                    (rule.fee.mul_decimal(qty), rule.is_taxable)
                }
                _ => (Money::zero(currency), true),
            }
        }
        _ => (Money::zero(currency), true),
    };
    let taxable = if eco_taxable {
        line_total.checked_add(eco_fee)?
    } else {
        line_total
    };
    // Effective tax rule: edited components when present, else
    // the shipped sample preset for the jurisdiction.
    let tax_amount = match (&ctx.country, &ctx.region) {
        (Some(country), Some(region)) => {
            let edited;
            let rule = if ctx.tax_rate_overrides.is_empty() {
                find_tax_rule(&tax_presets(), *country, region).cloned()
            } else {
                edited = TaxRule {
                    country: *country,
                    region: region.clone(),
                    components: ctx
                        .tax_rate_overrides
                        .iter()
                        .filter_map(|row| {
                            rp_db::parse_tax_kind(&row.kind).map(|kind| TaxComponent {
                                kind,
                                rate: row.rate,
                            })
                        })
                        .collect(),
                };
                Some(edited)
            };
            match rule {
                Some(rule) => compute_tax(&rule, taxable, tax_exempt)?.total,
                None => Money::zero(currency),
            }
        }
        _ => Money::zero(currency),
    };
    Ok((tax_amount, eco_fee))
}

/// Does `promo` scope-match this line? Product scope matches the
/// product id; category scope matches the product's free-text
/// category, trimmed and case-insensitively (categories are typed
/// by hand in both places).
fn promotion_matches(promo: &rp_db::Promotion, product_id: Uuid, category: Option<&str>) -> bool {
    if let Some(scoped) = promo.product_id {
        return scoped == product_id;
    }
    match (&promo.category, category) {
        (Some(scoped), Some(actual)) => scoped.trim().eq_ignore_ascii_case(actual.trim()),
        _ => false,
    }
}

/// The unit price `promo` offers for a line whose list (entered)
/// price is `list_price`: the fixed `promo_price`, or
/// `list_price x (1 - pct_off/100)`. Percent-off is taken off list,
/// not off the matrix price, so a promo does not stack on a level
/// discount — the caller takes `min(matrix, candidate)`.
fn promotion_candidate(promo: &rp_db::Promotion, list_price: Money) -> Money {
    if let Some(price) = promo.promo_price {
        return Money::new(price, list_price.currency());
    }
    if let Some(pct) = promo.pct_off {
        return list_price.mul_decimal(Decimal::ONE - pct / Decimal::from(100));
    }
    // Unreachable for a validated row (value XOR); list price is
    // the no-op candidate.
    list_price
}

/// Slice 27: resolve a sale line's UOM to (factor, alternate
/// list price). Base/blank code is factor 1 with no alternate
/// list. Any other code needs a sellable `product_uoms` row for
/// this org's product; unknown or non-sellable is refused with
/// the SKU/UOM/base named. A product that cannot be loaded
/// keeps the legacy base behaviour only for a blank/base code —
/// an alternate code without a product row cannot be verified
/// and is refused.
pub async fn resolve_line_uom(
    pool: &AnyPool,
    ctx: &PricingContext,
    line: &SaleLineInput,
    product: Option<&Product>,
) -> Result<(Decimal, Option<Decimal>), EdgeError> {
    let code = line.uom.trim();
    let base = product.map(|p| p.base_uom.trim()).unwrap_or("");
    if code.is_empty() || (!base.is_empty() && code.eq_ignore_ascii_case(base)) {
        return Ok((Decimal::ONE, None));
    }
    let Some(product) = product else {
        return Err(EdgeError::InvalidInput(format!(
            "unknown UOM '{code}' for {}: product not found, cannot verify conversion",
            line.sku
        )));
    };
    let row = rp_db::get_product_uom(pool, ctx.org_id, line.product_id, code, true)
        .await
        .map_err(EdgeError::from)?;
    let Some(row) = row else {
        return Err(EdgeError::InvalidInput(format!(
            "unknown or non-sellable UOM '{code}' for {} (base UOM '{}');              add it in Inventory > Alternate Units Of Measure first",
            line.sku, product.base_uom
        )));
    };
    let list =
        rp_domain::uom::alt_list_price(product.list_price, row.to_base_factor, row.list_price)
            .map_err(|e| EdgeError::InvalidInput(e.to_string()))?;
    Ok((row.to_base_factor, Some(list)))
}

/// Slice 27: factor for a STORED transaction line's UOM
/// (returns restock, layaway payoff, BOPIS pickup). Base code
/// is 1; an alternate code resolves through any product_uoms
/// row (sellable or not — it was sellable when sold). A
/// missing row for a non-base code is an honest error: the
/// exact base quantity cannot be reconstructed, never guess.
pub async fn stored_line_factor(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
    uom_code: &str,
) -> Result<Decimal, EdgeError> {
    let code = uom_code.trim();
    if code.is_empty() {
        return Ok(Decimal::ONE);
    }
    if let Ok(product) = rp_db::get_product(pool, product_id).await
        && code.eq_ignore_ascii_case(product.base_uom.trim())
    {
        return Ok(Decimal::ONE);
    }
    match rp_db::get_product_uom(pool, org_id, product_id, code, false).await? {
        Some(row) => Ok(row.to_base_factor),
        None => Err(EdgeError::InvalidInput(format!(
            "cannot convert UOM '{code}' for product {product_id}:              alternate-UOM row missing (deleted?) — restock quantity unknown"
        ))),
    }
}

/// Price lines with matrix pricing, tax and eco fees. (Returns do
/// not use this function: they reuse the original unit price and call
/// [`tax_and_eco_for`] directly.) `price_level_id` is the effective
/// level for this sale (the caller resolves `SaleInput.price_level_id`
/// ?? the customer's stored level); it is passed straight into the
/// matrix engine, so a level rule (e.g. Gold 20% off list) prices
/// the line.
pub async fn price_lines(
    pool: &AnyPool,
    ctx: &PricingContext,
    customer_id: Option<Uuid>,
    job_id: Option<Uuid>,
    price_level_id: Option<Uuid>,
    discount_card: Option<&rp_db::DiscountCard>,
    lines: &[SaleLineInput],
) -> Result<PricedSale, EdgeError> {
    let currency = ctx.currency;
    let today = Utc::now().date_naive();
    // Tax exemption (Wave 8 #23): own cert overrides, else
    // inherit the active group's. A failed lookup taxes —
    // never zero tax on an error, never fail the sale.
    let tax_exemption = rp_db::resolve_tax_exemption(pool, ctx.org_id, customer_id, today)
        .await
        .unwrap_or_else(|_| rp_db::EffectiveTaxExemption::none(customer_id));
    let mut priced = Vec::with_capacity(lines.len());
    let mut subtotal = Money::zero(currency);
    let mut tax_total = Money::zero(currency);
    let mut eco_fee_total = Money::zero(currency);

    for line in lines {
        let qty = line.qty;
        // Slice 27 alternate UOM resolution, server-authoritative:
        // blank/base code = factor 1; otherwise a sellable
        // product_uoms row must exist or the line is refused
        // (never guess a conversion). The alternate list price
        // (override, else base list * factor, scale 4) replaces
        // the entered price as the matrix/promo/card candidate
        // base — except an explicit manual price (final) or a
        // folded manual-discount price, which the clerk entered.
        let product: Option<Product> = rp_db::get_product(pool, line.product_id).await.ok();
        let (to_base_factor, alt_list) =
            resolve_line_uom(pool, ctx, line, product.as_ref()).await?;
        let base_qty = rp_domain::uom::base_qty(qty, to_base_factor)
            .map_err(|e| EdgeError::InvalidInput(e.to_string()))?;
        let entered_list = match alt_list {
            Some(list)
                if line.manual_unit_price.is_none()
                    && !line.manual_discount_pct.is_some_and(|p| p > Decimal::ZERO) =>
            {
                Money::new(list, currency)
            }
            _ => line.unit_price,
        };
        // Matrix pricing: list price is the entered (or alternate
        // derived) price, so evaluate_price falls back to it when
        // no rule matches.
        let input = PricingInput {
            list_price: entered_list,
            cost: line.unit_cost,
            qty: line.qty,
            customer_id,
            job_id,
            price_level_id,
            product_id: Some(line.product_id),
            product_line_id: None,
            class_id: None,
            department_id: None,
            vendor_id: None,
            on: today,
        };
        let outcome = evaluate_price(&ctx.rules, &input);
        // Promotional pricing: lowest matching candidate wins, and
        // only when it beats the matrix/level price — a promo never
        // raises a price. The product load above is shared with
        // the tax/eco computation below (category for promo
        // matching, eco category + volume for the fee).
        let category = product.as_ref().and_then(|p| p.category.as_deref());
        let mut unit_price = outcome.unit_price;
        let mut promotion_id = None;
        let mut promotion_name = None;
        for promo in &ctx.promotions {
            if !promotion_matches(promo, line.product_id, category) {
                continue;
            }
            let candidate = promotion_candidate(promo, entered_list);
            if candidate.amount() < unit_price.amount() {
                unit_price = candidate;
                promotion_id = Some(promo.id);
                promotion_name = Some(promo.name.clone());
            }
        }
        // Discount card (Wave 8 #15): one more candidate off
        // the entered unit price, taken only when strictly
        // lowest — min(level, promo, card), never stacked,
        // never raised. A tie leaves the level/promo naming
        // the line and the card unapplied.
        let mut discount_card_applied = false;
        if let Some(card) = discount_card {
            let candidate =
                entered_list.mul_decimal(Decimal::ONE - card.discount_pct / Decimal::from(100));
            if candidate.amount() < unit_price.amount() {
                unit_price = candidate;
                promotion_id = None;
                promotion_name = None;
                discount_card_applied = true;
            }
        }
        // Explicit manual unit price (slice 21): the clerk's
        // entered price IS the final price. It replaces — never
        // stacks with — matrix/contract, promo and card pricing,
        // so what the till showed is what the customer pays.
        // The winning rule/promo/card naming is cleared: none
        // of them set this price.
        let mut manual_price_applied = false;
        let mut rule_id = outcome.rule_id;
        if let Some(manual) = line.manual_unit_price {
            unit_price = manual;
            manual_price_applied = true;
            rule_id = None;
            promotion_id = None;
            promotion_name = None;
            discount_card_applied = false;
        }
        let line_total = unit_price.mul_decimal(qty);
        let (tax_amount, eco_fee) = tax_and_eco_with_product(
            ctx,
            product.as_ref(),
            line_total,
            base_qty,
            tax_exemption.exempt,
        )?;

        subtotal = subtotal.checked_add(line_total)?;
        tax_total = tax_total.checked_add(tax_amount)?;
        eco_fee_total = eco_fee_total.checked_add(eco_fee)?;
        priced.push(PricedLine {
            product_id: line.product_id,
            sku: line.sku.clone(),
            description: line.description.clone(),
            qty,
            uom: line.uom.clone(),
            base_qty,
            to_base_factor,
            unit_price,
            unit_cost: line.unit_cost,
            line_total,
            tax_amount,
            eco_fee_amount: eco_fee,
            rule_id,
            promotion_id,
            promotion_name,
            discount_card_applied,
            manual_price_applied,
        });
    }

    let discount_card_applied = priced.iter().any(|l| l.discount_card_applied);
    Ok(PricedSale {
        lines: priced,
        subtotal,
        tax_total,
        eco_fee_total,
        tax_exemption,
        discount_card: discount_card.cloned(),
        discount_card_applied,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edge::Edge;
    use crate::edge::test_support::{seed_product, test_config};
    use crate::types::EdgeConfig;
    use rp_db::models::{Organization, Store};
    use rp_domain::money::Currency;

    /// An edge whose config currency may disagree with the store
    /// row's jurisdiction — the demo-seed case is a US/CA store row
    /// under a CAD till.
    async fn edge_with_store(currency: Currency, country: &str, region: &str) -> (Edge, Uuid) {
        let mut config = test_config();
        config.currency = currency;
        config.surcharge_rules = EdgeConfig::default_surcharge_rules(currency);
        let edge = Edge::open(config).await.unwrap();
        let org = Organization {
            id: Uuid::from_u128(0x2000),
            name: "Test Paint Co".to_string(),
            default_currency: currency.code().to_string(),
            enabled_modules: serde_json::json!({"core_pos": true}),
            settings_json: serde_json::json!({}),
            created_at: Utc::now(),
        };
        rp_db::insert_organization(edge.pool(), &org).await.unwrap();
        let store = Store {
            id: Uuid::from_u128(0x1000),
            org_id: org.id,
            code: "MAIN".to_string(),
            name: "Main Store".to_string(),
            country_code: country.to_string(),
            region_code: region.to_string(),
            postal_code: String::new(),
            currency: currency.code().to_string(),
            tax_zone_id: Uuid::now_v7(),
            timezone: "UTC".to_string(),
            is_warehouse: false,
        };
        rp_db::insert_store(edge.pool(), &store).await.unwrap();
        let product_id = seed_product(&edge).await;
        (edge, product_id)
    }

    #[tokio::test]
    async fn eco_fee_in_other_currency_is_zero_not_an_error() {
        // Regression: a US/CA store row under a CAD till used to fail
        // the whole sale with "currency mismatch: CAD vs USD" because
        // the USD PaintCare fee was added to a CAD line total.
        let (edge, product_id) = edge_with_store(Currency::Cad, "US", "CA").await;
        let ctx = PricingContext::load(
            edge.pool(),
            Uuid::from_u128(0x2000),
            Uuid::from_u128(0x1000),
            Currency::Cad,
        )
        .await;
        let (tax, eco_fee) = tax_and_eco_for(
            edge.pool(),
            &ctx,
            product_id,
            Money::from_units(100, Currency::Cad),
            Decimal::ONE,
            false,
        )
        .await
        .expect("mismatched-currency eco fee must not fail the sale");
        assert_eq!(eco_fee, Money::zero(Currency::Cad));
        // Tax still prices on the line total alone (US/CA tax rule
        // is 7.25% on $100).
        assert_eq!(
            tax,
            Money::from_str_amount("7.2500", Currency::Cad).unwrap()
        );
    }

    #[tokio::test]
    async fn eco_fee_applies_when_preset_matches_sale_currency() {
        // A genuine BC store under a CAD till still charges the
        // shipped BC preset: $1.00 per 1-gallon container.
        let (edge, product_id) = edge_with_store(Currency::Cad, "CA", "BC").await;
        let ctx = PricingContext::load(
            edge.pool(),
            Uuid::from_u128(0x2000),
            Uuid::from_u128(0x1000),
            Currency::Cad,
        )
        .await;
        let (tax, eco_fee) = tax_and_eco_for(
            edge.pool(),
            &ctx,
            product_id,
            Money::from_units(100, Currency::Cad),
            Decimal::ONE,
            false,
        )
        .await
        .unwrap();
        assert_eq!(
            eco_fee,
            Money::from_str_amount("1.0000", Currency::Cad).unwrap()
        );
        // BC tax is 12% on line total + eco fee: 12% of $101.
        assert_eq!(
            tax,
            Money::from_str_amount("12.1200", Currency::Cad).unwrap()
        );
    }

    #[tokio::test]
    async fn eco_fee_unchanged_for_us_store() {
        // US/CA store under a USD till: the $0.75 PaintCare fee
        // still applies exactly as before.
        let (edge, product_id) = edge_with_store(Currency::Usd, "US", "CA").await;
        let ctx = PricingContext::load(
            edge.pool(),
            Uuid::from_u128(0x2000),
            Uuid::from_u128(0x1000),
            Currency::Usd,
        )
        .await;
        let (_tax, eco_fee) = tax_and_eco_for(
            edge.pool(),
            &ctx,
            product_id,
            Money::from_units(100, Currency::Usd),
            Decimal::ONE,
            false,
        )
        .await
        .unwrap();
        assert_eq!(
            eco_fee,
            Money::from_str_amount("0.7500", Currency::Usd).unwrap()
        );
    }
}
