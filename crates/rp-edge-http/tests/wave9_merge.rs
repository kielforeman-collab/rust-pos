//! Wave 9 #12 merge customers / merge inventory over HTTP:
//! Admin-only preview → execute (`SystemAdmin`; Manager and
//! Cashier 403 on both), exact preview counts/totals, survivor
//! reconciliation after the merge, merged-away rejection at
//! checkout and on returns, re-merge refusal, and counter
//! search hiding merged rows. Collision/rollback depth lives
//! in `rp_db::merge` unit tests.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{Organization, Store};
use rp_domain::Currency;
use rp_edge::{Edge, EdgeConfig};
use tower::ServiceExt;
use uuid::Uuid;

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;
const CUST_S: u128 = 0x4000;
const CUST_D: u128 = 0x4001;
const PROD_S: u128 = 0x3000;
const PROD_D: u128 = 0x3001;

async fn exec(edge: &Edge, sql: String) {
    sqlx::query(&sql).execute(edge.pool()).await.unwrap();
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
            timezone: "America/Vancouver".to_string(),
            is_warehouse: false,
        },
    )
    .await
    .unwrap();
    let now = "2026-12-19T00:00:00+00:00";
    for (id, account, name) in [
        (CUST_S, "C-100", "Acme Painting"),
        (CUST_D, "C-101", "Acme Paintng"),
    ] {
        exec(&edge, format!(
            "INSERT INTO customers (id, org_id, account_number, customer_type, company_name, charge_enabled, credit_limit, payment_terms, credit_hold, require_po_number, require_job_name, portal_enabled) VALUES ('{}', '{}', '{account}', 'contractor', '{name}', 1, '10000', 'NET30', 0, 0, 0, 0)",
            Uuid::from_u128(id),
            Uuid::from_u128(ORG_ID)
        )).await;
    }
    for (id, sku, name) in [
        (PROD_S, "BM-REGAL-1G", "Regal Select Interior Gallon"),
        (
            PROD_D,
            "BM-REGAL-1G-DUP",
            "Regal Select Interior Gallon (dup)",
        ),
    ] {
        exec(&edge, format!(
            "INSERT INTO products (id, org_id, sku, name, department_id, product_type, base_uom, list_price, standard_cost, avg_cost, tax_class_id, is_active) VALUES ('{}', '{}', '{sku}', '{name}', '{}', 'paint_base', 'gal', '100.0000', '50.0000', '50.0000', '{}', 1)",
            Uuid::from_u128(id),
            Uuid::from_u128(ORG_ID),
            Uuid::now_v7(),
            Uuid::now_v7()
        )).await;
    }
    // AR: survivor 100.10, duplicate 49.90. Stock: survivor
    // 10, duplicate 4 (before the sale below takes 1 dup unit).
    for (cust, amount) in [(CUST_S, "100.10"), (CUST_D, "49.90")] {
        exec(&edge, format!(
            "INSERT INTO ar_ledger (id, org_id, store_id, customer_id, entry_type, reference_type, reference_id, amount, created_at) VALUES ('{}', '{}', '{}', '{}', 'charge', 'invoice', '{}', '{amount}', '{now}')",
            Uuid::now_v7(),
            Uuid::from_u128(ORG_ID),
            Uuid::from_u128(STORE_ID),
            Uuid::from_u128(cust),
            Uuid::now_v7()
        )).await;
    }
    for (prod, delta) in [(PROD_S, "10"), (PROD_D, "4")] {
        exec(&edge, format!(
            "INSERT INTO inventory_ledger (id, org_id, store_id, product_id, delta_on_hand, delta_committed, delta_on_order, delta_in_transit, unit_cost, reason_type, reference_id, created_at) VALUES ('{}', '{}', '{}', '{}', '{delta}', '0', '0', '0', '50', 'receive', '{}', '{now}')",
            Uuid::now_v7(),
            Uuid::from_u128(ORG_ID),
            Uuid::from_u128(STORE_ID),
            Uuid::from_u128(prod),
            Uuid::now_v7()
        )).await;
    }
    let users = seed_test_users(pool, Uuid::from_u128(ORG_ID)).await;
    (edge, users)
}

async fn call(
    edge: &Edge,
    method: Method,
    uri: &str,
    body: serde_json::Value,
    token: Option<&str>,
) -> (StatusCode, serde_json::Value) {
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
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let value = if text.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))
    };
    (status, value)
}

fn sale_body(customer_id: Uuid, product_id: Uuid, sku: &str) -> serde_json::Value {
    serde_json::json!({
        "customer_id": customer_id.to_string(), "job_id": null,
        "lines": [{
            "product_id": product_id.to_string(), "sku": sku,
            "description": "Regal Select Interior Gallon", "qty": "1", "uom": "gal",
            "unit_price": {"amount": "100.0000", "currency": "Cad"},
            "unit_cost": {"amount": "50.0000", "currency": "Cad"},
        }],
        "tenders": [{"kind": "Cash", "amount": null}],
        "po_number": null,
    })
}

#[tokio::test]
async fn merge_customers_and_products_admin_only_and_till_rejects_merged() {
    let (edge, users) = seeded_edge().await;
    let admin = users.admin.token.as_str();
    let manager = users.manager.token.as_str();
    let cashier = users.cashier.token.as_str();
    let cust_s = Uuid::from_u128(CUST_S);
    let cust_d = Uuid::from_u128(CUST_D);
    let prod_s = Uuid::from_u128(PROD_S);
    let prod_d = Uuid::from_u128(PROD_D);
    let cust_body = serde_json::json!({
        "survivor_id": cust_s.to_string(), "duplicate_id": cust_d.to_string(),
    });
    let prod_body = serde_json::json!({
        "survivor_id": prod_s.to_string(), "duplicate_id": prod_d.to_string(),
    });

    // RBAC: Manager and Cashier 403 on preview and execute,
    // both kinds; unauthenticated 401.
    for uri in [
        "/admin/merge/customers/preview",
        "/admin/merge/customers",
        "/admin/merge/products/preview",
        "/admin/merge/products",
    ] {
        for token in [manager, cashier] {
            let (status, _) = call(&edge, Method::POST, uri, cust_body.clone(), Some(token)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        }
        let (status, _) = call(&edge, Method::POST, uri, cust_body.clone(), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
    }

    // A pre-merge sale: duplicate customer buys duplicate product.
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(cust_d, prod_d, "BM-REGAL-1G-DUP"),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    let tx_id = sale["transaction_id"].as_str().unwrap().to_string();

    // Customer preview: exact totals (AR 100.10 + 49.90 =
    // 150.00; invoices 0 + 1 = 1) and the transaction moves.
    let (status, preview) = call(
        &edge,
        Method::POST,
        "/admin/merge/customers/preview",
        cust_body.clone(),
        Some(admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["combined_totals"]["ar_balance"], "150.00");
    assert_eq!(preview["combined_totals"]["invoice_count"], 1);
    let tx_count = preview["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["table"] == "transactions")
        .unwrap();
    assert_eq!(tx_count["duplicate_rows"], 1);
    // Preview wrote nothing: duplicate still transactable name.
    assert_eq!(
        rp_merge::customer_merged_into(edge.pool(), cust_d)
            .await
            .unwrap(),
        None
    );

    // Execute both merges.
    let (status, outcome) = call(
        &edge,
        Method::POST,
        "/admin/merge/customers",
        cust_body.clone(),
        Some(admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{outcome}");
    assert!(outcome["merge_log_id"].as_str().is_some());
    let (status, prod_preview) = call(
        &edge,
        Method::POST,
        "/admin/merge/products/preview",
        prod_body.clone(),
        Some(admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prod_preview}");
    // On hand: survivor 10 + duplicate (4 - 1 sold) = 13.
    assert_eq!(prod_preview["combined_totals"]["on_hand"], "13");
    let (status, prod_outcome) = call(
        &edge,
        Method::POST,
        "/admin/merge/products",
        prod_body.clone(),
        Some(admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prod_outcome}");

    // Re-merge and self-merge fail cleanly (400, nothing moves).
    for body in [
        cust_body.clone(),
        serde_json::json!({
            "survivor_id": cust_s.to_string(), "duplicate_id": cust_s.to_string(),
        }),
    ] {
        let (status, err) = call(
            &edge,
            Method::POST,
            "/admin/merge/customers",
            body,
            Some(admin),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    }

    // Till rejects the merged customer and the merged product.
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(cust_d, prod_s, "BM-REGAL-1G"),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(
        err["error"].as_str().unwrap().contains("merged into"),
        "{err}"
    );
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(cust_s, prod_d, "BM-REGAL-1G-DUP"),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(
        err["error"].as_str().unwrap().contains("merged into"),
        "{err}"
    );

    // Returns: naming the merged product is rejected; a row
    // that still names the merged customer (synced in after
    // the merge) is rejected; the survivor return works.
    let (status, codes) = call(
        &edge,
        Method::GET,
        "/pos/return-reason-codes",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{codes}");
    let reason_id = codes[0]["id"].as_str().unwrap().to_string();
    let return_uri = format!("/pos/transactions/{tx_id}/return");
    let (status, err) = call(
        &edge,
        Method::POST,
        &return_uri,
        serde_json::json!({
            "reason_code_id": reason_id,
            "lines": [{"product_id": prod_d.to_string(), "qty": "1"}],
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(
        err["error"].as_str().unwrap().contains("merged into"),
        "{err}"
    );

    exec(
        &edge,
        format!("UPDATE transactions SET customer_id = '{cust_d}' WHERE id = '{tx_id}'"),
    )
    .await;
    let (status, err) = call(
        &edge,
        Method::POST,
        &return_uri,
        serde_json::json!({
            "reason_code_id": reason_id,
            "lines": [{"product_id": prod_s.to_string(), "qty": "1"}],
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(
        err["error"].as_str().unwrap().contains("merged into"),
        "{err}"
    );
    exec(
        &edge,
        format!("UPDATE transactions SET customer_id = '{cust_s}' WHERE id = '{tx_id}'"),
    )
    .await;
    let (status, ret) = call(
        &edge,
        Method::POST,
        &return_uri,
        serde_json::json!({
            "reason_code_id": reason_id,
            "lines": [{"product_id": prod_s.to_string(), "qty": "1"}],
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ret}");

    // Counter search hides both merged rows.
    let (status, found) = call(
        &edge,
        Method::GET,
        "/pos/customers/search?q=Acme",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["id"], cust_s.to_string());
    let (status, found) = call(
        &edge,
        Method::GET,
        "/pos/products/search?q=Regal",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["product_id"], prod_s.to_string());
    // Survivor on-hand reconciles: 13 + 1 returned = 14.
    assert_eq!(found[0]["on_hand"], "14");
}
