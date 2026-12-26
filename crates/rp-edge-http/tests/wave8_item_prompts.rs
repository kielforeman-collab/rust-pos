//! Wave 8 #28 item prompts at the till: prompt groups
//! assigned to products/categories fire on add-to-cart
//! (`GET /pos/item-prompts`), a required prompt blocks
//! checkout and layaway until answered, answers persist on
//! the line (`prompts_json`) and display on the invoice,
//! holds carry answers without re-prompting, and quotes may
//! be recorded with required prompts still open.
//! Management is `PricingManage`; the till lookup is
//! `PosCheckout`.
//!
//! Fixture: CA-BC store, CAD, $100 interior gallon
//! (category `INTERIOR`) + a $100 exterior gallon
//! (category `EXTERIOR`) that no prompt applies to.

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
const OTHER_PRODUCT_ID: u128 = 0x3001;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn product(id: u128, sku: &str, name: &str, category: &str) -> Product {
    Product {
        id: Uuid::from_u128(id),
        org_id: Uuid::from_u128(ORG_ID),
        sku: sku.to_string(),
        manufacturer_code: Some("BM".to_string()),
        name: name.to_string(),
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
        category: Some(category.to_string()),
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
        &product(
            PRODUCT_ID,
            "BM-REGAL-1G",
            "Regal Select Interior Gallon",
            "INTERIOR",
        ),
    )
    .await
    .unwrap();
    rp_db::insert_product(
        pool,
        &product(
            OTHER_PRODUCT_ID,
            "BM-EXT-1G",
            "Aura Exterior Gallon",
            "EXTERIOR",
        ),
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

fn sale_body(product_id: u128, sku: &str, answers: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "customer_id": null, "job_id": null,
        "lines": [{
            "product_id": Uuid::from_u128(product_id).to_string(), "sku": sku,
            "description": sku, "qty": "1", "uom": "gal",
            "unit_price": {"amount": "100.0000", "currency": "Cad"},
            "unit_cost": {"amount": "50.0000", "currency": "Cad"},
            "prompt_answers": answers,
        }],
        "tenders": [{"kind": "Cash", "amount": null}],
        "po_number": null,
    })
}

#[tokio::test]
async fn item_prompts_block_persist_and_display() {
    let (edge, users) = seeded_edge().await;
    let manager = users.manager.token.as_str();
    let cashier = users.cashier.token.as_str();
    let warehouse = users.warehouse.token.as_str();

    // Management RBAC + validation.
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/item-prompt-groups",
        serde_json::json!({"name": "Tintable bases"}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, group) = call(
        &edge,
        Method::POST,
        "/admin/item-prompt-groups",
        serde_json::json!({"name": "Tintable bases"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    let group_id = group["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &edge,
        Method::POST,
        "/admin/item-prompt-groups",
        serde_json::json!({"name": "tintable bases"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "duplicate group name");

    // Required colour prompt + optional note prompt.
    let (status, colour) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-groups/{group_id}/prompts"),
        serde_json::json!({"text": "Colour / formula?", "required": true, "sort_order": 1}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{colour}");
    let colour_id = colour["id"].as_str().unwrap().to_string();
    let (status, note) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-groups/{group_id}/prompts"),
        serde_json::json!({"text": "Tint note?", "required": false, "sort_order": 2}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{note}");
    let note_id = note["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-groups/{group_id}/prompts"),
        serde_json::json!({"text": "  "}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "blank prompt text");

    // Assign by category (case-insensitive) AND by product:
    // the group still contributes each prompt once.
    // Assignment validation: XOR scope, unknown product,
    // duplicate.
    for body in [
        serde_json::json!({}),
        serde_json::json!({
            "product_id": Uuid::from_u128(PRODUCT_ID).to_string(),
            "category": "INTERIOR",
        }),
        serde_json::json!({"product_id": Uuid::now_v7().to_string()}),
    ] {
        let (status, _) = call(
            &edge,
            Method::POST,
            &format!("/admin/item-prompt-groups/{group_id}/assignments"),
            body,
            Some(manager),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, assignment) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-groups/{group_id}/assignments"),
        serde_json::json!({"category": "interior"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assignment}");
    let category_assignment_id = assignment["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-groups/{group_id}/assignments"),
        serde_json::json!({"category": "INTERIOR"}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "duplicate assignment");
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-groups/{group_id}/assignments"),
        serde_json::json!({"product_id": Uuid::from_u128(PRODUCT_ID).to_string()}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Till lookup: both prompts once, modal order, group
    // named. Other product: none. Warehouse: no PosCheckout.
    let (status, prompts) = call(
        &edge,
        Method::GET,
        &format!(
            "/pos/item-prompts?product_id={}",
            Uuid::from_u128(PRODUCT_ID)
        ),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prompts}");
    let prompts = prompts.as_array().unwrap();
    assert_eq!(prompts.len(), 2, "deduped across product+category");
    assert_eq!(prompts[0]["text"], "Colour / formula?");
    assert_eq!(prompts[0]["required"], true);
    assert_eq!(prompts[0]["group_name"], "Tintable bases");
    assert_eq!(prompts[1]["required"], false);
    let (status, prompts) = call(
        &edge,
        Method::GET,
        &format!(
            "/pos/item-prompts?product_id={}",
            Uuid::from_u128(OTHER_PRODUCT_ID)
        ),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(prompts.as_array().unwrap().len(), 0);
    let (status, _) = call(
        &edge,
        Method::GET,
        &format!(
            "/pos/item-prompts?product_id={}",
            Uuid::from_u128(PRODUCT_ID)
        ),
        serde_json::json!({}),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Required prompt blocks checkout (missing and blank),
    // naming the prompt; nothing is sold. Preview does not
    // block (totals stay live while answering).
    let before = rp_db::count_transactions_for_store(edge.pool(), Uuid::from_u128(STORE_ID))
        .await
        .unwrap();
    for answers in [
        serde_json::json!([]),
        serde_json::json!([{"prompt_id": colour_id, "answer": "   "}]),
        serde_json::json!([{"prompt_id": note_id, "answer": "two coats"}]),
    ] {
        let (status, err) = call(
            &edge,
            Method::POST,
            "/pos/transactions",
            sale_body(PRODUCT_ID, "BM-REGAL-1G", answers),
            Some(cashier),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
        assert!(
            err["error"]
                .as_str()
                .unwrap()
                .contains("item prompt required for BM-REGAL-1G"),
            "{err}"
        );
        assert!(
            err["error"].as_str().unwrap().contains("Colour / formula?"),
            "{err}"
        );
    }
    let after = rp_db::count_transactions_for_store(edge.pool(), Uuid::from_u128(STORE_ID))
        .await
        .unwrap();
    assert_eq!(before, after, "blocked checkout sells nothing");
    let (status, preview) = call(
        &edge,
        Method::POST,
        "/pos/carts/price-preview",
        sale_body(PRODUCT_ID, "BM-REGAL-1G", serde_json::json!([])),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");

    // Answered required + optional: sale completes, answers
    // persist on the line and display on the invoice.
    let answers = serde_json::json!([
        {"prompt_id": colour_id, "answer": "BM White OC-117"},
        {"prompt_id": note_id, "answer": "two coats"},
    ]);
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(PRODUCT_ID, "BM-REGAL-1G", answers.clone()),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    let tx_id = Uuid::parse_str(sale["transaction_id"].as_str().unwrap()).unwrap();
    let lines = rp_db::list_transaction_lines(edge.pool(), tx_id)
        .await
        .unwrap();
    let snapshot = lines[0].prompts_json.as_array().unwrap();
    assert_eq!(snapshot.len(), 2);
    assert_eq!(snapshot[0]["text"], "Colour / formula?");
    assert_eq!(snapshot[0]["answer"], "BM White OC-117");
    assert_eq!(snapshot[0]["group_name"], "Tintable bases");
    let (status, invoice) = call(
        &edge,
        Method::GET,
        &format!("/pos/transactions/{tx_id}/invoice"),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invoice}");
    let shown = invoice["lines"][0]["prompt_answers"].as_array().unwrap();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0]["text"], "Colour / formula?");
    assert_eq!(shown[0]["answer"], "BM White OC-117");
    assert_eq!(shown[0]["required"], true);

    // Optional-only answer set on an unprompted product is
    // dropped, not an error; over-long answers reject.
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(OTHER_PRODUCT_ID, "BM-EXT-1G", answers.clone()),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(
            PRODUCT_ID,
            "BM-REGAL-1G",
            serde_json::json!([{"prompt_id": colour_id, "answer": "x".repeat(501)}]),
        ),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        err["error"].as_str().unwrap().contains("at most 500"),
        "{err}"
    );

    // Holds: park unanswered, resume, answer, park again —
    // answers ride the payload so the resumed hold does not
    // re-prompt answered lines; checkout from the resumed
    // answers completes.
    let (status, hold) = call(
        &edge,
        Method::POST,
        "/pos/holds",
        sale_body(PRODUCT_ID, "BM-REGAL-1G", serde_json::json!([])),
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
    assert_eq!(
        resumed["lines"][0]["prompt_answers"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let (status, hold) = call(
        &edge,
        Method::POST,
        "/pos/holds",
        sale_body(PRODUCT_ID, "BM-REGAL-1G", answers.clone()),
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
    assert_eq!(
        resumed["lines"][0]["prompt_answers"][0]["answer"],
        "BM White OC-117"
    );

    // Quotes record with required prompts open, storing
    // answers given; layaways block like checkout.
    let (status, quote) = call(
        &edge,
        Method::POST,
        "/pos/quotes",
        sale_body(PRODUCT_ID, "BM-REGAL-1G", serde_json::json!([])),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quote}");
    let (status, quote) = call(
        &edge,
        Method::POST,
        "/pos/quotes",
        sale_body(PRODUCT_ID, "BM-REGAL-1G", answers.clone()),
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
    assert_eq!(
        invoice["lines"][0]["prompt_answers"][0]["answer"],
        "BM White OC-117"
    );
    let (status, err) = call(
        &edge,
        Method::POST,
        "/pos/layaways",
        serde_json::json!({
            "sale": sale_body(PRODUCT_ID, "BM-REGAL-1G", serde_json::json!([])),
            "deposit": {"kind": "Cash", "amount": {"amount": "20.0000", "currency": "Cad"}},
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(
        err["error"]
            .as_str()
            .unwrap()
            .contains("item prompt required"),
        "{err}"
    );
    let (status, layaway) = call(
        &edge,
        Method::POST,
        "/pos/layaways",
        serde_json::json!({
            "sale": sale_body(PRODUCT_ID, "BM-REGAL-1G", answers.clone()),
            "deposit": {"kind": "Cash", "amount": {"amount": "20.0000", "currency": "Cad"}},
        }),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{layaway}");

    // Retiring the prompt, then the group, stops firing;
    // unassigning removes the category scope. Management
    // list carries prompts + assignments.
    let (status, view) = call(
        &edge,
        Method::GET,
        "/admin/item-prompt-groups?include_inactive=true",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view[0]["prompts"].as_array().unwrap().len(), 2);
    assert_eq!(view[0]["assignments"].as_array().unwrap().len(), 2);
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompts/{colour_id}"),
        serde_json::json!({"active": false}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Required prompt retired: checkout without answers now
    // completes (optional note still applies, unanswered).
    let (status, sale) = call(
        &edge,
        Method::POST,
        "/pos/transactions",
        sale_body(PRODUCT_ID, "BM-REGAL-1G", serde_json::json!([])),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sale}");
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-assignments/{category_assignment_id}/delete"),
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &edge,
        Method::POST,
        &format!("/admin/item-prompt-groups/{group_id}"),
        serde_json::json!({"active": false}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, prompts) = call(
        &edge,
        Method::GET,
        &format!(
            "/pos/item-prompts?product_id={}",
            Uuid::from_u128(PRODUCT_ID)
        ),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        prompts.as_array().unwrap().len(),
        0,
        "retired group fires nothing"
    );
}
