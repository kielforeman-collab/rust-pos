//! Wave 7 #24 tax remittance: the read-only
//! `GET /bi/tax-remittance` endpoint — JSON + CSV with a
//! `TOTAL` row, tax by jurisdiction/code (BC GST/PST split of
//! the stored blended line tax), exempt sales at `0.0000` tax,
//! preset rates labelled unverified, and the `ReportView` RBAC
//! gate (Manager/Admin 200; Warehouse and Cashier 403;
//! unauthenticated 401).
//!
//! Hand-checked fixture (Feb 2026, CA-BC store): sale base
//! 101.0000 tax 12.1200, return base -50.0000 tax -6.0000,
//! exempt sale base 202.0000 tax 0.0000. GST 2.5500, PST
//! 3.5700, EXEMPT 0.0000, total 6.1200 (sales less returns).

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{TimeZone, Utc};
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{Customer, Organization, Product, Store, Transaction, TransactionLine};
use rp_domain::Currency;
use rp_edge::{Edge, EdgeConfig};
use rust_decimal::Decimal;
use std::str::FromStr;
use tower::ServiceExt;
use uuid::Uuid;

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;
const PRODUCT_ID: u128 = 0x3000;
const EXEMPT_CUSTOMER_ID: u128 = 0x4000;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn at(day: u32) -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 2, day, 12, 0, 0).unwrap()
}

async fn insert_tx(
    pool: &rp_db::AnyPool,
    doc_type: &str,
    customer_id: Option<Uuid>,
    day: u32,
    line_total: &str,
    eco: &str,
    tax: &str,
) {
    let tx_id = Uuid::now_v7();
    rp_db::insert_transaction(
        pool,
        &Transaction {
            id: tx_id,
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            till_session_id: None,
            doc_number: format!("TX-{tx_id}"),
            doc_type: doc_type.to_string(),
            status: "completed".to_string(),
            customer_id,
            job_id: None,
            po_number: None,
            salesperson_id: None,
            cashier_id: None,
            currency: "CAD".to_string(),
            subtotal: dec(line_total),
            tax_total: dec(tax),
            eco_fee_total: dec(eco),
            pos_fee_total: Decimal::ZERO,
            grand_total: dec(line_total) + dec(eco) + dec(tax),
            deposit_paid: Decimal::ZERO,
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: Some(at(day)),
            created_at: at(day),
            job_name: None,
        },
    )
    .await
    .unwrap();
    rp_db::insert_transaction_line(
        pool,
        &TransactionLine {
            id: Uuid::now_v7(),
            transaction_id: tx_id,
            line_no: 1,
            product_id: Uuid::from_u128(PRODUCT_ID),
            description: "line".to_string(),
            qty: Decimal::ONE,
            uom_code: "gal".to_string(),
            unit_price: dec(line_total),
            base_unit_cost: Decimal::ZERO,
            tint_unit_cost: Decimal::ZERO,
            discount_amount: Decimal::ZERO,
            tax_amount: dec(tax),
            eco_fee_amount: dec(eco),
            line_total: dec(line_total),
            tint_formula_id: None,
            prompts_json: serde_json::json!({}),
            vertical_spec_json: serde_json::json!({}),
            linked_po_line_id: None,
            fulfilled_qty: Decimal::ONE,
        },
    )
    .await
    .unwrap();
}

async fn seeded_edge() -> (Edge, SeededUsers) {
    let config = EdgeConfig {
        store_id: Uuid::from_u128(STORE_ID),
        org_id: Uuid::from_u128(ORG_ID),
        db_url: "sqlite::memory:".to_string(),
        store_name: "Test Paint Co".to_string(),
        currency: Currency::Cad,
        surcharge_rules: EdgeConfig::default_surcharge_rules(Currency::Cad),
    };
    let edge = Edge::open(config).await.unwrap();
    let pool = edge.pool();
    rp_db::insert_organization(
        pool,
        &Organization {
            id: Uuid::from_u128(ORG_ID),
            name: "Test Paint Co".to_string(),
            default_currency: "CAD".to_string(),
            enabled_modules: serde_json::json!({}),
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
    rp_db::insert_product(
        pool,
        &Product {
            id: Uuid::from_u128(PRODUCT_ID),
            org_id: Uuid::from_u128(ORG_ID),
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
    rp_db::insert_customer(
        pool,
        &Customer {
            id: Uuid::from_u128(EXEMPT_CUSTOMER_ID),
            org_id: Uuid::from_u128(ORG_ID),
            account_number: "C-EXEMPT".to_string(),
            customer_type: "contractor".to_string(),
            company_name: Some("Exempt Painting".to_string()),
            first_name: None,
            last_name: None,
            email: None,
            phone: None,
            price_level_id: None,
            salesperson_id: None,
            tax_exempt_cert: Some("CERT-1".to_string()),
            tax_exempt_expires: None,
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
    insert_tx(pool, "sale", None, 3, "100.0000", "1.0000", "12.1200").await;
    insert_tx(pool, "return", None, 10, "-49.0000", "-1.0000", "-6.0000").await;
    insert_tx(
        pool,
        "sale",
        Some(Uuid::from_u128(EXEMPT_CUSTOMER_ID)),
        5,
        "200.0000",
        "2.0000",
        "0.0000",
    )
    .await;
    let users = seed_test_users(pool, Uuid::from_u128(ORG_ID)).await;
    (edge, users)
}

async fn call(edge: &Edge, uri: &str, token: Option<&str>) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .uri(uri)
        .method(Method::GET)
        .header("content-type", "application/json");
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = rp_edge_http::router(edge.clone())
        .oneshot(builder.body(Body::from("null")).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn tax_remittance_http_rbac_json_and_csv() {
    let (edge, users) = seeded_edge().await;
    let uri = "/bi/tax-remittance?start=2026-02-01&end=2026-02-28";

    // RBAC: ReportView only (Manager/Admin).
    let (status, _) = call(&edge, uri, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for token in [users.cashier.token.as_str(), users.warehouse.token.as_str()] {
        let (status, _) = call(&edge, uri, Some(token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    let (status, body) = call(&edge, uri, Some(users.manager.token.as_str())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["start"], "2026-02-01");
    assert_eq!(json["end"], "2026-02-28");
    assert_eq!(json["total"]["amount"], "6.1200");
    assert_eq!(json["taxable_sales_total"]["amount"], "51.0000");
    assert_eq!(json["exempt_sales_total"]["amount"], "202.0000");
    assert_eq!(json["exempt_tax_total"]["amount"], "0.0000");
    assert_eq!(json["preset_rates_unverified"], true);
    assert!(
        json["notes"].as_array().unwrap().iter().any(|note| note
            .as_str()
            .unwrap()
            .contains("BC eco-fee preset is unverified")),
        "{body}"
    );
    let rows = json["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["tax_code"], "GST");
    assert_eq!(rows[0]["tax_collected"]["amount"], "2.5500");
    assert_eq!(rows[1]["tax_code"], "PST");
    assert_eq!(rows[1]["tax_collected"]["amount"], "3.5700");
    assert_eq!(rows[2]["tax_code"], "EXEMPT");
    assert_eq!(rows[2]["tax_collected"]["amount"], "0.0000");

    // Admin reads it too; CSV TOTAL row matches the JSON totals.
    let (status, csv) = call(
        &edge,
        "/bi/tax-remittance?start=2026-02-01&end=2026-02-28&format=csv",
        Some(users.admin.token.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    assert!(
        csv.contains("CA,BC,MAIN,GST,0.05,2,2,51.0000,2.5500\n"),
        "{csv}"
    );
    assert!(
        csv.contains("CA,BC,MAIN,EXEMPT,0,1,1,202.0000,0.0000\n"),
        "{csv}"
    );
    assert!(csv.ends_with("TOTAL,,,,,,,253.0000,6.1200\n"), "{csv}");

    // Reversed range is a 400, not an empty report.
    let (status, _) = call(
        &edge,
        "/bi/tax-remittance?start=2026-02-28&end=2026-02-01",
        Some(users.manager.token.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
