//! Standard-reports edge tests: the mid-shift X read
//! (reconciliation + no state change) and BOPIS
//! authorize-then-persist voiding on persist failure.

use std::sync::Arc;

use chrono::Utc;
use rp_db::models::{Organization, PaymentRow, Product, Store, TillSession, Transaction};
use rp_domain::{Currency, Money};
use rp_edge::{Edge, EdgeConfig, MockTerminal};
use rp_portal::{BopisLine, BopisOrderRequest};
use rust_decimal::Decimal;
use std::str::FromStr;
use uuid::Uuid;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn money(s: &str) -> Money {
    Money::from_str_amount(s, Currency::Usd).unwrap()
}

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;
const PRODUCT_ID: u128 = 0x3000;
const CASHIER_ID: u128 = 0x4000;
const TILL_ID: u128 = 0x5000;

async fn test_edge() -> Edge {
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
    edge
}

#[allow(clippy::too_many_arguments)]
async fn seed_tx(
    edge: &Edge,
    doc: &str,
    doc_type: &str,
    status: &str,
    subtotal: &str,
    tax: &str,
    grand: &str,
    payments: &[(&str, &str)],
) {
    let tx_id = Uuid::now_v7();
    let now = Utc::now();
    rp_db::insert_transaction(
        edge.pool(),
        &Transaction {
            id: tx_id,
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            till_session_id: Some(Uuid::from_u128(TILL_ID)),
            doc_number: doc.to_string(),
            doc_type: doc_type.to_string(),
            status: status.to_string(),
            customer_id: None,
            job_id: None,
            po_number: None,
            job_name: None,
            salesperson_id: None,
            cashier_id: Some(Uuid::from_u128(CASHIER_ID)),
            currency: "USD".to_string(),
            subtotal: dec(subtotal),
            tax_total: dec(tax),
            eco_fee_total: Decimal::ZERO,
            pos_fee_total: Decimal::ZERO,
            grand_total: dec(grand),
            deposit_paid: Decimal::ZERO,
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: (status == "completed").then_some(now),
            created_at: now,
        },
    )
    .await
    .unwrap();
    for (tender, amount) in payments {
        rp_db::insert_payment(
            edge.pool(),
            &PaymentRow {
                id: Uuid::now_v7(),
                transaction_id: tx_id,
                tender: tender.to_string(),
                amount: dec(amount),
                reference: tender.to_uppercase(),
                authorization: None,
                created_at: now,
            },
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn x_report_reconciles_and_changes_no_state() {
    let edge = test_edge().await;
    rp_db::insert_till_session(
        edge.pool(),
        &TillSession {
            id: Uuid::from_u128(TILL_ID),
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            cashier_id: Uuid::from_u128(CASHIER_ID),
            opened_at: Utc::now(),
            closed_at: None,
            opening_float: dec("100.0000"),
            counted_cash: None,
            expected_cash: None,
            status: "open".to_string(),
        },
    )
    .await
    .unwrap();
    // Cash sale 112 (100 + 12 tax), e-transfer sale 56, cash
    // return -56, voided sale 224 (payments must not count).
    seed_tx(
        &edge,
        "TX-1",
        "sale",
        "completed",
        "100",
        "12",
        "112",
        &[("cash", "112")],
    )
    .await;
    seed_tx(
        &edge,
        "TX-2",
        "sale",
        "completed",
        "50",
        "6",
        "56",
        &[("etransfer", "56")],
    )
    .await;
    seed_tx(
        &edge,
        "TX-3",
        "return",
        "completed",
        "-50",
        "-6",
        "-56",
        &[("cash", "-56")],
    )
    .await;
    seed_tx(
        &edge,
        "TX-4",
        "sale",
        "voided",
        "200",
        "24",
        "224",
        &[("cash", "224")],
    )
    .await;
    // Payout 20 + petty in 10 / out 5 through the real paths.
    let codes = edge.list_payout_codes(false).await.unwrap();
    edge.record_payout(
        Uuid::from_u128(TILL_ID),
        codes[0].id,
        money("20.0000"),
        "Courier".to_string(),
        None,
        Uuid::from_u128(CASHIER_ID),
    )
    .await
    .unwrap();
    edge.record_petty_cash(
        Uuid::from_u128(TILL_ID),
        "in".to_string(),
        money("10.0000"),
        "safe top-up".to_string(),
        Uuid::from_u128(CASHIER_ID),
    )
    .await
    .unwrap();
    edge.record_petty_cash(
        Uuid::from_u128(TILL_ID),
        "out".to_string(),
        money("5.0000"),
        "tape".to_string(),
        Uuid::from_u128(CASHIER_ID),
    )
    .await
    .unwrap();

    let x = edge.x_report(Uuid::from_u128(TILL_ID)).await.unwrap();
    assert_eq!(x.status, "open");
    assert_eq!(x.sale_count, 2);
    assert_eq!(x.subtotal, money("150.0000"));
    assert_eq!(x.tax_total, money("18.0000"));
    assert_eq!(x.gross_sales, money("168.0000"));
    // Every tender kind, signed: cash 112 - 56, e-transfer 56.
    let tenders: Vec<(&str, u32, Decimal)> = x
        .tenders
        .iter()
        .map(|t| (t.tender.as_str(), t.count, t.total.amount()))
        .collect();
    assert_eq!(
        tenders,
        [
            ("cash", 2, dec("56.0000")),
            ("etransfer", 1, dec("56.0000"))
        ]
    );
    assert_eq!(x.return_count, 1);
    assert_eq!(x.return_total, money("-56.0000"));
    assert_eq!(x.cash_returns, money("-56.0000"));
    assert_eq!(x.void_count, 1);
    assert_eq!(x.void_total, money("224.0000"));
    assert_eq!(x.payout_count, 1);
    assert_eq!(x.total_payouts, money("20.0000"));
    // Expected: 100 float + 112 cash - 56 cash return + 10 - 20 - 5.
    assert_eq!(x.expected_cash, money("141.0000"));
    assert_eq!(
        x.expected_cash,
        edge.cash_on_hand(Uuid::from_u128(TILL_ID)).await.unwrap()
    );
    let csv = rp_edge::render_x_report_csv(&x);
    assert!(csv.contains("tender,TOTAL,3,112.0000"), "{csv}");
    assert!(csv.contains("metric,expected_cash,0,141.0000"), "{csv}");

    // No state change: till still open, a second read is
    // identical apart from the timestamp, and no closeout row.
    let again = edge.x_report(Uuid::from_u128(TILL_ID)).await.unwrap();
    assert_eq!(again.sale_count, x.sale_count);
    assert_eq!(again.expected_cash, x.expected_cash);
    let till = rp_db::get_till_session(edge.pool(), Uuid::from_u128(TILL_ID))
        .await
        .unwrap();
    assert_eq!(till.status, "open");
    assert!(till.closed_at.is_none());
    assert!(
        rp_db::get_till_closeout(edge.pool(), Uuid::from_u128(TILL_ID))
            .await
            .is_err(),
        "an X read writes no closeout"
    );
}

#[tokio::test]
async fn bopis_persist_failure_voids_the_authorization() {
    let edge = test_edge().await;
    let provider = Arc::new(MockTerminal::new());
    edge.set_payment_provider(provider.clone());
    // Force the persist to fail after authorization: the
    // bopis_orders insert is the last step of the transaction.
    sqlx::query("DROP TABLE bopis_orders")
        .execute(edge.pool())
        .await
        .unwrap();
    let result = edge
        .record_bopis_order(BopisOrderRequest {
            lines: vec![BopisLine {
                product_id: Uuid::from_u128(PRODUCT_ID),
                qty: dec("1"),
            }],
            pickup_name: "Dana Driver".to_string(),
            contact: "dana@example.invalid".to_string(),
            scheduled_at: Utc::now() + chrono::Duration::hours(4),
        })
        .await;
    assert!(result.is_err(), "persist failure surfaces as an error");
    assert_eq!(provider.calls().len(), 1, "card was authorized first");
    assert_eq!(
        provider.voided_refs(),
        ["mock_1".to_string()],
        "the orphan authorization is voided, not left live"
    );
    // And nothing persisted: no order transaction for the store.
    assert!(
        rp_db::list_transactions_for_store(edge.pool(), Uuid::from_u128(STORE_ID))
            .await
            .unwrap()
            .is_empty(),
        "the failed order rolled back"
    );
}
