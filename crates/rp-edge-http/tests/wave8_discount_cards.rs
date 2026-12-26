//! Wave 8 #15 discount / loyalty cards: a presented card
//! prices at `min(level, promo, card)` through `price_lines`
//! (never stacked, never raised), is named on the preview,
//! completed sale and invoice only when it set a line's
//! price, never logs a #18 price exception, and unknown /
//! inactive / expired / other-customer cards are rejected
//! with a clear error. Management is `PricingManage`; the
//! till lookup is `PosCheckout`.
//!
//! Fixture: CA-BC store, CAD, one $100 line, no eco fee —
//! taxed sale is $12.0000 tax (12%) before any card.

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

fn sale_body(customer_id: Option<&str>, card: Option<&str>) -> serde_json::Value {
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
        "discount_card_number": card,
    })
}

async fn price_exceptions(edge: &Edge) -> Vec<rp_db::models::PriceException> {
    rp_db::list_price_exceptions(
        edge.pool(),
        Uuid::from_u128(ORG_ID),
        Some(Uuid::from_u128(STORE_ID)),
        "2000-01-01",
        "2100-01-01",
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn discount_cards_price_name_and_reject() {
    let (edge, users) = seeded_edge().await;
    let manager = users.manager.token.as_str();
    let cashier = users.cashier.token.as_str();
    let warehouse = users.warehouse.token.as_str();

    // Management RBAC + validation: cashier cannot create or
    // list; duplicate number (any case), blank number and
    // out-of-range pct are 400s.
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/discount-cards",
        serde_json::json!({"number": "CARD-1", "discount_pct": "10"}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, card) = call(
        &edge,
        Method::POST,
        "/admin/discount-cards",
        serde_json::json!({
            "number": "CARD-1", "name": "Contractor loyalty",
            "discount_pct": "10", "expires_on": date_in(365),
        }),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{card}");
    let card_id = card["id"].as_str().unwrap().to_string();
    for body in [
        serde_json::json!({"number": "card-1", "discount_pct": "5"}),
        serde_json::json!({"number": "  ", "discount_pct": "5"}),
        serde_json::json!({"number": "CARD-X", "discount_pct": "0"}),
        serde_json::json!({"number": "CARD-X", "discount_pct": "101"}),
        serde_json::json!({
            "number": "CARD-X", "discount_pct": "5",
            "customer_id": Uuid::now_v7().to_string(),
        }),
    ] {
        let (status, _) = call(
            &edge,
            Method::POST,
            "/admin/discount-cards",
            body,
            Some(manager),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        &edge,
        Method::GET,
        "/admin/discount-cards",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, cards) = call(
        &edge,
        Method::GET,
        "/admin/discount-cards",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cards}");
    assert_eq!(cards.as_array().unwrap().len(), 1);

    // Till lookup: cashier yes (case-insensitive), warehouse
    // no PosCheckout, unknown is a clear 400.
    let (status, found) = call(
        &edge,
        Method::GET,
        "/pos/discount-cards/lookup?number=card-1",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["number"], "CARD-1");
    assert_eq!(found["discount_pct"], "10");
    let (status, _) = call(
        &edge,
        Method::GET,
        "/pos/discount-cards/lookup?number=CARD-1",
        serde_json::json!({}),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, err) = call(
        &edge,
        Method::GET,
        "/pos/discount-cards/lookup?number=NOPE",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        err["error"]
            .as_str()
            .unwrap()
            .contains("unknown discount card NOPE"),
        "{err}"
    );

    // Preview: card candidate 90 beats list 100; named +
    // applied; tax on the discounted price.
    let (status, preview) = call(
        &edge,
        Method::POST,
        "/pos/carts/price-preview",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["lines"][0]["unit_price"]["amount"], "90.0000");
    assert_eq!(preview["lines"][0]["discount_card_applied"], true);
    assert_eq!(preview["discount_card_number"], "CARD-1");
    assert_eq!(preview["discount_card_name"], "Contractor loyalty");
    assert_eq!(preview["discount_card_applied"], true);
    assert_eq!(preview["tax_total"]["amount"], "10.8000");
    assert_eq!(preview["grand_total"]["amount"], "100.8000");

    // Checkout: same totals, card named on the sale and the
    // invoice, and NO #18 price exception (non-manual).
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    assert_eq!(sale["subtotal"]["amount"], "90.0000");
    assert_eq!(sale["discount_card_number"], "CARD-1");
    assert_eq!(sale["discount_card_applied"], true);
    let tx_id = sale["transaction_id"].as_str().unwrap().to_string();
    let (status, invoice) = call(
        &edge,
        Method::GET,
        &format!("/pos/transactions/{tx_id}/invoice"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invoice}");
    assert_eq!(invoice["discount_card"]["number"], "CARD-1");
    assert_eq!(
        invoice["discount_card"]["label"],
        "Contractor loyalty (CARD-1, 10% off)"
    );
    assert!(price_exceptions(&edge).await.is_empty());

    // Promo 20% beats card 10%: min(level, promo, card) =
    // 80, promo names the line, card presented but not
    // applied, invoice stamps no card. Never stacked (not
    // 72), never raised.
    let (status, promo) = call(
        &edge,
        Method::POST,
        "/pricing/promotions",
        serde_json::json!({
            "name": "Regal sale",
            "product_id": Uuid::from_u128(PRODUCT_ID).to_string(),
            "pct_off": "20",
            "start_date": date_in(-1), "end_date": date_in(6),
        }),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{promo}");
    let (status, preview) = call(
        &edge,
        Method::POST,
        "/pos/carts/price-preview",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["lines"][0]["unit_price"]["amount"], "80.0000");
    assert_eq!(preview["lines"][0]["promotion_name"], "Regal sale");
    assert_eq!(preview["lines"][0]["discount_card_applied"], false);
    assert_eq!(preview["discount_card_number"], "CARD-1");
    assert_eq!(preview["discount_card_applied"], false);
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    assert_eq!(sale["subtotal"]["amount"], "80.0000");
    assert_eq!(sale["discount_card_applied"], false);
    assert_eq!(sale["discount_card_number"], serde_json::Value::Null);
    let tx_id = sale["transaction_id"].as_str().unwrap().to_string();
    let (_, invoice) = call(
        &edge,
        Method::GET,
        &format!("/pos/transactions/{tx_id}/invoice"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(invoice["discount_card"], serde_json::Value::Null);
    assert!(price_exceptions(&edge).await.is_empty());

    // Bigger card (30%) beats the promo: 70, card applied.
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/discount-cards/{card_id}"),
        serde_json::json!({"discount_pct": "30"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, preview) = call(
        &edge,
        Method::POST,
        "/pos/carts/price-preview",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["lines"][0]["unit_price"]["amount"], "70.0000");
    assert_eq!(preview["lines"][0]["discount_card_applied"], true);
    assert_eq!(
        preview["lines"][0]["promotion_name"],
        serde_json::Value::Null
    );

    // Manual discount + card: the clerk's 10% already
    // folded into the entered 90; the card candidate (30%
    // off entered = 63) wins the min. Exactly one price
    // exception — the manual one, final price 63; the card
    // adds none.
    let mut manual = sale_body(None, Some("CARD-1"));
    manual["lines"][0]["unit_price"] = serde_json::json!({"amount": "90.0000", "currency": "Cad"});
    manual["lines"][0]["list_unit_price"] =
        serde_json::json!({"amount": "100.0000", "currency": "Cad"});
    manual["lines"][0]["manual_discount_pct"] = serde_json::json!("10");
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        manual,
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    assert_eq!(sale["subtotal"]["amount"], "63.0000");
    let exceptions = price_exceptions(&edge).await;
    assert_eq!(exceptions.len(), 1);
    assert_eq!(exceptions[0].discount_pct, dec("10"));
    assert_eq!(exceptions[0].final_unit_price, dec("63.0000"));

    // Unknown / inactive / expired cards reject checkout
    // and preview with clear errors; nothing is sold.
    let before = rp_db::count_transactions_for_store(edge.pool(), Uuid::from_u128(STORE_ID))
        .await
        .unwrap();
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(None, Some("GHOST")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        err["error"]
            .as_str()
            .unwrap()
            .contains("unknown discount card GHOST"),
        "{err}"
    );
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/discount-cards/{card_id}"),
        serde_json::json!({"active": false}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/carts/price-preview",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(err["error"].as_str().unwrap().contains("inactive"), "{err}");
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/discount-cards/{card_id}"),
        serde_json::json!({"active": true, "expires_on": date_in(-1)}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(err["error"].as_str().unwrap().contains("expired"), "{err}");
    let after = rp_db::count_transactions_for_store(edge.pool(), Uuid::from_u128(STORE_ID))
        .await
        .unwrap();
    assert_eq!(before, after, "rejected cards sell nothing");

    // Bound card: only its customer may use it.
    let (status, customer) = call(
        &edge,
        Method::POST,
        "/pos/customers",
        serde_json::json!({"company_name": "Bound Co"}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{customer}");
    let customer_id = customer["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/discount-cards/{card_id}"),
        serde_json::json!({"expires_on": null, "customer_id": customer_id}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(None, Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        err["error"]
            .as_str()
            .unwrap()
            .contains("belongs to another customer"),
        "{err}"
    );
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(Some(&customer_id), Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    assert_eq!(sale["discount_card_applied"], true);

    // Holds carry the card number; quotes price and stamp
    // it like a sale.
    let (status, hold) = call(
        &edge,
        Method::POST,
        "/pos/holds",
        sale_body(Some(&customer_id), Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hold}");
    let hold_id = hold["hold_id"].as_str().unwrap().to_string();
    let (status, resumed) = call(
        &edge,
        Method::POST,
        &format!("/pos/holds/{hold_id}/resume"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resumed}");
    assert_eq!(resumed["discount_card_number"], "CARD-1");
    let (status, quote) = call(
        &edge,
        Method::POST,
        "/pos/quotes",
        sale_body(Some(&customer_id), Some("CARD-1")),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quote}");
    let quote_id = quote["transaction_id"].as_str().unwrap().to_string();
    let (_, invoice) = call(
        &edge,
        Method::GET,
        &format!("/pos/transactions/{quote_id}/invoice"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(invoice["discount_card"]["number"], "CARD-1");
    assert_eq!(invoice["lines"][0]["unit_price"], "70.0000");
}
