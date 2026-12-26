//! Counter checkout, tender resolution, surcharge & credit-limit enforcement,
//! and receipt printing.

use base64::{Engine, engine::general_purpose::STANDARD as BASE64_STANDARD};
use chrono::Utc;
use rp_db::DbError;
use rp_db::models::{
    ArLedgerEntry, InventoryLedgerEntry, PaymentRow, PriceException, SaleSignature, Transaction,
    TransactionLine,
};
use rp_delivery::pod::PodSignature;
use rp_domain::Money;
use rp_payments::SurchargeRule;
use rp_sync::{Outbox, OutboxEntry};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::Edge;
use crate::error::EdgeError;
use crate::fulfilment::{mode_is_queued, normalize_fulfilment_mode, validate_ship_to};
use crate::hw::{ReceiptData, ReceiptLine};
use crate::payments::{
    PaymentProvider, PaymentRequest, PaymentResult, PaymentStatus, TenderKind, compute_surcharge,
    surcharge_rule_for,
};
use crate::pricing::{PricingContext, price_lines};
use crate::spiffs::AccrualLine;
use crate::types::{CompletedSale, SaleInput, SaleSignatureInput, TenderInput};

/// Maximum decoded signature image: a 640x220 canvas PNG is a few
/// tens of KB; 1 MB is a generous cap that still keeps the base64
/// column small.
const MAX_SIGNATURE_BYTES: usize = 1_000_000;

/// Printed-name cap from the old `frmSignature` (`MaxLength` 26).
const MAX_SIGNER_NAME_CHARS: usize = 26;

/// Validate a till-captured signature (feature #6) into its capture
/// bytes + printed name. Runs before any pricing, card authorization
/// or write, so a bad signature leaves nothing behind.
fn validate_sale_signature(input: &SaleSignatureInput) -> Result<(Vec<u8>, String), EdgeError> {
    let signer_name = input.signer_name.trim().to_string();
    if signer_name.is_empty() {
        return Err(EdgeError::InvalidInput(
            "signature needs a printed name".to_string(),
        ));
    }
    if signer_name.chars().count() > MAX_SIGNER_NAME_CHARS {
        return Err(EdgeError::InvalidInput(format!(
            "printed name must be at most {MAX_SIGNER_NAME_CHARS} characters"
        )));
    }
    let bytes = BASE64_STANDARD
        .decode(input.signature_b64.trim())
        .map_err(|_| EdgeError::InvalidInput("signature is not valid base64".to_string()))?;
    if bytes.is_empty() {
        return Err(EdgeError::InvalidInput(
            "signature capture is empty".to_string(),
        ));
    }
    if bytes.len() > MAX_SIGNATURE_BYTES {
        return Err(EdgeError::InvalidInput(format!(
            "signature image is too large ({} bytes, max {MAX_SIGNATURE_BYTES})",
            bytes.len()
        )));
    }
    Ok((bytes, signer_name))
}
/// One resolved tender: what the customer owes on it, the surcharge
/// (card only) and the total actually collected.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ResolvedTender {
    pub(super) kind: TenderKind,
    /// Portion of the pre-surcharge total this tender covers.
    pub(super) tendered: Money,
    pub(super) surcharge: Money,
    /// Total collected (`tendered + surcharge`).
    pub(super) charged: Money,
    /// The reference the counter supplied with the tender (only
    /// E-Transfer uses it — the customer's confirmation number).
    pub(super) reference: Option<String>,
}

/// Resolve tender amounts against a pre-surcharge total.
///
/// `None` amounts mean "the remaining balance". Cash may exceed the
/// remainder (the excess is change due); card / charge
/// tenders may not exceed it. Under-tendering is an error. A tender's
/// surcharge comes from `rules` via
/// [`rp_payments::compute_surcharge`] (default rules: 3% on card
/// only).
pub(super) fn resolve_tenders(
    tenders: &[TenderInput],
    pre_surcharge_total: Money,
    rules: &[SurchargeRule],
) -> Result<(Vec<ResolvedTender>, Money), EdgeError> {
    let currency = pre_surcharge_total.currency();
    let zero = Money::zero(currency);
    let mut remaining = pre_surcharge_total;
    let mut resolved = Vec::with_capacity(tenders.len());
    for tender in tenders {
        let amount = match tender.amount {
            Some(amount) => amount,
            None => {
                if remaining.is_negative() {
                    zero
                } else {
                    remaining
                }
            }
        };
        if amount.is_negative() {
            return Err(EdgeError::InvalidInput(format!(
                "tender amount must not be negative: {}",
                amount.amount()
            )));
        }
        if tender.kind != TenderKind::Cash && amount.amount() > remaining.amount() {
            return Err(EdgeError::InvalidInput(format!(
                "{:?} tender {} exceeds the remaining balance {}",
                tender.kind,
                amount.amount(),
                remaining.amount()
            )));
        }
        let surcharge = compute_surcharge(surcharge_rule_for(tender.kind, rules), amount);
        let charged = amount.checked_add(surcharge)?;
        remaining = remaining.checked_sub(amount)?;
        resolved.push(ResolvedTender {
            kind: tender.kind,
            tendered: amount,
            surcharge,
            charged,
            reference: tender.reference.clone(),
        });
    }
    if remaining.amount() > Decimal::ZERO {
        return Err(EdgeError::InvalidInput(format!(
            "tenders cover {} but the total is {}; {} is still owed",
            pre_surcharge_total
                .checked_sub(remaining)
                .map(|m| m.amount())
                .unwrap_or_default(),
            pre_surcharge_total.amount(),
            remaining.amount()
        )));
    }
    let change_due = if remaining.is_negative() {
        Money::new(-remaining.amount(), currency)
    } else {
        zero
    };
    Ok((resolved, change_due))
}

/// The gift-card tender has no ledger behind it yet: accepting
/// it would auto-approve any amount against no stored balance.
/// Every money-taking path rejects it server-side until a real
/// gift-card ledger exists.
pub(super) fn reject_gift_card_tender(kind: TenderKind) -> Result<(), EdgeError> {
    if kind == TenderKind::GiftCard {
        return Err(EdgeError::InvalidInput(
            "gift-card tender is not supported yet (no gift-card ledger); \
             use cash, card, e-transfer or charge account"
                .to_string(),
        ));
    }
    Ok(())
}

/// A peeked, not-yet-consumed override token (audit S2). Checkout
/// peeks before card authorization, then consumes this inside the
/// persist transaction so consumption and sale commit together.
pub(crate) struct OverrideUse {
    pub(crate) approver_id: Uuid,
    pub(crate) token: String,
    pub(crate) redemption: rp_db::OverrideRedemption,
}

impl Edge {
    /// Below-cost manual discounts need manager authority.
    /// Two ways to hold it: the signed-in cashier's own role
    /// (`PosPriceOverride`, Manager/Admin only), or a single-use
    /// override token minted by a manager PIN verification for
    /// this requesting user/session, store and action (audit S2 —
    /// the old reusable 15-minute audit-row window is gone).
    /// Returns the peeked token use to consume inside the persist
    /// transaction, or `None` when no token is needed (nothing
    /// below cost, or the cashier's own role covers it — in both
    /// cases a presented token is left unconsumed).
    /// Scoped to manual lines only (discount % or explicit
    /// manual unit price): matrix / promo / discount-card
    /// pricing below cost is a configured pricing decision,
    /// not a clerk edit, and stays allowed. Cost is the higher
    /// of the line's entered cost and the product's stored
    /// standard cost, so understating the entered cost cannot
    /// slip under the gate. Unknown users fail closed.
    pub(crate) async fn enforce_below_cost_manual_discounts(
        &self,
        input: &SaleInput,
        priced: &crate::pricing::PricedSale,
        cashier_id: Option<Uuid>,
        session_id: Option<Uuid>,
    ) -> Result<Option<OverrideUse>, EdgeError> {
        let mut below_cost: Vec<String> = Vec::new();
        for (entered, line) in input.lines.iter().zip(&priced.lines) {
            let manual = entered
                .manual_discount_pct
                .is_some_and(|pct| pct > Decimal::ZERO)
                || entered.manual_unit_price.is_some();
            if !manual {
                continue;
            }
            // Slice 27: stored standard cost is per BASE unit;
            // scale by the line factor so it compares against
            // the per-alternate-unit price like with like.
            let stored_cost = rp_db::get_product(&self.pool, line.product_id)
                .await
                .map(|product| product.standard_cost * line.to_base_factor)
                .unwrap_or(Decimal::ZERO);
            let cost = line.unit_cost.amount().max(stored_cost);
            if line.unit_price.amount() < cost {
                below_cost.push(format!(
                    "{} priced {} below cost {}",
                    line.sku,
                    line.unit_price.amount(),
                    cost
                ));
            }
        }
        if below_cost.is_empty() {
            return Ok(None);
        }
        let actor = match cashier_id {
            Some(actor) => Some(actor),
            None => rp_db::open_till_for_store(&self.pool, self.config.store_id)
                .await
                .ok()
                .flatten()
                .map(|till| till.cashier_id),
        };
        let holds_permission = |user_id: Uuid| async move {
            rp_db::get_user_by_id(&self.pool, user_id)
                .await
                .ok()
                .and_then(|user| rp_auth::role_from_id(user.role_id))
                .is_some_and(|role| role.has_permission(rp_auth::Permission::PosPriceOverride))
        };
        if let Some(actor) = actor
            && holds_permission(actor).await
        {
            return Ok(None);
        }
        // Token path: bound to the requesting cashier (and session
        // when the HTTP layer supplied one). No actor = no binding
        // possible = fail closed.
        if let (Some(actor), Some(token)) = (
            actor,
            input
                .price_override_token
                .as_deref()
                .map(str::trim)
                .filter(|token| !token.is_empty()),
        ) {
            let redemption = rp_db::OverrideRedemption {
                org_id: self.config.org_id,
                store_id: self.config.store_id,
                requesting_user_id: actor,
                requesting_session_id: session_id,
                action: rp_db::OVERRIDE_ACTION_BELOW_COST.to_string(),
            };
            if let Some(approver_id) =
                rp_db::peek_override_token(&self.pool, token, &redemption).await?
                && input
                    .price_override_approver_id
                    .is_none_or(|claimed| claimed == approver_id)
                && holds_permission(approver_id).await
            {
                return Ok(Some(OverrideUse {
                    approver_id,
                    token: token.to_string(),
                    redemption,
                }));
            }
        }
        Err(EdgeError::Forbidden(format!(
            "manual discount below cost requires a Manager or Admin \
             (manager override PIN for this ticket): {}",
            below_cost.join("; ")
        )))
    }

    /// Roll back already-authorized card tenders when a later
    /// split-tender fails or the local commit fails. A void that
    /// itself fails is NOT swallowed: it is recorded as a
    /// `void_failed` audit row (entity = payment reference) so
    /// the possibly-live authorization is visible for manual
    /// follow-up instead of silently orphaned. `actor` is the
    /// signed-in cashier when known; the open till's cashier is
    /// the fallback, and with neither the store id stands in as
    /// actor with `actor_unknown` flagged in the row — a visible
    /// row with a placeholder actor beats no row at all.
    pub(crate) async fn void_authorized_cards(
        &self,
        provider: &dyn PaymentProvider,
        refs: &[String],
        actor: Option<Uuid>,
        context: &str,
    ) {
        for reference in refs.iter().rev() {
            let failure = match provider.void(reference).await {
                Ok(result) if result.status == PaymentStatus::Voided => None,
                Ok(result) => Some(format!(
                    "provider returned {:?} for void of {reference}",
                    result.status
                )),
                Err(err) => Some(err.to_string()),
            };
            let Some(error) = failure else { continue };
            let actor = match actor {
                Some(actor) => Some(actor),
                None => rp_db::open_till_for_store(&self.pool, self.config.store_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|till| till.cashier_id),
            };
            let entry = rp_db::NewAuditLog::new(
                self.config.org_id,
                actor.unwrap_or(self.config.store_id),
                rp_db::audit::action::VOID_FAILED,
                "payment",
                reference.clone(),
            )
            .store(self.config.store_id)
            .after(serde_json::json!({
                "context": context,
                "provider": provider.name(),
                "error": error,
                "actor_unknown": actor.is_none(),
            }));
            // The audit write is the last resort: if the database
            // itself is the failure, there is nowhere left to
            // record it from here.
            let _ = rp_db::record_audit_log(&self.pool, &entry).await;
        }
    }
}

impl Edge {
    // --- checkout -----------------------------------------------------------

    /// Complete a sale offline: price, authorize card tenders, then
    /// write transaction + lines + inventory deltas + AR entry (charge
    /// account) + payment rows + outbox entries in one local SQLite
    /// transaction. Prints the receipt (best-effort) and kicks the
    /// drawer when cash was taken.
    pub async fn checkout(
        &self,
        input: SaleInput,
        provider: &dyn PaymentProvider,
    ) -> Result<CompletedSale, EdgeError> {
        self.checkout_as(input, provider, None).await
    }

    /// Same as [`Edge::checkout`], stamping `cashier_id` when supplied
    /// (falling back to the open till's cashier when `None`). Any card
    /// authorization taken before a split-tender decline or failed DB
    /// commit is automatically voided via [`PaymentProvider::void`].
    pub async fn checkout_as(
        &self,
        input: SaleInput,
        provider: &dyn PaymentProvider,
        cashier_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        self.checkout_as_session(input, provider, cashier_id, None)
            .await
    }

    /// [`Edge::checkout_as`] with the requesting session id, so a
    /// manager-override token minted for that session can redeem
    /// (audit S2). The HTTP layer passes `AuthSession::session_id`.
    pub async fn checkout_as_session(
        &self,
        input: SaleInput,
        provider: &dyn PaymentProvider,
        cashier_id: Option<Uuid>,
        session_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        self.validate_lines(&input.lines)?;
        self.ensure_sale_not_merged(&input).await?;
        if input.tenders.is_empty() {
            return Err(EdgeError::InvalidInput("sale has no tenders".to_string()));
        }
        for tender in &input.tenders {
            reject_gift_card_tender(tender.kind)?;
        }
        if input
            .tenders
            .iter()
            .any(|t| t.kind == TenderKind::ChargeAccount)
            && input.customer_id.is_none()
        {
            return Err(EdgeError::InvalidInput(
                "charge-account tender requires a customer".to_string(),
            ));
        }
        // Till-captured signature (feature #6): validated up front,
        // before any card authorization or write. The bytes + name
        // are carried into the persist step, which stamps them with
        // the sale time and stores them in `sale_signatures` in the
        // same transaction as the sale.
        // Fulfilment pick + temp ship-to (Wave 7 #21/#26):
        // validated before pricing / authorization, like the
        // signature, so a bad pick leaves nothing behind.
        let fulfilment_mode = normalize_fulfilment_mode(input.fulfilment_mode.as_deref())?;
        let ship_to = validate_ship_to(input.ship_to.as_ref())?;
        // Item prompts (Wave 8 #28) + discount card (#15):
        // both validated before pricing / authorization, like
        // the signature, so a missing required answer or a
        // bad card leaves nothing behind. The prompt snapshot
        // per line rides into the persist step.
        let prompt_snapshots = self.validate_prompt_answers(&input.lines, true).await?;
        let discount_card = self
            .resolve_discount_card(input.discount_card_number.as_deref(), input.customer_id)
            .await?;
        let signature_bytes: Option<(Vec<u8>, String)> = match &input.signature {
            None => None,
            Some(signature) => Some(validate_sale_signature(signature)?),
        };
        let ctx = PricingContext::load(
            &self.pool,
            self.config.org_id,
            self.config.store_id,
            self.currency(),
        )
        .await;
        let price_level_id = self.effective_price_level(&input).await;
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
        // Below-cost manual discount gate: after pricing (the
        // final unit price is what counts), before any tender
        // resolution or card authorization.
        let override_use = self
            .enforce_below_cost_manual_discounts(&input, &priced, cashier_id, session_id)
            .await?;
        let validated_approver = override_use.as_ref().map(|use_| use_.approver_id);
        let pre_surcharge = priced
            .subtotal
            .checked_add(priced.tax_total)?
            .checked_add(priced.eco_fee_total)?;
        let (resolved, change_due) =
            resolve_tenders(&input.tenders, pre_surcharge, &self.surcharge_rules())?;
        let pos_fee_total = resolved
            .iter()
            .map(|t| t.surcharge)
            .fold(Money::zero(self.currency()), |acc, s| {
                acc.checked_add(s).unwrap_or(acc)
            });
        let grand_total = pre_surcharge.checked_add(pos_fee_total)?;

        // Charge-account credit check (Phase 3): runs before any card
        // authorization or write, so a blocked charge leaves nothing
        // behind.
        let charge_total = resolved
            .iter()
            .filter(|t| t.kind == TenderKind::ChargeAccount)
            .map(|t| t.tendered)
            .fold(Money::zero(self.currency()), |acc, m| {
                acc.checked_add(m).unwrap_or(acc)
            });
        let charge_due_date = self
            .check_charge_credit(input.customer_id, charge_total)
            .await?;

        // Authorize card tenders before writing anything. Track every
        // approved card reference so a later split-tender decline/error
        // or a failed DB commit automatically voids prior authorizations.
        let mut payments: Vec<PaymentResult> = Vec::with_capacity(resolved.len());
        let mut authorized_card_refs: Vec<String> = Vec::new();
        for tender in &resolved {
            match tender.kind {
                kind if kind.is_card() => {
                    let result = match provider
                        .authorize(&PaymentRequest {
                            amount: tender.charged,
                            idempotency_key: Uuid::now_v7(),
                            tender: kind,
                            surcharge: tender.surcharge,
                        })
                        .await
                    {
                        Ok(res) => res,
                        Err(err) => {
                            self.void_authorized_cards(
                                provider,
                                &authorized_card_refs,
                                cashier_id,
                                "checkout",
                            )
                            .await;
                            return Err(EdgeError::Payment(err));
                        }
                    };
                    if result.status != PaymentStatus::Approved {
                        self.void_authorized_cards(
                            provider,
                            &authorized_card_refs,
                            cashier_id,
                            "checkout",
                        )
                        .await;
                        return Err(EdgeError::PaymentDeclined(format!(
                            "card authorization declined (ref {})",
                            result.reference
                        )));
                    }
                    authorized_card_refs.push(result.reference.clone());
                    payments.push(result);
                }
                TenderKind::ETransfer => payments.push(PaymentResult {
                    status: PaymentStatus::Approved,
                    authorization: None,
                    reference: tender
                        .reference
                        .clone()
                        .filter(|reference| !reference.trim().is_empty())
                        .unwrap_or_else(|| "ETRANSFER".to_string()),
                    amount: tender.charged,
                    surcharge: tender.surcharge,
                    tender: TenderKind::ETransfer,
                }),
                TenderKind::Cash => payments.push(PaymentResult {
                    status: PaymentStatus::Approved,
                    authorization: None,
                    reference: "CASH".to_string(),
                    amount: tender.charged,
                    surcharge: tender.surcharge,
                    tender: TenderKind::Cash,
                }),
                TenderKind::ChargeAccount => payments.push(PaymentResult {
                    status: PaymentStatus::Approved,
                    authorization: None,
                    reference: format!(
                        "CHARGE-{}",
                        input
                            .customer_id
                            .map(|id| id.to_string())
                            .unwrap_or_default()
                    ),
                    amount: tender.charged,
                    surcharge: tender.surcharge,
                    tender: TenderKind::ChargeAccount,
                }),
                // Rejected up front by `reject_gift_card_tender`:
                // no gift-card ledger exists to approve against.
                TenderKind::GiftCard => {
                    unreachable!("gift-card tender rejected before authorization")
                }
                // `resolve_tenders` only produces the kinds above;
                // the guard arm covers every card brand.
                _ => unreachable!("unresolved tender kind reached authorization"),
            }
        }

        // Persist the sale in one local SQLite transaction. If ANY DB
        // step or the commit fails, auto-void every card authorization
        // taken above so the customer is never left with an orphaned charge.
        let persist_result: Result<(Uuid, String), EdgeError> = async {
            let tx_id = Uuid::now_v7();
            let now = Utc::now();
            let till = rp_db::open_till_for_store(&self.pool, self.config.store_id).await?;
            let effective_cashier = cashier_id.or_else(|| till.as_ref().map(|t| t.cashier_id));
            let salesperson_id = self
                .resolve_salesperson(input.salesperson_id, effective_cashier)
                .await?;
            // Cashier display-name snapshot for price exceptions
            // (Wave 5 #18), resolved before the transaction opens.
            // Best-effort: an unresolvable cashier (user data not
            // synced yet) snapshots as `None`, never a failed sale.
            let cashier_name = match effective_cashier {
                Some(cashier_id) => rp_db::get_user_by_id(&self.pool, cashier_id)
                    .await
                    .ok()
                    .map(|user| user.display_name),
                None => None,
            };
            let doc_number = format!(
                "TX-{:06}",
                rp_db::count_transactions_for_store(&self.pool, self.config.store_id).await? + 1
            );
            let transaction = Transaction {
                id: tx_id,
                org_id: self.config.org_id,
                store_id: self.config.store_id,
                till_session_id: till.as_ref().map(|t| t.id),
                doc_number: doc_number.clone(),
                doc_type: "sale".to_string(),
                status: "completed".to_string(),
                customer_id: input.customer_id,
                job_id: input.job_id,
                po_number: input.po_number.clone(),
                job_name: input.job_name.clone(),
                salesperson_id,
                cashier_id: effective_cashier,
                currency: self.currency().code().to_string(),
                subtotal: priced.subtotal.amount(),
                tax_total: priced.tax_total.amount(),
                eco_fee_total: priced.eco_fee_total.amount(),
                pos_fee_total: pos_fee_total.amount(),
                grand_total: grand_total.amount(),
                deposit_paid: Money::zero(self.currency()).amount(),
                fulfillment_mode: fulfilment_mode.clone(),
                scheduled_at: None,
                completed_at: Some(now),
                created_at: now,
            };

            let mut db_tx = self.pool.begin().await.map_err(DbError::Sqlx)?;
            rp_db::insert_transaction(&mut *db_tx, &transaction).await?;
            // Fulfilment queue stamp (#21/#26), same transaction
            // as the sale: will-call / delivery / pickup enter
            // the queue open; take-now is fulfilled on the spot
            // and never queued.
            let queued = mode_is_queued(&fulfilment_mode);
            rp_db::set_transaction_fulfilment_exec(
                &mut *db_tx,
                tx_id,
                input.required_by,
                if queued { "open" } else { "fulfilled" },
                if queued { None } else { Some(now) },
                ship_to.as_ref(),
            )
            .await?;
            // Discount-card snapshot (#15), same transaction:
            // stamped only when the card set at least one
            // line's price, so the invoice names a discount
            // that actually applied.
            if priced.discount_card_applied {
                rp_db::set_transaction_discount_card_exec(
                    &mut *db_tx,
                    tx_id,
                    priced.discount_card.as_ref(),
                )
                .await?;
            }
            // Till-captured signature, in the same transaction as
            // the sale: a failed sale never leaves a signature
            // behind, and a signature never lands without its sale.
            // `PodSignature` computes the stored SHA-256 from the
            // validated bytes.
            if let Some((bytes, signer_name)) = &signature_bytes {
                let captured = PodSignature::capture(bytes.clone(), signer_name.clone(), now)
                    .map_err(|err| EdgeError::InvalidInput(err.to_string()))?;
                rp_db::insert_sale_signature_exec(
                    &mut *db_tx,
                    &SaleSignature {
                        id: Uuid::now_v7(),
                        transaction_id: tx_id,
                        signature_b64: captured.to_b64(),
                        signature_sha256: captured.sha256_hex.clone(),
                        signer_name: captured.signer_name.clone(),
                        captured_at: now,
                        created_at: now,
                    },
                )
                .await?;
            }
            let mut outbox_entries: Vec<OutboxEntry> = Vec::new();
            let mut accrual_lines: Vec<AccrualLine> = Vec::new();
            for (index, line) in priced.lines.iter().enumerate() {
                let line_id = Uuid::now_v7();
                rp_db::insert_transaction_line(
                    &mut *db_tx,
                    &TransactionLine {
                        id: line_id,
                        transaction_id: tx_id,
                        line_no: (index + 1) as i32,
                        product_id: line.product_id,
                        description: line.description.clone(),
                        qty: line.qty,
                        uom_code: line.uom.clone(),
                        unit_price: line.unit_price.amount(),
                        base_unit_cost: line.unit_cost.amount(),
                        tint_unit_cost: Money::zero(self.currency()).amount(),
                        discount_amount: Money::zero(self.currency()).amount(),
                        tax_amount: line.tax_amount.amount(),
                        eco_fee_amount: line.eco_fee_amount.amount(),
                        line_total: line.line_total.amount(),
                        tint_formula_id: None,
                        prompts_json: prompt_snapshots[index].clone(),
                        vertical_spec_json: serde_json::json!({}),
                        linked_po_line_id: None,
                        fulfilled_qty: line.qty,
                    },
                )
                .await?;
                // Price exception (Wave 5 #18, slice 21): one
                // audit row per manually discounted line, in the
                // same transaction as the sale. Wave 5 tills fold
                // the discount into `unit_price` and pricing may
                // move the final price further (matrix / promo);
                // slice 21 explicit manual prices ARE the final
                // price. Original / edited / final, the clerk's
                // reason and the validated approver are all
                // recorded so the row says what actually happened.
                let entered_line = &input.lines[index];
                let manual_pct = entered_line
                    .manual_discount_pct
                    .filter(|pct| *pct > Decimal::ZERO);
                if manual_pct.is_some() || entered_line.manual_unit_price.is_some() {
                    let entered = entered_line;
                    let final_price = line.unit_price.amount();
                    let original_price = entered
                        .list_unit_price
                        .unwrap_or(entered.unit_price)
                        .amount();
                    // A manual price with no reported percent
                    // derives it from original -> final, so the
                    // report never shows a 0% manual edit.
                    let discount_pct = manual_pct.unwrap_or_else(|| {
                        if original_price.is_zero() {
                            Decimal::ZERO
                        } else {
                            ((original_price - final_price) / original_price
                                * Decimal::from(100))
                            .round_dp(4)
                        }
                    });
                    let margin_amount = final_price - line.unit_cost.amount();
                    let margin_pct = if final_price.is_zero() {
                        None
                    } else {
                        Some((margin_amount / final_price * Decimal::from(100)).round_dp(4))
                    };
                    rp_db::insert_price_exception_exec(
                        &mut *db_tx,
                        &PriceException {
                            id: Uuid::now_v7(),
                            org_id: self.config.org_id,
                            store_id: self.config.store_id,
                            transaction_id: tx_id,
                            doc_number: doc_number.clone(),
                            cashier_id: effective_cashier,
                            cashier_name: cashier_name.clone(),
                            product_id: line.product_id,
                            sku: line.sku.clone(),
                            description: line.description.clone(),
                            qty: line.qty,
                            original_unit_price: original_price,
                            edited_unit_price: entered
                                .manual_unit_price
                                .unwrap_or(entered.unit_price)
                                .amount(),
                            final_unit_price: final_price,
                            unit_cost: line.unit_cost.amount(),
                            margin_amount,
                            margin_pct,
                            discount_pct,
                            reason: entered
                                .manual_discount_reason
                                .as_deref()
                                .map(str::trim)
                                .filter(|reason| !reason.is_empty())
                                .map(str::to_string),
                            approved_by_user_id: validated_approver,
                            created_at: now,
                        },
                    )
                    .await?;
                }
                accrual_lines.push(AccrualLine {
                    line_id,
                    product_id: line.product_id,
                    // Spiffs accrue per base unit sold.
                    qty: line.base_qty,
                    line_total: line.line_total.amount(),
                    unit_cost: line.unit_cost.amount(),
                });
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
                        // Ledger cost is per BASE unit: line cost
                        // (per sold unit) / factor, scale 4.
                        unit_cost: (line.unit_cost.amount() / line.to_base_factor)
                            .round_dp_with_strategy(
                                4,
                                rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                            ),
                        reason_type: "sale".to_string(),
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
                        "reason_type": "sale",
                        "reference_id": tx_id.to_string(),
                        "created_at": now.to_rfc3339(),
                    }),
                ));
            }

            // Spiff accrual, in the same transaction as the sale.
            if let Some(rep_id) = transaction.salesperson_id {
                self.accrue_spiffs_for_sale(
                    &mut db_tx,
                    tx_id,
                    rep_id,
                    &accrual_lines,
                    now.date_naive(),
                )
                .await?;
            }

            // Charge-account AR entry (the charge portion only — card
            // surcharges never land on AR).
            if !charge_total.is_zero() {
                let customer_id = input.customer_id.expect("charge requires a customer");
                let ar_id = Uuid::now_v7();
                rp_db::insert_ar_entry_exec(
                    &mut *db_tx,
                    &ArLedgerEntry {
                        id: ar_id,
                        org_id: self.config.org_id,
                        store_id: self.config.store_id,
                        customer_id,
                        job_id: input.job_id,
                        entry_type: "charge".to_string(),
                        reference_type: "transaction".to_string(),
                        reference_id: tx_id,
                        amount: charge_total.amount(),
                        due_date: charge_due_date,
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
                        "amount": charge_total.amount().to_string(),
                        "entry_type": "charge",
                        "reference_type": "transaction",
                        "reference_id": tx_id.to_string(),
                        "due_date": charge_due_date.map(|d| d.to_string()),
                        "job_id": input.job_id.map(|id| id.to_string()),
                        "created_at": now.to_rfc3339(),
                    }),
                ));
            }

            for payment in &payments {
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
            }

            outbox_entries.push(OutboxEntry::new(
                self.config.store_id,
                "transaction",
                tx_id,
                serde_json::json!({
                    "id": tx_id.to_string(),
                    "doc_number": doc_number,
                    "doc_type": "sale",
                    "status": "completed",
                    "customer_id": input.customer_id.map(|id| id.to_string()),
                    "job_id": input.job_id.map(|id| id.to_string()),
                    "po_number": input.po_number.clone(),
                    "subtotal": priced.subtotal.amount().to_string(),
                    "tax_total": priced.tax_total.amount().to_string(),
                    "eco_fee_total": priced.eco_fee_total.amount().to_string(),
                    "pos_fee_total": pos_fee_total.amount().to_string(),
                    "grand_total": grand_total.amount().to_string(),
                    "fulfillment_mode": fulfilment_mode.clone(),
                    "required_by": input.required_by.map(|d| d.to_string()),
                    "fulfilment_state": if mode_is_queued(&fulfilment_mode) { "open" } else { "fulfilled" },
                    "ship_to": ship_to.clone(),
                    "discount_card_number": if priced.discount_card_applied {
                        priced.discount_card.as_ref().map(|c| c.number.clone())
                    } else {
                        None
                    },
                }),
            ));
            for entry in &outbox_entries {
                Outbox::enqueue_exec(&mut *db_tx, entry).await?;
            }
            // Audit S2: consume the override token in the same
            // transaction as the sale. A token redeemed (or expired)
            // since the peek aborts the sale; card authorizations
            // are voided by the persist error path.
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
            Ok((tx_id, doc_number))
        }
        .await;

        let (tx_id, doc_number) = match persist_result {
            Ok(ok) => ok,
            Err(err) => {
                self.void_authorized_cards(provider, &authorized_card_refs, cashier_id, "checkout")
                    .await;
                return Err(err);
            }
        };

        // Best-effort receipt + drawer kick, after the commit.
        let kick_drawer = payments.iter().any(|p| p.tender == TenderKind::Cash);
        let receipt_printed = self
            .print_receipt_async(
                ReceiptData {
                    store_name: self.config.store_name.clone(),
                    doc_number: doc_number.clone(),
                    lines: priced
                        .lines
                        .iter()
                        .enumerate()
                        .map(|(index, l)| ReceiptLine {
                            description: l.description.clone(),
                            qty: l.qty,
                            unit_price: l.unit_price,
                            line_total: l.line_total,
                            // Prompt answers print under the line
                            // (#28), as on the invoice.
                            notes: prompt_snapshots[index]
                                .as_array()
                                .map(|answers| {
                                    answers
                                        .iter()
                                        .filter_map(|a| {
                                            Some(format!(
                                                "{} {}",
                                                a.get("text")?.as_str()?,
                                                a.get("answer")?.as_str()?
                                            ))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                        })
                        .collect(),
                    discount_card: if priced.discount_card_applied {
                        priced.discount_card.as_ref().map(|c| c.display_label())
                    } else {
                        None
                    },
                    subtotal: priced.subtotal,
                    tax_total: priced.tax_total,
                    eco_fee_total: priced.eco_fee_total,
                    pos_fee_total,
                    grand_total,
                    payments: payments.iter().map(Self::payment_summary).collect(),
                    change_due,
                },
                kick_drawer,
            )
            .await;
        let _ = self.events.send(
            serde_json::json!({
                "type": "sale_completed",
                "store_id": self.config.store_id.to_string(),
                "transaction_id": tx_id.to_string(),
                "doc_number": doc_number,
                "doc_type": "sale",
                "grand_total": grand_total.amount().to_string(),
            })
            .to_string(),
        );
        Ok(CompletedSale {
            transaction_id: tx_id,
            doc_number,
            subtotal: priced.subtotal,
            tax_total: priced.tax_total,
            eco_fee_total: priced.eco_fee_total,
            pos_fee_total,
            grand_total,
            change_due,
            payments,
            receipt_printed,
            return_reason_code_id: None,
            fulfilment_mode: Some(fulfilment_mode.clone()),
            required_by: input.required_by,
            fulfilment_state: Some(
                if mode_is_queued(&fulfilment_mode) {
                    "open"
                } else {
                    "fulfilled"
                }
                .to_string(),
            ),
            tax_exempt: priced.tax_exemption.exempt,
            tax_exempt_warning: priced.tax_exemption.warning(),
            discount_card_number: if priced.discount_card_applied {
                priced.discount_card.as_ref().map(|c| c.number.clone())
            } else {
                None
            },
            discount_card_name: if priced.discount_card_applied {
                priced.discount_card.as_ref().and_then(|c| c.name.clone())
            } else {
                None
            },
            discount_card_pct: if priced.discount_card_applied {
                priced.discount_card.as_ref().map(|c| c.discount_pct)
            } else {
                None
            },
            discount_card_applied: priced.discount_card_applied,
        })
    }

    /// HTTP checkout: uses the configured default provider (or the
    /// mock provider installed by `rp-server edge`). A card tender
    /// with no provider configured is a 503-style error here.
    pub async fn checkout_with_default_provider(
        &self,
        input: SaleInput,
    ) -> Result<CompletedSale, EdgeError> {
        self.checkout_with_default_provider_as(input, None).await
    }

    /// HTTP checkout attributed to the signed-in cashier's `user_id`.
    pub async fn checkout_with_default_provider_as(
        &self,
        input: SaleInput,
        cashier_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        self.checkout_with_default_provider_as_session(input, cashier_id, None)
            .await
    }

    /// [`Edge::checkout_with_default_provider_as`] with the
    /// requesting session id for override-token redemption (S2).
    pub async fn checkout_with_default_provider_as_session(
        &self,
        input: SaleInput,
        cashier_id: Option<Uuid>,
        session_id: Option<Uuid>,
    ) -> Result<CompletedSale, EdgeError> {
        let has_card = input.tenders.iter().any(|t| t.kind.is_card());
        let provider = self.http_provider(has_card)?;
        self.checkout_as_session(input, provider.as_ref(), cashier_id, session_id)
            .await
    }
}
