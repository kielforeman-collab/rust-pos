//! Shared test fixtures for `rp-edge-http` integration tests
//! (moved out of `rp-edge::edge::test_support` when the HTTP layer
//! was extracted into `rp-edge-http`).

use std::sync::Mutex;

use chrono::Utc;
use rp_db::models::{Organization, Product, Store};
use rp_domain::{Currency, Money};
use rp_edge::hw::{HwError, Printer};
use rp_edge::payments::TenderKind;
use rp_edge::{Edge, EdgeConfig, SaleInput, SaleLineInput, TenderInput};
use rust_decimal::Decimal;
use uuid::Uuid;

pub fn test_config() -> EdgeConfig {
    EdgeConfig {
        store_id: Uuid::from_u128(0x1000),
        org_id: Uuid::from_u128(0x2000),
        db_url: "sqlite::memory:".to_string(),
        store_name: "Test Paint Co".to_string(),
        currency: Currency::Usd,
        surcharge_rules: EdgeConfig::default_surcharge_rules(Currency::Usd),
    }
}

pub async fn test_edge() -> Edge {
    let config = test_config();
    let edge = Edge::open(config).await.unwrap();
    let org = Organization {
        id: Uuid::from_u128(0x2000),
        name: "Test Paint Co".to_string(),
        default_currency: "USD".to_string(),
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
        country_code: "US".to_string(),
        region_code: "CA".to_string(),
        postal_code: "90210".to_string(),
        currency: "USD".to_string(),
        tax_zone_id: Uuid::now_v7(),
        timezone: "America/Los_Angeles".to_string(),
        is_warehouse: false,
    };
    rp_db::insert_store(edge.pool(), &store).await.unwrap();
    edge
}

/// A 1-gallon architectural-paint product: list $100, cost $50,
/// 3785 ml (PaintCare CA $0.75/container band).
pub async fn seed_product(edge: &Edge) -> Uuid {
    let product_id = Uuid::from_u128(0x3000);
    let product = Product {
        id: product_id,
        org_id: Uuid::from_u128(0x2000),
        sku: "BM-REGAL-1G".to_string(),
        manufacturer_code: Some("BM".to_string()),
        name: "Regal Select Interior Gallon".to_string(),
        department_id: Uuid::now_v7(),
        class_id: None,
        product_line_id: None,
        primary_vendor_id: None,
        product_type: "paint_base".to_string(),
        base_uom: "gal".to_string(),
        list_price: Money::from_units(100, Currency::Usd).amount(),
        standard_cost: Money::from_units(50, Currency::Usd).amount(),
        avg_cost: Money::from_units(50, Currency::Usd).amount(),
        min_margin_pct: None,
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
    rp_db::insert_product(edge.pool(), &product).await.unwrap();
    product_id
}

pub fn sale_input(product_id: Uuid, qty: &str, tender: TenderKind) -> SaleInput {
    SaleInput {
        salesperson_id: None,
        customer_id: None,
        job_id: None,
        price_level_id: None,
        job_name: None,
        lines: vec![SaleLineInput {
            product_id,
            sku: "BM-REGAL-1G".to_string(),
            description: "Regal Select Interior Gallon".to_string(),
            qty: Decimal::from_str_exact(qty).unwrap(),
            uom: "gal".to_string(),
            unit_price: Money::from_units(100, Currency::Usd),
            unit_cost: Money::from_units(50, Currency::Usd),
            list_unit_price: None,
            manual_discount_pct: None,
            manual_discount_reason: None,
            manual_unit_price: None,
            prompt_answers: Vec::new(),
        }],
        tenders: vec![TenderInput {
            kind: tender,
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
    }
}

/// A printer that captures every print into memory.
#[derive(Debug, Default)]
pub struct CapturingPrinter {
    pub prints: Mutex<Vec<Vec<u8>>>,
}

impl Printer for CapturingPrinter {
    fn print(&self, bytes: &[u8]) -> Result<(), HwError> {
        self.prints.lock().expect("print lock").push(bytes.to_vec());
        Ok(())
    }

    fn name(&self) -> &str {
        "capturing-test-printer"
    }
}
