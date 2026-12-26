use super::*;
use chrono::{DateTime, NaiveDate, Utc};
use rp_domain::Currency;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::test_support::test_pool;
use chrono::TimeZone;
use rp_db::models::{
    Customer, InventoryLedgerEntry, Organization, PaymentRow, Product, Store, Transaction,
    TransactionLine, UserRow, Vendor,
};
use std::str::FromStr;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
}

const ORG: u128 = 0x2000;
const STORE: u128 = 0x1000;
const DEPT_A: u128 = 0xa1;
const DEPT_B: u128 = 0xa2;
const VENDOR: u128 = 0xb1;
const CLERK: u128 = 0xc1;
const CUSTOMER: u128 = 0xd1;
const P1: u128 = 0xe1;
const P2: u128 = 0xe2;
const P3: u128 = 0xe3;

fn product(
    id: u128,
    dept: u128,
    vendor: Option<u128>,
    category: Option<&str>,
    cost: &str,
) -> Product {
    Product {
        id: Uuid::from_u128(id),
        org_id: Uuid::from_u128(ORG),
        sku: format!("SKU-{id:x}"),
        manufacturer_code: None,
        name: format!("Product {id:x}"),
        department_id: Uuid::from_u128(dept),
        class_id: None,
        product_line_id: None,
        primary_vendor_id: vendor.map(Uuid::from_u128),
        product_type: "stock".to_string(),
        base_uom: "ea".to_string(),
        list_price: dec("100.0000"),
        standard_cost: dec(cost),
        avg_cost: dec(cost),
        msrp: None,
        map: None,
        min_margin_pct: None,
        sheen: None,
        paint_base_code: None,
        container_volume_ml: None,
        eco_fee_category: None,
        tax_class_id: Uuid::now_v7(),
        prompt_template_id: None,
        upc: None,
        category: category.map(str::to_string),
        line_code: None,
        color_name: None,
        size_code: None,
        source_metadata: None,
        is_active: true,
        merged_into: None,
        merged_at: None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn seed_tx(
    pool: &rp_db::AnyPool,
    doc: &str,
    doc_type: &str,
    status: &str,
    created_at: DateTime<Utc>,
    subtotal: &str,
    grand_total: &str,
    clerk: Option<u128>,
    customer: Option<u128>,
    deposit_paid: &str,
    lines: &[(u128, &str, &str, &str)], // product, qty, unit price, unit cost
) -> Uuid {
    let tx_id = Uuid::now_v7();
    rp_db::insert_transaction(
        pool,
        &Transaction {
            id: tx_id,
            org_id: Uuid::from_u128(ORG),
            store_id: Uuid::from_u128(STORE),
            till_session_id: None,
            doc_number: doc.to_string(),
            doc_type: doc_type.to_string(),
            status: status.to_string(),
            customer_id: customer.map(Uuid::from_u128),
            job_id: None,
            po_number: None,
            job_name: None,
            salesperson_id: None,
            cashier_id: clerk.map(Uuid::from_u128),
            currency: "CAD".to_string(),
            subtotal: dec(subtotal),
            tax_total: dec(grand_total) - dec(subtotal),
            eco_fee_total: Decimal::ZERO,
            pos_fee_total: Decimal::ZERO,
            grand_total: dec(grand_total),
            deposit_paid: dec(deposit_paid),
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: (status == "completed").then_some(created_at),
            created_at,
        },
    )
    .await
    .unwrap();
    for (index, (product_id, qty, unit_price, unit_cost)) in lines.iter().enumerate() {
        rp_db::insert_transaction_line(
            pool,
            &TransactionLine {
                id: Uuid::now_v7(),
                transaction_id: tx_id,
                line_no: (index + 1) as i32,
                product_id: Uuid::from_u128(*product_id),
                description: "line".to_string(),
                qty: dec(qty),
                uom_code: "ea".to_string(),
                unit_price: dec(unit_price),
                base_unit_cost: dec(unit_cost),
                tint_unit_cost: Decimal::ZERO,
                discount_amount: Decimal::ZERO,
                tax_amount: Decimal::ZERO,
                eco_fee_amount: Decimal::ZERO,
                line_total: dec(qty) * dec(unit_price),
                tint_formula_id: None,
                prompts_json: serde_json::json!({}),
                vertical_spec_json: serde_json::json!({}),
                linked_po_line_id: None,
                fulfilled_qty: Decimal::ZERO,
            },
        )
        .await
        .unwrap();
    }
    tx_id
}

async fn seed() -> rp_db::AnyPool {
    let pool = test_pool().await;
    rp_db::insert_organization(
        &pool,
        &Organization {
            id: Uuid::from_u128(ORG),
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
        &pool,
        &Store {
            id: Uuid::from_u128(STORE),
            org_id: Uuid::from_u128(ORG),
            code: "MAIN".to_string(),
            name: "Main".to_string(),
            country_code: "CA".to_string(),
            region_code: "BC".to_string(),
            postal_code: "V6B 1A1".to_string(),
            currency: "CAD".to_string(),
            tax_zone_id: Uuid::now_v7(),
            timezone: "America/Vancouver".to_string(),
            is_warehouse: false,
        },
    )
    .await
    .unwrap();
    rp_db::insert_vendor(
        &pool,
        &Vendor {
            id: Uuid::from_u128(VENDOR),
            org_id: Uuid::from_u128(ORG),
            name: "BENNETT".to_string(),
            display_name: Some("Bennett".to_string()),
            contact_name: None,
            email: None,
            phone: None,
            edi_enabled: false,
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    rp_db::insert_user(
        &pool,
        &UserRow {
            id: Uuid::from_u128(CLERK),
            org_id: Uuid::from_u128(ORG),
            email: "clerk@example.invalid".to_string(),
            display_name: "Casey Clerk".to_string(),
            password_hash: None,
            oidc_subject: None,
            counter_pin_hash: None,
            badge_token_hash: None,
            role_id: Uuid::now_v7(),
            portal_customer_id: None,
            active: true,
        },
    )
    .await
    .unwrap();
    rp_db::insert_customer(
        &pool,
        &Customer {
            id: Uuid::from_u128(CUSTOMER),
            org_id: Uuid::from_u128(ORG),
            account_number: "CUST-1".to_string(),
            customer_type: "contractor".to_string(),
            company_name: Some("Cust One Painting".to_string()),
            first_name: None,
            last_name: None,
            email: None,
            phone: None,
            price_level_id: None,
            salesperson_id: None,
            tax_exempt_cert: None,
            tax_exempt_expires: None,
            charge_enabled: true,
            credit_limit: dec("5000"),
            payment_terms: "NET30".to_string(),
            terms_days: Some(30),
            finance_rate_pct_monthly: None,
            credit_hold: false,
            require_po_number: false,
            require_job_name: false,
            portal_enabled: false,
            address_line1: None,
            address_line2: None,
            city: None,
            province: None,
            postal_code: None,
            notes: None,
            ship_to_name: None,
            ship_to_address_line1: None,
            ship_to_address_line2: None,
            ship_to_city: None,
            ship_to_province: None,
            ship_to_postal_code: None,
            ship_to_phone: None,
            ship_to_instructions: None,
            tax_exempt_group_id: None,
            merged_into: None,
            merged_at: None,
        },
    )
    .await
    .unwrap();
    for p in [
        product(P1, DEPT_A, Some(VENDOR), Some("INTERIOR"), "40.0000"),
        product(P2, DEPT_B, None, None, "10.0000"),
        product(P3, DEPT_A, Some(VENDOR), Some("EXTERIOR"), "25.0000"),
    ] {
        rp_db::insert_product(&pool, &p).await.unwrap();
    }
    // Sale 1: Dec 10 noon Vancouver (20:00 UTC).
    seed_tx(
        &pool,
        "TX-1",
        "sale",
        "completed",
        at(2026, 12, 10, 20),
        "230.0000",
        "230.0000",
        Some(CLERK),
        Some(CUSTOMER),
        "0",
        &[
            (P1, "2", "100.0000", "40.0000"),
            (P2, "1", "30.0000", "10.0000"),
        ],
    )
    .await;
    // Sale 2: Dec 11 04:00 UTC is still Dec 10 in Vancouver.
    seed_tx(
        &pool,
        "TX-2",
        "sale",
        "completed",
        at(2026, 12, 11, 4),
        "50.0000",
        "50.0000",
        None,
        None,
        "0",
        &[(P3, "1", "50.0000", "25.0000")],
    )
    .await;
    // Return of one P1, reason DAMAGED.
    let return_id = seed_tx(
        &pool,
        "TX-3",
        "return",
        "completed",
        at(2026, 12, 12, 20),
        "-100.0000",
        "-112.0000",
        Some(CLERK),
        Some(CUSTOMER),
        "0",
        &[(P1, "-1", "100.0000", "40.0000")],
    )
    .await;
    rp_db::ensure_default_return_reason_codes(&pool, Uuid::from_u128(ORG))
        .await
        .unwrap();
    let damaged = rp_db::list_return_reason_codes(&pool, Uuid::from_u128(ORG), true)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.code == "DAMAGED")
        .unwrap();
    rp_db::set_transaction_return_reason_code(&pool, return_id, damaged.id)
        .await
        .unwrap();
    pool
}

#[tokio::test]
async fn breakdown_dimensions_net_returns_and_bucket_store_local_days() {
    let pool = seed().await;
    let (org, store) = (Uuid::from_u128(ORG), Uuid::from_u128(STORE));
    let from = date(2026, 12, 1);
    let to = date(2026, 12, 31);

    let by_category = sales_breakdown_report(
        &pool,
        org,
        store,
        from,
        to,
        SalesDimension::Category,
        Currency::Cad,
    )
    .await
    .unwrap();
    assert_eq!(by_category.timezone, "America/Vancouver");
    let rows: Vec<(&str, Decimal, Decimal)> = by_category
        .rows
        .iter()
        .map(|r| (r.label.as_str(), r.revenue.amount(), r.margin.amount()))
        .collect();
    assert_eq!(
        rows,
        [
            ("INTERIOR", dec("100.0000"), dec("60.0000")),
            ("EXTERIOR", dec("50.0000"), dec("25.0000")),
            ("Uncategorized", dec("30.0000"), dec("20.0000")),
        ]
    );
    assert_eq!(by_category.total.revenue.amount(), dec("180.0000"));
    assert_eq!(by_category.total.cogs.amount(), dec("75.0000"));
    assert_eq!(by_category.total.margin.amount(), dec("105.0000"));
    assert_eq!(by_category.rows[0].margin_pct, Some(dec("60")));
    assert!(render_sales_breakdown_csv(&by_category).contains("TOTAL,TOTAL,"));

    for (dimension, expected) in [
        (
            SalesDimension::Vendor,
            vec![
                ("Bennett", dec("150.0000")),
                ("Unassigned vendor", dec("30.0000")),
            ],
        ),
        (
            SalesDimension::Clerk,
            vec![
                ("Casey Clerk", dec("130.0000")),
                ("Unassigned clerk", dec("50.0000")),
            ],
        ),
    ] {
        let report = sales_breakdown_report(&pool, org, store, from, to, dimension, Currency::Cad)
            .await
            .unwrap();
        let got: Vec<(&str, Decimal)> = report
            .rows
            .iter()
            .map(|r| (r.label.as_str(), r.revenue.amount()))
            .collect();
        assert_eq!(got, expected, "{dimension:?}");
        assert_eq!(report.total.revenue.amount(), dec("180.0000"));
    }
    let by_dept = sales_breakdown_report(
        &pool,
        org,
        store,
        from,
        to,
        SalesDimension::Department,
        Currency::Cad,
    )
    .await
    .unwrap();
    assert_eq!(by_dept.rows.len(), 2);
    assert_eq!(by_dept.rows[0].key, Uuid::from_u128(DEPT_A).to_string());
    assert_eq!(by_dept.rows[0].revenue.amount(), dec("150.0000"));

    // Store-local day: both sales are Dec 10 in Vancouver.
    let one_day = sales_breakdown_report(
        &pool,
        org,
        store,
        date(2026, 12, 10),
        date(2026, 12, 10),
        SalesDimension::Category,
        Currency::Cad,
    )
    .await
    .unwrap();
    assert_eq!(one_day.total.revenue.amount(), dec("280.0000"));

    // Margin view sorts by margin and refuses clerk/department.
    let margin = gross_margin_report(
        &pool,
        org,
        store,
        from,
        to,
        SalesDimension::Category,
        Currency::Cad,
    )
    .await
    .unwrap();
    assert_eq!(margin.rows[0].label, "INTERIOR");
    assert_eq!(margin.total.margin.amount(), dec("105.0000"));
    assert!(
        gross_margin_report(
            &pool,
            org,
            store,
            from,
            to,
            SalesDimension::Clerk,
            Currency::Cad,
        )
        .await
        .is_err()
    );
    assert!(render_gross_margin_csv(&margin).contains("INTERIOR"));
}

#[tokio::test]
async fn returns_by_reason_reconciles() {
    let pool = seed().await;
    let report = returns_by_reason_report(
        &pool,
        Uuid::from_u128(ORG),
        Uuid::from_u128(STORE),
        date(2026, 12, 1),
        date(2026, 12, 31),
        Currency::Cad,
    )
    .await
    .unwrap();
    assert_eq!(report.rows.len(), 1);
    let row = &report.rows[0];
    assert_eq!(row.reason_code, "DAMAGED");
    assert_eq!(row.clerk_name, "Casey Clerk");
    assert_eq!(row.return_count, 1);
    assert_eq!(row.qty, dec("1"));
    assert_eq!(row.amount.amount(), dec("100.0000"));
    assert_eq!(row.grand_amount.amount(), dec("112.0000"));
    assert_eq!(report.total.amount.amount(), dec("100.0000"));
    assert!(render_returns_by_reason_csv(&report).contains("TOTAL"));
}

#[tokio::test]
async fn open_documents_aging_buckets_and_balances() {
    let pool = seed().await;
    let layaway = seed_tx(
        &pool,
        "TX-L",
        "layaway",
        "open",
        at(2026, 12, 1, 20),
        "200.0000",
        "224.0000",
        Some(CLERK),
        Some(CUSTOMER),
        "50.0000",
        &[(P1, "2", "100.0000", "40.0000")],
    )
    .await;
    rp_db::insert_payment(
        &pool,
        &PaymentRow {
            id: Uuid::now_v7(),
            transaction_id: layaway,
            tender: "cash".to_string(),
            amount: dec("50.0000"),
            reference: "CASH".to_string(),
            authorization: None,
            created_at: at(2026, 12, 1, 20),
        },
    )
    .await
    .unwrap();
    rp_db::set_transaction_fulfilment_exec(
        &pool,
        layaway,
        Some(date(2027, 1, 15)),
        "open",
        None,
        None,
    )
    .await
    .unwrap();
    seed_tx(
        &pool,
        "TX-Q",
        "quote",
        "open",
        at(2026, 10, 1, 20),
        "100.0000",
        "100.0000",
        None,
        Some(CUSTOMER),
        "0",
        &[(P1, "1", "100.0000", "40.0000")],
    )
    .await;
    rp_db::insert_pos_hold(
        &pool,
        &rp_db::PosHoldRow {
            id: Uuid::now_v7(),
            store_id: Uuid::from_u128(STORE),
            cashier_id: Some(Uuid::from_u128(CLERK)),
            payload_json: serde_json::json!({
                "customer_id": Uuid::from_u128(CUSTOMER).to_string(),
                "lines": [{"qty": "2", "unit_price": {"amount": "10.0000", "currency": "Cad"}}]
            })
            .to_string(),
            created_at: at(2026, 12, 29, 20),
        },
    )
    .await
    .unwrap();

    let report = open_documents_aging_report(
        &pool,
        Uuid::from_u128(ORG),
        Uuid::from_u128(STORE),
        date(2026, 12, 31),
        Currency::Cad,
    )
    .await
    .unwrap();
    assert_eq!(report.total_count, 3);
    // Oldest first: quote (91d, 90+), layaway (30d, 8-30), hold (2d, 0-7).
    let kinds: Vec<(&str, i64, &str, Decimal)> = report
        .rows
        .iter()
        .map(|r| {
            (
                r.kind.as_str(),
                r.age_days,
                r.bucket.as_str(),
                r.balance_owing.amount(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("quote", 91, "90+", dec("100.0000")),
            ("layaway", 30, "8-30", dec("174.0000")),
            ("hold", 2, "0-7", dec("20.0000")),
        ]
    );
    assert_eq!(report.rows[1].deposits_applied.amount(), dec("50.0000"));
    assert_eq!(report.rows[1].expiry, Some(date(2027, 1, 15)));
    assert_eq!(report.rows[1].customer_name, "Cust One Painting");
    assert!(report.rows[2].total_is_estimate);
    assert_eq!(report.total_balance_owing.amount(), dec("294.0000"));
    assert_eq!(report.buckets.len(), 5);
    assert_eq!(report.buckets[4].balance_owing.amount(), dec("100.0000"));
    assert!(render_open_documents_csv(&report).contains("TOTAL"));
}

#[tokio::test]
async fn shrinkage_values_adjustments_at_cost_by_reason() {
    let pool = seed().await;
    let count_id = Uuid::now_v7();
    rp_db::insert_physical_count(
        &pool,
        &rp_db::models::PhysicalCount {
            id: count_id,
            store_id: Uuid::from_u128(STORE),
            status: "reconciled".to_string(),
            counted_at: Some(at(2026, 12, 15, 20)),
            created_at: at(2026, 12, 15, 18),
            name: None,
            filter_category: None,
            filter_line: None,
            filter_vendor_id: None,
        },
    )
    .await
    .unwrap();
    rp_db::insert_count_line(
        &pool,
        &rp_db::models::CountLine {
            id: Uuid::now_v7(),
            count_id,
            product_id: Uuid::from_u128(P1),
            counted_qty: dec("8"),
            system_qty: dec("10"),
            variance_qty: dec("-2"),
            unit_cost: dec("40.0000"),
            reason: Some("damaged".to_string()),
        },
    )
    .await
    .unwrap();
    for (reason_type, delta, cost, reference, day) in [
        ("count_adj", "-2", "40.0000", count_id, 15),
        ("damage_writeoff", "-1", "10.0000", Uuid::now_v7(), 16),
        ("sale", "-5", "40.0000", Uuid::now_v7(), 16),
    ] {
        rp_db::insert_inventory_delta(
            &pool,
            &InventoryLedgerEntry {
                id: Uuid::now_v7(),
                org_id: Uuid::from_u128(ORG),
                store_id: Uuid::from_u128(STORE),
                product_id: Uuid::from_u128(P1),
                lot_number: None,
                delta_on_hand: dec(delta),
                delta_committed: Decimal::ZERO,
                delta_on_order: Decimal::ZERO,
                delta_in_transit: Decimal::ZERO,
                unit_cost: dec(cost),
                reason_type: reason_type.to_string(),
                reference_id: reference,
                created_at: at(2026, 12, day, 20),
            },
        )
        .await
        .unwrap();
    }
    let report = shrinkage_report(
        &pool,
        Uuid::from_u128(ORG),
        Some(Uuid::from_u128(STORE)),
        date(2026, 12, 1),
        date(2026, 12, 31),
        Currency::Cad,
    )
    .await
    .unwrap();
    assert_eq!(report.rows.len(), 2);
    assert_eq!(report.rows[0].reason_type, "count_adj");
    assert_eq!(report.rows[0].reason, "damaged");
    assert_eq!(report.rows[0].value_at_cost.amount(), dec("-80.0000"));
    assert_eq!(report.rows[1].value_at_cost.amount(), dec("-10.0000"));
    assert_eq!(report.total.qty_delta, dec("-3"));
    assert_eq!(report.total.value_at_cost.amount(), dec("-90.0000"));
    assert!(render_shrinkage_csv(&report).contains("TOTAL"));
}
