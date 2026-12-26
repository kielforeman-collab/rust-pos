//! Wave 7 #21 fulfilment queue + #26 ship-to addresses:
//! will-call / delivery sales queue by required-by date
//! (overdue, due-today, future, undated; take-now excluded),
//! marking fulfilled leaves the queue with totals unchanged,
//! a temp ship-to prints on the packing slip while billing
//! stays on the invoice, and the saved customer ship-to is
//! the fallback destination.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{Organization, Product, Store};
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
    (edge, users)
}

async fn call_text(
    edge: &Edge,
    method: Method,
    uri: &str,
    body: serde_json::Value,
    token: Option<&str>,
) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .uri(uri)
        .method(method)
        .header("content-type", "application/json");
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = rp_edge_http::router(edge.clone())
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn call(
    edge: &Edge,
    method: Method,
    uri: &str,
    body: serde_json::Value,
    token: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let (status, text) = call_text(edge, method, uri, body, token).await;
    let value = if text.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&text).unwrap()
    };
    (status, value)
}

fn sale_body(
    customer_id: Option<&str>,
    mode: &str,
    required_by: Option<&str>,
    ship_to: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({
        "customer_id": customer_id, "job_id": null,
        "lines": [{
            "product_id": Uuid::from_u128(PRODUCT_ID).to_string(), "sku": "BM-REGAL-1G",
            "description": "Regal Select Interior Gallon", "qty": "1", "uom": "gal",
            "unit_price": {"amount": "100.0000", "currency": "Usd"},
            "unit_cost": {"amount": "50.0000", "currency": "Usd"},
        }],
        "tenders": [{"kind": "Cash", "amount": null}],
        "po_number": null,
        "fulfilment_mode": mode,
        "required_by": required_by,
        "ship_to": ship_to,
    })
}

async fn checkout(edge: &Edge, token: &str, body: serde_json::Value) -> serde_json::Value {
    let (status, sale) = call(edge, Method::POST, "/pos/transactions", body, Some(token)).await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    sale
}

#[tokio::test]
async fn fulfilment_queue_and_ship_to() {
    let (edge, users) = seeded_edge().await;
    let cashier = users.cashier.token.as_str();
    let warehouse = users.warehouse.token.as_str();
    let driver = users.driver.token.as_str();
    let contractor = users.contractor_a.token.as_str();

    // Migration idempotence neighbour: re-running the migrator
    // (0034/0035 included) over the live edge DB is a no-op.
    rp_db::migrate(edge.pool(), rp_db::Dialect::Sqlite)
        .await
        .unwrap();

    // Customer with a billing address and a saved ship-to.
    let (status, customer) = call(
        &edge,
        Method::POST,
        "/pos/customers",
        serde_json::json!({
            "company_name": "Harbourview Painting Ltd.",
            "address_line1": "1 Billing Way",
            "city": "Vancouver", "province": "BC", "postal_code": "V6B 1A1",
            "ship_to": {
                "name": "Harbourview Yard", "address_line1": "9 Saved Ship Road",
                "city": "Burnaby", "province": "BC", "postal_code": "V5C 2B2"
            }
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{customer}");
    let customer_id = customer["id"].as_str().unwrap().to_string();

    // Saved ship-to round-trips; warehouse (no CustomerManage) is 403.
    let (status, saved) = call(
        &edge,
        Method::GET,
        &format!("/pos/customers/{customer_id}/ship-to"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["address_line1"], "9 Saved Ship Road");
    let (status, _) = call(
        &edge,
        Method::GET,
        &format!("/pos/customers/{customer_id}/ship-to"),
        serde_json::json!({}),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Queue fixtures against today = 2026-12-19.
    let overdue = checkout(
        &edge,
        cashier,
        sale_body(
            Some(&customer_id),
            "will_call",
            Some("2026-12-18"),
            serde_json::Value::Null,
        ),
    )
    .await;
    let due_today = checkout(
        &edge,
        cashier,
        sale_body(
            Some(&customer_id),
            "delivery",
            Some("2026-12-19"),
            serde_json::json!({
                "name": "Site Foreman", "address_line1": "77 Temp Site Ave",
                "city": "Vancouver", "province": "BC", "postal_code": "V6A 3C3",
                "instructions": "Back door"
            }),
        ),
    )
    .await;
    assert_eq!(due_today["fulfilment_mode"], "delivery");
    assert_eq!(due_today["fulfilment_state"], "open");
    let future = checkout(
        &edge,
        cashier,
        sale_body(
            Some(&customer_id),
            "delivery",
            Some("2026-12-25"),
            serde_json::Value::Null,
        ),
    )
    .await;
    let undated = checkout(
        &edge,
        cashier,
        sale_body(None, "will_call", None, serde_json::Value::Null),
    )
    .await;
    let take_now = checkout(
        &edge,
        cashier,
        sale_body(
            Some(&customer_id),
            "take_now",
            None,
            serde_json::Value::Null,
        ),
    )
    .await;
    assert_eq!(take_now["fulfilment_state"], "fulfilled");

    // Bad mode / partial ship-to are rejected before any write.
    let (status, _) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(None, "teleport", None, serde_json::Value::Null),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(
            None,
            "delivery",
            None,
            serde_json::json!({"name": "No Street"}),
        ),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Queue order: overdue, due-today, future, undated.
    // Take-now is absent. Warehouse + driver may work it;
    // a portal contractor may not.
    let queue_uri = "/pos/fulfilment-queue?today=2026-12-19";
    let (status, queue) = call(
        &edge,
        Method::GET,
        queue_uri,
        serde_json::json!({}),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{queue}");
    let rows = queue.as_array().unwrap();
    let docs: Vec<&str> = rows
        .iter()
        .map(|r| r["doc_number"].as_str().unwrap())
        .collect();
    assert_eq!(
        docs,
        vec![
            overdue["doc_number"].as_str().unwrap(),
            due_today["doc_number"].as_str().unwrap(),
            future["doc_number"].as_str().unwrap(),
            undated["doc_number"].as_str().unwrap(),
        ]
    );
    let buckets: Vec<&str> = rows.iter().map(|r| r["bucket"].as_str().unwrap()).collect();
    assert_eq!(buckets, vec!["overdue", "due_today", "upcoming", "no_date"]);
    // Effective destinations: temp on due-today, saved on the
    // other customer orders, none on the walk-in.
    assert_eq!(rows[1]["ship_to_source"], "temp");
    assert_eq!(rows[1]["ship_to"]["address_line1"], "77 Temp Site Ave");
    assert!(
        rows[1]["directions_url"]
            .as_str()
            .unwrap()
            .contains("77%20Temp%20Site%20Ave")
    );
    assert_eq!(rows[0]["ship_to_source"], "saved");
    assert_eq!(rows[0]["ship_to"]["address_line1"], "9 Saved Ship Road");
    assert_eq!(rows[3]["ship_to_source"], "none");
    let (status, _) = call(
        &edge,
        Method::GET,
        queue_uri,
        serde_json::json!({}),
        Some(driver),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &edge,
        Method::GET,
        queue_uri,
        serde_json::json!({}),
        Some(contractor),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Packing slip prints the temp ship-to, never billing;
    // the invoice keeps billing and names the ship-to apart.
    let due_id = due_today["transaction_id"].as_str().unwrap();
    let (status, slip) = call(
        &edge,
        Method::GET,
        &format!("/pos/orders/{due_id}/packing-slip"),
        serde_json::json!({}),
        Some(driver),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{slip}");
    let text = slip["text"].as_str().unwrap();
    assert!(text.contains("77 Temp Site Ave"), "{text}");
    assert!(text.contains("Required by: 2026-12-19"), "{text}");
    assert!(!text.contains("1 Billing Way"), "{text}");
    assert_eq!(slip["billing_address"]["address_line1"], "1 Billing Way");

    let (status, invoice) = call(
        &edge,
        Method::GET,
        &format!("/pos/transactions/{due_id}/invoice"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invoice}");
    assert_eq!(
        invoice["customer"]["billing_address"]["address_line1"],
        "1 Billing Way"
    );
    assert_eq!(invoice["ship_to"]["address_line1"], "77 Temp Site Ave");
    assert_eq!(invoice["ship_to_source"], "temp");
    assert_eq!(invoice["required_by"], "2026-12-19");
    let total_before = invoice["totals"]["grand_total"].clone();

    // Mark fulfilled (warehouse): leaves the queue, totals
    // unchanged, repeat mark is a no-op, take-now refuses.
    let (status, marked) = call(
        &edge,
        Method::POST,
        &format!("/pos/orders/{due_id}/mark-fulfilled"),
        serde_json::json!({}),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    assert_eq!(marked["fulfilment_state"], "fulfilled");
    assert_eq!(marked["grand_total"], total_before);
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/pos/orders/{due_id}/mark-fulfilled"),
        serde_json::json!({}),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let take_id = take_now["transaction_id"].as_str().unwrap();
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/pos/orders/{take_id}/mark-fulfilled"),
        serde_json::json!({}),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, queue) = call(
        &edge,
        Method::GET,
        queue_uri,
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(queue.as_array().unwrap().len(), 3);
    let (status, invoice) = call(
        &edge,
        Method::GET,
        &format!("/pos/transactions/{due_id}/invoice"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(invoice["totals"]["grand_total"], total_before);

    // Edit an existing order: undated will-call gains a
    // required-by date + temp ship-to and jumps the queue.
    let undated_id = undated["transaction_id"].as_str().unwrap();
    let (status, edited) = call(
        &edge,
        Method::POST,
        &format!("/pos/orders/{undated_id}/fulfilment"),
        serde_json::json!({
            "required_by": "2026-12-17",
            "ship_to": {"address_line1": "5 Edited Lane", "city": "Vancouver"}
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["ship_to_source"], "temp");
    let (status, queue) = call(
        &edge,
        Method::GET,
        queue_uri,
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(queue[0]["doc_number"], undated["doc_number"]);
    assert_eq!(queue[0]["bucket"], "overdue");

    // Clearing the saved ship-to falls back to billing for
    // paperwork; billing itself is untouched.
    let (status, cleared) = call(
        &edge,
        Method::POST,
        &format!("/pos/customers/{customer_id}/ship-to"),
        serde_json::Value::Null,
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert!(cleared.is_null());
    let future_id = future["transaction_id"].as_str().unwrap();
    let (status, slip) = call(
        &edge,
        Method::GET,
        &format!("/pos/orders/{future_id}/packing-slip"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{slip}");
    assert_eq!(slip["ship_to_source"], "billing");
    assert!(slip["text"].as_str().unwrap().contains("1 Billing Way"));
}
