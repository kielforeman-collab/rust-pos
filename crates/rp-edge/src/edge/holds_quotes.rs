//! Counter holds, quotes, layaways, and transaction voids.

use chrono::Utc;
use rp_db::DbError;
use rp_db::models::{InventoryLedgerEntry, PaymentRow, Transaction, TransactionLine};
use rp_domain::Money;
use rp_sync::{Outbox, OutboxEntry};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::Edge;
use super::checkout::reject_gift_card_tender;
use crate::error::EdgeError;
use crate::fulfilment::{normalize_fulfilment_mode, validate_ship_to};
use crate::payments::{
    PaymentProvider, PaymentRequest, PaymentResult, PaymentStatus, TenderKind, compute_surcharge,
    surcharge_rule_for,
};
use crate::pricing::{PricingContext, price_lines, stored_line_factor};
use crate::types::{
    ConvertedQuote, ConvertedQuoteLine, LayawayPaymentResult, SaleInput, TenderInput,
};

impl Edge {
    // --- holds & quotes -----------------------------------------------------

    /// Park a sale at the counter; persisted in SQLite (`pos_holds`,
    /// migration `0017`) so parked carts survive edge restarts.
    pub async fn park_hold(&self, input: SaleInput) -> Result<Uuid, EdgeError> {
        self.park_hold_as(input, None).await
    }

    /// Same as [`Edge::park_hold`], attributing the hold to `cashier_id`.
    pub async fn park_hold_as(
        &self,
        input: SaleInput,
        cashier_id: Option<Uuid>,
    ) -> Result<Uuid, EdgeError> {
        self.validate_lines(&input.lines)?;
        self.ensure_sale_not_merged(&input).await?;
        let hold_id = Uuid::now_v7();
        let payload_json = serde_json::to_string(&input)
            .map_err(|e| EdgeError::InvalidInput(format!("serialize hold: {e}")))?;
        rp_db::insert_pos_hold(
            &self.pool,
            &rp_db::PosHoldRow {
                id: hold_id,
                store_id: self.config.store_id,
                cashier_id,
                payload_json,
                created_at: Utc::now(),
            },
        )
        .await?;
        Ok(hold_id)
    }

    /// Resume a parked hold (atomically removes it from `pos_holds`).
    pub async fn resume_hold(&self, hold_id: Uuid) -> Result<SaleInput, EdgeError> {
        let row = rp_db::take_pos_hold(&self.pool, self.config.store_id, hold_id)
            .await
            .map_err(|e| match e {
                DbError::NotFound(_) => EdgeError::NotFound(format!("hold {hold_id}")),
                other => EdgeError::Db(other),
            })?;
        serde_json::from_str(&row.payload_json)
            .map_err(|e| EdgeError::InvalidInput(format!("corrupt hold payload {hold_id}: {e}")))
    }

    /// Ids of currently parked holds for this store (DB-backed,
    /// oldest first).
    pub async fn list_holds(&self) -> Vec<Uuid> {
        rp_db::list_pos_holds(&self.pool, self.config.store_id)
            .await
            .map(|rows| rows.into_iter().map(|r| r.id).collect())
            .unwrap_or_default()
    }

    /// Record a quote: persisted as a `doc_type = 'quote'` transaction
    /// with lines, but no inventory movement, no payments and no
    /// outbox entries.
    pub async fn record_quote(&self, input: SaleInput) -> Result<Uuid, EdgeError> {
        self.record_quote_as(input, None).await
    }

    /// Same as [`Edge::record_quote`], stamping `cashier_id`.
    pub async fn record_quote_as(
        &self,
        input: SaleInput,
        cashier_id: Option<Uuid>,
    ) -> Result<Uuid, EdgeError> {
        self.validate_lines(&input.lines)?;
        self.ensure_sale_not_merged(&input).await?;
        // A quote is not a completion: required prompts may
        // stay open (#28), but answers given are stored, and
        // a presented discount card (#15) is validated and
        // priced exactly as at checkout.
        let prompt_snapshots = self.validate_prompt_answers(&input.lines, false).await?;
        let discount_card = self
            .resolve_discount_card(input.discount_card_number.as_deref(), input.customer_id)
            .await?;
        let ctx = PricingContext::load(
            &self.pool,
            self.config.org_id,
            self.config.store_id,
            self.currency(),
        )
        .await;
        let price_level_id = self.effective_price_level(&input).await;
        let salesperson_id = self
            .resolve_salesperson(input.salesperson_id, cashier_id)
            .await?;
        let priced = price_lines(
            &self.pool,
            &ctx,
            input.customer_id,
            input.job_id,
            price_level_id,
            discount_card.as_ref(),
            &input.lines,
        )
        .await?;
        let tx_id = Uuid::now_v7();
        let now = Utc::now();
        let doc_number = format!(
            "TX-{:06}",
            rp_db::count_transactions_for_store(&self.pool, self.config.store_id).await? + 1
        );
        let mut db_tx = self.pool.begin().await.map_err(DbError::Sqlx)?;
        rp_db::insert_transaction(
            &mut *db_tx,
            &Transaction {
                id: tx_id,
                org_id: self.config.org_id,
                store_id: self.config.store_id,
                till_session_id: None,
                doc_number,
                doc_type: "quote".to_string(),
                status: "open".to_string(),
                customer_id: input.customer_id,
                job_id: input.job_id,
                po_number: input.po_number.clone(),
                job_name: input.job_name.clone(),
                salesperson_id,
                cashier_id,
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
                fulfillment_mode: normalize_fulfilment_mode(input.fulfilment_mode.as_deref())?,
                scheduled_at: None,
                completed_at: None,
                created_at: now,
            },
        )
        .await?;
        // Required-by / temp ship-to ride along (#21/#26); a
        // quote is not queued (doc_type filter) until it
        // becomes a sale/order.
        rp_db::set_transaction_fulfilment_exec(
            &mut *db_tx,
            tx_id,
            input.required_by,
            "open",
            None,
            validate_ship_to(input.ship_to.as_ref())?.as_ref(),
        )
        .await?;
        if priced.discount_card_applied {
            rp_db::set_transaction_discount_card_exec(
                &mut *db_tx,
                tx_id,
                priced.discount_card.as_ref(),
            )
            .await?;
        }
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
                    prompts_json: prompt_snapshots[index].clone(),
                    vertical_spec_json: serde_json::json!({}),
                    linked_po_line_id: None,
                    fulfilled_qty: Decimal::ZERO,
                },
            )
            .await?;
        }
        db_tx.commit().await.map_err(DbError::Sqlx)?;
        Ok(tx_id)
    }

    /// Record a layaway: a persisted open `doc_type = 'layaway'`
    /// transaction with a deposit collected now, no inventory
    /// movement and no AR entry. Returns the layaway transaction id.
    pub async fn record_layaway(
        &self,
        input: SaleInput,
        deposit: TenderInput,
        provider: &dyn PaymentProvider,
    ) -> Result<Uuid, EdgeError> {
        self.record_layaway_as(input, deposit, provider, None).await
    }

    /// Same as [`Edge::record_layaway`], stamping `cashier_id` and
    /// auto-voiding an authorized card deposit if the local DB commit fails.
    pub async fn record_layaway_as(
        &self,
        input: SaleInput,
        deposit: TenderInput,
        provider: &dyn PaymentProvider,
        cashier_id: Option<Uuid>,
    ) -> Result<Uuid, EdgeError> {
        self.record_layaway_as_session(input, deposit, provider, cashier_id, None)
            .await
    }

    /// [`Edge::record_layaway_as`] with the requesting session id
    /// for override-token redemption (audit S2).
    pub async fn record_layaway_as_session(
        &self,
        input: SaleInput,
        deposit: TenderInput,
        provider: &dyn PaymentProvider,
        cashier_id: Option<Uuid>,
        session_id: Option<Uuid>,
    ) -> Result<Uuid, EdgeError> {
        self.validate_lines(&input.lines)?;
        reject_gift_card_tender(deposit.kind)?;
        self.ensure_sale_not_merged(&input).await?;
        // A layaway takes a deposit, so it completes like a
        // sale: required prompts block it (#28) and a
        // presented discount card (#15) is validated/priced
        // as at checkout, before the deposit is authorized.
        let prompt_snapshots = self.validate_prompt_answers(&input.lines, true).await?;
        let discount_card = self
            .resolve_discount_card(input.discount_card_number.as_deref(), input.customer_id)
            .await?;
        let ctx = PricingContext::load(
            &self.pool,
            self.config.org_id,
            self.config.store_id,
            self.currency(),
        )
        .await;
        let price_level_id = self.effective_price_level(&input).await;
        let salesperson_id = self
            .resolve_salesperson(input.salesperson_id, cashier_id)
            .await?;
        let priced = price_lines(
            &self.pool,
            &ctx,
            input.customer_id,
            input.job_id,
            price_level_id,
            discount_card.as_ref(),
            &input.lines,
        )
        .await?;
        // Slice 21: a layaway takes money at the manual price,
        // so the below-cost gate runs here too, not only at
        // checkout — otherwise deposit-then-payoff bypasses it.
        let override_use = self
            .enforce_below_cost_manual_discounts(&input, &priced, cashier_id, session_id)
            .await?;
        let pre_surcharge = priced
            .subtotal
            .checked_add(priced.tax_total)?
            .checked_add(priced.eco_fee_total)?;
        // Deposit: explicit amount, or the whole pre-surcharge total.
        // It must be positive and may not exceed the total (no change
        // due on a layaway deposit).
        let tendered = deposit.amount.unwrap_or(pre_surcharge);
        if tendered.is_negative() || tendered.is_zero() {
            return Err(EdgeError::InvalidInput(
                "layaway deposit must be positive".to_string(),
            ));
        }
        if tendered.amount() > pre_surcharge.amount() {
            return Err(EdgeError::InvalidInput(format!(
                "layaway deposit {} exceeds the total {}",
                tendered.amount(),
                pre_surcharge.amount()
            )));
        }
        let surcharge = compute_surcharge(
            surcharge_rule_for(deposit.kind, &self.surcharge_rules()),
            tendered,
        );
        let charged = tendered.checked_add(surcharge)?;
        let pos_fee_total = surcharge;
        let grand_total = pre_surcharge.checked_add(pos_fee_total)?;

        let mut authorized_card_refs: Vec<String> = Vec::new();
        let payment = if deposit.kind.is_card() {
            let result = provider
                .authorize(&PaymentRequest {
                    amount: charged,
                    idempotency_key: Uuid::now_v7(),
                    tender: deposit.kind,
                    surcharge,
                })
                .await?;
            if result.status != PaymentStatus::Approved {
                return Err(EdgeError::PaymentDeclined(format!(
                    "card authorization declined (ref {})",
                    result.reference
                )));
            }
            authorized_card_refs.push(result.reference.clone());
            result
        } else {
            PaymentResult {
                status: PaymentStatus::Approved,
                authorization: None,
                reference: match deposit.kind {
                    TenderKind::Cash => "CASH".to_string(),
                    TenderKind::ChargeAccount => format!(
                        "CHARGE-{}",
                        input
                            .customer_id
                            .map(|id| id.to_string())
                            .unwrap_or_default()
                    ),
                    // Rejected up front: no gift-card ledger exists.
                    TenderKind::GiftCard => unreachable!("gift-card tender rejected"),
                    TenderKind::ETransfer => deposit
                        .reference
                        .clone()
                        .filter(|reference| !reference.trim().is_empty())
                        .unwrap_or_else(|| "ETRANSFER".to_string()),
                    _ => unreachable!("card tenders authorize above"),
                },
                amount: charged,
                surcharge,
                tender: deposit.kind,
            }
        };

        let persist_result: Result<Uuid, EdgeError> = async {
            let tx_id = Uuid::now_v7();
            let now = Utc::now();
            let doc_number = format!(
                "TX-{:06}",
                rp_db::count_transactions_for_store(&self.pool, self.config.store_id).await? + 1
            );
            let mut db_tx = self.pool.begin().await.map_err(DbError::Sqlx)?;
            rp_db::insert_transaction(
                &mut *db_tx,
                &Transaction {
                    id: tx_id,
                    org_id: self.config.org_id,
                    store_id: self.config.store_id,
                    till_session_id: None,
                    doc_number: doc_number.clone(),
                    doc_type: "layaway".to_string(),
                    status: "open".to_string(),
                    customer_id: input.customer_id,
                    job_id: input.job_id,
                    po_number: input.po_number.clone(),
                    job_name: input.job_name.clone(),
                    salesperson_id,
                    cashier_id,
                    currency: self.currency().code().to_string(),
                    subtotal: priced.subtotal.amount(),
                    tax_total: priced.tax_total.amount(),
                    eco_fee_total: priced.eco_fee_total.amount(),
                    pos_fee_total: pos_fee_total.amount(),
                    grand_total: grand_total.amount(),
                    deposit_paid: tendered.amount(),
                    fulfillment_mode: normalize_fulfilment_mode(input.fulfilment_mode.as_deref())?,
                    scheduled_at: None,
                    completed_at: None,
                    created_at: now,
                },
            )
            .await?;
            rp_db::set_transaction_fulfilment_exec(
                &mut *db_tx,
                tx_id,
                input.required_by,
                "open",
                None,
                validate_ship_to(input.ship_to.as_ref())?.as_ref(),
            )
            .await?;
            if priced.discount_card_applied {
                rp_db::set_transaction_discount_card_exec(
                    &mut *db_tx,
                    tx_id,
                    priced.discount_card.as_ref(),
                )
                .await?;
            }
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
                        prompts_json: prompt_snapshots[index].clone(),
                        vertical_spec_json: serde_json::json!({}),
                        linked_po_line_id: None,
                        fulfilled_qty: Decimal::ZERO,
                    },
                )
                .await?;
            }
            rp_db::insert_payment(
                &mut *db_tx,
                &PaymentRow {
                    id: Uuid::now_v7(),
                    transaction_id: tx_id,
                    tender: payment.tender.as_str().to_string(),
                    amount: payment.amount.amount(),
                    reference: payment.reference.clone(),
                    authorization: payment.authorization.clone(),
                    created_at: now,
                },
            )
            .await?;
            Outbox::enqueue_exec(
                &mut *db_tx,
                &OutboxEntry::new(
                    self.config.store_id,
                    "transaction",
                    tx_id,
                    serde_json::json!({
                        "id": tx_id.to_string(),
                        "doc_number": doc_number,
                        "doc_type": "layaway",
                        "status": "open",
                        "customer_id": input.customer_id.map(|id| id.to_string()),
                        "job_id": input.job_id.map(|id| id.to_string()),
                        "po_number": input.po_number.clone(),
                        "subtotal": priced.subtotal.amount().to_string(),
                        "tax_total": priced.tax_total.amount().to_string(),
                        "eco_fee_total": priced.eco_fee_total.amount().to_string(),
                        "pos_fee_total": pos_fee_total.amount().to_string(),
                        "grand_total": grand_total.amount().to_string(),
                        "deposit_paid": tendered.amount().to_string(),
                    }),
                ),
            )
            .await?;
            // Audit S2: consume the override token with the layaway.
            if let Some(use_) = &override_use
                && !rp_db::consume_override_token_exec(
                    &mut *db_tx,
                    &use_.token,
                    &use_.redemption,
                    &tx_id.to_string(),
                )
                .await?
            {
                return Err(EdgeError::Forbidden(
                    "manager override token already used or expired — verify the manager PIN again for this ticket"
                        .to_string(),
                ));
            }
            db_tx.commit().await.map_err(DbError::Sqlx)?;
            Ok(tx_id)
        }
        .await;

        match persist_result {
            Ok(tx_id) => Ok(tx_id),
            Err(err) => {
                self.void_authorized_cards(provider, &authorized_card_refs, cashier_id, "layaway")
                    .await;
                Err(err)
            }
        }
    }

    /// HTTP layaway: uses the configured default provider (or the
    /// mock provider when the deposit is not a card tender).
    pub async fn record_layaway_with_default_provider(
        &self,
        input: SaleInput,
        deposit: TenderInput,
    ) -> Result<Uuid, EdgeError> {
        self.record_layaway_with_default_provider_as(input, deposit, None)
            .await
    }

    /// HTTP layaway attributed to the signed-in cashier's `user_id`.
    pub async fn record_layaway_with_default_provider_as(
        &self,
        input: SaleInput,
        deposit: TenderInput,
        cashier_id: Option<Uuid>,
    ) -> Result<Uuid, EdgeError> {
        self.record_layaway_with_default_provider_as_session(input, deposit, cashier_id, None)
            .await
    }

    /// [`Edge::record_layaway_with_default_provider_as`] with the
    /// requesting session id for override-token redemption (S2).
    pub async fn record_layaway_with_default_provider_as_session(
        &self,
        input: SaleInput,
        deposit: TenderInput,
        cashier_id: Option<Uuid>,
        session_id: Option<Uuid>,
    ) -> Result<Uuid, EdgeError> {
        let provider = self.http_provider(deposit.kind.is_card())?;
        self.record_layaway_as_session(input, deposit, provider.as_ref(), cashier_id, session_id)
            .await
    }

    /// Balance owing on an open layaway: `grand_total -
    /// deposit_paid - pos_fee_total`. `deposit_paid` accumulates
    /// tendered amounts only (card surcharge excluded) while
    /// `grand_total` includes the accumulated surcharge, so the
    /// surcharge is subtracted back out here.
    fn layaway_balance(tx: &Transaction) -> Decimal {
        tx.grand_total - tx.deposit_paid - tx.pos_fee_total
    }

    /// Fetch + validate an open layaway at this store, with
    /// plain-language refusals the counter can act on.
    async fn open_layaway(&self, id: Uuid) -> Result<Transaction, EdgeError> {
        let tx = rp_db::get_transaction(&self.pool, id)
            .await
            .map_err(|e| match e {
                DbError::NotFound(_) => EdgeError::NotFound(format!("layaway {id}")),
                other => EdgeError::Db(other),
            })?;
        if tx.store_id != self.config.store_id {
            return Err(EdgeError::InvalidInput(format!(
                "{} belongs to another store",
                tx.doc_number
            )));
        }
        if tx.doc_type != "layaway" {
            return Err(EdgeError::InvalidInput(format!(
                "{} is a {}, not a layaway",
                tx.doc_number, tx.doc_type
            )));
        }
        if tx.status != "open" {
            return Err(EdgeError::InvalidInput(format!(
                "layaway {} is {} — no further payment can be taken",
                tx.doc_number, tx.status
            )));
        }
        Ok(tx)
    }

    /// Take a further payment on an open layaway (slice 11).
    /// `tender.amount = None` pays the whole balance owing. The
    /// amount must be positive and may not exceed the balance
    /// (no change due on a layaway). Gift-card tender is refused
    /// (no gift-card ledger). Card tenders authorize through
    /// `provider` for amount + surcharge and auto-void if the
    /// local DB commit fails, exactly like the deposit in
    /// [`Edge::record_layaway_as`]. Charge-account tender mirrors
    /// layaway creation: recorded as a payment with a
    /// `CHARGE-{customer}` reference and NO AR entry (creation
    /// posts none, so a payment inventing one would unbalance
    /// the account). When the balance reaches zero the layaway
    /// completes in the same transaction: status + completed_at,
    /// and the inventory ledger deltas (-qty per line) that
    /// creation deliberately did not post.
    pub async fn pay_layaway_as(
        &self,
        id: Uuid,
        tender: TenderInput,
        provider: &dyn PaymentProvider,
        cashier_id: Option<Uuid>,
    ) -> Result<LayawayPaymentResult, EdgeError> {
        reject_gift_card_tender(tender.kind)?;
        let tx = self.open_layaway(id).await?;
        let balance = Self::layaway_balance(&tx);
        let tendered = tender
            .amount
            .unwrap_or_else(|| Money::new(balance, self.currency()));
        if tendered.currency() != self.currency() {
            return Err(EdgeError::InvalidInput(format!(
                "layaway payment currency {} does not match the store currency {}",
                tendered.currency().code(),
                self.currency().code()
            )));
        }
        // Slice 16: a layaway deposited in full at creation has a
        // $0 balance and no completion path — a $0 cash tender now
        // completes it (stock posts, no payment row). $0 with a
        // balance owing, or on card, is still refused plainly.
        if tendered.is_negative() || (tendered.is_zero() && !balance.is_zero()) {
            return Err(EdgeError::InvalidInput(
                "layaway payment must be positive".to_string(),
            ));
        }
        if tendered.is_zero() && tender.kind.is_card() {
            return Err(EdgeError::InvalidInput(
                "nothing owing — complete a paid-in-full layaway with Cash, no card charge"
                    .to_string(),
            ));
        }
        if tendered.amount() > balance {
            return Err(EdgeError::InvalidInput(format!(
                "layaway payment {} exceeds the balance owing {} on {}",
                tendered.amount(),
                balance,
                tx.doc_number
            )));
        }
        // Slice 27: resolve alternate-UOM factors BEFORE any
        // card authorization — payoff posts stock in base
        // units, and a missing UOM row must fail before money
        // moves, not inside the persist transaction.
        let mut line_base_qty: std::collections::HashMap<Uuid, Decimal> =
            std::collections::HashMap::new();
        for line in rp_db::list_transaction_lines(&self.pool, id).await? {
            let factor = stored_line_factor(
                &self.pool,
                self.config.org_id,
                line.product_id,
                &line.uom_code,
            )
            .await?;
            line_base_qty.insert(line.id, line.qty * factor);
        }
        let surcharge = compute_surcharge(
            surcharge_rule_for(tender.kind, &self.surcharge_rules()),
            tendered,
        );
        let charged = tendered.checked_add(surcharge)?;

        let mut authorized_card_refs: Vec<String> = Vec::new();
        let payment = if tender.kind.is_card() {
            let result = provider
                .authorize(&PaymentRequest {
                    amount: charged,
                    idempotency_key: Uuid::now_v7(),
                    tender: tender.kind,
                    surcharge,
                })
                .await?;
            if result.status != PaymentStatus::Approved {
                return Err(EdgeError::PaymentDeclined(format!(
                    "card authorization declined (ref {})",
                    result.reference
                )));
            }
            authorized_card_refs.push(result.reference.clone());
            result
        } else {
            PaymentResult {
                status: PaymentStatus::Approved,
                authorization: None,
                reference: match tender.kind {
                    TenderKind::Cash => "CASH".to_string(),
                    TenderKind::ChargeAccount => format!(
                        "CHARGE-{}",
                        tx.customer_id.map(|id| id.to_string()).unwrap_or_default()
                    ),
                    // Rejected up front: no gift-card ledger exists.
                    TenderKind::GiftCard => unreachable!("gift-card tender rejected"),
                    TenderKind::ETransfer => tender
                        .reference
                        .clone()
                        .filter(|reference| !reference.trim().is_empty())
                        .unwrap_or_else(|| "ETRANSFER".to_string()),
                    _ => unreachable!("card tenders authorize above"),
                },
                amount: charged,
                surcharge,
                tender: tender.kind,
            }
        };

        let persist_result: Result<LayawayPaymentResult, EdgeError> = async {
            let now = Utc::now();
            let mut db_tx = self.pool.begin().await.map_err(DbError::Sqlx)?;
            // Re-read inside the transaction: a racing payment or
            // void since the pre-authorization check must not let
            // this payment overpay or resurrect a closed layaway.
            // On refusal the card authorization auto-voids below.
            let current = rp_db::get_transaction_exec(&mut *db_tx, id)
                .await?
                .ok_or_else(|| EdgeError::NotFound(format!("layaway {id}")))?;
            if current.store_id != self.config.store_id
                || current.doc_type != "layaway"
                || current.status != "open"
            {
                return Err(EdgeError::InvalidInput(format!(
                    "layaway {} is no longer open — payment not taken",
                    current.doc_number
                )));
            }
            let balance_now = Self::layaway_balance(&current);
            if tendered.amount() > balance_now {
                return Err(EdgeError::InvalidInput(format!(
                    "layaway payment {} exceeds the balance owing {} on {}",
                    tendered.amount(),
                    balance_now,
                    current.doc_number
                )));
            }
            let deposit_paid = current.deposit_paid + tendered.amount();
            let pos_fee_total = current.pos_fee_total + surcharge.amount();
            let grand_total = current.grand_total + surcharge.amount();
            let balance_after = balance_now - tendered.amount();
            let completed = balance_after.is_zero();

            let payment_id = Uuid::now_v7();
            // $0 completion (paid in full at creation): no payment
            // row — nothing was tendered now.
            if !tendered.is_zero() {
                rp_db::insert_payment(
                    &mut *db_tx,
                    &PaymentRow {
                        id: payment_id,
                        transaction_id: id,
                        tender: payment.tender.as_str().to_string(),
                        amount: payment.amount.amount(),
                        reference: payment.reference.clone(),
                        authorization: payment.authorization.clone(),
                        created_at: now,
                    },
                )
                .await?;
            }
            rp_db::update_layaway_totals_exec(
                &mut *db_tx,
                id,
                deposit_paid,
                pos_fee_total,
                grand_total,
            )
            .await?;
            if completed {
                rp_db::complete_transaction(&mut *db_tx, id, now).await?;
                // Layaway creation moved no stock; payoff is when
                // the goods leave, so the -qty deltas post now.
                // reason_type is "sale", not "layaway": COGS
                // journal export and replenishment velocity count
                // only sale/return ledger rows, so a layaway
                // reason would silently drop these units from
                // both. reference_id (the layaway transaction)
                // keeps the movement traceable to its document.
                for line in rp_db::list_transaction_lines_exec(&mut *db_tx, id).await? {
                    let base_qty = line_base_qty.get(&line.id).copied().unwrap_or(line.qty);
                    let delta_id = Uuid::now_v7();
                    let unit_cost = line.base_unit_cost + line.tint_unit_cost;
                    rp_db::insert_inventory_delta(
                        &mut *db_tx,
                        &InventoryLedgerEntry {
                            id: delta_id,
                            org_id: self.config.org_id,
                            store_id: self.config.store_id,
                            product_id: line.product_id,
                            lot_number: None,
                            delta_on_hand: -base_qty,
                            delta_committed: Decimal::ZERO,
                            delta_on_order: Decimal::ZERO,
                            delta_in_transit: Decimal::ZERO,
                            unit_cost,
                            reason_type: "sale".to_string(),
                            reference_id: id,
                            created_at: now,
                        },
                    )
                    .await?;
                    Outbox::enqueue_exec(
                        &mut *db_tx,
                        &OutboxEntry::new(
                            self.config.store_id,
                            "inventory_ledger",
                            delta_id,
                            serde_json::json!({
                                "product_id": line.product_id.to_string(),
                                "delta_on_hand": (-base_qty).to_string(),
                                "delta_committed": "0",
                                "delta_on_order": "0",
                                "delta_in_transit": "0",
                                "unit_cost": unit_cost.to_string(),
                                "lot_number": null,
                                "reason_type": "sale",
                                "reference_id": id.to_string(),
                                "created_at": now.to_rfc3339(),
                            }),
                        ),
                    )
                    .await?;
                }
            }
            // Distinct aggregate type, like order deposits: a
            // second "transaction" entry for the same layaway
            // with changed totals/status would conflict at HQ
            // sync ingest (stored version kept, entry pending),
            // while "layaway_payment" records the movement
            // without poisoning the queue. The stock movement
            // above syncs as inventory_ledger entries.
            Outbox::enqueue_exec(
                &mut *db_tx,
                &OutboxEntry::new(
                    self.config.store_id,
                    "layaway_payment",
                    payment_id,
                    serde_json::json!({
                        "id": payment_id.to_string(),
                        "transaction_id": id.to_string(),
                        "doc_number": current.doc_number,
                        "doc_type": "layaway",
                        "status": if completed { "completed" } else { "open" },
                        "customer_id": current.customer_id.map(|c| c.to_string()),
                        "tender": payment.tender.as_str(),
                        "amount": tendered.amount().to_string(),
                        "surcharge": surcharge.amount().to_string(),
                        "charged": payment.amount.amount().to_string(),
                        "deposit_paid": deposit_paid.to_string(),
                        "pos_fee_total": pos_fee_total.to_string(),
                        "grand_total": grand_total.to_string(),
                        "balance_owing": balance_after.to_string(),
                        "completed": completed,
                        "cashier_id": cashier_id.map(|c| c.to_string()),
                    }),
                ),
            )
            .await?;
            db_tx.commit().await.map_err(DbError::Sqlx)?;
            Ok(LayawayPaymentResult {
                transaction_id: id,
                doc_number: current.doc_number,
                balance_owing: balance_after,
                completed,
            })
        }
        .await;

        match persist_result {
            Ok(result) => Ok(result),
            Err(err) => {
                self.void_authorized_cards(provider, &authorized_card_refs, cashier_id, "layaway")
                    .await;
                Err(err)
            }
        }
    }

    /// HTTP layaway payment: uses the configured default provider
    /// (or the mock provider when the tender is not a card).
    pub async fn pay_layaway_with_default_provider_as(
        &self,
        id: Uuid,
        tender: TenderInput,
        cashier_id: Option<Uuid>,
    ) -> Result<LayawayPaymentResult, EdgeError> {
        let provider = self.http_provider(tender.kind.is_card())?;
        self.pay_layaway_as(id, tender, provider.as_ref(), cashier_id)
            .await
    }

    /// Convert an open quote into a till ticket (slice 11): the
    /// quote closes atomically (`status = 'converted'` — reports
    /// and queues filter open quotes, so it leaves Daily Work)
    /// and its customer / job / PO / lines are returned for the
    /// GUI to load into the cart. Abandoning the ticket after
    /// convert loses the quote, same semantics as resuming a
    /// hold. A second convert is refused.
    pub async fn convert_quote(&self, id: Uuid) -> Result<ConvertedQuote, EdgeError> {
        let tx = rp_db::get_transaction(&self.pool, id)
            .await
            .map_err(|e| match e {
                DbError::NotFound(_) => EdgeError::NotFound(format!("quote {id}")),
                other => EdgeError::Db(other),
            })?;
        if tx.store_id != self.config.store_id {
            return Err(EdgeError::InvalidInput(format!(
                "{} belongs to another store",
                tx.doc_number
            )));
        }
        if tx.doc_type != "quote" {
            return Err(EdgeError::InvalidInput(format!(
                "{} is a {}, not a quote",
                tx.doc_number, tx.doc_type
            )));
        }
        if tx.status != "open" {
            return Err(EdgeError::InvalidInput(format!(
                "quote {} is {} — it cannot be converted again",
                tx.doc_number, tx.status
            )));
        }
        let mut db_tx = self.pool.begin().await.map_err(DbError::Sqlx)?;
        // Conditional flip: zero rows means a racing convert (or
        // void) closed it first — refuse rather than hand the
        // same quote to two tills.
        let flipped = rp_db::set_transaction_status_if_exec(
            &mut *db_tx,
            id,
            self.config.store_id,
            "quote",
            "open",
            "converted",
        )
        .await?;
        if flipped == 0 {
            return Err(EdgeError::InvalidInput(format!(
                "quote {} is no longer open — it cannot be converted again",
                tx.doc_number
            )));
        }
        let lines = rp_db::list_transaction_lines_exec(&mut *db_tx, id).await?;
        // Quote creation enqueued no outbox entry; record the
        // conversion under its own aggregate type (like order
        // deposits) so the close-out is in the sync audit trail
        // without a conflicting second "transaction" entry.
        Outbox::enqueue_exec(
            &mut *db_tx,
            &OutboxEntry::new(
                self.config.store_id,
                "quote_converted",
                id,
                serde_json::json!({
                    "id": id.to_string(),
                    "doc_number": tx.doc_number,
                    "doc_type": "quote",
                    "status": "converted",
                    "customer_id": tx.customer_id.map(|c| c.to_string()),
                    "job_name": tx.job_name,
                    "po_number": tx.po_number,
                    "grand_total": tx.grand_total.to_string(),
                }),
            ),
        )
        .await?;
        db_tx.commit().await.map_err(DbError::Sqlx)?;
        Ok(ConvertedQuote {
            transaction_id: id,
            doc_number: tx.doc_number,
            customer_id: tx.customer_id,
            job_name: tx.job_name,
            po_number: tx.po_number,
            lines: lines
                .into_iter()
                .map(|line| ConvertedQuoteLine {
                    product_id: line.product_id,
                    qty: line.qty,
                    description: line.description,
                })
                .collect(),
        })
    }

    /// Void a transaction, voiding any original card payment references
    /// through the configured payment provider before flipping status to
    /// `"voided"`.
    pub async fn void_transaction(&self, id: Uuid) -> Result<Transaction, EdgeError> {
        let provider = self.default_provider();
        self.void_transaction_with_provider(id, provider.as_deref())
            .await
    }

    /// Void a transaction with an explicit optional payment provider.
    pub async fn void_transaction_with_provider(
        &self,
        id: Uuid,
        provider: Option<&dyn PaymentProvider>,
    ) -> Result<Transaction, EdgeError> {
        let tx = rp_db::get_transaction(&self.pool, id).await?;
        if tx.status == "voided" {
            return Ok(tx);
        }
        let payments = rp_db::list_payments_for_transaction(&self.pool, id).await?;
        let card_refs: Vec<String> = payments
            .iter()
            .filter(|p| {
                p.amount > Decimal::ZERO
                    && TenderKind::from_str_opt(&p.tender).is_some_and(TenderKind::is_card)
            })
            .map(|p| p.reference.clone())
            .collect();
        if !card_refs.is_empty()
            && let Some(provider) = provider
        {
            for reference in &card_refs {
                provider.void(reference).await?;
            }
        }
        rp_db::set_transaction_status(&self.pool, id, "voided").await?;
        rp_db::void_accruals_for_transaction(&self.pool, id).await?;
        Ok(rp_db::get_transaction(&self.pool, id).await?)
    }
}
