//! Wave 6 #20 inventory transaction history: the read-only
//! `GET /inventory/history` endpoint over the append-only
//! ledger — JSON + CSV, product/store/date/movement-type
//! filters, exact running balances, and the
//! `InventoryView`-or-`ReportView` RBAC gate (Cashier 403,
//! Warehouse and Manager 200, unauthenticated 401).
//!
//! The seeded movements mirror the rp-reports unit test: an
//! opening receipt before the range, then receipt / sale /
//! transfer / count adjustment inside it.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{InventoryLedgerEntry, Organization, Product, Store, Transaction};
use rp_domain::Currency;
use rp_edge::{Edge, EdgeConfig};
use rust_decimal::Decimal;
use std::str::FromStr;
use tower::ServiceExt;
use uuid::Uuid;

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;
const PRODUCT_ID: u128 = 0x3000;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn noon(year: i32, month: u32, day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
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
            sku: "BM-REGAL-1G".to_string(),
            manufacturer_code: Some("BM".to_string()),
            name: "Regal Select Interior Gallon".to_string(),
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
        },
    )
    .await
    .unwrap();
    let users = seed_test_users(pool, Uuid::from_u128(ORG_ID)).await;

    // The sale document, so the sale movement names its clerk.
    let tx_id = Uuid::from_u128(0x6001);
    rp_db::insert_transaction(
        pool,
        &Transaction {
            id: tx_id,
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            till_session_id: None,
            doc_number: "TX-000001".to_string(),
            doc_type: "sale".to_string(),
            status: "completed".to_string(),
            customer_id: None,
            job_id: None,
            po_number: None,
            job_name: None,
            salesperson_id: None,
            cashier_id: Some(users.cashier.id()),
            currency: "USD".to_string(),
            subtotal: dec("225.0000"),
            tax_total: Decimal::ZERO,
            eco_fee_total: Decimal::ZERO,
            pos_fee_total: Decimal::ZERO,
            grand_total: dec("225.0000"),
            deposit_paid: Decimal::ZERO,
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: Some(noon(2026, 12, 11)),
            created_at: noon(2026, 12, 11),
        },
    )
    .await
    .unwrap();

    // Dec 1 opening receipt +10, then Dec 10 receipt +5.5,
    // Dec 11 sale -2.25, Dec 12 transfer out -3 (+3 in
    // transit), Dec 13 count adjustment -0.25. Running balance
    // over Dec 10-13: 15.5 -> 13.25 -> 10.25 -> 10.
    let rows: [(NaiveDate, &str, &str, &str, Uuid); 5] = [
        (
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            "10",
            "0",
            "po_receive",
            Uuid::now_v7(),
        ),
        (
            NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
            "5.5",
            "0",
            "po_receive",
            Uuid::now_v7(),
        ),
        (
            NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
            "-2.25",
            "0",
            "sale",
            tx_id,
        ),
        (
            NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            "-3",
            "3",
            "transfer",
            Uuid::now_v7(),
        ),
        (
            NaiveDate::from_ymd_opt(2026, 12, 13).unwrap(),
            "-0.25",
            "0",
            "count_adj",
            Uuid::now_v7(),
        ),
    ];
    for (day, delta, in_transit, reason, reference) in rows {
        rp_db::insert_inventory_delta(
            pool,
            &InventoryLedgerEntry {
                id: Uuid::now_v7(),
                org_id: Uuid::from_u128(ORG_ID),
                store_id: Uuid::from_u128(STORE_ID),
                product_id: Uuid::from_u128(PRODUCT_ID),
                lot_number: None,
                delta_on_hand: dec(delta),
                delta_committed: Decimal::ZERO,
                delta_on_order: Decimal::ZERO,
                delta_in_transit: dec(in_transit),
                unit_cost: dec("50.0000"),
                reason_type: reason.to_string(),
                reference_id: reference,
                created_at: noon(day.year(), day.month(), day.day()),
            },
        )
        .await
        .unwrap();
    }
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
async fn inventory_history_http_rbac_filters_and_csv() {
    let (edge, users) = seeded_edge().await;
    let manager = users.manager.token.as_str();
    let warehouse = users.warehouse.token.as_str();
    let cashier = users.cashier.token.as_str();
    let product = Uuid::from_u128(PRODUCT_ID);
    let store = Uuid::from_u128(STORE_ID);
    let range = format!(
        "/inventory/history?store_id={store}&product_id={product}&from=2026-12-10&to=2026-12-13"
    );

    // RBAC: no token 401; Cashier holds neither InventoryView
    // nor ReportView -> 403; Warehouse (InventoryView) and
    // Manager (both) read it.
    let (status, _) = call(&edge, &range, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(&edge, &range, Some(cashier)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = call(&edge, &range, Some(warehouse)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Chronological receipt/sale/transfer/adjustment with exact
    // running balances from the Dec 1 opening receipt.
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["count"], 4);
    assert_eq!(value["summary"]["net_delta_on_hand"], "0");
    let movements = value["movements"].as_array().unwrap();
    let seen: Vec<(&str, &str, &str)> = movements
        .iter()
        .map(|m| {
            (
                m["movement_type"].as_str().unwrap(),
                m["qty_delta"].as_str().unwrap(),
                m["running_balance"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("receipt", "5.5", "15.5"),
            ("sale", "-2.25", "13.25"),
            ("transfer", "-3", "10.25"),
            ("adjustment", "-0.25", "10"),
        ]
    );
    assert_eq!(movements[0]["sku"], "BM-REGAL-1G");
    assert_eq!(movements[0]["store_code"], "MAIN");
    assert_eq!(movements[1]["clerk_name"], "Test Cashier");
    assert_eq!(movements[1]["reference_label"], "TX-000001");
    assert_eq!(movements[2]["delta_in_transit"], "3");

    // CSV matches the JSON rows.
    let (status, csv) = call(&edge, &format!("{range}&format=csv"), Some(manager)).await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 5);
    assert!(
        lines[0].starts_with("created_at,store_code,store_id,sku,"),
        "{csv}"
    );
    assert!(lines[1].contains(",receipt,po_receive,"), "{}", lines[1]);
    assert!(lines[1].contains(",5.5,0,0,0,15.5,"), "{}", lines[1]);
    assert!(lines[2].contains("Test Cashier"), "{}", lines[2]);
    assert!(lines[2].contains(",-2.25,0,0,0,13.25,"), "{}", lines[2]);
    assert!(lines[4].contains(",adjustment,count_adj,"), "{}", lines[4]);
    assert!(lines[4].contains(",-0.25,0,0,0,10,"), "{}", lines[4]);

    // Movement-type filter: sale only, running balance still
    // includes the receipts. Raw reason_type alias works too.
    let (status, body) = call(
        &edge,
        &format!("/inventory/history?product_id={product}&movement_type=sale"),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["count"], 1);
    assert_eq!(value["movements"][0]["running_balance"], "13.25");
    let (status, body) = call(
        &edge,
        "/inventory/history?movement_type=count_adj",
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["count"], 1);
    assert_eq!(value["movements"][0]["movement_type"], "adjustment");

    // Store filter with an unknown store is empty, not an error;
    // unknown movement type, malformed date and reversed range
    // are 400s.
    let (status, body) = call(
        &edge,
        &format!("/inventory/history?store_id={}", Uuid::now_v7()),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["count"], 0);
    for uri in [
        "/inventory/history?movement_type=bogus",
        "/inventory/history?from=2026-13-01",
        "/inventory/history?from=2026-12-13&to=2026-12-10",
    ] {
        let (status, _) = call(&edge, uri, Some(manager)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }
}
