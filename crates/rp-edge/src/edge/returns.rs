//! Sale returns: inventory, AR, and card-provider refund reversal with
//! outbox recording. Every return must pick an active return
//! reason code (Wave 7 #27, migration `0033`); the pick is
//! validated before any refund is issued and stamped on the
//! return transaction.

use chrono::Utc;
use rp_db::DbError;
use rp_db::models::{
    ArLedgerEntry, InventoryLedgerEntry, PaymentRow, Transaction, TransactionLine,
};
use rp_domain::Money;
use rp_sync::{Outbox, OutboxEntry};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::{Edge, money_add};
use crate::error::EdgeError;
use crate::hw::{ReceiptData, ReceiptLine};
use crate::payments::{PaymentProvider, PaymentResult, PaymentStatus, TenderKind};
use crate::pricing::{PricedLine, PricingContext, stored_line_factor, tax_and_eco_for};
use crate::types::{CompletedSale, ReturnLineInput};

impl Edge {
    // --- returns ------------------------------------------------------------

    /// Record a return against a completed sale: negative-qty lines
    /// reversing inventory, AR credit memo when originally charged,
    /// and card provider refund via the default payment provider when
    /// the original sale was paid by card. `reason_code_id` is the
    /// required reason pick (Wave 7 #27): `None`, an unknown code,
    /// or a retired code is rejected before any money moves.
    pub async fn record_return(
        &self,
        original_tx_id: Uuid,
        lines: Vec<ReturnLineInput>,
        reason_code_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        self.record_return_as(original_tx_id, lines, reason_code_id, None)
            .await
    }

    /// Same as [`Edge::record_return`], stamping the signed-in
    /// `cashier_id` and refunding original card payments via the
    /// configured default payment provider.
    pub async fn record_return_as(
        &self,
        original_tx_id: Uuid,
        lines: Vec<ReturnLineInput>,
        reason_code_id: Option<Uuid>,
        cashier_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        let provider = self.default_provider();
        self.record_return_inner(
            original_tx_id,
            lines,
            reason_code_id,
            provider.as_deref(),
            cashier_id,
        )
        .await
    }

    /// Record a return using an explicit [`PaymentProvider`] (useful
    /// when a caller manages its own provider handle).
    pub async fn record_return_with_provider(
        &self,
        original_tx_id: Uuid,
        lines: Vec<ReturnLineInput>,
        reason_code_id: Option<Uuid>,
        provider: &dyn PaymentProvider,
        cashier_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        self.record_return_inner(
            original_tx_id,
            lines,
            reason_code_id,
            Some(provider),
            cashier_id,
        )
        .await
    }

    async fn record_return_inner(
        &self,
        original_tx_id: Uuid,
        lines: Vec<ReturnLineInput>,
        reason_code_id: Option<Uuid>,
        provider: Option<&dyn PaymentProvider>,
        cashier_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        // Reason pick first: a rejected return must not reach the
        // card-refund step below.
        let reason_code = self.require_return_reason_code(reason_code_id).await?;
        if lines.is_empty() {
            return Err(EdgeError::InvalidInput("return has no lines".to_string()));
        }
        let original = rp_db::get_transaction(&self.pool, original_tx_id).await?;
        if original.doc_type != "sale" || original.status != "completed" {
            return Err(EdgeError::InvalidInput(format!(
                "transaction {original_tx_id} is not a completed sale"
            )));
        }
        // Wave 9 #12: a return against a merged-away customer
        // or product is rejected before any refund. (After a
        // merge the original rows name the survivor, so this
        // fires only for rows that still name the duplicate —
        // e.g. synced in after the merge.)
        rp_merge::ensure_customer_not_merged(&self.pool, original.customer_id).await?;
        let return_product_ids: Vec<Uuid> = lines.iter().map(|line| line.product_id).collect();
        rp_merge::ensure_products_not_merged(&self.pool, &return_product_ids).await?;
        let original_lines = rp_db::list_transaction_lines(&self.pool, original_tx_id).await?;
        // Net prior returns (migration `0041` link): cumulative
        // returned quantity per product and cumulative card
        // refunds already issued against this sale. Without this
        // the same sale could be returned — and refunded —
        // repeatedly, each event passing its own per-event cap.
        // Returns recorded before `0041` carry no link and cannot
        // be netted; every return from now on is stamped.
        let prior_returns = rp_db::list_returns_for_original(&self.pool, original_tx_id).await?;
        let mut prior_returned_qty: std::collections::HashMap<Uuid, Decimal> =
            std::collections::HashMap::new();
        let mut prior_card_refunded = Decimal::ZERO;
        for prior in &prior_returns {
            for line in rp_db::list_transaction_lines(&self.pool, prior.id).await? {
                // Return lines store negative quantities.
                *prior_returned_qty.entry(line.product_id).or_default() += -line.qty;
            }
            for payment in rp_db::list_payments_for_transaction(&self.pool, prior.id).await? {
                // Refund rows store negative amounts.
                if payment.amount < Decimal::ZERO
                    && TenderKind::from_str_opt(&payment.tender).is_some_and(TenderKind::is_card)
                {
                    prior_card_refunded += -payment.amount;
                }
            }
        }
        // Aggregate this request per product first: the same
        // product on two return lines must not sum past what is
        // still returnable even if each line alone would pass.
        let mut requested_qty: std::collections::HashMap<Uuid, Decimal> =
            std::collections::HashMap::new();
        for ret in &lines {
            if ret.qty <= Decimal::ZERO {
                return Err(EdgeError::InvalidInput(format!(
                    "return qty must be positive: {}",
                    ret.qty
                )));
            }
            *requested_qty.entry(ret.product_id).or_default() += ret.qty;
        }
        for (product_id, requested) in &requested_qty {
            let sold: Decimal = original_lines
                .iter()
                .filter(|l| l.product_id == *product_id)
                .map(|l| l.qty)
                .sum();
            if sold <= Decimal::ZERO {
                return Err(EdgeError::NotFound(format!(
                    "product {product_id} was not on transaction {original_tx_id}"
                )));
            }
            let already = prior_returned_qty
                .get(product_id)
                .copied()
                .unwrap_or(Decimal::ZERO);
            if already + requested > sold {
                return Err(EdgeError::InvalidInput(format!(
                    "cannot return {requested} of {product_id}; only {sold} were sold \
                     and {already} were already returned"
                )));
            }
        }
        let ctx = PricingContext::load(
            &self.pool,
            self.config.org_id,
            self.config.store_id,
            self.currency(),
        )
        .await;
        // Tax exemption (Wave 8 #23) resolves from the
        // original sale's customer at return time, like the
        // recomputed tax itself: a valid cert refunds no tax
        // (none was collected on an exempt sale); a failed
        // lookup taxes (refunds tax) rather than failing.
        let tax_exemption = rp_db::resolve_tax_exemption(
            &self.pool,
            self.config.org_id,
            original.customer_id,
            chrono::Utc::now().date_naive(),
        )
        .await
        .unwrap_or_else(|_| rp_db::EffectiveTaxExemption::none(original.customer_id));
        let currency = self.currency();
        let zero = Money::zero(currency);
        let mut priced: Vec<PricedLine> = Vec::with_capacity(lines.len());
        let mut subtotal = zero;
        let mut tax_total = zero;
        let mut eco_fee_total = zero;
        for ret in &lines {
            // Quantity was validated cumulatively above (this
            // request + prior returns <= sold); here we only need
            // the original line to reuse its price and cost.
            let Some(orig_line) = original_lines
                .iter()
                .find(|l| l.product_id == ret.product_id)
            else {
                return Err(EdgeError::NotFound(format!(
                    "product {} was not on transaction {original_tx_id}",
                    ret.product_id
                )));
            };
            let qty = -ret.qty;
            // Slice 27: restock/eco in BASE units (return qty
            // counts the original sold UOM, e.g. 1 case = +12).
            let factor = stored_line_factor(
                &self.pool,
                self.config.org_id,
                ret.product_id,
                &orig_line.uom_code,
            )
            .await?;
            let base_qty = qty * factor;
            let unit_price = Money::new(orig_line.unit_price, currency);
            let unit_cost = Money::new(orig_line.base_unit_cost, currency);
            let line_total = unit_price.mul_decimal(qty);
            let (tax_amount, eco_fee) = tax_and_eco_for(
                &self.pool,
                &ctx,
                ret.product_id,
                line_total,
                base_qty,
                tax_exemption.exempt,
            )
            .await?;
            subtotal = money_add(subtotal, line_total)?;
            tax_total = money_add(tax_total, tax_amount)?;
            eco_fee_total = money_add(eco_fee_total, eco_fee)?;
            priced.push(PricedLine {
                product_id: ret.product_id,
                sku: String::new(),
                description: orig_line.description.clone(),
                qty,
                uom: orig_line.uom_code.clone(),
                base_qty,
                to_base_factor: factor,
                unit_price,
                unit_cost,
                line_total,
                tax_amount,
                eco_fee_amount: eco_fee,
                rule_id: None,
                // Returns reuse the original unit price; no promo.
                promotion_id: None,
                promotion_name: None,
                // ...and no discount card (#15).
                discount_card_applied: false,
                // ...and no manual price (slice 21).
                manual_price_applied: false,
            });
        }
        let grand_total = subtotal
            .checked_add(tax_total)?
            .checked_add(eco_fee_total)?;
        let pos_fee_total = zero;

        let original_payments =
            rp_db::list_payments_for_transaction(&self.pool, original_tx_id).await?;
        let was_charged = original_payments
            .iter()
            .any(|p| p.tender == "charge_account");
        let card_payments: Vec<&PaymentRow> = original_payments
            .iter()
            .filter(|p| {
                p.amount > Decimal::ZERO
                    && TenderKind::from_str_opt(&p.tender).is_some_and(TenderKind::is_card)
            })
            .collect();

        // Issue card refunds through the payment provider before writing
        // the return rows, capping each refund chunk at what is left of
        // the original card payment after prior returns' refunds
        // (exact Decimal arithmetic — zero floats). Prior refunds are
        // attributed FIFO across the original card payments — refund
        // rows do not name the payment they reversed — so cumulative
        // refunds against any one original payment never exceed it.
        let mut refund_capacity: Vec<Decimal> = Vec::with_capacity(card_payments.len());
        let mut unattributed_prior = prior_card_refunded;
        for orig_payment in &card_payments {
            let already = unattributed_prior.min(orig_payment.amount);
            unattributed_prior -= already;
            refund_capacity.push(orig_payment.amount - already);
        }
        let mut refund_payments: Vec<PaymentResult> = Vec::new();
        if refund_capacity
            .iter()
            .any(|capacity| *capacity > Decimal::ZERO)
            && grand_total.amount() < Decimal::ZERO
        {
            let Some(provider) = provider else {
                return Err(EdgeError::NoPaymentProvider(
                    "no payment provider configured for card refund (call Edge::set_payment_provider)"
                        .to_string(),
                ));
            };
            let mut remaining = -grand_total.amount();
            for (orig_payment, capacity) in card_payments.iter().zip(&refund_capacity) {
                if remaining <= Decimal::ZERO {
                    break;
                }
                let chunk = remaining.min(*capacity);
                if chunk <= Decimal::ZERO {
                    continue;
                }
                let result = provider
                    .refund(&orig_payment.reference, Money::new(chunk, currency))
                    .await?;
                if result.status != PaymentStatus::Approved {
                    return Err(EdgeError::PaymentDeclined(format!(
                        "card refund declined (ref {})",
                        result.reference
                    )));
                }
                remaining -= chunk;
                refund_payments.push(result);
            }
        }

        let tx_id = Uuid::now_v7();
        let now = Utc::now();
        let doc_number = format!(
            "TX-{:06}",
            rp_db::count_transactions_for_store(&self.pool, self.config.store_id).await? + 1
        );
        let transaction = Transaction {
            id: tx_id,
            org_id: self.config.org_id,
            store_id: self.config.store_id,
            till_session_id: original.till_session_id,
            doc_number: doc_number.clone(),
            doc_type: "return".to_string(),
            status: "completed".to_string(),
            customer_id: original.customer_id,
            job_id: original.job_id,
            po_number: original.po_number.clone(),
            job_name: original.job_name.clone(),
            salesperson_id: original.salesperson_id,
            cashier_id: cashier_id.or(original.cashier_id),
            currency: currency.code().to_string(),
            subtotal: subtotal.amount(),
            tax_total: tax_total.amount(),
            eco_fee_total: eco_fee_total.amount(),
            pos_fee_total: pos_fee_total.amount(),
            grand_total: grand_total.amount(),
            deposit_paid: Decimal::ZERO,
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: Some(now),
            created_at: now,
        };

        let mut db_tx = self.pool.begin().await.map_err(DbError::Sqlx)?;
        rp_db::insert_transaction(&mut *db_tx, &transaction).await?;
        rp_db::set_transaction_return_reason_code(&mut *db_tx, tx_id, reason_code.id).await?;
        // Link to the original sale (migration `0041`) in the
        // same transaction, so the next return nets this one.
        rp_db::set_transaction_original_transaction(&mut *db_tx, tx_id, original_tx_id).await?;
        let mut outbox_entries: Vec<OutboxEntry> = Vec::new();
        for (index, line) in priced.iter().enumerate() {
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
                    fulfilled_qty: line.qty,
                },
            )
            .await?;
            // Return clawback: shrink the original line's still-open
            // spiff accruals pro-rata to the quantity returned.
            if let Some(orig_line) = original_lines
                .iter()
                .find(|l| l.product_id == line.product_id)
            {
                rp_db::reduce_accruals_for_returned_line(
                    &mut db_tx,
                    orig_line.id,
                    -line.qty,
                    orig_line.qty,
                )
                .await?;
            }
            let delta_id = Uuid::now_v7();
            rp_db::insert_inventory_delta(
                &mut *db_tx,
                &InventoryLedgerEntry {
                    id: delta_id,
                    org_id: self.config.org_id,
                    store_id: self.config.store_id,
                    product_id: line.product_id,
                    lot_number: None,
                    delta_on_hand: -line.base_qty,
                    delta_committed: Decimal::ZERO,
                    delta_on_order: Decimal::ZERO,
                    delta_in_transit: Decimal::ZERO,
                    unit_cost: (line.unit_cost.amount() / line.to_base_factor)
                        .round_dp_with_strategy(
                            4,
                            rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                        ),
                    reason_type: "return".to_string(),
                    reference_id: tx_id,
                    created_at: now,
                },
            )
            .await?;
            outbox_entries.push(OutboxEntry::new(
                self.config.store_id,
                "inventory_ledger",
                delta_id,
                serde_json::json!({
                    "product_id": line.product_id.to_string(),
                    "delta_on_hand": (-line.base_qty).to_string(),
                    "delta_committed": "0",
                    "delta_on_order": "0",
                    "delta_in_transit": "0",
                    "unit_cost": (line.unit_cost.amount() / line.to_base_factor)
                            .round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero).to_string(),
                    "lot_number": null,
                    "reason_type": "return",
                    "reference_id": tx_id.to_string(),
                    "created_at": now.to_rfc3339(),
                }),
            ));
        }
        if was_charged && let Some(customer_id) = original.customer_id {
            let ar_id = Uuid::now_v7();
            rp_db::insert_ar_entry_exec(
                &mut *db_tx,
                &ArLedgerEntry {
                    id: ar_id,
                    org_id: self.config.org_id,
                    store_id: self.config.store_id,
                    customer_id,
                    job_id: original.job_id,
                    entry_type: "credit_memo".to_string(),
                    reference_type: "transaction".to_string(),
                    reference_id: tx_id,
                    amount: grand_total.amount(),
                    due_date: None,
                    statement_id: None,
                    created_at: now,
                },
            )
            .await?;
            outbox_entries.push(OutboxEntry::new(
                self.config.store_id,
                "ar_ledger",
                ar_id,
                serde_json::json!({
                    "customer_id": customer_id.to_string(),
                    "amount": grand_total.amount().to_string(),
                    "entry_type": "credit_memo",
                    "reference_type": "transaction",
                    "reference_id": tx_id.to_string(),
                    "due_date": null,
                    "job_id": original.job_id.map(|id| id.to_string()),
                    "created_at": now.to_rfc3339(),
                }),
            ));
        }
        for refund in &refund_payments {
            rp_db::insert_payment(
                &mut *db_tx,
                &PaymentRow {
                    id: Uuid::now_v7(),
                    transaction_id: tx_id,
                    tender: refund.tender.as_str().to_string(),
                    amount: -refund.amount.amount(),
                    reference: refund.reference.clone(),
                    authorization: refund.authorization.clone(),
                    created_at: now,
                },
            )
            .await?;
        }
        outbox_entries.push(OutboxEntry::new(
            self.config.store_id,
            "transaction",
            tx_id,
            serde_json::json!({
                "id": tx_id.to_string(),
                "doc_number": doc_number,
                "doc_type": "return",
                "status": "completed",
                "customer_id": original.customer_id.map(|id| id.to_string()),
                "job_id": original.job_id.map(|id| id.to_string()),
                "po_number": original.po_number.clone(),
                "subtotal": subtotal.amount().to_string(),
                "tax_total": tax_total.amount().to_string(),
                "eco_fee_total": eco_fee_total.amount().to_string(),
                "pos_fee_total": "0.0000",
                "grand_total": grand_total.amount().to_string(),
                "return_reason_code_id": reason_code.id.to_string(),
                "return_reason_code": reason_code.code.clone(),
                "original_transaction_id": original_tx_id.to_string(),
            }),
        ));
        for entry in &outbox_entries {
            Outbox::enqueue_exec(&mut *db_tx, entry).await?;
        }
        db_tx.commit().await.map_err(DbError::Sqlx)?;

        let receipt_printed = self
            .print_receipt_async(
                ReceiptData {
                    store_name: self.config.store_name.clone(),
                    doc_number: doc_number.clone(),
                    lines: priced
                        .iter()
                        .map(|l| ReceiptLine {
                            description: format!("RETURN {}", l.description),
                            qty: l.qty,
                            unit_price: l.unit_price,
                            line_total: l.line_total,
                            notes: Vec::new(),
                        })
                        .collect(),
                    subtotal,
                    tax_total,
                    eco_fee_total,
                    pos_fee_total,
                    grand_total,
                    payments: refund_payments.iter().map(Self::payment_summary).collect(),
                    change_due: zero,
                    discount_card: None,
                },
                false,
            )
            .await;
        let _ = self.events.send(
            serde_json::json!({
                "type": "return_completed",
                "store_id": self.config.store_id.to_string(),
                "transaction_id": tx_id.to_string(),
                "doc_number": doc_number,
                "doc_type": "return",
                "grand_total": grand_total.amount().to_string(),
                "return_reason_code_id": reason_code.id.to_string(),
                "return_reason_code": reason_code.code.clone(),
            })
            .to_string(),
        );
        Ok(CompletedSale {
            transaction_id: tx_id,
            doc_number,
            subtotal,
            tax_total,
            eco_fee_total,
            pos_fee_total,
            grand_total,
            change_due: zero,
            payments: refund_payments,
            receipt_printed,
            return_reason_code_id: Some(reason_code.id),
            fulfilment_mode: None,
            required_by: None,
            fulfilment_state: None,
            tax_exempt: tax_exemption.exempt,
            tax_exempt_warning: tax_exemption.warning(),
            // Returns reuse the original price; no card is
            // presented or re-applied (#15).
            discount_card_number: None,
            discount_card_name: None,
            discount_card_pct: None,
            discount_card_applied: false,
        })
    }
}
