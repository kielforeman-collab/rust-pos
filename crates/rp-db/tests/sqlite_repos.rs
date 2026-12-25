//! SQLite round-trip tests for rp-db (Phase 0).
//!
//! Covers: migrations apply, UUIDv7 ids, NUMERIC(14,4) money round-trip
//! with no float drift, pricing-rule persistence + domain evaluation,
//! tint-formula JSON, and append-only AR ledger balances.

use chrono::{NaiveDate, Utc};
use rp_db::models::{
    ArLedgerEntry, ColorCatalogEntry, Customer, Organization, PriceLevel, PricingRuleRow, Product,
    Store, TintFormula,
};
use rp_db::{Dialect, connect, migrate};
use rp_domain::pricing::evaluate_price;
use rust_decimal::Decimal;
use std::str::FromStr;
use uuid::Uuid;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

async fn test_pool() -> rp_db::AnyPool {
    let pool = connect("sqlite::memory:").await.unwrap();
    migrate(&pool, Dialect::Sqlite).await.unwrap();
    pool
}

fn org() -> Organization {
    Organization {
        id: Uuid::now_v7(),
        name: "Test Paint Co".to_string(),
        default_currency: "USD".to_string(),
        enabled_modules: serde_json::json!({"core_pos": true}),
        settings_json: serde_json::json!({}),
        created_at: Utc::now(),
    }
}

#[tokio::test]
async fn migrations_apply_and_org_round_trips() {
    let pool = test_pool().await;
    let org = org();
    rp_db::insert_organization(&pool, &org).await.unwrap();
    let back = rp_db::get_organization(&pool, org.id).await.unwrap();
    assert_eq!(back.name, "Test Paint Co");
    assert_eq!(back.default_currency, "USD");
    assert_eq!(back.enabled_modules, serde_json::json!({"core_pos": true}));
    // UUIDv7 ids are time-ordered: a later id sorts after an earlier one.
    assert!(Uuid::now_v7() > org.id);
}

#[tokio::test]
async fn store_and_product_round_trip_with_exact_money() {
    let pool = test_pool().await;
    let org = org();
    rp_db::insert_organization(&pool, &org).await.unwrap();
    let store = Store {
        id: Uuid::now_v7(),
        org_id: org.id,
        code: "MAIN".to_string(),
        name: "Main Store".to_string(),
        country_code: "US".to_string(),
        region_code: "CA".to_string(),
        postal_code: "90210".to_string(),
        currency: "USD".to_string(),
        tax_zone_id: Uuid::now_v7(),
        timezone: "America/Los_Angeles".to_string(),
        is_warehouse: false,
    };
    rp_db::insert_store(&pool, &store).await.unwrap();
    let back = rp_db::get_store_by_code(&pool, org.id, "MAIN")
        .await
        .unwrap();
    assert_eq!(back.name, "Main Store");
    assert!(!back.is_warehouse);

    let product = Product {
        id: Uuid::now_v7(),
        org_id: org.id,
        sku: "BM-REGAL-1G".to_string(),
        manufacturer_code: Some("BM".to_string()),
        name: "Regal Select Interior Gallon".to_string(),
        department_id: Uuid::now_v7(),
        class_id: None,
        product_line_id: None,
        primary_vendor_id: None,
        product_type: "paint_base".to_string(),
        base_uom: "gal".to_string(),
        list_price: dec("64.9900"),
        standard_cost: dec("38.5000"),
        avg_cost: dec("38.5000"),
        min_margin_pct: Some(dec("25.000")),
        sheen: Some("Eggshell".to_string()),
        paint_base_code: Some("1X".to_string()),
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
    };
    rp_db::insert_product(&pool, &product).await.unwrap();
    let back = rp_db::get_product_by_sku(&pool, org.id, "BM-REGAL-1G")
        .await
        .unwrap();
    assert_eq!(back.list_price, dec("64.9900"));
    assert_eq!(back.standard_cost, dec("38.5000"));
    assert_eq!(back.container_volume_ml, Some(3785));
    assert!(back.is_active);
}

#[tokio::test]
async fn color_and_tint_formula_round_trip() {
    let pool = test_pool().await;
    let org = org();
    rp_db::insert_organization(&pool, &org).await.unwrap();
    let store_id = Uuid::now_v7();
    let product_id = Uuid::now_v7();
    // Minimal product row so the tint formula FK holds.
    let product = Product {
        id: product_id,
        org_id: org.id,
        sku: "BASE-1G".to_string(),
        manufacturer_code: None,
        name: "Base Gallon".to_string(),
        department_id: Uuid::now_v7(),
        class_id: None,
        product_line_id: None,
        primary_vendor_id: None,
        product_type: "paint_base".to_string(),
        base_uom: "gal".to_string(),
        list_price: dec("50.0000"),
        standard_cost: dec("30.0000"),
        avg_cost: dec("30.0000"),
        min_margin_pct: None,
        sheen: None,
        paint_base_code: Some("1X".to_string()),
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
    };
    rp_db::insert_product(&pool, &product).await.unwrap();

    let color = ColorCatalogEntry {
        id: Uuid::now_v7(),
        org_id: org.id,
        manufacturer: "Benjamin Moore".to_string(),
        color_code: "OC-17".to_string(),
        color_name: "White Dove".to_string(),
        collection: Some("Off-White".to_string()),
        rgb_hex: Some("#EFEDE6".to_string()),
        recommended_base: Some("1X".to_string()),
    };
    rp_db::insert_color(&pool, &color).await.unwrap();
    let back = rp_db::get_color_by_code(&pool, org.id, "Benjamin Moore", "OC-17")
        .await
        .unwrap();
    assert_eq!(back.color_name, "White Dove");

    let customer_id = Uuid::now_v7();
    let formula = TintFormula {
        id: Uuid::now_v7(),
        org_id: org.id,
        store_id,
        customer_id: Some(customer_id),
        job_id: None,
        color_id: Some(color.id),
        color_code_snapshot: "OC-17".to_string(),
        color_name_snapshot: "White Dove".to_string(),
        base_product_id: product_id,
        container_volume_ml: 3785,
        sheen: Some("Eggshell".to_string()),
        room_or_usage: Some("Master Bedroom Trim".to_string()),
        is_custom_match: false,
        colorants_json: serde_json::json!([
            {"code": "Y3", "oz": 0, "shots": 14, "sub_shots": 2, "unit_cost": "0.42"}
        ]),
        total_tint_cost: dec("0.6225"),
        tint_surcharge: dec("0.0000"),
        dispenser_name: Some("virtual-simulator".to_string()),
        external_formula_ref: None,
        tint_system: "Gennex".to_string(),
        shots_per_fl_oz: 32,
        dispensed_at: Utc::now(),
    };
    rp_db::insert_tint_formula(&pool, &formula).await.unwrap();
    let formulas = rp_db::list_tint_formulas_for_customer(&pool, customer_id)
        .await
        .unwrap();
    assert_eq!(formulas.len(), 1);
    assert_eq!(formulas[0].total_tint_cost, dec("0.6225"));
    assert_eq!(
        formulas[0].colorants_json[0]["code"],
        serde_json::json!("Y3")
    );
}

#[tokio::test]
async fn pricing_rule_persists_and_evaluates() {
    let pool = test_pool().await;
    let org = org();
    rp_db::insert_organization(&pool, &org).await.unwrap();
    let rule = PricingRuleRow {
        id: Uuid::now_v7(),
        org_id: org.id,
        priority: 10,
        customer_id: None,
        job_id: None,
        price_level_id: None,
        product_id: None,
        product_line_id: None,
        class_id: None,
        department_id: None,
        vendor_id: None,
        min_qty: dec("1"),
        calc_method: "pct_off_list".to_string(),
        calc_value: dec("20"),
        min_margin_floor: Some(dec("30")),
        effective_from: None,
        effective_to: None,
    };
    rp_db::insert_pricing_rule(&pool, &rule).await.unwrap();
    let rules = rp_db::list_pricing_rules(&pool, org.id).await.unwrap();
    assert_eq!(rules.len(), 1);
    let domain_rules: Vec<_> = rules.iter().map(|r| r.to_domain().unwrap()).collect();
    let input = rp_domain::pricing::PricingInput {
        list_price: rp_domain::Money::from_units(100, rp_domain::Currency::Usd),
        cost: rp_domain::Money::from_units(50, rp_domain::Currency::Usd),
        qty: dec("1"),
        customer_id: None,
        job_id: None,
        price_level_id: None,
        product_id: None,
        product_line_id: None,
        class_id: None,
        department_id: None,
        vendor_id: None,
        on: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(),
    };
    let outcome = evaluate_price(&domain_rules, &input);
    assert_eq!(
        outcome.unit_price,
        rp_domain::Money::from_units(80, rp_domain::Currency::Usd)
    );
    assert!(!outcome.floor_applied);
}

#[tokio::test]
async fn price_level_discount_update_is_org_scoped() {
    let pool = test_pool().await;
    let org = org();
    rp_db::insert_organization(&pool, &org).await.unwrap();
    let level = PriceLevel {
        id: Uuid::now_v7(),
        org_id: org.id,
        code: "gold".to_string(),
        name: "Gold".to_string(),
        discount_pct: dec("0.20"),
    };
    rp_db::insert_price_level(&pool, &level).await.unwrap();

    let updated = rp_db::update_price_level_discount_pct(&pool, org.id, level.id, dec("0.35"))
        .await
        .unwrap()
        .expect("row in org updates");
    assert_eq!(updated.discount_pct, dec("0.35"));
    let back = rp_db::get_price_level(&pool, level.id).await.unwrap();
    assert_eq!(back.discount_pct, dec("0.35"));

    // Slice 22 catch: pricing evaluates the unscoped matrix
    // rule, so the update must create/sync it (35 percent
    // points) — a fraction-only edit would price at the old %.
    let rules = rp_db::list_pricing_rules(&pool, org.id).await.unwrap();
    let level_rules: Vec<_> = rules
        .iter()
        .filter(|r| r.price_level_id == Some(level.id))
        .collect();
    assert_eq!(level_rules.len(), 1);
    assert_eq!(level_rules[0].calc_method, "pct_off_list");
    assert_eq!(level_rules[0].calc_value, dec("35.00"));
    assert!(level_rules[0].product_id.is_none());

    // A scoped rule for the same level is an operator override
    // and must not be rewritten by the next level edit; the
    // unscoped rule syncs to 0 instead of being deleted.
    let scoped = PricingRuleRow {
        id: Uuid::now_v7(),
        org_id: org.id,
        priority: 50,
        customer_id: None,
        job_id: None,
        price_level_id: Some(level.id),
        product_id: None,
        product_line_id: None,
        class_id: None,
        department_id: Some(Uuid::now_v7()),
        vendor_id: None,
        min_qty: dec("1"),
        calc_method: "pct_off_list".to_string(),
        calc_value: dec("5"),
        min_margin_floor: None,
        effective_from: None,
        effective_to: None,
    };
    rp_db::insert_pricing_rule(&pool, &scoped).await.unwrap();
    rp_db::update_price_level_discount_pct(&pool, org.id, level.id, dec("0"))
        .await
        .unwrap()
        .expect("zero update applies");
    let rules = rp_db::list_pricing_rules(&pool, org.id).await.unwrap();
    let unscoped = rules
        .iter()
        .find(|r| r.price_level_id == Some(level.id) && r.department_id.is_none())
        .unwrap();
    assert_eq!(unscoped.calc_value, dec("0"));
    let scoped_back = rules.iter().find(|r| r.id == scoped.id).unwrap();
    assert_eq!(scoped_back.calc_value, dec("5"));
    // Restore 0.35 for the org-scope assertions below.
    rp_db::update_price_level_discount_pct(&pool, org.id, level.id, dec("0.35"))
        .await
        .unwrap()
        .expect("restore applies");

    // Another org's id reads as missing and leaves the row alone.
    let other_org = Uuid::now_v7();
    let none = rp_db::update_price_level_discount_pct(&pool, other_org, level.id, dec("0.40"))
        .await
        .unwrap();
    assert!(none.is_none());
    let back = rp_db::get_price_level(&pool, level.id).await.unwrap();
    assert_eq!(back.discount_pct, dec("0.35"));

    // Unknown id in the owning org also returns None.
    let none = rp_db::update_price_level_discount_pct(&pool, org.id, Uuid::now_v7(), dec("0.40"))
        .await
        .unwrap();
    assert!(none.is_none());
}

#[tokio::test]
async fn pricing_rule_update_syncs_level_fraction_only_when_unscoped() {
    let pool = test_pool().await;
    let org = org();
    rp_db::insert_organization(&pool, &org).await.unwrap();
    let level = PriceLevel {
        id: Uuid::now_v7(),
        org_id: org.id,
        code: "gold".to_string(),
        name: "Gold".to_string(),
        discount_pct: dec("0.20"),
    };
    rp_db::insert_price_level(&pool, &level).await.unwrap();
    let unscoped = PricingRuleRow {
        id: Uuid::now_v7(),
        org_id: org.id,
        priority: 100,
        customer_id: None,
        job_id: None,
        price_level_id: Some(level.id),
        product_id: None,
        product_line_id: None,
        class_id: None,
        department_id: None,
        vendor_id: None,
        min_qty: dec("1"),
        calc_method: "pct_off_list".to_string(),
        calc_value: dec("20"),
        min_margin_floor: None,
        effective_from: None,
        effective_to: None,
    };
    rp_db::insert_pricing_rule(&pool, &unscoped).await.unwrap();

    // Editing the level's unscoped pct_off_list rule syncs the
    // level fraction in the same transaction (reverse of slice 22).
    let mut edited = rp_db::get_pricing_rule(&pool, unscoped.id).await.unwrap();
    edited.calc_value = dec("35");
    rp_db::update_pricing_rule(&pool, &edited).await.unwrap();
    let back = rp_db::get_price_level(&pool, level.id).await.unwrap();
    assert_eq!(back.discount_pct, dec("0.35"));

    // A scoped override for the same level must not rewrite the
    // level fraction (nor the unscoped rule).
    let scoped = PricingRuleRow {
        id: Uuid::now_v7(),
        org_id: org.id,
        priority: 50,
        customer_id: None,
        job_id: None,
        price_level_id: Some(level.id),
        product_id: None,
        product_line_id: None,
        class_id: None,
        department_id: Some(Uuid::now_v7()),
        vendor_id: None,
        min_qty: dec("1"),
        calc_method: "pct_off_list".to_string(),
        calc_value: dec("5"),
        min_margin_floor: None,
        effective_from: None,
        effective_to: None,
    };
    rp_db::insert_pricing_rule(&pool, &scoped).await.unwrap();
    let mut scoped_edit = rp_db::get_pricing_rule(&pool, scoped.id).await.unwrap();
    scoped_edit.calc_value = dec("12");
    rp_db::update_pricing_rule(&pool, &scoped_edit)
        .await
        .unwrap();
    let back = rp_db::get_price_level(&pool, level.id).await.unwrap();
    assert_eq!(back.discount_pct, dec("0.35"));
    let scoped_back = rp_db::get_pricing_rule(&pool, scoped.id).await.unwrap();
    assert_eq!(scoped_back.calc_value, dec("12"));
    let unscoped_back = rp_db::get_pricing_rule(&pool, unscoped.id).await.unwrap();
    assert_eq!(unscoped_back.calc_value, dec("35"));

    // Changing the unscoped rule away from pct_off_list does not
    // invent a fraction; the stored level value stays untouched.
    let mut fixed = unscoped_back;
    fixed.calc_method = "fixed".to_string();
    fixed.calc_value = dec("80");
    rp_db::update_pricing_rule(&pool, &fixed).await.unwrap();
    let back = rp_db::get_price_level(&pool, level.id).await.unwrap();
    assert_eq!(back.discount_pct, dec("0.35"));
}

#[tokio::test]
async fn ar_ledger_balance_is_derived_from_append_only_rows() {
    let pool = test_pool().await;
    let org = org();
    rp_db::insert_organization(&pool, &org).await.unwrap();
    let customer = Customer {
        id: Uuid::now_v7(),
        org_id: org.id,
        account_number: "C-1001".to_string(),
        customer_type: "contractor".to_string(),
        company_name: Some("Acme Painting".to_string()),
        first_name: None,
        last_name: None,
        email: None,
        phone: None,
        price_level_id: None,
        salesperson_id: None,
        tax_exempt_cert: None,
        tax_exempt_expires: None,
        charge_enabled: true,
        credit_limit: dec("5000.0000"),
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
    };
    rp_db::insert_customer(&pool, &customer).await.unwrap();
    let back = rp_db::get_customer_by_account(&pool, org.id, "C-1001")
        .await
        .unwrap();
    assert_eq!(back.credit_limit, dec("5000.0000"));
    assert!(back.charge_enabled);

    let store_id = Uuid::now_v7();
    let charge = ArLedgerEntry {
        id: Uuid::now_v7(),
        org_id: org.id,
        store_id,
        customer_id: customer.id,
        job_id: None,
        entry_type: "charge".to_string(),
        reference_type: "transaction".to_string(),
        reference_id: Uuid::now_v7(),
        amount: dec("250.0000"),
        due_date: Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()),
        statement_id: None,
        created_at: Utc::now(),
    };
    let payment = ArLedgerEntry {
        amount: dec("-100.0000"),
        entry_type: "payment".to_string(),
        reference_type: "payment".to_string(),
        id: Uuid::now_v7(),
        ..charge.clone()
    };
    rp_db::insert_ar_entry(&pool, &charge).await.unwrap();
    rp_db::insert_ar_entry(&pool, &payment).await.unwrap();
    let balance = rp_db::ar_balance_for_customer(&pool, customer.id)
        .await
        .unwrap();
    assert_eq!(balance, dec("150.0000"));
}
