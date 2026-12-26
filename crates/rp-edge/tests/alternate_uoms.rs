//! Alternate UOMs (slice 27): exact Decimal conversion.
//!
//! Canonical example throughout: base `ea` list $10.0000, cost
//! $6.0000, alternate `case` = 12 each. Derived case list is
//! exactly $120.0000; selling 2 cases is $240.0000 and moves
//! stock by exactly -24 base units. No binary float anywhere.

use chrono::Utc;
use rp_db::models::{InventoryLedgerEntry, Organization, Product, Store};
use rp_domain::{Currency, Money};
use rp_edge::{
    Edge, EdgeConfig, MockTerminal, ReturnLineInput, SaleInput, SaleLineInput, TenderInput,
    TenderKind,
};
use rust_decimal::Decimal;
use std::str::FromStr;
use uuid::Uuid;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn money(s: &str) -> Money {
    Money::from_str_amount(s, Currency::Usd).unwrap()
}

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;
const PRODUCT_ID: u128 = 0x3000;

async fn test_edge() -> Edge {
    let edge = Edge::open(EdgeConfig {
        store_id: Uuid::from_u128(STORE_ID),
        org_id: Uuid::from_u128(ORG_ID),
        db_url: "sqlite::memory:".to_string(),
        store_name: "Test Paint Co".to_string(),
        currency: Currency::Usd,
        surcharge_rules: EdgeConfig::default_surcharge_rules(Currency::Usd),
    })
    .await
    .unwrap();
    let pool = edge.pool();
    rp_db::insert_organization(
        pool,
        &Organization {
            id: Uuid::from_u128(ORG_ID),
            name: "Test Paint Co".to_string(),
            default_currency: "USD".to_string(),
            enabled_modules: serde_json::json!({"core_pos": true}),
            settings_json: serde_json::json!({}),
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    rp_db::insert_store(
        pool,
        &Store {
            id: Uuid::from_u128(STORE_ID),
            org_id: Uuid::from_u128(ORG_ID),
            code: "MAIN".to_string(),
            name: "Main Store".to_string(),
            country_code: "US".to_string(),
            region_code: "CA".to_string(),
            postal_code: "90210".to_string(),
            currency: "USD".to_string(),
            tax_zone_id: Uuid::now_v7(),
            timezone: "America/Los_Angeles".to_string(),
            is_warehouse: false,
        },
    )
    .await
    .unwrap();
    rp_db::insert_product(
        pool,
        &Product {
            id: Uuid::from_u128(PRODUCT_ID),
            org_id: Uuid::from_u128(ORG_ID),
            sku: "EA-1".to_string(),
            manufacturer_code: None,
            name: "Each item".to_string(),
            department_id: Uuid::now_v7(),
            class_id: None,
            product_line_id: None,
            primary_vendor_id: None,
            product_type: "paint_base".to_string(),
            base_uom: "ea".to_string(),
            list_price: dec("10.0000"),
            standard_cost: dec("6.0000"),
            avg_cost: dec("6.0000"),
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
    // 100 each on hand.
    rp_db::insert_inventory_delta(
        pool,
        &InventoryLedgerEntry {
            id: Uuid::now_v7(),
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            product_id: Uuid::from_u128(PRODUCT_ID),
            lot_number: None,
            delta_on_hand: dec("100"),
            delta_committed: Decimal::ZERO,
            delta_on_order: Decimal::ZERO,
            delta_in_transit: Decimal::ZERO,
            unit_cost: dec("6.0000"),
            reason_type: "opening".to_string(),
            reference_id: Uuid::now_v7(),
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    edge
}

async fn add_case(edge: &Edge, list_price: Option<&str>, sellable: bool) {
    rp_db::upsert_product_uom(
        edge.pool(),
        Uuid::from_u128(ORG_ID),
        Uuid::from_u128(PRODUCT_ID),
        &rp_db::UpsertProductUom {
            uom_code: "case".to_string(),
            to_base_factor: dec("12"),
            list_price: list_price.map(dec),
            is_sellable: sellable,
            is_purchasable: true,
            default_waste_pct: None,
        },
    )
    .await
    .unwrap();
}

fn case_sale(qty: &str, entered_price: &str) -> SaleInput {
    SaleInput {
        salesperson_id: None,
        customer_id: None,
        job_id: None,
        lines: vec![SaleLineInput {
            product_id: Uuid::from_u128(PRODUCT_ID),
            sku: "EA-1".to_string(),
            description: "Each item".to_string(),
            qty: dec(qty),
            uom: "case".to_string(),
            // Deliberately wrong entered price: the server
            // derives the alternate list, never trusts this.
            unit_price: money(entered_price),
            unit_cost: money("72.0000"),
            list_unit_price: None,
            manual_discount_pct: None,
            manual_discount_reason: None,
            manual_unit_price: None,
            prompt_answers: Vec::new(),
        }],
        tenders: vec![TenderInput {
            kind: TenderKind::Cash,
            amount: None,
            reference: None,
        }],
        po_number: None,
        signature: None,
        fulfilment_mode: None,
        required_by: None,
        ship_to: None,
        discount_card_number: None,
        price_override_approver_id: None,
        price_override_token: None,
        job_name: None,
        price_level_id: None,
    }
}

async fn on_hand(edge: &Edge) -> Decimal {
    rp_db::inventory_on_hand(
        edge.pool(),
        Uuid::from_u128(STORE_ID),
        Uuid::from_u128(PRODUCT_ID),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn case_of_twelve_exact_price_stock_eco_and_return() {
    let edge = test_edge().await;
    add_case(&edge, None, true).await;

    // Preview: derived $120/case, base_qty 24, eco per base
    // container (24 x $0.75 = $18.0000).
    let preview = edge
        .price_preview(&case_sale("2", "999.0000"))
        .await
        .unwrap();
    assert_eq!(preview.lines[0].unit_price, money("120.0000"));
    assert_eq!(preview.lines[0].base_qty, dec("24"));
    assert_eq!(preview.lines[0].to_base_factor, dec("12"));
    assert_eq!(preview.lines[0].uom, "case");
    assert_eq!(preview.subtotal, money("240.0000"));
    assert_eq!(preview.eco_fee_total, money("18.0000"));

    let sale = edge
        .checkout(case_sale("2", "999.0000"), &MockTerminal::new())
        .await
        .unwrap();
    assert_eq!(sale.subtotal, money("240.0000"));
    assert_eq!(on_hand(&edge).await, dec("76")); // 100 - 24 exact

    // Return 1 case restocks exactly +12 base units.
    let reason_code_id = edge.list_return_reason_codes(false).await.unwrap()[0].id;
    let ret = edge
        .record_return(
            sale.transaction_id,
            vec![ReturnLineInput {
                product_id: Uuid::from_u128(PRODUCT_ID),
                qty: dec("1"),
            }],
            Some(reason_code_id),
        )
        .await
        .unwrap();
    assert_eq!(ret.subtotal, money("-120.0000"));
    assert_eq!(ret.eco_fee_total, money("-9.0000"));
    assert_eq!(on_hand(&edge).await, dec("88"));
}

#[tokio::test]
async fn explicit_case_price_override_wins() {
    let edge = test_edge().await;
    add_case(&edge, Some("110.0000"), true).await;
    let preview = edge
        .price_preview(&case_sale("2", "999.0000"))
        .await
        .unwrap();
    assert_eq!(preview.lines[0].unit_price, money("110.0000"));
    assert_eq!(preview.subtotal, money("220.0000"));
}

#[tokio::test]
async fn unknown_and_non_sellable_uom_refused() {
    let edge = test_edge().await;
    // No case row at all.
    let err = edge
        .price_preview(&case_sale("1", "120.0000"))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("case"), "{err}");
    // Row exists but not sellable.
    add_case(&edge, None, false).await;
    assert!(
        edge.price_preview(&case_sale("1", "120.0000"))
            .await
            .is_err()
    );
    assert!(
        edge.checkout(case_sale("1", "120.0000"), &MockTerminal::new())
            .await
            .is_err()
    );
    assert_eq!(on_hand(&edge).await, dec("100"));
}

#[tokio::test]
async fn base_uom_sale_unchanged() {
    let edge = test_edge().await;
    add_case(&edge, None, true).await;
    let mut input = case_sale("3", "10.0000");
    input.lines[0].uom = "ea".to_string();
    input.lines[0].unit_cost = money("6.0000");
    let sale = edge.checkout(input, &MockTerminal::new()).await.unwrap();
    assert_eq!(sale.subtotal, money("30.0000"));
    assert_eq!(on_hand(&edge).await, dec("97"));
}
