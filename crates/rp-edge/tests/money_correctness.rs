//! Money-correctness fixes (backend audit):
//!
//! (1) Repeat returns: prior returns are netted via the
//!     `original_transaction_id` link (migration `0041`) — a
//!     second full return is rejected, partial + partial up to
//!     the sold quantity is fine, duplicate lines in one
//!     request cannot sum past it, and cumulative card refunds
//!     never exceed the original card payment.
//! (2) Bill-pay orphan auth: AR posting + idempotency record
//!     are one transaction after authorization; losing a
//!     same-key race voids the loser's authorization and
//!     replays the winner instead of double-posting.
//! (3) Gift-card tender auto-approved any amount with no
//!     ledger: checkout, layaway deposit and order deposit all
//!     reject it server-side now.
//! (4) A failed auto-void during checkout rollback is recorded
//!     as a `void_failed` audit row, not swallowed.
//! (5) Below-cost manual discounts are enforced server-side:
//!     a Cashier is rejected, a Manager is allowed, and
//!     understating the entered cost does not slip the gate.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{ArLedgerEntry, Customer, Organization, Product, Store, Transaction};
use rp_domain::{Currency, Money};
use rp_edge::{
    Edge, EdgeConfig, EdgeError, MockTerminal, PaymentError, PaymentProvider, PaymentRequest,
    PaymentResult, PaymentStatus, ReturnLineInput, SaleInput, SaleLineInput, TenderInput,
    TenderKind,
};
use rp_portal::BillPayIntent;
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
const CUSTOMER_ID: u128 = 0x4001;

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
            category: None,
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

fn sale_line(qty: &str, unit_price: &str, unit_cost: &str) -> SaleLineInput {
    SaleLineInput {
        product_id: Uuid::from_u128(PRODUCT_ID),
        sku: "BM-REGAL-1G".to_string(),
        description: "Regal Select Interior Gallon".to_string(),
        qty: dec(qty),
        uom: "gal".to_string(),
        unit_price: money(unit_price),
        unit_cost: money(unit_cost),
        list_unit_price: None,
        manual_discount_pct: None,
        manual_discount_reason: None,
        manual_unit_price: None,
        prompt_answers: Vec::new(),
    }
}

fn sale_input(lines: Vec<SaleLineInput>, tenders: Vec<TenderInput>) -> SaleInput {
    SaleInput {
        salesperson_id: None,
        customer_id: None,
        job_id: None,
        lines,
        tenders,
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

fn tender(kind: TenderKind, amount: Option<&str>) -> TenderInput {
    TenderInput {
        kind,
        amount: amount.map(money),
        reference: None,
    }
}

fn return_line(qty: &str) -> ReturnLineInput {
    ReturnLineInput {
        product_id: Uuid::from_u128(PRODUCT_ID),
        qty: dec(qty),
    }
}

async fn reason_code(edge: &Edge) -> Uuid {
    edge.list_return_reason_codes(false).await.unwrap()[0].id
}

// --- (1) repeat returns ---------------------------------------------------

#[tokio::test]
async fn repeat_returns_are_netted_against_the_original_sale() {
    let (edge, _users) = seeded_edge().await;
    let reason = reason_code(&edge).await;
    let sale = edge
        .checkout(
            sale_input(
                vec![sale_line("2", "100.0000", "50.0000")],
                vec![tender(TenderKind::Cash, None)],
            ),
            &MockTerminal::new(),
        )
        .await
        .unwrap();

    // Partial + partial up to the sold quantity is fine.
    let first = edge
        .record_return(sale.transaction_id, vec![return_line("1")], Some(reason))
        .await
        .unwrap();
    // The return is stamped with its original sale (0041), and
    // the sync payload carries the link.
    assert_eq!(
        rp_db::get_transaction_original_transaction_id(edge.pool(), first.transaction_id)
            .await
            .unwrap(),
        Some(sale.transaction_id)
    );
    let payload: String = sqlx::query_scalar(
        "SELECT payload_json FROM sync_outbox WHERE aggregate_id = $1 AND aggregate_type = 'transaction'",
    )
    .bind(first.transaction_id.to_string())
    .fetch_one(edge.pool())
    .await
    .unwrap();
    assert!(
        payload.contains(&format!(
            "\"original_transaction_id\":\"{}\"",
            sale.transaction_id
        )),
        "sync payload carries the original link: {payload}"
    );
    edge.record_return(sale.transaction_id, vec![return_line("1")], Some(reason))
        .await
        .unwrap();

    // Everything is back: any further return is rejected, even
    // though 1 <= the original line quantity on its own.
    let err = edge
        .record_return(sale.transaction_id, vec![return_line("1")], Some(reason))
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("already returned"),
        "repeat return rejected: {err}"
    );

    // A second full return of a fully returned sale, and
    // duplicate lines in one request summing past the sold
    // quantity, are both rejected.
    let sale2 = edge
        .checkout(
            sale_input(
                vec![sale_line("1", "100.0000", "50.0000")],
                vec![tender(TenderKind::Cash, None)],
            ),
            &MockTerminal::new(),
        )
        .await
        .unwrap();
    assert!(
        edge.record_return(
            sale2.transaction_id,
            vec![return_line("1"), return_line("1")],
            Some(reason),
        )
        .await
        .is_err(),
        "duplicate lines summing past sold qty rejected"
    );
    edge.record_return(sale2.transaction_id, vec![return_line("1")], Some(reason))
        .await
        .unwrap();
    assert!(
        edge.record_return(sale2.transaction_id, vec![return_line("1")], Some(reason))
            .await
            .is_err(),
        "second full return rejected"
    );
}

#[tokio::test]
async fn cumulative_card_refunds_never_exceed_the_original_card_payment() {
    let (edge, _users) = seeded_edge().await;
    let reason = reason_code(&edge).await;
    let provider = MockTerminal::new();
    // Split tender: 50.00 on card (+ 3% surcharge = 51.50
    // charged), the rest cash. Total for 2 gal is 216.1088.
    let sale = edge
        .checkout(
            sale_input(
                vec![sale_line("2", "100.0000", "50.0000")],
                vec![
                    tender(TenderKind::Card, Some("50.0000")),
                    tender(TenderKind::Cash, None),
                ],
            ),
            &provider,
        )
        .await
        .unwrap();

    // First partial return (108.0544 of value) refunds the
    // whole card payment and no more.
    let first = edge
        .record_return_with_provider(
            sale.transaction_id,
            vec![return_line("1")],
            Some(reason),
            &provider,
            None,
        )
        .await
        .unwrap();
    assert_eq!(first.payments.len(), 1);
    assert_eq!(first.payments[0].amount, money("51.5000"));

    // Second partial return: the card capacity is exhausted, so
    // no second card refund is issued (the cash portion is the
    // till's to hand back). Before the fix this refunded
    // another 51.50 against the same 51.50 payment.
    let second = edge
        .record_return_with_provider(
            sale.transaction_id,
            vec![return_line("1")],
            Some(reason),
            &provider,
            None,
        )
        .await
        .unwrap();
    assert!(
        second.payments.is_empty(),
        "no over-refund past the original card payment: {:?}",
        second.payments
    );
}

// --- (3) gift-card tender ---------------------------------------------------

#[tokio::test]
async fn gift_card_tender_is_rejected_everywhere_money_is_taken() {
    let (edge, _users) = seeded_edge().await;

    let err = edge
        .checkout(
            sale_input(
                vec![sale_line("1", "100.0000", "50.0000")],
                vec![tender(TenderKind::GiftCard, None)],
            ),
            &MockTerminal::new(),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("gift-card"), "{err}");

    let err = edge
        .record_layaway(
            sale_input(vec![sale_line("1", "100.0000", "50.0000")], vec![]),
            tender(TenderKind::GiftCard, Some("10.0000")),
            &MockTerminal::new(),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("gift-card"), "{err}");

    // Order deposit against an open special order.
    let order_id = Uuid::now_v7();
    let now = Utc::now();
    rp_db::insert_transaction(
        edge.pool(),
        &Transaction {
            id: order_id,
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            till_session_id: None,
            doc_number: "TX-ORDER-1".to_string(),
            doc_type: "order".to_string(),
            status: "open".to_string(),
            customer_id: None,
            job_id: None,
            po_number: None,
            job_name: None,
            salesperson_id: None,
            cashier_id: None,
            currency: "USD".to_string(),
            subtotal: dec("100.0000"),
            tax_total: dec("0"),
            eco_fee_total: dec("0"),
            pos_fee_total: dec("0"),
            grand_total: dec("100.0000"),
            deposit_paid: dec("0"),
            fulfillment_mode: "pickup".to_string(),
            scheduled_at: None,
            completed_at: None,
            created_at: now,
        },
    )
    .await
    .unwrap();
    let err = edge
        .take_order_deposit(
            order_id,
            dec("10.0000"),
            TenderKind::GiftCard,
            None,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("gift-card"), "{err}");
    // Nothing was recorded for any of the three attempts.
    assert_eq!(edge.pending_outbox_count().await.unwrap(), 0);
}

// --- (5) below-cost manual discount ----------------------------------------

#[tokio::test]
async fn below_cost_manual_discount_requires_manager_or_admin() {
    let (edge, users) = seeded_edge().await;
    let provider = MockTerminal::new();

    let discounted = |unit_price: &str, unit_cost: &str, pct: Option<&str>| {
        let mut line = sale_line("1", unit_price, unit_cost);
        line.list_unit_price = Some(money("100.0000"));
        line.manual_discount_pct = pct.map(dec);
        sale_input(vec![line], vec![tender(TenderKind::Cash, None)])
    };

    // Cashier, 60% manual discount to 40.00 against 50.00 cost.
    let err = edge
        .checkout_as(
            discounted("40.0000", "50.0000", Some("60")),
            &provider,
            Some(users.cashier.id()),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, EdgeError::Forbidden(_)), "{err}");
    assert!(err.to_string().contains("below cost"), "{err}");

    // Understating the entered cost does not slip the gate:
    // the product's stored standard cost (50.00) governs.
    let err = edge
        .checkout_as(
            discounted("40.0000", "10.0000", Some("60")),
            &provider,
            Some(users.cashier.id()),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, EdgeError::Forbidden(_)), "{err}");

    // No signed-in cashier at all also fails closed.
    assert!(
        edge.checkout(discounted("40.0000", "50.0000", Some("60")), &provider)
            .await
            .is_err()
    );

    // Manager may sell below cost with a manual discount.
    edge.checkout_as(
        discounted("40.0000", "50.0000", Some("60")),
        &provider,
        Some(users.manager.id()),
    )
    .await
    .unwrap();

    // Cashier manual discount that stays above cost is fine.
    edge.checkout_as(
        discounted("90.0000", "50.0000", Some("10")),
        &provider,
        Some(users.cashier.id()),
    )
    .await
    .unwrap();

    // Scope: a below-cost price with NO manual discount
    // reported (matrix/promo/configured pricing) is not gated.
    edge.checkout_as(
        discounted("40.0000", "50.0000", None),
        &provider,
        Some(users.cashier.id()),
    )
    .await
    .unwrap();
}

// --- (4) void-failure audit --------------------------------------------------

/// Approves the first authorization, errors the second, and
/// fails every void — the split-tender rollback path.
#[derive(Default)]
struct VoidFailsProvider {
    authorizations: Mutex<u32>,
}

impl PaymentProvider for VoidFailsProvider {
    fn name(&self) -> &'static str {
        "void-fails"
    }

    fn authorize<'a>(
        &'a self,
        req: &'a PaymentRequest,
    ) -> Pin<Box<dyn Future<Output = Result<PaymentResult, PaymentError>> + Send + 'a>> {
        let n = {
            let mut count = self.authorizations.lock().unwrap();
            *count += 1;
            *count
        };
        let amount = req.amount;
        let surcharge = req.surcharge;
        let tender = req.tender;
        Box::pin(async move {
            if n == 1 {
                Ok(PaymentResult {
                    status: PaymentStatus::Approved,
                    authorization: Some("AUTH1".to_string()),
                    reference: "card_1".to_string(),
                    amount,
                    surcharge,
                    tender,
                })
            } else {
                Err(PaymentError::ProviderUnavailable(
                    "terminal offline".to_string(),
                ))
            }
        })
    }

    fn void<'a>(
        &'a self,
        _transaction_ref: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<PaymentResult, PaymentError>> + Send + 'a>> {
        Box::pin(async {
            Err(PaymentError::ProviderUnavailable(
                "void refused".to_string(),
            ))
        })
    }

    fn refund<'a>(
        &'a self,
        _transaction_ref: &'a str,
        _amount: Money,
    ) -> Pin<Box<dyn Future<Output = Result<PaymentResult, PaymentError>> + Send + 'a>> {
        Box::pin(async { Err(PaymentError::NotSupported("no refunds".to_string())) })
    }
}

#[tokio::test]
async fn failed_auto_void_is_recorded_in_the_audit_log() {
    let (edge, users) = seeded_edge().await;
    let provider = VoidFailsProvider::default();
    let err = edge
        .checkout_as(
            sale_input(
                vec![sale_line("2", "100.0000", "50.0000")],
                vec![
                    tender(TenderKind::Card, Some("50.0000")),
                    tender(TenderKind::Card, None),
                ],
            ),
            &provider,
            Some(users.cashier.id()),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("terminal offline"), "{err}");

    let rows = rp_db::list_audit_logs(
        edge.pool(),
        Uuid::from_u128(ORG_ID),
        &rp_db::AuditLogFilter {
            action: Some("void_failed".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "void failure is visible: {rows:?}");
    assert_eq!(rows[0].entity_type, "payment");
    assert_eq!(rows[0].entity_id, "card_1");
    assert_eq!(rows[0].actor_user_id, users.cashier.id());
    let after = rows[0].after_json.clone().unwrap();
    assert_eq!(after["context"], "checkout");
    assert!(
        after["error"].as_str().unwrap().contains("void refused"),
        "{after}"
    );
}

// --- (2) bill-pay race / orphan auth ----------------------------------------

/// Approves after a delay (so two same-key requests both pass
/// the replay check and both authorize) and records voids.
#[derive(Default)]
struct SlowApproveProvider {
    authorizations: Mutex<u32>,
    voids: Mutex<Vec<String>>,
}

impl PaymentProvider for SlowApproveProvider {
    fn name(&self) -> &'static str {
        "slow-approve"
    }

    fn authorize<'a>(
        &'a self,
        req: &'a PaymentRequest,
    ) -> Pin<Box<dyn Future<Output = Result<PaymentResult, PaymentError>> + Send + 'a>> {
        let n = {
            let mut count = self.authorizations.lock().unwrap();
            *count += 1;
            *count
        };
        let amount = req.amount;
        let tender = req.tender;
        Box::pin(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            Ok(PaymentResult {
                status: PaymentStatus::Approved,
                authorization: Some(format!("AUTH{n}")),
                reference: format!("billpay_{n}"),
                amount,
                surcharge: Money::zero(Currency::Usd),
                tender,
            })
        })
    }

    fn void<'a>(
        &'a self,
        transaction_ref: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<PaymentResult, PaymentError>> + Send + 'a>> {
        let reference = transaction_ref.to_string();
        self.voids.lock().unwrap().push(reference.clone());
        Box::pin(async move {
            Ok(PaymentResult {
                status: PaymentStatus::Voided,
                authorization: None,
                reference,
                amount: Money::zero(Currency::Usd),
                surcharge: Money::zero(Currency::Usd),
                tender: TenderKind::Card,
            })
        })
    }

    fn refund<'a>(
        &'a self,
        _transaction_ref: &'a str,
        _amount: Money,
    ) -> Pin<Box<dyn Future<Output = Result<PaymentResult, PaymentError>> + Send + 'a>> {
        Box::pin(async { Err(PaymentError::NotSupported("no refunds".to_string())) })
    }
}

fn portal_customer(id: Uuid) -> Customer {
    Customer {
        id,
        org_id: Uuid::from_u128(ORG_ID),
        account_number: "C-PORTAL".to_string(),
        customer_type: "contractor".to_string(),
        company_name: Some("Portal Painting".to_string()),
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
        terms_days: None,
        finance_rate_pct_monthly: None,
        credit_hold: false,
        require_po_number: false,
        require_job_name: false,
        portal_enabled: true,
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
    }
}

#[tokio::test]
async fn concurrent_bill_pay_same_key_posts_once_and_voids_the_loser() {
    let (edge, _users) = seeded_edge().await;
    let edge = Arc::new(edge);
    let customer_id = Uuid::from_u128(CUSTOMER_ID);
    rp_db::insert_customer(edge.pool(), &portal_customer(customer_id))
        .await
        .unwrap();
    rp_db::insert_ar_entry(
        edge.pool(),
        &ArLedgerEntry {
            id: Uuid::now_v7(),
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            customer_id,
            job_id: None,
            entry_type: "charge".to_string(),
            reference_type: "transaction".to_string(),
            reference_id: Uuid::now_v7(),
            amount: dec("400.0000"),
            due_date: None,
            statement_id: None,
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    let provider = Arc::new(SlowApproveProvider::default());
    edge.set_payment_provider(provider.clone());

    let intent = || BillPayIntent {
        customer_id,
        amount: money("150.0000"),
        method: "card".to_string(),
        idempotency_key: "billpay-race".to_string(),
    };
    let (a, b) = tokio::join!(
        edge.portal_pay_bill(intent()),
        edge.portal_pay_bill(intent())
    );
    let a = a.unwrap();
    let b = b.unwrap();

    // One posted, one replayed the winner; same payment entry.
    assert_ne!(a.replayed, b.replayed, "exactly one winner: {a:?} {b:?}");
    assert_eq!(a.payment_entry_id, b.payment_entry_id);
    // AR credited exactly once.
    assert_eq!(
        edge.open_balance_for(customer_id).await.unwrap(),
        money("250.0000")
    );
    // Both authorized; the loser's authorization was voided,
    // the winner's was not.
    assert_eq!(*provider.authorizations.lock().unwrap(), 2);
    let voids = provider.voids.lock().unwrap().clone();
    assert_eq!(voids.len(), 1, "loser voided exactly once: {voids:?}");
    let winner_ref = if a.replayed {
        &b.provider_reference
    } else {
        &a.provider_reference
    };
    assert_ne!(&voids[0], winner_ref);
}
