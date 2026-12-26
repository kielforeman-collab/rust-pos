//! Contractor portal, mobile KPIs and BOPIS on the edge (Phase 5,
//! v0.6; spec §4 `contractor_portal_ecom`, §6.1 `/portal/v1`, §7
//! Phase 5).
//!
//! The Rust API the HTTP endpoints call — no HTTP here.
//!
//! * Portal (contractor-scoped, `portal_enabled` required on every
//!   call): invoices (the customer's transactions), statements,
//!   formula history, formula reorders and online bill pay.
//! * Bill pay: the amount is authorized through the configured
//!   `PaymentProvider` (mock in dev — no live payment API, no card
//!   data stored) and, only on approval, posted to AR with FIFO
//!   allocation — AR entry, allocations and the idempotency
//!   record in one transaction, with the authorization voided
//!   if posting fails (including losing a same-key race), so no
//!   orphan charge is left behind. The idempotency key makes a
//!   retried payment a no-op: the original payment record is
//!   returned and nothing is posted twice. No surcharge is
//!   applied to bill-pay in v0.6.
//! * Formula reorder: look up a stored formula and re-create the
//!   sale line for it — same base product, priced through the
//!   normal matrix-pricing path, with the line linked to the
//!   formula. Formula tracking only (Kiel, Nov 26 rescope): the
//!   POS never drives a tint machine.
//! * BOPIS: a public pickup order. Placing it authorizes the card
//!   (mock in dev), reserves stock (committed) and records the
//!   payment — voiding the authorization if persisting fails,
//!   like bill pay; the counter completes the pickup, which
//!   moves committed stock to sold and closes the order.
//! * Mobile KPIs: today's sales, open quotes/orders, total open
//!   AR, deliveries out — derived at read time, never stored.
//!
//! All money is [`Money`] — never floats.

use chrono::{DateTime, Utc};
use rp_db::DbError;
use rp_db::models::{
    BopisOrderRow, Customer, PortalPaymentRow, Product, StatementRow, Transaction, TransactionLine,
};
use rp_db::models::{InventoryLedgerEntry, PaymentRow, TintFormula};
use rp_domain::{Currency, Money};
use rp_payments::{MockTerminal, PaymentRequest, PaymentStatus, TenderKind};
use rp_portal::{
    BillPayIntent, BillPayResult, BopisOrderRequest, Fulfillment, MobileKpis, PortalError,
    ReorderRequest, require_portal_access, validate_bill_pay, validate_bopis_order,
    validate_reorder,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;
use crate::pricing::{PricingContext, price_lines, stored_line_factor};
use crate::types::SaleLineInput;

/// A portal customer view: the customer row plus the open AR
/// balance the portal shows next to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortalCustomerView {
    pub customer: Customer,
    pub open_balance: Money,
}

/// A portal formula reorder: the order created for the formula.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortalReorderResponse {
    pub order_id: Uuid,
    pub doc_number: String,
    pub formula_id: Uuid,
    pub fulfillment: String,
    pub grand_total: Money,
}

/// A BOPIS pickup order, as placed: the order plus the pickup
/// details the counter needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BopisOrderResponse {
    pub order_id: Uuid,
    pub doc_number: String,
    pub grand_total: Money,
    pub pickup_name: String,
    pub contact: String,
    pub scheduled_at: DateTime<Utc>,
    pub payment_reference: String,
}

/// A BOPIS order with its lines and pickup details, for the
/// storefront status lookup and the counter pickup screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BopisOrderView {
    pub order: Transaction,
    pub lines: Vec<TransactionLine>,
    pub pickup_name: String,
    pub contact: String,
}

/// One product on the public storefront catalog (audit S1).
/// Deliberately a stripped DTO, never the `Product` row: no
/// wholesale cost (`standard_cost` / `avg_cost`), no
/// `min_margin_pct`, no vendor/department ids, and no
/// `source_metadata` (the raw price-list columns can carry cost
/// fields). Only what a guest needs to browse and order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicCatalogProduct {
    pub id: Uuid,
    pub sku: String,
    pub manufacturer_code: Option<String>,
    pub name: String,
    pub base_uom: String,
    pub list_price: Decimal,
    pub msrp: Option<Decimal>,
    pub category: Option<String>,
    pub sheen: Option<String>,
    pub container_volume_ml: Option<i32>,
    pub is_active: bool,
}

impl From<&Product> for PublicCatalogProduct {
    fn from(p: &Product) -> Self {
        Self {
            id: p.id,
            sku: p.sku.clone(),
            manufacturer_code: p.manufacturer_code.clone(),
            name: p.name.clone(),
            base_uom: p.base_uom.clone(),
            list_price: p.list_price,
            msrp: p.msrp,
            category: p.category.clone(),
            sheen: p.sheen.clone(),
            container_volume_ml: p.container_volume_ml,
            is_active: p.is_active,
        }
    }
}

/// Default / maximum page size for `GET /catalog/products`.
pub const CATALOG_DEFAULT_LIMIT: usize = 500;
pub const CATALOG_MAX_LIMIT: usize = 1000;

/// Public BOPIS order header (audit S1): totals and status only —
/// no org/store/till/customer/job/salesperson/cashier ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicBopisOrderHeader {
    pub id: Uuid,
    pub doc_number: String,
    pub doc_type: String,
    pub status: String,
    pub currency: String,
    pub subtotal: Decimal,
    pub tax_total: Decimal,
    pub eco_fee_total: Decimal,
    pub grand_total: Decimal,
    pub fulfillment_mode: String,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// Public BOPIS order line (audit S1): no `base_unit_cost` /
/// `tint_unit_cost`, no prompt/vertical JSON, no formula or
/// linked-PO ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicBopisOrderLine {
    pub id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub description: String,
    pub qty: Decimal,
    pub uom_code: String,
    pub unit_price: Decimal,
    pub discount_amount: Decimal,
    pub tax_amount: Decimal,
    pub eco_fee_amount: Decimal,
    pub line_total: Decimal,
    pub fulfilled_qty: Decimal,
}

/// What the unauthenticated `GET /bopis/orders/{id}` returns
/// (audit S1): the stripped order + lines, and **no guest PII** —
/// `pickup_name` / `contact` are never serialized here. The
/// caller must present the contact used at checkout (see
/// [`Edge::public_bopis_order`]); the counter's staff-gated
/// pickup flow keeps the full [`BopisOrderView`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicBopisOrderView {
    pub order: PublicBopisOrderHeader,
    pub lines: Vec<PublicBopisOrderLine>,
}

impl From<&BopisOrderView> for PublicBopisOrderView {
    fn from(view: &BopisOrderView) -> Self {
        let o = &view.order;
        Self {
            order: PublicBopisOrderHeader {
                id: o.id,
                doc_number: o.doc_number.clone(),
                doc_type: o.doc_type.clone(),
                status: o.status.clone(),
                currency: o.currency.clone(),
                subtotal: o.subtotal,
                tax_total: o.tax_total,
                eco_fee_total: o.eco_fee_total,
                grand_total: o.grand_total,
                fulfillment_mode: o.fulfillment_mode.clone(),
                scheduled_at: o.scheduled_at,
                completed_at: o.completed_at,
                created_at: o.created_at,
            },
            lines: view
                .lines
                .iter()
                .map(|l| PublicBopisOrderLine {
                    id: l.id,
                    line_no: l.line_no,
                    product_id: l.product_id,
                    description: l.description.clone(),
                    qty: l.qty,
                    uom_code: l.uom_code.clone(),
                    unit_price: l.unit_price,
                    discount_amount: l.discount_amount,
                    tax_amount: l.tax_amount,
                    eco_fee_amount: l.eco_fee_amount,
                    line_total: l.line_total,
                    fulfilled_qty: l.fulfilled_qty,
                })
                .collect(),
        }
    }
}

/// Normalize a BOPIS contact for comparison: trim + lowercase;
/// phone-shaped contacts (no `@`) compare on digits only, so
/// `+1 (604) 555-0100` matches `16045550100`.
fn normalize_contact(contact: &str) -> String {
    let trimmed = contact.trim().to_ascii_lowercase();
    if trimmed.contains('@') {
        trimmed
    } else {
        let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 7 { digits } else { trimmed }
    }
}

/// Constant-time-ish equality for the contact check (lengths of
/// normalized contacts are not secret; content is compared
/// without early exit).
fn contact_matches(stored: &str, presented: &str) -> bool {
    let a = normalize_contact(stored);
    let b = normalize_contact(presented);
    if a.is_empty() || b.is_empty() || a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

fn next_doc_number(count: i64) -> String {
    format!("TX-{:06}", count + 1)
}

impl Edge {
    fn portal_provider(&self) -> Arc<dyn rp_payments::PaymentProvider> {
        match self.default_provider() {
            Some(provider) => provider,
            // No provider configured: the dev mock. Card data never
            // reaches a live API through this path.
            None => Arc::new(MockTerminal::new()),
        }
    }

    /// Load a customer and require portal access. Every portal
    /// call goes through here — disabling `portal_enabled` locks
    /// the contractor out immediately.
    pub async fn portal_customer(
        &self,
        customer_id: Uuid,
    ) -> Result<PortalCustomerView, EdgeError> {
        let customer = rp_db::get_customer(self.pool(), customer_id).await?;
        require_portal_access(customer.portal_enabled)?;
        let open_balance = self.open_balance_for(customer_id).await?;
        Ok(PortalCustomerView {
            customer,
            open_balance,
        })
    }

    /// The contractor's invoices: their transactions, newest
    /// first (completed sales and open orders alike).
    pub async fn portal_invoices(&self, customer_id: Uuid) -> Result<Vec<Transaction>, EdgeError> {
        self.portal_customer(customer_id).await?;
        Ok(rp_db::list_transactions_for_customer(self.pool(), customer_id).await?)
    }

    /// The contractor's frozen monthly statements, newest first.
    pub async fn portal_statements(
        &self,
        customer_id: Uuid,
    ) -> Result<Vec<StatementRow>, EdgeError> {
        self.portal_customer(customer_id).await?;
        Ok(rp_db::list_statements_for_customer(self.pool(), customer_id).await?)
    }

    /// The contractor's stored formulas (colour history), newest
    /// first — the list a reorder picks from.
    pub async fn portal_formulas(&self, customer_id: Uuid) -> Result<Vec<TintFormula>, EdgeError> {
        self.portal_customer(customer_id).await?;
        self.search_tint_formulas(None, Some(customer_id), None)
            .await
    }

    /// Past bill payments through the portal, newest first.
    pub async fn portal_payments(
        &self,
        customer_id: Uuid,
    ) -> Result<Vec<PortalPaymentRow>, EdgeError> {
        self.portal_customer(customer_id).await?;
        Ok(rp_db::list_portal_payments_for_customer(self.pool(), customer_id).await?)
    }

    /// Reorder a stored formula: re-create the sale line for it
    /// as an open order (pickup or delivery). The formula must
    /// belong to the contractor; the line is priced through the
    /// normal matrix-pricing path and linked to the formula.
    pub async fn portal_reorder(
        &self,
        req: ReorderRequest,
    ) -> Result<PortalReorderResponse, EdgeError> {
        validate_reorder(&req)?;
        self.portal_customer(req.customer_id).await?;
        let formula = rp_db::get_tint_formula(self.pool(), req.formula_id)
            .await
            .map_err(|_| {
                EdgeError::from(PortalError::FormulaNotFound(req.formula_id.to_string()))
            })?;
        if formula.customer_id != Some(req.customer_id) {
            return Err(EdgeError::from(PortalError::FormulaNotForCustomer));
        }
        let product = rp_db::get_product(self.pool(), formula.base_product_id).await?;
        let customer = rp_db::get_customer(self.pool(), req.customer_id).await?;
        let priced = self
            .price_order_lines(
                Some(req.customer_id),
                req.job_id,
                customer.price_level_id,
                &[formula_line(&formula, &product, req.qty, self.currency())],
            )
            .await?;
        let tx_id = Uuid::now_v7();
        let now = Utc::now();
        let doc_number = next_doc_number(
            rp_db::count_transactions_for_store(self.pool(), self.config().store_id).await?,
        );
        let mut db_tx = self.pool().begin().await.map_err(DbError::Sqlx)?;
        self.insert_order_tx(
            &mut db_tx,
            OrderTxParams {
                tx_id,
                doc_number: &doc_number,
                customer_id: Some(req.customer_id),
                job_id: req.job_id,
                priced: &priced,
                fulfillment_mode: req.fulfillment.as_str(),
                scheduled_at: None,
                now,
            },
        )
        .await?;
        // Link the single line to the formula being reordered.
        let line = &priced.lines[0];
        rp_db::insert_transaction_line(
            &mut *db_tx,
            &TransactionLine {
                id: Uuid::now_v7(),
                transaction_id: tx_id,
                line_no: 1,
                product_id: line.product_id,
                description: line.description.clone(),
                qty: line.qty,
                uom_code: line.uom.clone(),
                unit_price: line.unit_price.amount(),
                base_unit_cost: line.unit_cost.amount(),
                tint_unit_cost: Decimal::ZERO,
                discount_amount: Decimal::ZERO,
                tax_amount: line.tax_amount.amount(),
                eco_fee_amount: line.eco_fee_amount.amount(),
                line_total: line.line_total.amount(),
                tint_formula_id: Some(formula.id),
                prompts_json: serde_json::json!({
                    "color_code": formula.color_code_snapshot,
                    "color_name": formula.color_name_snapshot,
                    "sheen": formula.sheen,
                    "room_or_usage": formula.room_or_usage,
                }),
                vertical_spec_json: serde_json::json!({}),
                linked_po_line_id: None,
                fulfilled_qty: Decimal::ZERO,
            },
        )
        .await?;
        db_tx.commit().await.map_err(DbError::Sqlx)?;
        Ok(PortalReorderResponse {
            order_id: tx_id,
            doc_number,
            formula_id: formula.id,
            fulfillment: req.fulfillment.as_str().to_string(),
            grand_total: priced
                .subtotal
                .checked_add(priced.tax_total)?
                .checked_add(priced.eco_fee_total)?,
        })
    }

    /// Online bill pay: authorize through the payment provider
    /// (mock in dev), then post to AR with FIFO allocation. A
    /// retried idempotency key returns the original payment and
    /// posts nothing twice.
    pub async fn portal_pay_bill(&self, intent: BillPayIntent) -> Result<BillPayResult, EdgeError> {
        validate_bill_pay(&intent, self.currency())?;
        self.portal_customer(intent.customer_id).await?;
        if let Some(existing) =
            rp_db::get_portal_payment(self.pool(), &intent.idempotency_key).await?
        {
            // A key is one customer's payment: replaying another
            // customer's key must not return (or leak) theirs.
            if existing.customer_id != intent.customer_id {
                return Err(EdgeError::InvalidInput(
                    "idempotency key was already used for a different customer".to_string(),
                ));
            }
            let allocations =
                rp_db::list_allocations_for_payment(self.pool(), existing.payment_entry_id).await?;
            return Ok(BillPayResult {
                payment_entry_id: existing.payment_entry_id,
                customer_id: existing.customer_id,
                amount: Money::new(existing.amount, self.currency()),
                method: existing.method,
                provider_reference: existing.provider_reference,
                allocations: allocations
                    .iter()
                    .map(|a| (a.charge_entry_id, a.allocated_amount))
                    .collect(),
                replayed: true,
            });
        }
        let provider = self.portal_provider();
        let authorized = provider
            .authorize(&PaymentRequest {
                amount: intent.amount,
                idempotency_key: Uuid::now_v7(),
                tender: TenderKind::Card,
                surcharge: Money::zero(self.currency()),
            })
            .await
            .map_err(EdgeError::Payment)?;
        if authorized.status != PaymentStatus::Approved {
            return Err(EdgeError::PaymentDeclined(format!(
                "provider returned {:?} for bill payment {}",
                authorized.status, intent.idempotency_key
            )));
        }
        // Post AR + allocations + idempotency record in one
        // transaction. Any failure voids the authorization just
        // taken — the customer is never left with an orphan
        // charge and no AR credit. Losing a same-key race is
        // one such failure (the winner's record insert hits the
        // primary key first): void ours, then replay the
        // winner's payment exactly like a sequential retry.
        let posted = match self
            .post_ar_payment_with_portal_record(
                intent.customer_id,
                intent.amount,
                &intent.method,
                &intent.idempotency_key,
                &authorized.reference,
            )
            .await
        {
            Ok(posted) => posted,
            Err(err) => {
                self.void_authorized_cards(
                    provider.as_ref(),
                    std::slice::from_ref(&authorized.reference),
                    Some(intent.customer_id),
                    "portal_bill_pay",
                )
                .await;
                if let Ok(Some(existing)) =
                    rp_db::get_portal_payment(self.pool(), &intent.idempotency_key).await
                    && existing.customer_id == intent.customer_id
                {
                    let allocations =
                        rp_db::list_allocations_for_payment(self.pool(), existing.payment_entry_id)
                            .await?;
                    return Ok(BillPayResult {
                        payment_entry_id: existing.payment_entry_id,
                        customer_id: existing.customer_id,
                        amount: Money::new(existing.amount, self.currency()),
                        method: existing.method,
                        provider_reference: existing.provider_reference,
                        allocations: allocations
                            .iter()
                            .map(|a| (a.charge_entry_id, a.allocated_amount))
                            .collect(),
                        replayed: true,
                    });
                }
                return Err(err);
            }
        };
        Ok(BillPayResult {
            payment_entry_id: posted.payment_entry_id,
            customer_id: posted.customer_id,
            amount: posted.amount,
            method: posted.method,
            provider_reference: authorized.reference,
            allocations: posted.allocations,
            replayed: false,
        })
    }

    /// The public catalog the BOPIS storefront browses: active
    /// products for the org, by SKU, as stripped
    /// [`PublicCatalogProduct`] DTOs (audit S1 — never the full
    /// `Product` row with wholesale cost/margin/vendor fields).
    /// Paginated: `limit` is clamped to
    /// `1..=CATALOG_MAX_LIMIT` (default
    /// [`CATALOG_DEFAULT_LIMIT`] when `None`), `offset` defaults
    /// to 0. Callers page with `offset += limit` until a short
    /// page comes back.
    pub async fn catalog_products(
        &self,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<Vec<PublicCatalogProduct>, EdgeError> {
        let limit = limit
            .unwrap_or(CATALOG_DEFAULT_LIMIT)
            .clamp(1, CATALOG_MAX_LIMIT);
        let offset = offset.unwrap_or(0);
        let mut products = rp_db::list_products_for_org(self.pool(), self.config().org_id).await?;
        products.retain(|p| p.is_active);
        products.sort_by(|a, b| a.sku.cmp(&b.sku));
        Ok(products
            .iter()
            .skip(offset)
            .take(limit)
            .map(PublicCatalogProduct::from)
            .collect())
    }

    /// Place a BOPIS pickup order: price the lines, authorize the
    /// card (mock in dev), reserve the stock (committed) and
    /// record the payment. The order stays open until the counter
    /// completes the pickup.
    pub async fn record_bopis_order(
        &self,
        req: BopisOrderRequest,
    ) -> Result<BopisOrderResponse, EdgeError> {
        validate_bopis_order(&req)?;
        if req.scheduled_at <= Utc::now() {
            return Err(EdgeError::InvalidInput(
                "pickup slot must be in the future".to_string(),
            ));
        }
        let mut lines = Vec::with_capacity(req.lines.len());
        for line in &req.lines {
            let product = rp_db::get_product(self.pool(), line.product_id)
                .await
                .map_err(|_| {
                    EdgeError::from(PortalError::ProductNotFound(line.product_id.to_string()))
                })?;
            lines.push(SaleLineInput {
                product_id: product.id,
                sku: product.sku.clone(),
                description: product.name.clone(),
                qty: line.qty,
                uom: product.base_uom.clone(),
                unit_price: Money::new(product.list_price, self.currency()),
                unit_cost: Money::new(product.standard_cost, self.currency()),
                list_unit_price: None,
                manual_discount_pct: None,
                manual_discount_reason: None,
                manual_unit_price: None,
                prompt_answers: Vec::new(),
            });
        }
        let priced = self.price_order_lines(None, None, None, &lines).await?;
        let grand_total = priced
            .subtotal
            .checked_add(priced.tax_total)?
            .checked_add(priced.eco_fee_total)?;
        let provider = self.portal_provider();
        let authorized = provider
            .authorize(&PaymentRequest {
                amount: grand_total,
                idempotency_key: Uuid::now_v7(),
                tender: TenderKind::Card,
                surcharge: Money::zero(self.currency()),
            })
            .await
            .map_err(EdgeError::Payment)?;
        if authorized.status != PaymentStatus::Approved {
            return Err(EdgeError::PaymentDeclined(format!(
                "provider returned {:?} for BOPIS order",
                authorized.status
            )));
        }
        // Persist order + lines + stock reservation + payment in
        // one transaction. Any failure voids the authorization
        // just taken (the bill-pay pattern) — the guest is never
        // left with an orphan charge and no order; a void that
        // itself fails lands a `void_failed` audit row via
        // `void_authorized_cards`.
        let persist_result: Result<(Uuid, String), EdgeError> = async {
            let tx_id = Uuid::now_v7();
            let now = Utc::now();
            let doc_number = next_doc_number(
                rp_db::count_transactions_for_store(self.pool(), self.config().store_id).await?,
            );
            let mut db_tx = self.pool().begin().await.map_err(DbError::Sqlx)?;
            self.insert_order_tx(
                &mut db_tx,
                OrderTxParams {
                    tx_id,
                    doc_number: &doc_number,
                    customer_id: None,
                    job_id: None,
                    priced: &priced,
                    fulfillment_mode: Fulfillment::Pickup.as_str(),
                    scheduled_at: Some(req.scheduled_at),
                    now,
                },
            )
            .await?;
            for (index, line) in priced.lines.iter().enumerate() {
                rp_db::insert_transaction_line(
                    &mut *db_tx,
                    &TransactionLine {
                        id: Uuid::now_v7(),
                        transaction_id: tx_id,
                        line_no: (index + 1) as i32,
                        product_id: line.product_id,
                        description: line.description.clone(),
                        qty: line.qty,
                        uom_code: line.uom.clone(),
                        unit_price: line.unit_price.amount(),
                        base_unit_cost: line.unit_cost.amount(),
                        tint_unit_cost: Decimal::ZERO,
                        discount_amount: Decimal::ZERO,
                        tax_amount: line.tax_amount.amount(),
                        eco_fee_amount: line.eco_fee_amount.amount(),
                        line_total: line.line_total.amount(),
                        tint_formula_id: None,
                        prompts_json: serde_json::json!({}),
                        vertical_spec_json: serde_json::json!({}),
                        linked_po_line_id: None,
                        fulfilled_qty: Decimal::ZERO,
                    },
                )
                .await?;
            }
            // Reserve the stock: committed up, on-hand untouched until
            // pickup completes.
            for line in &priced.lines {
                let delta_id = Uuid::now_v7();
                rp_db::insert_inventory_delta(
                    &mut *db_tx,
                    &InventoryLedgerEntry {
                        id: delta_id,
                        org_id: self.config().org_id,
                        store_id: self.config().store_id,
                        product_id: line.product_id,
                        lot_number: None,
                        delta_on_hand: Decimal::ZERO,
                        delta_committed: line.qty,
                        delta_on_order: Decimal::ZERO,
                        delta_in_transit: Decimal::ZERO,
                        unit_cost: line.unit_cost.amount(),
                        reason_type: "order".to_string(),
                        reference_id: tx_id,
                        created_at: now,
                    },
                )
                .await?;
            }
            rp_db::insert_payment(
                &mut *db_tx,
                &PaymentRow {
                    id: Uuid::now_v7(),
                    transaction_id: tx_id,
                    tender: TenderKind::Card.as_str().to_string(),
                    amount: grand_total.amount(),
                    reference: authorized.reference.clone(),
                    authorization: authorized.authorization.clone(),
                    created_at: now,
                },
            )
            .await?;
            rp_db::insert_bopis_order(
                &mut *db_tx,
                &BopisOrderRow {
                    order_id: tx_id,
                    pickup_name: req.pickup_name.clone(),
                    contact: req.contact.clone(),
                    created_at: now,
                },
            )
            .await?;
            db_tx.commit().await.map_err(DbError::Sqlx)?;
            Ok((tx_id, doc_number))
        }
        .await;
        let (tx_id, doc_number) = match persist_result {
            Ok(persisted) => persisted,
            Err(err) => {
                self.void_authorized_cards(
                    provider.as_ref(),
                    std::slice::from_ref(&authorized.reference),
                    None,
                    "bopis_order",
                )
                .await;
                return Err(err);
            }
        };
        Ok(BopisOrderResponse {
            order_id: tx_id,
            doc_number,
            grand_total,
            pickup_name: req.pickup_name,
            contact: req.contact,
            scheduled_at: req.scheduled_at,
            payment_reference: authorized.reference,
        })
    }

    /// A BOPIS order with its lines and pickup details.
    pub async fn bopis_order(&self, order_id: Uuid) -> Result<BopisOrderView, EdgeError> {
        let order = rp_db::get_transaction(self.pool(), order_id)
            .await
            .map_err(|_| EdgeError::from(PortalError::OrderNotFound(order_id.to_string())))?;
        if order.doc_type != "order" || order.fulfillment_mode != "pickup" {
            return Err(EdgeError::from(PortalError::OrderNotPickup));
        }
        let lines = rp_db::list_transaction_lines(self.pool(), order_id).await?;
        let pickup = rp_db::get_bopis_order(self.pool(), order_id).await?;
        Ok(BopisOrderView {
            order,
            lines,
            pickup_name: pickup.pickup_name,
            contact: pickup.contact,
        })
    }

    /// Public BOPIS status lookup (audit S1): the caller must
    /// present the contact (email or phone) used at checkout.
    /// A missing/wrong contact answers exactly like an unknown
    /// order id, so the endpoint is not an oracle for which ids
    /// exist or whose they are. The response is the stripped
    /// [`PublicBopisOrderView`] — no line costs, no guest PII.
    pub async fn public_bopis_order(
        &self,
        order_id: Uuid,
        contact: &str,
    ) -> Result<PublicBopisOrderView, EdgeError> {
        let view = self.bopis_order(order_id).await?;
        if !contact_matches(&view.contact, contact) {
            return Err(EdgeError::from(PortalError::OrderNotFound(
                order_id.to_string(),
            )));
        }
        Ok(PublicBopisOrderView::from(&view))
    }

    /// Complete a BOPIS pickup at the counter: the stock moves
    /// from committed to sold (on-hand down, committed released),
    /// the lines are marked fulfilled and the order closes.
    /// Refuses when on-hand stock is short — the counter must
    /// resolve the shortage first, the order is not half-closed.
    pub async fn complete_bopis_pickup(&self, order_id: Uuid) -> Result<BopisOrderView, EdgeError> {
        let order = rp_db::get_transaction(self.pool(), order_id)
            .await
            .map_err(|_| EdgeError::from(PortalError::OrderNotFound(order_id.to_string())))?;
        if order.doc_type != "order" || order.fulfillment_mode != "pickup" {
            return Err(EdgeError::from(PortalError::OrderNotPickup));
        }
        if order.status == "completed" {
            return Err(EdgeError::from(PortalError::OrderAlreadyCompleted));
        }
        let lines = rp_db::list_transaction_lines(self.pool(), order_id).await?;
        // Slice 27: stock checks/deltas in BASE units.
        let mut line_base_qty: Vec<Decimal> = Vec::with_capacity(lines.len());
        for line in &lines {
            let factor = stored_line_factor(
                self.pool(),
                self.config().org_id,
                line.product_id,
                &line.uom_code,
            )
            .await?;
            let base_qty = line.qty * factor;
            let on_hand =
                rp_db::inventory_on_hand(self.pool(), self.config().store_id, line.product_id)
                    .await?;
            if on_hand < base_qty {
                return Err(EdgeError::from(PortalError::InsufficientStock(
                    line.description.clone(),
                    base_qty.to_string(),
                    on_hand.to_string(),
                )));
            }
            line_base_qty.push(base_qty);
        }
        let now = Utc::now();
        let mut db_tx = self.pool().begin().await.map_err(DbError::Sqlx)?;
        rp_db::complete_transaction(&mut *db_tx, order_id, now).await?;
        // Pickup collected: leaves the fulfilment queue (#21).
        sqlx::query(
            "UPDATE transactions SET fulfilment_state = 'fulfilled', fulfilled_at = $1 WHERE id = $2",
        )
        .bind(now.to_rfc3339())
        .bind(order_id.to_string())
        .execute(&mut *db_tx)
        .await
        .map_err(DbError::Sqlx)?;
        for (line, base_qty) in lines.iter().zip(&line_base_qty) {
            rp_db::set_transaction_line_fulfilled(&mut *db_tx, line.id, line.qty).await?;
            let delta_id = Uuid::now_v7();
            rp_db::insert_inventory_delta(
                &mut *db_tx,
                &InventoryLedgerEntry {
                    id: delta_id,
                    org_id: self.config().org_id,
                    store_id: self.config().store_id,
                    product_id: line.product_id,
                    lot_number: None,
                    delta_on_hand: -*base_qty,
                    delta_committed: -*base_qty,
                    delta_on_order: Decimal::ZERO,
                    delta_in_transit: Decimal::ZERO,
                    unit_cost: line.base_unit_cost,
                    reason_type: "sale".to_string(),
                    reference_id: order_id,
                    created_at: now,
                },
            )
            .await?;
        }
        db_tx.commit().await.map_err(DbError::Sqlx)?;
        self.bopis_order(order_id).await
    }

    /// Outside Sales KPIs: today's completed sales, open
    /// quotes/orders, total open AR and deliveries out now.
    /// Derived at read time from the edge ledger, never stored.
    /// "Today" is the store-local calendar day (the store row's
    /// IANA timezone, the same helper the reports bucket by).
    pub async fn mobile_kpis(&self, store_id: Uuid) -> Result<MobileKpis, EdgeError> {
        let (_timezone, tz) = rp_reports::store_timezone(self.pool(), store_id).await?;
        let today = rp_reports::local_today(tz);
        let date = today.to_string();
        let currency = self.currency();
        let (window_from, window_to) = rp_reports::local_date_range_utc(today, today, tz);
        let mut transactions = rp_db::list_transactions_for_store_filtered(
            self.pool(),
            store_id,
            &rp_db::TransactionFilter {
                created_from: Some(window_from),
                created_to: Some(window_to),
                status: Some("completed"),
                doc_types: &["sale"],
                ..Default::default()
            },
        )
        .await?;
        transactions.extend(
            rp_db::list_transactions_for_store_filtered(
                self.pool(),
                store_id,
                &rp_db::TransactionFilter {
                    status: Some("open"),
                    doc_types: &["quote", "order"],
                    ..Default::default()
                },
            )
            .await?,
        );
        let mut sales_today = Decimal::ZERO;
        let mut sales_today_count = 0i64;
        let mut open_quotes = 0i64;
        let mut open_orders = 0i64;
        for tx in &transactions {
            if tx.status == "completed"
                && tx.doc_type == "sale"
                && rp_reports::local_date(tx.created_at, tz) == today
            {
                sales_today += tx.grand_total;
                sales_today_count += 1;
            }
            if tx.status == "open" && tx.doc_type == "quote" {
                open_quotes += 1;
            }
            if tx.status == "open" && tx.doc_type == "order" {
                open_orders += 1;
            }
        }
        let charge_customers =
            rp_db::list_charge_customers(self.pool(), self.config().org_id).await?;
        let mut ar_open_total = Decimal::ZERO;
        for customer in &charge_customers {
            ar_open_total += self.open_balance_for(customer.id).await?.amount();
        }
        let board = rp_db::list_dispatch_board(self.pool(), store_id).await?;
        let deliveries_out_today = board
            .iter()
            .filter(|d| d.status == "out_for_delivery")
            .count() as i64;
        Ok(MobileKpis {
            date,
            sales_today: Money::new(sales_today, currency),
            sales_today_count,
            open_quotes,
            open_orders,
            ar_open_total: Money::new(ar_open_total, currency),
            deliveries_out_today,
        })
    }

    /// Price order lines through the normal matrix-pricing path
    /// (same as quotes: no till, no tenders, no inventory move).
    async fn price_order_lines(
        &self,
        customer_id: Option<Uuid>,
        job_id: Option<Uuid>,
        price_level_id: Option<Uuid>,
        lines: &[SaleLineInput],
    ) -> Result<crate::pricing::PricedSale, EdgeError> {
        let ctx = PricingContext::load(
            self.pool(),
            self.config().org_id,
            self.config().store_id,
            self.currency(),
        )
        .await;
        // Portal/BOPIS orders present no discount card and
        // answer no item prompts (till-only, Wave 8 #15/#28).
        price_lines(
            self.pool(),
            &ctx,
            customer_id,
            job_id,
            price_level_id,
            None,
            lines,
        )
        .await
    }
}

/// The header fields for an open `doc_type = 'order'`
/// transaction, bundled so `insert_order_tx` stays under the
/// argument-count lint.
struct OrderTxParams<'a> {
    tx_id: Uuid,
    doc_number: &'a str,
    customer_id: Option<Uuid>,
    job_id: Option<Uuid>,
    priced: &'a crate::pricing::PricedSale,
    fulfillment_mode: &'a str,
    scheduled_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
}

impl Edge {
    /// Insert an open `doc_type = 'order'` transaction header for
    /// a priced set of lines. The caller inserts the lines (a
    /// reorder links its line to a formula; BOPIS does not).
    async fn insert_order_tx(
        &self,
        db_tx: &mut sqlx::Transaction<'_, sqlx::Any>,
        params: OrderTxParams<'_>,
    ) -> Result<(), EdgeError> {
        let OrderTxParams {
            tx_id,
            doc_number,
            customer_id,
            job_id,
            priced,
            fulfillment_mode,
            scheduled_at,
            now,
        } = params;
        rp_db::insert_transaction(
            &mut **db_tx,
            &Transaction {
                id: tx_id,
                org_id: self.config().org_id,
                store_id: self.config().store_id,
                till_session_id: None,
                doc_number: doc_number.to_string(),
                doc_type: "order".to_string(),
                status: "open".to_string(),
                customer_id,
                job_id,
                po_number: None,
                job_name: None,
                salesperson_id: None,
                cashier_id: None,
                currency: self.currency().code().to_string(),
                subtotal: priced.subtotal.amount(),
                tax_total: priced.tax_total.amount(),
                eco_fee_total: priced.eco_fee_total.amount(),
                pos_fee_total: Money::zero(self.currency()).amount(),
                grand_total: priced
                    .subtotal
                    .checked_add(priced.tax_total)?
                    .checked_add(priced.eco_fee_total)?
                    .amount(),
                deposit_paid: Decimal::ZERO,
                fulfillment_mode: fulfillment_mode.to_string(),
                scheduled_at,
                completed_at: None,
                created_at: now,
            },
        )
        .await?;
        Ok(())
    }
}

/// The sale line for a formula reorder: the formula's base
/// product, the requested quantity, priced at list (matrix rules
/// may replace it).
fn formula_line(
    formula: &TintFormula,
    product: &Product,
    qty: Decimal,
    currency: Currency,
) -> SaleLineInput {
    SaleLineInput {
        product_id: product.id,
        sku: product.sku.clone(),
        description: format!(
            "{} {} — {} ({})",
            product.name,
            formula.color_code_snapshot,
            formula.color_name_snapshot,
            formula.sheen.clone().unwrap_or_default(),
        ),
        qty,
        uom: product.base_uom.clone(),
        unit_price: Money::new(product.list_price, currency),
        unit_cost: Money::new(product.standard_cost, currency),
        list_unit_price: None,
        manual_discount_pct: None,
        manual_discount_reason: None,
        manual_unit_price: None,
        prompt_answers: Vec::new(),
    }
}

#[cfg(test)]
mod public_bopis_tests {
    use super::{contact_matches, normalize_contact};

    #[test]
    fn contact_matching_normalizes_email_and_phone() {
        assert!(contact_matches(
            "Dana@Example.Invalid",
            " dana@example.invalid "
        ));
        assert!(contact_matches("+1 (604) 555-0100", "16045550100"));
        assert!(contact_matches("604-555-0100", "6045550100"));
        assert!(!contact_matches(
            "dana@example.invalid",
            "other@example.invalid"
        ));
        assert!(!contact_matches("dana@example.invalid", ""));
        assert!(!contact_matches("", ""));
        assert_eq!(normalize_contact(" A@B.C "), "a@b.c");
    }
}
