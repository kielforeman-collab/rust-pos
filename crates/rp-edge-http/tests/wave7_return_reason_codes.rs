//! Wave 7 #27 return reason codes + voided/duplicate reports:
//! the till pick list seeds generic defaults, a return without a
//! reason (or with an unknown/retired one) is rejected, a valid
//! pick is stamped on the return transaction, code management is
//! Manager/Admin, and the voided-orders report names the void
//! actor from the #22 audit trail while the duplicate detector
//! catches seeded duplicates and ignores distinct orders.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{Organization, Product, Store, Transaction};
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

fn sale_body() -> serde_json::Value {
    serde_json::json!({
        "customer_id": null, "job_id": null,
        "lines": [{
            "product_id": Uuid::from_u128(PRODUCT_ID).to_string(), "sku": "BM-REGAL-1G",
            "description": "Regal Select Interior Gallon", "qty": "2", "uom": "gal",
            "unit_price": {"amount": "100.0000", "currency": "Usd"},
            "unit_cost": {"amount": "50.0000", "currency": "Usd"},
        }],
        "tenders": [{"kind": "Cash", "amount": null}],
        "po_number": null,
    })
}

#[tokio::test]
async fn return_reason_codes_and_voided_duplicate_reports() {
    let (edge, users) = seeded_edge().await;
    let manager = users.manager.token.as_str();
    let cashier = users.cashier.token.as_str();
    let product_id = Uuid::from_u128(PRODUCT_ID);

    // Pick list: cashier can read it; defaults are seeded.
    let (status, codes) = call(
        &edge,
        Method::GET,
        "/pos/return-reason-codes",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{codes}");
    let codes = codes.as_array().unwrap();
    assert_eq!(codes.len(), 6);
    assert_eq!(codes[0]["code"], "DAMAGED");
    let damaged_id = codes[0]["id"].as_str().unwrap().to_string();

    // Management is Manager/Admin: cashier create is 403,
    // manager create works, a duplicate code is a 400.
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/return-reason-codes",
        serde_json::json!({"code": "TINT_MISMATCH", "name": "Tint mismatch"}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, custom) = call(
        &edge,
        Method::POST,
        "/admin/return-reason-codes",
        serde_json::json!({"code": "tint mismatch", "name": "Tint mismatch"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{custom}");
    assert_eq!(custom["code"], "TINT_MISMATCH");
    let custom_id = custom["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/return-reason-codes",
        serde_json::json!({"code": "DAMAGED", "name": "Again"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A sale to return against.
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    let tx_id = sale["transaction_id"].as_str().unwrap().to_string();
    let return_uri = format!("/pos/transactions/{tx_id}/return");
    let lines = serde_json::json!([{"product_id": product_id.to_string(), "qty": "1"}]);

    // Missing reason: bare-array body and reason-less object
    // are both rejected with the plain message.
    for body in [lines.clone(), serde_json::json!({"lines": lines.clone()})] {
        let (status, err) = call(&edge, Method::POST, &return_uri, body, Some(cashier)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
        assert!(
            err["error"]
                .as_str()
                .unwrap()
                .contains("reason code is required"),
            "{err}"
        );
    }
    // Unknown reason id is rejected.
    let (status, err) = call(
        &edge,
        Method::POST,
        &return_uri,
        serde_json::json!({"reason_code_id": Uuid::now_v7().to_string(), "lines": lines.clone()}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");

    // Retire the custom code, then a return naming it is
    // rejected as inactive.
    let (status, updated) = call(
        &edge,
        Method::POST,
        &format!("/admin/return-reason-codes/{custom_id}"),
        serde_json::json!({"active": false}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["active"], false);
    let (status, err) = call(
        &edge,
        Method::POST,
        &return_uri,
        serde_json::json!({"reason_code_id": custom_id, "lines": lines.clone()}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(err["error"].as_str().unwrap().contains("inactive"), "{err}");

    // Valid pick: return succeeds and the code is stamped on
    // the return transaction.
    let (status, ret) = call(
        &edge,
        Method::POST,
        &return_uri,
        serde_json::json!({"reason_code_id": damaged_id, "lines": lines}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ret}");
    assert_eq!(ret["return_reason_code_id"], damaged_id);
    let ret_tx_id = Uuid::parse_str(ret["transaction_id"].as_str().unwrap()).unwrap();
    assert_eq!(
        rp_db::get_transaction_return_reason_code_id(edge.pool(), ret_tx_id)
            .await
            .unwrap(),
        Some(Uuid::parse_str(&damaged_id).unwrap())
    );

    // Void a second sale as the manager; the voided report
    // names the manager from the audit trail. Cashier is 403.
    let (status, sale2) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale2}");
    let tx2_id = sale2["transaction_id"].as_str().unwrap().to_string();
    let sale2_doc = sale2["doc_number"].as_str().unwrap().to_string();
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/pos/transactions/{tx2_id}/void"),
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = call(
        &edge,
        Method::GET,
        "/bi/voided-orders",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, voided) = call(
        &edge,
        Method::GET,
        "/bi/voided-orders",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{voided}");
    assert_eq!(voided["summary"]["count"], 1);
    let row = &voided["voided"][0];
    assert_eq!(row["doc_number"], sale2_doc);
    assert_eq!(
        row["voided_by_user_id"].as_str().unwrap(),
        users.manager.user.id.to_string()
    );
    assert!(row["voided_by_name"].as_str().is_some());
    assert!(row["voided_at"].as_str().is_some());

    let (status, csv) = call_text(
        &edge,
        Method::GET,
        "/bi/voided-orders?format=csv",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(csv.contains(&sale2_doc), "{csv}");
    assert!(csv.contains("voided_by_name"), "{csv}");

    // Seed duplicate + distinct completed sales directly: the
    // detector flags the same-customer/day/amount pair and
    // leaves the distinct order alone.
    let customer_id = Uuid::now_v7();
    let now = Utc::now();
    for (doc, customer, total) in [
        ("TX-DUP-1", Some(customer_id), "90.0000"),
        ("TX-DUP-2", Some(customer_id), "90.0000"),
        ("TX-DISTINCT", Some(customer_id), "91.0000"),
    ] {
        rp_db::insert_transaction(
            edge.pool(),
            &Transaction {
                id: Uuid::now_v7(),
                org_id: Uuid::from_u128(ORG_ID),
                store_id: Uuid::from_u128(STORE_ID),
                till_session_id: None,
                doc_number: doc.to_string(),
                doc_type: "sale".to_string(),
                status: "completed".to_string(),
                customer_id: customer,
                job_id: None,
                po_number: None,
                job_name: None,
                salesperson_id: None,
                cashier_id: None,
                currency: "USD".to_string(),
                subtotal: dec(total),
                tax_total: Decimal::ZERO,
                eco_fee_total: Decimal::ZERO,
                pos_fee_total: Decimal::ZERO,
                grand_total: dec(total),
                deposit_paid: Decimal::ZERO,
                fulfillment_mode: "counter".to_string(),
                scheduled_at: None,
                completed_at: Some(now),
                created_at: now,
            },
        )
        .await
        .unwrap();
    }
    let (status, dupes) = call(
        &edge,
        Method::GET,
        "/bi/duplicate-invoices",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dupes}");
    assert_eq!(dupes["summary"]["group_count"], 1, "{dupes}");
    let group = &dupes["groups"][0];
    assert_eq!(group["reasons"][0], "same_customer_date_amount");
    let docs: Vec<&str> = group["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["doc_number"].as_str().unwrap())
        .collect();
    assert_eq!(docs, ["TX-DUP-1", "TX-DUP-2"]);

    let (status, csv) = call_text(
        &edge,
        Method::GET,
        "/bi/duplicate-invoices?format=csv",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(csv.contains("TX-DUP-1"), "{csv}");
    assert!(!csv.contains("TX-DISTINCT"), "{csv}");
}
