//! Public input/output types for the edge daemon.
//!
//! All money is [`Money`] (`rust_decimal::Decimal`, scale 4) — never
//! floats. All ids are UUIDv7. These types are the JSON wire format
//! for the local HTTP API as well as the Rust API (`SaleInput` is the
//! `POST /pos/transactions` body verbatim).

use chrono::{DateTime, NaiveDate, Utc};
use rp_domain::{Currency, Money};
use rp_payments::SurchargeRule;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::payments::{PaymentResult, TenderKind};

/// Static configuration for one store edge node.
///
/// Remote HQ (Phase 8): the push target is NOT a field here — the
/// `rp-server` binary constructs `EdgeConfig` with struct literals,
/// so a new required field would break its construction sites.
/// Instead [`Edge::open`](crate::edge::Edge::open) reads `RP_HQ_URL`
/// and `RP_HQ_TOKEN` from the environment (both must be non-empty),
/// or call [`Edge::set_remote_hq`](crate::edge::Edge::set_remote_hq).
///
/// `RP_HQ_TOKEN` is a staff session token with the `SyncIngest`
/// permission (Manager/Admin only, 8h TTL). It is held in memory
/// only and never logged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeConfig {
    pub store_id: Uuid,
    pub org_id: Uuid,
    /// sqlx URL, e.g. `sqlite:edge.db` or `sqlite::memory:`.
    pub db_url: String,
    pub store_name: String,
    /// Currency used to seed a fresh store row (env `RP_CURRENCY` /
    /// `--currency`). Once the store row exists, the row's saved
    /// currency is the runtime currency (applied at startup and
    /// when the Admin screen saves one), so the Admin screen's
    /// currency governs sales — not this value.
    pub currency: Currency,
    /// Per-tender surcharge rules, applied by
    /// [`rp_payments::compute_surcharge`] at checkout and price
    /// preview. Defaults (see [`EdgeConfig::default_surcharge_rules`])
    /// to a single 3%-on-card rule, preserving the Phase 1 behaviour.
    pub surcharge_rules: Vec<SurchargeRule>,
}

impl EdgeConfig {
    /// The default surcharge rules for a store: one 3% card rule, no
    /// flat fee, no cap. Cash, charge-account and gift-card tenders
    /// carry no surcharge unless a rule is added for them.
    pub fn default_surcharge_rules(currency: Currency) -> Vec<SurchargeRule> {
        vec![SurchargeRule {
            tender: TenderKind::Card,
            pct: Decimal::from(3),
            flat: Money::zero(currency),
            max: None,
        }]
    }
}

/// One sale line as entered at the counter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaleLineInput {
    pub product_id: Uuid,
    pub sku: String,
    pub description: String,
    pub qty: Decimal,
    pub uom: String,
    /// List / fallback unit price — matrix pricing may replace it.
    pub unit_price: Money,
    pub unit_cost: Money,
    /// Pre-discount list unit price, when the clerk manually
    /// discounted this line at the till (Wave 5 #18). Audit only:
    /// pricing math never reads it — `unit_price` already carries
    /// the discounted price. Checkout copies it into the line's
    /// `price_exceptions` row as the original price. `None` (the
    /// serde default, so older tills keep working) means no
    /// manual edit was reported.
    #[serde(default)]
    pub list_unit_price: Option<Money>,
    /// The manual discount percent the clerk applied at the till
    /// (10 = 10% off), audit only like `list_unit_price`. When
    /// greater than zero, checkout records a `price_exceptions`
    /// row for the line; `None` / zero records nothing.
    #[serde(default)]
    pub manual_discount_pct: Option<Decimal>,
    /// Why the clerk discounted this line (slice 21), free text
    /// from the till, stored on the `price_exceptions` row.
    /// Optional on the wire so older tills (which send no
    /// reason) keep working; the egui till requires one.
    #[serde(default)]
    pub manual_discount_reason: Option<String>,
    /// Explicit manual unit price (slice 21): when present this
    /// IS the final unit price — matrix / contract / promo /
    /// discount-card pricing does not stack on or replace it,
    /// unlike the Wave 5 audit-only pair where the till folds
    /// the discount into `unit_price` and the matrix may still
    /// move the price. `unit_price` / `list_unit_price` then
    /// carry the pre-discount list price for the exception row.
    /// Below cost it needs the same manager authority as a
    /// below-cost manual discount.
    #[serde(default)]
    pub manual_unit_price: Option<Money>,
    /// Item-prompt answers for this line (Wave 8 #28),
    /// collected by the till modal on add-to-cart. Checkout
    /// validates them against the prompts that apply to the
    /// product (required prompts block completion) and
    /// snapshots the answered ones onto the line's
    /// `prompts_json`. Holds carry them in the parked sale
    /// payload, so a resumed hold does not re-prompt answered
    /// lines. Empty (the serde default) = no answers yet.
    #[serde(default)]
    pub prompt_answers: Vec<PromptAnswerInput>,
}

/// One item-prompt answer as entered at the till (Wave 8
/// #28). The prompt text/group are not sent — the server
/// resolves them from `prompt_id` and snapshots them with
/// the answer, so a later prompt edit never rewrites what
/// was asked on a past sale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptAnswerInput {
    pub prompt_id: Uuid,
    pub answer: String,
}

/// One tender as entered at the counter. `amount = None` means "the
/// remaining balance" (the usual counter flow: the last tender covers
/// whatever is left). Cash may exceed the remaining balance (change
/// due); card / charge / gift-card tenders may not. `reference` is
/// the reference recorded with the payment — for E-Transfer the
/// reference the customer supplied (e.g. their confirmation number);
/// other tenders ignore it and record the provider reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TenderInput {
    pub kind: TenderKind,
    pub amount: Option<Money>,
    #[serde(default)]
    pub reference: Option<String>,
}

/// Result of a further layaway payment (slice 11,
/// `POST /pos/layaways/{id}/payment`). Amounts are `Decimal`
/// (serialized as decimal strings, never floats).
/// `balance_owing = grand_total - deposit_paid - pos_fee_total`
/// after the payment; `completed` is true when the balance
/// reached zero and the layaway completed (stock posted).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayawayPaymentResult {
    pub transaction_id: Uuid,
    pub doc_number: String,
    pub balance_owing: Decimal,
    pub completed: bool,
}

/// One line of a converted quote (slice 11): what the till needs
/// to load the cart. Pricing is NOT carried — the till re-prices
/// through the normal sale path at completion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertedQuoteLine {
    pub product_id: Uuid,
    pub qty: Decimal,
    pub description: String,
}

/// Result of converting an open quote (slice 11,
/// `POST /pos/quotes/{id}/convert`): the quote is closed
/// (`status = 'converted'`) and its customer / job / PO / lines
/// are handed to the till. Abandoning the ticket after convert
/// loses the quote — same semantics as resuming a hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertedQuote {
    pub transaction_id: Uuid,
    pub doc_number: String,
    pub customer_id: Option<Uuid>,
    pub job_name: Option<String>,
    pub po_number: Option<String>,
    pub lines: Vec<ConvertedQuoteLine>,
}

/// A customer signature captured at the till for a sale (feature
/// #6, decompile `frmSignature`): the PNG bytes from the till
/// canvas as standard base64 plus the printed name. Validated in
/// `checkout` — non-empty, valid base64, decoded bytes under the
/// 1 MB cap, printed name present and at most 26 chars (the old
/// form's `MaxLength`) — via `rp_delivery::pod::PodSignature`,
/// which also computes the stored SHA-256.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaleSignatureInput {
    pub signature_b64: String,
    pub signer_name: String,
}

/// A sale (or quote / hold) as entered at the counter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaleInput {
    pub customer_id: Option<Uuid>,
    pub job_id: Option<Uuid>,
    /// The price level to price this sale at. When `None`, the
    /// customer's stored level is used (when the sale has a
    /// customer); otherwise list pricing applies.
    #[serde(default)]
    pub price_level_id: Option<Uuid>,
    /// The job name printed on the invoice (free text; distinct
    /// from `job_id`, which points at a `customer_jobs` row).
    #[serde(default)]
    pub job_name: Option<String>,
    /// The rep for this sale. When `None`, checkout falls back to
    /// the signed-in cashier's linked rep row (see
    /// `Edge::resolve_salesperson`); a sale with no rep earns no
    /// spiffs and no commission.
    #[serde(default)]
    pub salesperson_id: Option<Uuid>,
    pub lines: Vec<SaleLineInput>,
    pub tenders: Vec<TenderInput>,
    pub po_number: Option<String>,
    /// Till-captured customer signature, when one was taken.
    /// `checkout` stores it in `sale_signatures` in the same
    /// transaction as the sale; the invoice endpoint returns it so
    /// reprint / history show who signed. Optional on purpose: the
    /// old form asked "Exit without Signature Capture?" when the
    /// clerk skipped it, so a sale without one still completes.
    /// Holds, quotes and layaways ignore it.
    #[serde(default)]
    pub signature: Option<SaleSignatureInput>,
    /// Till fulfilment pick (Wave 7 #21): `take_now` (default,
    /// also `counter`), `will_call`, `delivery` or `pickup`.
    /// Will-call / delivery / pickup sales enter the open
    /// fulfilment queue; take-now sales never do.
    #[serde(default)]
    pub fulfilment_mode: Option<String>,
    /// Date a will-call / delivery order is required by
    /// (Wave 7 #21). `None` = no date promised; undated orders
    /// sort after dated ones in the queue.
    #[serde(default)]
    pub required_by: Option<NaiveDate>,
    /// Temporary per-order ship-to (Wave 7 #26): where this
    /// order goes when it differs from the customer's saved
    /// ship-to / billing address. Prints on the packing slip;
    /// billing on the invoice / AR is untouched.
    #[serde(default)]
    pub ship_to: Option<rp_db::ShipToAddress>,
    /// Discount / loyalty card number scanned or typed at
    /// the till (Wave 8 #15). `None` / blank = no card. An
    /// unknown, inactive, expired or other-customer card is
    /// rejected with a clear error at preview / checkout /
    /// quote / layaway — never silently ignored. Pricing is
    /// `min(level, promo, card)`: never stacked, never
    /// raised, and never a #18 price exception.
    #[serde(default)]
    pub discount_card_number: Option<String>,
    /// Manager/Admin who approved a below-cost manual discount
    /// for this ticket via the override-PIN flow (slice 21).
    /// Naming someone is not enough (audit S2): checkout honours
    /// it only with the single-use `price_override_token` minted
    /// by that PIN verification, bound to the requesting
    /// user/session, this store and the below-cost action, and
    /// consumed atomically with the sale. The validated approver
    /// is stamped on each `price_exceptions` row.
    #[serde(default)]
    pub price_override_approver_id: Option<Uuid>,
    /// Single-use manager-override token from
    /// `POST /pos/auth/override-verify` (audit S2). Write-only on
    /// the wire: `skip_serializing` keeps it out of parked-hold
    /// payloads and any echoed sale JSON — a hold resumed later
    /// needs a fresh PIN verification. Never log a `SaleInput`
    /// carrying one.
    #[serde(default, skip_serializing)]
    pub price_override_token: Option<String>,
}

/// One returned line: a quantity of a product from the original sale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnLineInput {
    pub product_id: Uuid,
    pub qty: Decimal,
}

/// Outcome of a completed sale or return.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompletedSale {
    pub transaction_id: Uuid,
    pub doc_number: String,
    pub subtotal: Money,
    pub tax_total: Money,
    pub eco_fee_total: Money,
    pub pos_fee_total: Money,
    pub grand_total: Money,
    pub change_due: Money,
    pub payments: Vec<PaymentResult>,
    /// False when no printer was configured (the sale still succeeds)
    /// or the printer failed; true when the receipt printed.
    pub receipt_printed: bool,
    /// The return reason code picked for this document (Wave 7
    /// #27); `None` on sales. Returns always carry one — the
    /// return path rejects a missing/inactive pick.
    #[serde(default)]
    pub return_reason_code_id: Option<Uuid>,
    /// Stored fulfilment mode (Wave 7 #21): `counter` for
    /// take-now, else `will_call` / `delivery` / `pickup`.
    #[serde(default)]
    pub fulfilment_mode: Option<String>,
    /// Required-by date stamped on the order, when given.
    #[serde(default)]
    pub required_by: Option<NaiveDate>,
    /// `open` (queued) | `fulfilled` (take-now, or marked).
    #[serde(default)]
    pub fulfilment_state: Option<String>,
    /// True when a valid tax-exempt cert (own or group,
    /// Wave 8 #23) zeroed this sale's tax.
    #[serde(default)]
    pub tax_exempt: bool,
    /// Till warning when tax applied despite a cert on file
    /// (expired cert / retired group); `None` otherwise.
    #[serde(default)]
    pub tax_exempt_warning: Option<String>,
    /// Discount card that set at least one line's price
    /// (Wave 8 #15), named for the till/invoice; `None`
    /// when no card was presented or the level/promo price
    /// beat the card on every line. Always `None` on
    /// returns (original price stands).
    #[serde(default)]
    pub discount_card_number: Option<String>,
    #[serde(default)]
    pub discount_card_name: Option<String>,
    #[serde(default)]
    pub discount_card_pct: Option<Decimal>,
    /// True when the card candidate was the lowest price on
    /// at least one line.
    #[serde(default)]
    pub discount_card_applied: bool,
}

/// One priced line in a [`PricePreview`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PricePreviewLine {
    pub product_id: Uuid,
    pub description: String,
    pub qty: Decimal,
    /// Slice 27 sold UOM + exact base units (qty * factor).
    #[serde(default)]
    pub uom: String,
    #[serde(default)]
    pub base_qty: Decimal,
    #[serde(default)]
    pub to_base_factor: Decimal,
    pub unit_price: Money,
    pub line_total: Money,
    pub tax_amount: Money,
    pub eco_fee_amount: Money,
    /// The promotion that set this line's price, when a promo
    /// candidate beat the matrix/level price (migration `0030`).
    #[serde(default)]
    pub promotion_id: Option<Uuid>,
    #[serde(default)]
    pub promotion_name: Option<String>,
    /// True when the discount-card candidate set this
    /// line's price (Wave 8 #15; mutually exclusive with a
    /// promotion naming the line — the lowest wins).
    #[serde(default)]
    pub discount_card_applied: bool,
    /// The pricing rule that set this line's price (level /
    /// contract / job), when one won (slice 21) — lets the till
    /// label a contract price instead of showing its local
    /// level estimate. `None` = list, promo, card, or manual.
    #[serde(default)]
    pub rule_id: Option<Uuid>,
    /// True when an explicit manual unit price set this line
    /// (slice 21); it replaced matrix/promo/card pricing.
    #[serde(default)]
    pub manual_price_applied: bool,
}

/// Totals for a cart, computed without persisting anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PricePreview {
    pub lines: Vec<PricePreviewLine>,
    pub subtotal: Money,
    pub tax_total: Money,
    pub eco_fee_total: Money,
    pub pos_fee_total: Money,
    pub grand_total: Money,
    /// True when a valid tax-exempt cert (own or group,
    /// Wave 8 #23) zeroed the tax.
    #[serde(default)]
    pub tax_exempt: bool,
    /// Effective cert number when one is on file (own or
    /// inherited), for the till's exempt badge.
    #[serde(default)]
    pub tax_exempt_cert: Option<String>,
    /// Till warning when tax applies despite a cert on file
    /// (expired cert / retired group); `None` otherwise.
    #[serde(default)]
    pub tax_exempt_warning: Option<String>,
    /// Discount card presented for this cart (Wave 8 #15),
    /// named whether or not it beat the level/promo price;
    /// `discount_card_applied` says if it set any line.
    #[serde(default)]
    pub discount_card_number: Option<String>,
    #[serde(default)]
    pub discount_card_name: Option<String>,
    #[serde(default)]
    pub discount_card_pct: Option<Decimal>,
    #[serde(default)]
    pub discount_card_applied: bool,
}

/// Till close report. `gross_sales` / `tax_total` cover completed
/// `sale` documents only; `return_total` is the (negative) sum of
/// completed `return` documents. `expected_cash` is the opening float
/// plus cash payments on sales; `over_short` is
/// `counted_cash - expected_cash`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZReport {
    pub till_id: Uuid,
    pub opened_at: DateTime<Utc>,
    pub closed_at: DateTime<Utc>,
    pub expected_cash: Money,
    pub counted_cash: Money,
    pub over_short: Money,
    pub sale_count: u32,
    pub gross_sales: Money,
    pub tax_total: Money,
    pub cash_sales: Money,
    pub card_sales: Money,
    pub charge_sales: Money,
    pub return_count: u32,
    pub return_total: Money,
    /// Signed cash payments on completed return transactions
    /// (negative for a cash refund). A cash refund leaves the
    /// drawer, so it nets against cash_sales in expected_cash.
    pub cash_returns: Money,
    /// Cash paid out of the till before close-out (payouts).
    pub total_payouts: Money,
    /// Petty cash taken in from the safe (in) / spent (out).
    pub total_petty_cash_in: Money,
    pub total_petty_cash_out: Money,
    /// Tomorrow float kept in the drawer at close-out.
    pub retained_float: Money,
    /// Cash to deposit at the bank: counted cash less the
    /// retained float.
    pub bank_deposit: Money,
}
