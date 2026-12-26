//! Wave 6 #22 user log / audit trail: every listed choke point
//! (login/logout, override, void, refund, till open/close, price
//! edit, customer/product edits) appends an `audit_logs` row with
//! the session actor, and the Admin-only viewer filters by
//! actor/action/entity/date range (Cashier and Manager 403).
//!
//! Actor spoofing is covered twice: the till-open body carries a
//! stranger `cashier_id`, and the override body carries a bogus
//! `actor_user_id` — both must be ignored in favour of the
//! session user.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use rp_auth_http::test_support::{SeededUsers, TEST_PASSWORD, TEST_PIN, seed_test_users};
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
    // Seeding logs every user in through the real login service,
    // so `login` audit rows already exist for each of them.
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
    let value = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, value)
}

async fn audit_rows(edge: &Edge, query: &str, token: &str) -> Vec<serde_json::Value> {
    let (status, body) = call(
        edge,
        Method::GET,
        &format!("/admin/audit-logs?limit=1000{query}"),
        serde_json::json!({}),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array().unwrap().clone()
}

fn find<'a>(rows: &'a [serde_json::Value], action: &str) -> &'a serde_json::Value {
    rows.iter()
        .find(|row| row["action"] == action)
        .unwrap_or_else(|| panic!("no {action} audit row in {rows:?}"))
}

#[tokio::test]
async fn audit_trail_covers_every_choke_point_with_session_actor() {
    let (edge, users) = seeded_edge().await;
    let admin = users.admin.token.as_str();
    let manager = users.manager.token.as_str();
    let cashier = users.cashier.token.as_str();
    let product_id = Uuid::from_u128(PRODUCT_ID);

    // Login over HTTP (fresh session, on top of the seed login).
    let (status, body) = call(
        &edge,
        Method::POST,
        "/pos/auth/login",
        serde_json::json!({"email": "cashier@example.invalid", "password": TEST_PASSWORD}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Till open with a spoofed body cashier_id: ignored.
    let stranger = Uuid::now_v7();
    let (status, body) = call(
        &edge,
        Method::POST,
        "/pos/tills/open",
        serde_json::json!({
            "cashier_id": stranger.to_string(),
            "actor_user_id": stranger.to_string(),
            "opening_float": {"amount": "150.0000", "currency": "Usd"},
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let till_id = body["id"].as_str().unwrap().to_string();

    // Sale, then a partial return (refund) by the cashier.
    let sale = serde_json::json!({
        "customer_id": null, "job_id": null,
        "lines": [{
            "product_id": product_id.to_string(), "sku": "BM-REGAL-1G",
            "description": "Regal Select Interior Gallon", "qty": "2", "uom": "gal",
            "unit_price": {"amount": "100.0000", "currency": "Usd"},
            "unit_cost": {"amount": "50.0000", "currency": "Usd"},
        }],
        "tenders": [{"kind": "Cash", "amount": null}],
        "po_number": null,
    });
    let (status, body) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale.clone(),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let tx_id = body["transaction_id"].as_str().unwrap().to_string();
    let reason_code_id = edge.list_return_reason_codes(false).await.unwrap()[0].id;
    let (status, body) = call(
        &edge,
        Method::POST,
        &format!("/pos/transactions/{tx_id}/return"),
        serde_json::json!({
            "reason_code_id": reason_code_id.to_string(),
            "lines": [{"product_id": product_id.to_string(), "qty": "1"}],
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Second sale, voided by the manager.
    let (status, body) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale,
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let tx2_id = body["transaction_id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &edge,
        Method::POST,
        &format!("/pos/transactions/{tx2_id}/void"),
        serde_json::json!({"actor_user_id": stranger.to_string()}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Manager override asked for by the cashier session; the
    // bogus body actor must not replace the session actor.
    let (status, body) = call(
        &edge,
        Method::POST,
        "/pos/auth/override-verify",
        serde_json::json!({
            "user_id": users.manager.id().to_string(),
            "pin": TEST_PIN,
            "reason_code": "price_below_floor",
            "actor_user_id": stranger.to_string(),
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Customer create + update by the cashier.
    let (status, body) = call(
        &edge,
        Method::POST,
        "/pos/customers",
        serde_json::json!({"company_name": "Audit Painting Co", "customer_type": "contractor"}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let customer_id = body["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &edge,
        Method::POST,
        &format!("/pos/customers/{customer_id}"),
        serde_json::json!({"company_name": "Audit Painting Co Ltd", "customer_type": "contractor"}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Product create + price-changing update by the manager
    // (PricingManage), plus a matrix price edit.
    let (status, body) = call(
        &edge,
        Method::POST,
        "/pos/inventory/products",
        serde_json::json!({
            "sku": "AUDIT-1", "name": "Audit Widget",
            "list_price": "10.0000", "standard_cost": "5.0000",
        }),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let new_product_id = body["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &edge,
        Method::POST,
        &format!("/pos/inventory/products/{new_product_id}"),
        serde_json::json!({
            "name": "Audit Widget", "list_price": "12.0000",
            "standard_cost": "5.0000", "base_uom": "ea", "is_active": true,
        }),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &edge,
        Method::POST,
        &format!("/pricing/matrix/products/{product_id}"),
        serde_json::json!({"list_price": "110.0000"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Till close by the cashier, then logout (sales session, so
    // the cashier token stays usable for the RBAC checks below).
    let (status, body) = call(
        &edge,
        Method::POST,
        &format!("/pos/tills/{till_id}/close"),
        serde_json::json!({"counted_cash": {"amount": "258.0544", "currency": "Usd"}}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = call(
        &edge,
        Method::POST,
        "/pos/auth/logout",
        serde_json::json!({}),
        Some(users.sales.token.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Viewer RBAC: unauthenticated 401, Cashier 403, Manager 403
    // (Admin only), Admin 200.
    let (status, _) = call(
        &edge,
        Method::GET,
        "/admin/audit-logs",
        serde_json::json!({}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &edge,
        Method::GET,
        "/admin/audit-logs",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &edge,
        Method::GET,
        "/admin/audit-logs",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let rows = audit_rows(&edge, "", admin).await;
    let cashier_id = users.cashier.id().to_string();
    let manager_id = users.manager.id().to_string();

    let login = find(&rows, "login");
    assert!(
        rows.iter()
            .any(|r| { r["action"] == "login" && r["actor_user_id"] == cashier_id.as_str() })
    );
    assert_eq!(login["entity_type"], "session");

    let till_open = find(&rows, "till_open");
    assert_eq!(till_open["actor_user_id"], cashier_id.as_str());
    assert_eq!(till_open["entity_type"], "till_session");
    assert_eq!(till_open["entity_id"], till_id.as_str());

    let till_close = find(&rows, "till_close");
    assert_eq!(till_close["actor_user_id"], cashier_id.as_str());
    assert_eq!(till_close["entity_id"], till_id.as_str());

    let refund = find(&rows, "refund");
    assert_eq!(refund["actor_user_id"], cashier_id.as_str());
    assert_eq!(refund["entity_type"], "transaction");
    assert_eq!(refund["entity_id"], tx_id.as_str());

    let void = find(&rows, "void");
    assert_eq!(void["actor_user_id"], manager_id.as_str());
    assert_eq!(void["entity_id"], tx2_id.as_str());
    assert_eq!(void["after_json"]["status"], "voided");

    let override_row = find(&rows, "override");
    assert_eq!(override_row["actor_user_id"], cashier_id.as_str());
    assert_eq!(override_row["approver_user_id"], manager_id.as_str());
    assert_eq!(override_row["reason_code"], "price_below_floor");

    let customer_create = find(&rows, "customer_create");
    assert_eq!(customer_create["actor_user_id"], cashier_id.as_str());
    assert_eq!(customer_create["entity_id"], customer_id.as_str());
    let customer_update = find(&rows, "customer_update");
    assert_eq!(customer_update["entity_id"], customer_id.as_str());
    assert_eq!(
        customer_update["before_json"]["company_name"],
        "Audit Painting Co"
    );
    assert_eq!(
        customer_update["after_json"]["company_name"],
        "Audit Painting Co Ltd"
    );

    let product_create = find(&rows, "product_create");
    assert_eq!(product_create["actor_user_id"], manager_id.as_str());
    assert_eq!(product_create["entity_id"], new_product_id.as_str());
    let product_update = find(&rows, "product_update");
    assert_eq!(product_update["entity_id"], new_product_id.as_str());
    assert_eq!(product_update["before_json"]["list_price"], "10.0000");
    assert_eq!(product_update["after_json"]["list_price"], "12.0000");

    // Price edits: the product update's price move AND the
    // matrix edit both land under price_edit.
    let price_edits: Vec<_> = rows
        .iter()
        .filter(|r| r["action"] == "price_edit")
        .collect();
    assert_eq!(price_edits.len(), 2, "{price_edits:?}");
    assert!(
        price_edits
            .iter()
            .all(|r| r["actor_user_id"] == manager_id.as_str())
    );
    assert!(
        price_edits
            .iter()
            .any(|r| r["entity_id"] == product_id.to_string().as_str()
                && r["after_json"]["list_price"] == "110.0000")
    );

    let logout = find(&rows, "logout");
    assert_eq!(
        logout["actor_user_id"],
        users.sales.id().to_string().as_str()
    );
    assert_eq!(logout["entity_type"], "session");

    // No row is ever attributed to the spoofed stranger id.
    assert!(
        rows.iter()
            .all(|r| r["actor_user_id"] != stranger.to_string().as_str())
    );

    // Filters: actor, action, entity, date range.
    let by_actor = audit_rows(&edge, &format!("&actor_user_id={manager_id}"), admin).await;
    assert!(!by_actor.is_empty());
    assert!(
        by_actor
            .iter()
            .all(|r| r["actor_user_id"] == manager_id.as_str())
    );

    let by_action = audit_rows(&edge, "&action=void", admin).await;
    assert_eq!(by_action.len(), 1);
    assert_eq!(by_action[0]["entity_id"], tx2_id.as_str());

    let by_entity = audit_rows(
        &edge,
        &format!("&entity_type=customer&entity_id={customer_id}"),
        admin,
    )
    .await;
    assert_eq!(by_entity.len(), 2);

    let today = Utc::now().date_naive();
    let in_range = audit_rows(&edge, &format!("&from={today}&to={today}"), admin).await;
    assert_eq!(in_range.len(), rows.len());
    let past = audit_rows(&edge, "&from=2000-01-01&to=2000-01-02", admin).await;
    assert!(past.is_empty());

    // Malformed date bound is a 400, not a silent default.
    let (status, _) = call(
        &edge,
        Method::GET,
        "/admin/audit-logs?from=not-a-date",
        serde_json::json!({}),
        Some(admin),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
