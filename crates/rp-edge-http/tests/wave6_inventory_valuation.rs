//! Wave 6 #25 inventory valuation + stock status: the
//! read-only `GET /bi/inventory-valuation` endpoint — JSON +
//! CSV with a `TOTAL` row, category/vendor grouping,
//! negative-stock flags, and the `ReportView` RBAC gate
//! (Manager/Admin 200; Warehouse and Cashier, who hold no
//! `ReportView`, 403; unauthenticated 401). Valuation exposes
//! cost, so unlike inventory history it is not opened to
//! `InventoryView`.
//!
//! Hand-checked fixture: A-1 on hand 10 at cost 40.25 / list
//! 79.99 (extended 402.50 / 799.90) and B-1 on hand −3 at
//! cost 12.50 / list 24.00 (extended −37.50 / −72.00,
//! negative). Totals: qty 7, cost 365.00, retail 727.90.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{InventoryLedgerEntry, Organization, Product, Store, Vendor};
use rp_domain::Currency;
use rp_edge::{Edge, EdgeConfig};
use rust_decimal::Decimal;
use std::str::FromStr;
use tower::ServiceExt;
use uuid::Uuid;

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn product(id: u128, sku: &str, vendor_id: Uuid, avg_cost: &str, list_price: &str) -> Product {
    Product {
        id: Uuid::from_u128(id),
        org_id: Uuid::from_u128(ORG_ID),
        sku: sku.to_string(),
        manufacturer_code: None,
        name: format!("{sku} name"),
        department_id: Uuid::now_v7(),
        class_id: None,
        product_line_id: None,
        primary_vendor_id: Some(vendor_id),
        product_type: "paint_base".to_string(),
        base_uom: "gal".to_string(),
        list_price: dec(list_price),
        standard_cost: dec(avg_cost),
        avg_cost: dec(avg_cost),
        min_margin_pct: None,
        sheen: None,
        paint_base_code: None,
        container_volume_ml: None,
        eco_fee_category: None,
        tax_class_id: Uuid::now_v7(),
        prompt_template_id: None,
        upc: None,
        category: Some("INTERIOR".to_string()),
        line_code: None,
        color_name: None,
        size_code: None,
        source_metadata: None,
        is_active: true,
        map: None,
        msrp: None,
        merged_into: None,
        merged_at: None,
    }
}

async fn seeded_edge() -> (Edge, SeededUsers) {
    let config = EdgeConfig {
        store_id: Uuid::from_u128(STORE_ID),
        org_id: Uuid::from_u128(ORG_ID),
        db_url: "sqlite::memory:".to_string(),
        store_name: "Test Paint Co".to_string(),
        currency: Currency::Usd,
        surcharge_rules: EdgeConfig::default_surcharge_rules(Currency::Usd),
    };
    let edge = Edge::open(config).await.unwrap();
    let pool = edge.pool();
    rp_db::insert_organization(
        pool,
        &Organization {
            id: Uuid::from_u128(ORG_ID),
            name: "Test Paint Co".to_string(),
            default_currency: "USD".to_string(),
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
            country_code: "US".to_string(),
            region_code: "CA".to_string(),
            postal_code: "90210".to_string(),
            currency: "USD".to_string(),
            tax_zone_id: Uuid::now_v7(),
            timezone: "UTC".to_string(),
            is_warehouse: false,
        },
    )
    .await
    .unwrap();
    let vendor_id = Uuid::from_u128(0x4000);
    rp_db::insert_vendor(
        pool,
        &Vendor {
            id: vendor_id,
            org_id: Uuid::from_u128(ORG_ID),
            name: "Benjamin Moore".to_string(),
            display_name: Some("Benjamin Moore".to_string()),
            contact_name: None,
            email: None,
            phone: None,
            edi_enabled: false,
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    for p in [
        product(0x3000, "A-1", vendor_id, "40.25", "79.99"),
        product(0x3001, "B-1", vendor_id, "12.50", "24.00"),
    ] {
        rp_db::insert_product(pool, &p).await.unwrap();
    }
    for (product_id, delta) in [(0x3000u128, "10"), (0x3001u128, "-3")] {
        rp_db::insert_inventory_delta(
            pool,
            &InventoryLedgerEntry {
                id: Uuid::now_v7(),
                org_id: Uuid::from_u128(ORG_ID),
                store_id: Uuid::from_u128(STORE_ID),
                product_id: Uuid::from_u128(product_id),
                lot_number: None,
                delta_on_hand: dec(delta),
                delta_committed: Decimal::ZERO,
                delta_on_order: Decimal::ZERO,
                delta_in_transit: Decimal::ZERO,
                unit_cost: Decimal::ZERO,
                reason_type: "po_receive".to_string(),
                reference_id: Uuid::now_v7(),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
    }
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
async fn inventory_valuation_http_rbac_json_and_csv() {
    let (edge, users) = seeded_edge().await;
    let uri = "/bi/inventory-valuation";

    // RBAC: ReportView only (Manager/Admin). Warehouse holds
    // InventoryView but not ReportView — valuation shows cost,
    // so it stays a report. Cashier holds neither.
    let (status, _) = call(&edge, uri, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for token in [users.cashier.token.as_str(), users.warehouse.token.as_str()] {
        let (status, _) = call(&edge, uri, Some(token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    // Manager, no store_id: defaults to the edge's store.
    let (status, body) = call(&edge, uri, Some(users.manager.token.as_str())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["store_id"], Uuid::from_u128(STORE_ID).to_string());
    assert_eq!(json["summary"]["row_count"], 2);
    assert_eq!(json["summary"]["negative_count"], 1);
    assert_eq!(json["summary"]["total_qty"], "7");
    assert_eq!(json["summary"]["total_extended_cost"]["amount"], "365.0000");
    assert_eq!(
        json["summary"]["total_extended_retail"]["amount"],
        "727.9000"
    );
    assert_eq!(json["rows"][0]["sku"], "A-1");
    assert_eq!(json["rows"][0]["status"], "in_stock");
    assert_eq!(json["rows"][1]["sku"], "B-1");
    assert_eq!(json["rows"][1]["status"], "negative");
    assert_eq!(json["rows"][1]["negative_stock"], true);
    assert_eq!(json["by_category"][0]["group"], "INTERIOR");
    assert_eq!(
        json["by_category"][0]["extended_cost"]["amount"],
        "365.0000"
    );
    assert_eq!(json["by_vendor"][0]["group"], "Benjamin Moore");

    // Admin reads it too; CSV TOTAL row matches the JSON totals.
    let (status, csv) = call(
        &edge,
        "/bi/inventory-valuation?format=csv",
        Some(users.admin.token.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    assert!(csv.contains(
        "B-1,B-1 name,INTERIOR,Benjamin Moore,gal,-3,0,0,0,-3,12.5000,24.0000,-37.5000,-72.0000,negative,true\n"
    ));
    assert!(
        csv.ends_with("TOTAL,,,,,7,,,,,,365.0000,727.9000,,\n"),
        "{csv}"
    );
}
