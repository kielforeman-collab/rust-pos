//! Wave 5 backend (local, unpushed): min/max bulk save + levels
//! view (#9), daily price exception report (#18), sales reports
//! set (#14). UI is a later step; these tests cover the edge API
//! and the HTTP routes + RBAC gates the UI will call.
//!
//! (a) Bulk reorder-point save round-trips; one invalid row
//!     (max < min, unknown product, duplicate) rejects the whole
//!     batch and writes nothing.
//! (b) Levels view joins reorder points with stock: below-min
//!     first, at-min still needs reorder, above-min is ok.
//! (c) Checkout with `manual_discount_pct` records a price
//!     exception with clerk + margin in the sale transaction; a
//!     normal sale records none.
//! (d) HTTP: bulk + levels under the existing inventory gates,
//!     price-exceptions + sales-reports under `ReportView`
//!     (unauthenticated 401, Cashier 403, Manager 200, CSV works).

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{InventoryLedgerEntry, Organization, Product, Store};
use rp_domain::{Currency, Money};
use rp_edge::{
    BulkReorderPointRow, BulkSetReorderPointsRequest, Edge, EdgeConfig, MinMaxStatus, MockTerminal,
    SaleInput, SaleLineInput, TenderInput, TenderKind,
};
use rust_decimal::Decimal;
use std::str::FromStr;
use tower::ServiceExt;
use uuid::Uuid;

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;
const PRODUCT_ID: u128 = 0x3000;
const PRODUCT2_ID: u128 = 0x3001;
const PRODUCT3_ID: u128 = 0x3002;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn money(s: &str) -> Money {
    Money::from_str_amount(s, Currency::Usd).unwrap()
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
    for (id, sku) in [
        (PRODUCT_ID, "BM-REGAL-1G"),
        (PRODUCT2_ID, "BM-EXT-1G"),
        (PRODUCT3_ID, "BM-PRIMER-1G"),
    ] {
        rp_db::insert_product(
            pool,
            &Product {
                id: Uuid::from_u128(id),
                org_id: Uuid::from_u128(ORG_ID),
                sku: sku.to_string(),
                manufacturer_code: Some("BM".to_string()),
                name: sku.to_string(),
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
    }
    let users = seed_test_users(pool, Uuid::from_u128(ORG_ID)).await;
    (edge, users)
}

/// Put stock on the shelf (and optionally on order) via the ledger.
async fn seed_stock(edge: &Edge, product_id: u128, on_hand: &str, on_order: &str) {
    rp_db::insert_inventory_delta(
        edge.pool(),
        &InventoryLedgerEntry {
            id: Uuid::now_v7(),
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            product_id: Uuid::from_u128(product_id),
            lot_number: None,
            delta_on_hand: dec(on_hand),
            delta_committed: Decimal::ZERO,
            delta_on_order: dec(on_order),
            delta_in_transit: Decimal::ZERO,
            unit_cost: dec("50.0000"),
            reason_type: "po_receive".to_string(),
            reference_id: Uuid::now_v7(),
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
}

fn bulk_row(product_id: u128, min: &str, max: &str, reorder: &str) -> BulkReorderPointRow {
    BulkReorderPointRow {
        product_id: Uuid::from_u128(product_id),
        min_qty: dec(min),
        max_qty: dec(max),
        reorder_qty: dec(reorder),
    }
}

#[tokio::test]
async fn bulk_reorder_points_round_trip_and_levels_view() {
    let (edge, _users) = seeded_edge().await;
    // PRODUCT: supply 3 (2 on hand + 1 on order) vs min 5 -> below.
    seed_stock(&edge, PRODUCT_ID, "2", "1").await;
    // PRODUCT2: supply 5 vs min 5 -> at min (still reorders).
    seed_stock(&edge, PRODUCT2_ID, "5", "0").await;
    // PRODUCT3: supply 20 vs min 5 -> ok.
    seed_stock(&edge, PRODUCT3_ID, "20", "0").await;

    let saved = edge
        .bulk_set_reorder_points(BulkSetReorderPointsRequest {
            store_id: None,
            rows: vec![
                bulk_row(PRODUCT3_ID, "5", "30", "10"),
                bulk_row(PRODUCT_ID, "5", "20", "10"),
                bulk_row(PRODUCT2_ID, "5", "20", "10"),
            ],
        })
        .await
        .unwrap();
    assert_eq!(saved.store_id, Uuid::from_u128(STORE_ID));
    assert_eq!(saved.updated, 3);
    assert_eq!(saved.points.len(), 3);

    // Round-trip through the existing list endpoint's data.
    let listed = edge
        .list_reorder_points(Uuid::from_u128(STORE_ID))
        .await
        .unwrap();
    assert_eq!(listed.len(), 3);
    let regal = listed
        .iter()
        .find(|p| p.product_id == Uuid::from_u128(PRODUCT_ID))
        .unwrap();
    assert_eq!(regal.min_qty, dec("5"));
    assert_eq!(regal.max_qty, dec("20"));

    // Levels: below-min first, then at-min, then ok — regardless
    // of the order they were saved in.
    let levels = edge
        .min_max_levels(Uuid::from_u128(STORE_ID))
        .await
        .unwrap();
    assert_eq!(levels.len(), 3);
    assert_eq!(levels[0].sku, "BM-REGAL-1G");
    assert_eq!(levels[0].status, MinMaxStatus::BelowMin);
    assert!(levels[0].needs_reorder);
    assert_eq!(levels[0].on_hand, dec("2"));
    assert_eq!(levels[0].on_order, dec("1"));
    assert_eq!(levels[0].supply, dec("3"));
    assert_eq!(levels[1].sku, "BM-EXT-1G");
    assert_eq!(levels[1].status, MinMaxStatus::AtMin);
    assert!(levels[1].needs_reorder);
    assert_eq!(levels[2].sku, "BM-PRIMER-1G");
    assert_eq!(levels[2].status, MinMaxStatus::Ok);
    assert!(!levels[2].needs_reorder);

    // A second bulk save updates in place (upsert), no duplicates.
    edge.bulk_set_reorder_points(BulkSetReorderPointsRequest {
        store_id: None,
        rows: vec![bulk_row(PRODUCT_ID, "2", "20", "10")],
    })
    .await
    .unwrap();
    let levels = edge
        .min_max_levels(Uuid::from_u128(STORE_ID))
        .await
        .unwrap();
    assert_eq!(levels.len(), 3);
    let regal = levels
        .iter()
        .find(|l| l.product_id == Uuid::from_u128(PRODUCT_ID))
        .unwrap();
    assert_eq!(regal.min_qty, dec("2"));
    assert_eq!(regal.status, MinMaxStatus::Ok);
}

#[tokio::test]
async fn bulk_reorder_points_invalid_row_rejects_whole_batch() {
    let (edge, _users) = seeded_edge().await;

    // Row 1 (0-based) has max < min: the valid row 0 must not land.
    let err = edge
        .bulk_set_reorder_points(BulkSetReorderPointsRequest {
            store_id: None,
            rows: vec![
                bulk_row(PRODUCT_ID, "5", "20", "10"),
                bulk_row(PRODUCT2_ID, "10", "5", "10"),
            ],
        })
        .await
        .unwrap_err();
    let message = err.to_string();
    assert!(message.contains("rows[1]"), "{message}");
    assert!(message.contains("below min_qty"), "{message}");
    assert!(
        edge.list_reorder_points(Uuid::from_u128(STORE_ID))
            .await
            .unwrap()
            .is_empty(),
        "rejected batch wrote nothing"
    );

    // Unknown product: row-identifying rejection, still nothing.
    let err = edge
        .bulk_set_reorder_points(BulkSetReorderPointsRequest {
            store_id: None,
            rows: vec![bulk_row(0x9999, "5", "20", "10")],
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("rows[0]"), "{err}");
    assert!(err.to_string().contains("not found"), "{err}");

    // Duplicate product in one batch.
    let err = edge
        .bulk_set_reorder_points(BulkSetReorderPointsRequest {
            store_id: None,
            rows: vec![
                bulk_row(PRODUCT_ID, "5", "20", "10"),
                bulk_row(PRODUCT_ID, "6", "20", "10"),
            ],
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("more than once"), "{err}");

    // Empty batch.
    let err = edge
        .bulk_set_reorder_points(BulkSetReorderPointsRequest {
            store_id: None,
            rows: vec![],
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("must not be empty"), "{err}");
    assert!(
        edge.list_reorder_points(Uuid::from_u128(STORE_ID))
            .await
            .unwrap()
            .is_empty()
    );
}

fn sale_input(manual_discount_pct: Option<Decimal>) -> SaleInput {
    // 10% manual discount: list 100, entered (edited) 90.
    let (unit_price, list_unit_price) = if manual_discount_pct.is_some() {
        (money("90.0000"), Some(money("100.0000")))
    } else {
        (money("100.0000"), None)
    };
    SaleInput {
        salesperson_id: None,
        customer_id: None,
        job_id: None,
        lines: vec![SaleLineInput {
            product_id: Uuid::from_u128(PRODUCT_ID),
            sku: "BM-REGAL-1G".to_string(),
            description: "Regal Select Interior Gallon".to_string(),
            qty: dec("2"),
            uom: "gal".to_string(),
            unit_price,
            unit_cost: money("50.0000"),
            list_unit_price,
            manual_discount_pct,
            manual_discount_reason: None,
            manual_unit_price: None,
            prompt_answers: Vec::new(),
        }],
        tenders: vec![TenderInput {
            kind: TenderKind::Cash,
            amount: None,
            reference: None,
        }],
        po_number: None,
        signature: None,
        fulfilment_mode: None,
        required_by: None,
        ship_to: None,
        discount_card_number: None,
        price_override_approver_id: None,
        price_override_token: None,
        job_name: None,
        price_level_id: None,
    }
}

#[tokio::test]
async fn checkout_manual_discount_records_price_exception() {
    let (edge, users) = seeded_edge().await;
    let today = Utc::now().date_naive();

    // Normal sale first: no exception.
    edge.checkout_as(
        sale_input(None),
        &MockTerminal::new(),
        Some(users.cashier.id()),
    )
    .await
    .unwrap();
    let report = edge
        .price_exception_report(Uuid::from_u128(STORE_ID), today, today)
        .await
        .unwrap();
    assert_eq!(report.summary.count, 0);
    assert!(report.exceptions.is_empty());

    // Manually discounted sale: one exception, clerk + margin.
    let completed = edge
        .checkout_as(
            sale_input(Some(dec("10"))),
            &MockTerminal::new(),
            Some(users.cashier.id()),
        )
        .await
        .unwrap();
    let report = edge
        .price_exception_report(Uuid::from_u128(STORE_ID), today, today)
        .await
        .unwrap();
    assert_eq!(report.summary.count, 1);
    // (100 - 90) * 2 = 20 given away by the manual edit.
    assert_eq!(report.summary.total_discount_amount.amount(), dec("20"));
    let row = &report.exceptions[0];
    assert_eq!(row.transaction_id, completed.transaction_id);
    assert_eq!(row.doc_number, completed.doc_number);
    assert_eq!(row.cashier_id, Some(users.cashier.id()));
    assert_eq!(row.cashier_name.as_deref(), Some("Test Cashier"));
    assert_eq!(row.sku, "BM-REGAL-1G");
    assert_eq!(row.qty, dec("2"));
    assert_eq!(row.original_unit_price.amount(), dec("100.0000"));
    assert_eq!(row.edited_unit_price.amount(), dec("90.0000"));
    assert_eq!(row.final_unit_price.amount(), dec("90.0000"));
    assert_eq!(row.unit_cost.amount(), dec("50.0000"));
    assert_eq!(row.margin_amount.amount(), dec("40.0000"));
    assert_eq!(row.margin_pct, Some(dec("44.4444")));
    assert_eq!(row.discount_pct, dec("10"));
    assert_eq!(row.discount_amount.amount(), dec("20"));

    // A nonsense percent is refused before anything is written.
    let err = edge
        .checkout_as(
            sale_input(Some(dec("150"))),
            &MockTerminal::new(),
            Some(users.cashier.id()),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("manual_discount_pct"), "{err}");
    let report = edge
        .price_exception_report(Uuid::from_u128(STORE_ID), today, today)
        .await
        .unwrap();
    assert_eq!(report.summary.count, 1);
}

/// Slice 21 + audit S2: explicit manual unit price is the final
/// price, reason + validated approver land on the exception, and
/// a below-cost manual price needs manager authority — cashier
/// alone refused, naming a manager without the single-use token
/// refused, token approves exactly once for its requesting
/// cashier and never again / for anyone else.
#[tokio::test]
async fn manual_unit_price_below_cost_needs_validated_approver() {
    let (edge, users) = seeded_edge().await;
    let today = Utc::now().date_naive();
    let manual_sale = |unit: &str, approver: Option<Uuid>| {
        let mut input = sale_input(Some(dec("60")));
        input.lines[0].unit_price = money("100.0000");
        input.lines[0].list_unit_price = Some(money("100.0000"));
        input.lines[0].manual_unit_price = Some(money(unit));
        input.lines[0].manual_discount_reason = Some("damaged can".to_string());
        input.price_override_approver_id = approver;
        input
    };
    // Below cost ($40 < $50 cost), cashier, no approver: refused.
    let err = edge
        .checkout_as(
            manual_sale("40.0000", None),
            &MockTerminal::new(),
            Some(users.cashier.id()),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("below cost"), "{err}");
    // Naming the manager without a PIN verification: refused.
    let err = edge
        .checkout_as(
            manual_sale("40.0000", Some(users.manager.id())),
            &MockTerminal::new(),
            Some(users.cashier.id()),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("below cost"), "{err}");
    // Manager PIN verified: mints a single-use token bound to
    // this cashier. Naming the manager without presenting the
    // token still refuses (the old 15-minute window is gone).
    let grant = rp_db::verify_manager_override(
        edge.pool(),
        "manager@example.invalid",
        &rp_auth::OverrideCredential::Pin(rp_auth_http::test_support::TEST_PIN.to_string()),
        "Below-cost line discount: BM-REGAL-1G",
        Some(users.cashier.id()),
    )
    .await
    .unwrap();
    let err = edge
        .checkout_as(
            manual_sale("40.0000", Some(users.manager.id())),
            &MockTerminal::new(),
            Some(users.cashier.id()),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("below cost"), "{err}");
    // The token does not redeem for a different requesting user.
    let mut other = manual_sale("40.0000", Some(users.manager.id()));
    other.price_override_token = Some(grant.token.clone());
    let err = edge
        .checkout_as(other, &MockTerminal::new(), Some(Uuid::now_v7()))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("below cost"), "{err}");
    // Presenting the token completes the sale at the manual price.
    let mut approved = manual_sale("40.0000", Some(users.manager.id()));
    approved.price_override_token = Some(grant.token.clone());
    let completed = edge
        .checkout_as(approved, &MockTerminal::new(), Some(users.cashier.id()))
        .await
        .unwrap();
    // Single-use: the same token never approves a second sale.
    let mut replay = manual_sale("40.0000", Some(users.manager.id()));
    replay.price_override_token = Some(grant.token.clone());
    let err = edge
        .checkout_as(replay, &MockTerminal::new(), Some(users.cashier.id()))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("below cost"), "{err}");
    // 2 x $40 manual + US/CA tax on $80.
    assert!(completed.grand_total.amount() > dec("80"));
    let report = edge
        .price_exception_report(Uuid::from_u128(STORE_ID), today, today)
        .await
        .unwrap();
    assert_eq!(report.summary.count, 1);
    let row = &report.exceptions[0];
    assert_eq!(row.original_unit_price.amount(), dec("100.0000"));
    assert_eq!(row.edited_unit_price.amount(), dec("40.0000"));
    assert_eq!(row.final_unit_price.amount(), dec("40.0000"));
    assert_eq!(row.reason.as_deref(), Some("damaged can"));
    assert_eq!(row.approved_by_user_id, Some(users.manager.id()));
    // Above-cost manual price needs no approver and records
    // no approver stamp even if one is named.
    edge.checkout_as(
        manual_sale("90.0000", Some(users.cashier.id())),
        &MockTerminal::new(),
        Some(users.cashier.id()),
    )
    .await
    .unwrap();
    let report = edge
        .price_exception_report(Uuid::from_u128(STORE_ID), today, today)
        .await
        .unwrap();
    assert_eq!(report.summary.count, 2);
    assert_eq!(report.exceptions[1].approved_by_user_id, None);
    assert_eq!(
        report.exceptions[1].final_unit_price.amount(),
        dec("90.0000")
    );
}

async fn call(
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

#[tokio::test]
async fn wave5_http_routes_and_rbac() {
    let (edge, users) = seeded_edge().await;
    seed_stock(&edge, PRODUCT_ID, "2", "0").await;
    let manager = users.manager.token.as_str();
    let warehouse = users.warehouse.token.as_str();
    let cashier = users.cashier.token.as_str();
    let bulk_body = serde_json::json!({
        "rows": [{
            "product_id": Uuid::from_u128(PRODUCT_ID).to_string(),
            "min_qty": "5",
            "max_qty": "20",
            "reorder_qty": "10",
        }],
    });

    // Bulk save: unauthenticated 401, Cashier 403 (no
    // InventoryAdjust), Warehouse 200 (holds InventoryAdjust).
    let (status, _) = call(
        &edge,
        Method::POST,
        "/inventory/reorder-points/bulk",
        bulk_body.clone(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &edge,
        Method::POST,
        "/inventory/reorder-points/bulk",
        bulk_body.clone(),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = call(
        &edge,
        Method::POST,
        "/inventory/reorder-points/bulk",
        bulk_body,
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["updated"], 1);
    assert_eq!(value["points"][0]["min_qty"], "5");

    // Invalid batch over HTTP: 400 naming the row.
    let (status, body) = call(
        &edge,
        Method::POST,
        "/inventory/reorder-points/bulk",
        serde_json::json!({
            "rows": [{
                "product_id": Uuid::from_u128(PRODUCT_ID).to_string(),
                "min_qty": "10",
                "max_qty": "5",
                "reorder_qty": "10",
            }],
        }),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("rows[0]"), "{body}");

    // Levels view: Warehouse (InventoryView) sees below-min first.
    let (status, body) = call(
        &edge,
        Method::GET,
        "/inventory/min-max-levels",
        serde_json::json!(null),
        Some(warehouse),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value[0]["sku"], "BM-REGAL-1G");
    assert_eq!(value[0]["status"], "below_min");
    assert_eq!(value[0]["needs_reorder"], true);
    assert_eq!(value[0]["supply"], "2");
    let (status, _) = call(
        &edge,
        Method::GET,
        "/inventory/min-max-levels",
        serde_json::json!(null),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // One discounted sale so both BI reports have a row.
    edge.checkout_as(
        sale_input(Some(dec("10"))),
        &MockTerminal::new(),
        Some(users.cashier.id()),
    )
    .await
    .unwrap();

    // Price exceptions: Cashier 403 (no ReportView), Manager 200
    // JSON + CSV; date+from combined is a 400.
    let (status, _) = call(
        &edge,
        Method::GET,
        "/bi/price-exceptions",
        serde_json::json!(null),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Price exceptions bucket by UTC calendar day (documented
    // in rp-reports::price_exceptions) while the handler's
    // default range is store-local today, so the default call
    // misses this evening's exception after 16:00 PST. Query
    // the UTC day explicitly; unifying report date semantics
    // is a separate change.
    let today_utc = Utc::now().date_naive();
    let (status, body) = call(
        &edge,
        Method::GET,
        &format!("/bi/price-exceptions?date={today_utc}"),
        serde_json::json!(null),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["count"], 1);
    assert_eq!(value["exceptions"][0]["cashier_name"], "Test Cashier");
    let (status, body) = call(
        &edge,
        Method::GET,
        &format!("/bi/price-exceptions?date={today_utc}&format=csv"),
        serde_json::json!(null),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.starts_with("created_at,doc_number,"), "{body}");
    assert!(body.contains("BM-REGAL-1G"), "{body}");
    let today = Utc::now().date_naive();
    let (status, _) = call(
        &edge,
        Method::GET,
        &format!("/bi/price-exceptions?date={today}&from={today}"),
        serde_json::json!(null),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Sales reports: Manager 200 with all four sections; the
    // walk-in sale is unassigned by rep and absent from top
    // customers; CSV carries the section column; months=0 is 400.
    let (status, body) = call(
        &edge,
        Method::GET,
        "/bi/sales-reports",
        serde_json::json!(null),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["by_rep"][0]["salesperson_name"], "Unassigned");
    assert_eq!(value["by_hour"].as_array().unwrap().len(), 24);
    assert_eq!(value["top_customers"].as_array().unwrap().len(), 0);
    let (status, body) = call(
        &edge,
        Method::GET,
        "/bi/sales-reports?format=csv",
        serde_json::json!(null),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("by_rep,"), "{body}");
    assert!(body.contains("lapsed_customers,"), "{body}");
    let (status, _) = call(
        &edge,
        Method::GET,
        "/bi/sales-reports?months=0",
        serde_json::json!(null),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &edge,
        Method::GET,
        "/bi/sales-reports",
        serde_json::json!(null),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
