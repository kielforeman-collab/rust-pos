//! Wave 8 #23 tax-exempt groups + the checkout exemption bug
//! fix: a valid cert (own, or inherited from an active group)
//! pays $0 tax at the till, an expired cert taxes and warns,
//! an own cert overrides the group as a pair, group CRUD is
//! Manager/Admin, and the expiry warning report flags expired
//! + expiring certs behind `ReportView`.
//!
//! Fixture: CA-BC store, CAD, one $100 line, no eco fee —
//! taxed sale is $12.0000 tax (12%), exempt sale is $0.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{Duration, Utc};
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

fn date_in(days: i64) -> String {
    (Utc::now().date_naive() + Duration::days(days)).to_string()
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

fn sale_body(customer_id: Option<&str>) -> serde_json::Value {
    serde_json::json!({
        "customer_id": customer_id, "job_id": null,
        "lines": [{
            "product_id": Uuid::from_u128(PRODUCT_ID).to_string(), "sku": "BM-REGAL-1G",
            "description": "Regal Select Interior Gallon", "qty": "1", "uom": "gal",
            "unit_price": {"amount": "100.0000", "currency": "Cad"},
            "unit_cost": {"amount": "50.0000", "currency": "Cad"},
        }],
        "tenders": [{"kind": "Cash", "amount": null}],
        "po_number": null,
    })
}

async fn create_customer(
    edge: &Edge,
    token: &str,
    company: &str,
    cert: Option<&str>,
    expires: Option<String>,
    group_id: Option<&str>,
) -> String {
    let (status, customer) = call(
        edge,
        Method::POST,
        "/pos/customers",
        serde_json::json!({
            "company_name": company,
            "tax_exempt_cert": cert,
            "tax_exempt_expires": expires,
            "tax_exempt_group_id": group_id,
        }),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{customer}");
    assert_eq!(
        customer["tax_exempt_group_id"],
        serde_json::json!(group_id),
        "customer JSON carries membership"
    );
    customer["id"].as_str().unwrap().to_string()
}

async fn checkout_tax(edge: &Edge, token: &str, customer_id: Option<&str>) -> serde_json::Value {
    let (status, sale) = call(
        edge,
        Method::POST,
        "/pos/transactions",
        sale_body(customer_id),
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    sale
}

#[tokio::test]
async fn tax_exempt_groups_and_checkout_exemption() {
    let (edge, users) = seeded_edge().await;
    let manager = users.manager.token.as_str();
    let cashier = users.cashier.token.as_str();
    let warehouse = users.warehouse.token.as_str();

    // Baseline: no customer, BC tax applies.
    let sale = checkout_tax(&edge, cashier, None).await;
    assert_eq!(sale["tax_total"]["amount"], "12.0000");
    assert_eq!(sale["tax_exempt"], false);

    // Own valid cert: $0 tax at checkout (the bug fix).
    let valid_own = create_customer(
        &edge,
        cashier,
        "Valid Cert Co",
        Some("OWN-VALID"),
        Some(date_in(365)),
        None,
    )
    .await;
    let sale = checkout_tax(&edge, cashier, Some(&valid_own)).await;
    assert_eq!(sale["tax_total"]["amount"], "0.0000", "{sale}");
    assert_eq!(sale["grand_total"]["amount"], "100.0000");
    assert_eq!(sale["tax_exempt"], true);
    assert_eq!(sale["tax_exempt_warning"], serde_json::Value::Null);

    // Own expired cert: taxed, warned on preview + checkout.
    let expired_own = create_customer(
        &edge,
        cashier,
        "Expired Cert Co",
        Some("OWN-EXPIRED"),
        Some(date_in(-1)),
        None,
    )
    .await;
    let (status, preview) = call(
        &edge,
        Method::POST,
        "/pos/carts/price-preview",
        sale_body(Some(&expired_own)),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["tax_total"]["amount"], "12.0000");
    assert_eq!(preview["tax_exempt"], false);
    assert!(
        preview["tax_exempt_warning"]
            .as_str()
            .unwrap()
            .contains("OWN-EXPIRED"),
        "{preview}"
    );
    let sale = checkout_tax(&edge, cashier, Some(&expired_own)).await;
    assert_eq!(sale["tax_total"]["amount"], "12.0000");
    assert!(sale["tax_exempt_warning"].is_string());

    // Group CRUD RBAC: cashier cannot create, manager can;
    // duplicate name (any case) and blank cert are 400s.
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/tax-exempt-groups",
        serde_json::json!({"name": "District", "cert_number": "GROUP-CERT"}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, group) = call(
        &edge,
        Method::POST,
        "/admin/tax-exempt-groups",
        serde_json::json!({
            "name": "District",
            "cert_number": "GROUP-CERT",
            "expires_on": date_in(30),
        }),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    let group_id = group["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/tax-exempt-groups",
        serde_json::json!({"name": "district", "cert_number": "OTHER"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/tax-exempt-groups",
        serde_json::json!({"name": "Blank Cert", "cert_number": "  "}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Inheritance: member with no own cert pays $0 tax.
    let member = create_customer(&edge, cashier, "Member Co", None, None, Some(&group_id)).await;
    let sale = checkout_tax(&edge, cashier, Some(&member)).await;
    assert_eq!(sale["tax_total"]["amount"], "0.0000", "{sale}");
    assert_eq!(sale["tax_exempt"], true);
    let (status, effective) = call(
        &edge,
        Method::GET,
        &format!("/pos/customers/{member}/tax-exemption"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{effective}");
    assert_eq!(effective["source"], "group");
    assert_eq!(effective["cert_number"], "GROUP-CERT");
    assert_eq!(effective["exempt"], true);

    // Override: member whose own cert is expired taxes even
    // though the group cert is valid (override pair wins).
    let overrider = create_customer(
        &edge,
        cashier,
        "Override Co",
        Some("OWN-EXPIRED-2"),
        Some(date_in(-10)),
        Some(&group_id),
    )
    .await;
    let sale = checkout_tax(&edge, cashier, Some(&overrider)).await;
    assert_eq!(sale["tax_total"]["amount"], "12.0000", "{sale}");
    assert_eq!(sale["tax_exempt"], false);

    // Expiry report: group (30 days) + inheriting member +
    // both expired own certs; the overrider is judged on the
    // own expired cert. ReportView only.
    for token in [cashier, warehouse] {
        let (status, _) = call(
            &edge,
            Method::GET,
            "/bi/tax-exempt-expiry",
            serde_json::json!({}),
            Some(token),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, report) = call(
        &edge,
        Method::GET,
        "/bi/tax-exempt-expiry?within_days=90",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let rows = report["rows"].as_array().unwrap();
    assert!(
        rows.iter().any(|r| r["entity_type"] == "group"
            && r["cert_number"] == "GROUP-CERT"
            && r["status"] == "expiring_soon"
            && r["member_count"] == 2),
        "{report}"
    );
    assert!(
        rows.iter()
            .any(|r| r["entity_id"] == member && r["source"] == "group"),
        "{report}"
    );
    assert_eq!(report["expired_count"], 2, "{report}");

    // Retiring the group: inheriting member taxes again and
    // the warning names the retired group; assigning into a
    // retired group is rejected.
    let (status, updated) = call(
        &edge,
        Method::POST,
        &format!("/admin/tax-exempt-groups/{group_id}"),
        serde_json::json!({"active": false}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["active"], false);
    assert_eq!(updated["member_count"], 2);
    let sale = checkout_tax(&edge, cashier, Some(&member)).await;
    assert_eq!(sale["tax_total"]["amount"], "12.0000", "{sale}");
    assert!(
        sale["tax_exempt_warning"]
            .as_str()
            .unwrap()
            .contains("retired"),
        "{sale}"
    );
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/pos/customers/{valid_own}/tax-exempt-group"),
        serde_json::json!({"tax_exempt_group_id": group_id}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Clearing membership + pick list excludes retired.
    let (status, effective) = call(
        &edge,
        Method::POST,
        &format!("/pos/customers/{member}/tax-exempt-group"),
        serde_json::json!({"tax_exempt_group_id": null}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{effective}");
    assert_eq!(effective["source"], "none");
    let (status, groups) = call(
        &edge,
        Method::GET,
        "/pos/tax-exempt-groups",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{groups}");
    assert_eq!(groups.as_array().unwrap().len(), 0);
    let (status, groups) = call(
        &edge,
        Method::GET,
        "/pos/tax-exempt-groups?include_inactive=true",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{groups}");
    assert_eq!(groups.as_array().unwrap().len(), 1);
}
