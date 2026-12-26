// Shared JSON shapes — the edge HTTP API and the Tauri commands use
// the same types (Money serializes as {amount: "12.3400", currency:
// "Usd"}; decimals serialize as strings; never floats).

import { getStoreCurrency } from './storeCurrency'

export type Money = { amount: string; currency: 'Usd' | 'Cad' }
// Card brands are sent as their own PascalCase kind; the server
// authorizes them as Card (3% surcharge) and ETransfer with no
// surcharge and no provider auth.
export type TenderKind =
  | 'Cash'
  | 'Card'
  | 'ChargeAccount'
  | 'GiftCard'
  | 'Visa'
  | 'Mastercard'
  | 'Amex'
  | 'Debit'
  | 'ETransfer'

export const TENDER_LABELS: Record<TenderKind, string> = {
  Cash: 'Cash',
  Card: 'Card',
  ChargeAccount: 'Charge to account',
  GiftCard: 'Gift card',
  Visa: 'Visa',
  Mastercard: 'Mastercard',
  Amex: 'American Express',
  Debit: 'Debit (Interac)',
  ETransfer: 'Interac e-Transfer',
}

/** Card-brand kinds authorize as Card server-side. */
export const CARD_BRAND_KINDS: TenderKind[] = ['Visa', 'Mastercard', 'Amex', 'Debit']

export interface SaleLineInput {
  product_id: string
  sku: string
  description: string
  qty: string
  uom: string
  unit_price: Money
  unit_cost: Money
  /** Wave 5 price-exception audit: the line's unit price before the
   * clerk's manual discount %. Audit-only — pricing math still runs
   * off `unit_price` (the discounted price). `null` when the line
   * had no manual discount. */
  list_unit_price: Money | null
  /** Wave 5 price-exception audit: the manual discount % applied
   * (decimal string, 10 = 10%), or `null` when none. A completed
   * sale with a pct > 0 records a price exception server-side. */
  manual_discount_pct: string | null
  /** Slice 21/22: why the clerk discounted (recorded on the
   * price exception). Required by this till when discPct > 0. */
  manual_discount_reason?: string | null
  /** Slice 21/22 explicit manual unit price: when present it IS
   * the final price (no level/contract/promo/card stacking),
   * unlike the audit-only pair above. This till sends the
   * discounted price here and list in unit_price, matching
   * the egui till (slice 22 parity). */
  manual_unit_price?: Money | null
  /** Item-prompt answers for this line (Wave 8 #28),
   * collected by the till modal on add-to-cart. Required
   * prompts block checkout server-side until answered. */
  prompt_answers?: PromptAnswerInput[]
}

/** One item-prompt answer sent with a sale line (#28). */
export interface PromptAnswerInput {
  prompt_id: string
  answer: string
}

/** An answered prompt as kept on a cart line: the answer
 * plus the question snapshot for ticket display. */
export interface CartPromptAnswer extends PromptAnswerInput {
  text?: string
  required?: boolean
  group_name?: string | null
}

export interface TenderInput {
  kind: TenderKind
  amount: Money | null // null = remaining balance
  /** Optional reference (e.g. e-Transfer reference / auth code). */
  reference?: string | null
}

/** Till-captured customer signature (feature #6): PNG bytes as
 * base64 plus the printed name, sent with checkout for charge
 * sales. */
export interface SaleSignatureInput {
  signature_b64: string
  signer_name: string
}

/** Ship-to / billing address block (Wave 7 #26). */
export interface ShipToAddress {
  name?: string | null
  address_line1?: string | null
  address_line2?: string | null
  city?: string | null
  province?: string | null
  postal_code?: string | null
  phone?: string | null
  instructions?: string | null
}

/** Printable lines for an address block. */
export function shipToLines(a: ShipToAddress | null | undefined): string[] {
  if (!a) return []
  const cityLine = [a.city, a.province].filter(Boolean).join(', ')
  return [
    a.name,
    a.address_line1,
    a.address_line2,
    [cityLine, a.postal_code].filter(Boolean).join(' ') || null,
    a.phone ? `Phone: ${a.phone}` : null,
    a.instructions ? `Note: ${a.instructions}` : null,
  ].filter((l): l is string => !!l)
}

export interface SaleInput {
  customer_id: string | null
  job_id: string | null
  lines: SaleLineInput[]
  tenders: TenderInput[]
  po_number: string | null
  price_level_id?: string | null
  job_name?: string | null
  salesperson_id?: string | null
  signature?: SaleSignatureInput | null
  /** Till fulfilment pick (Wave 7 #21). */
  fulfilment_mode?: string | null
  required_by?: string | null
  /** Temporary per-order ship-to (Wave 7 #26). */
  ship_to?: ShipToAddress | null
  /** Discount / loyalty card number scanned or typed at
   * the till (Wave 8 #15). Pricing is min(level, promo,
   * card); a bad card is rejected with a clear error. */
  discount_card_number?: string | null
  /** Slice 21: manager who PIN-approved a below-cost manual discount. */
  price_override_approver_id?: string | null
  /** Audit S2: single-use token from override-verify, bound to this
   * session/store/action; consumed atomically with the sale.
   * Memory only — never persist it (holds/quotes omit it). */
  price_override_token?: string | null
}

// --- Spiffs and commission (GET /pos/spiffs/*, /pos/commission/*) ----------
export interface Salesperson {
  id: string
  org_id: string
  display_name: string
  email: string | null
  commission_rate_pct: string
  active: boolean
  user_id: string | null
  created_at: string
}

export interface SpiffRule {
  id: string
  org_id: string
  description: string
  spiff_type: string
  amount: string
  product_id: string | null
  start_date: string
  end_date: string
  active: boolean
  created_at: string
}

export interface SpiffRuleView {
  id: string
  org_id: string
  description: string
  spiff_type: string
  amount: string
  product_id: string | null
  start_date: string
  end_date: string
  active: boolean
  created_at: string
  participant_ids: string[]
}

export interface SpiffAccrual {
  id: string
  org_id: string
  store_id: string
  transaction_id: string
  transaction_line_id: string
  salesperson_id: string
  spiff_id: string
  amount: string
  status: string
  created_at: string
  paid_at: string | null
}

export interface CommissionByCustomer {
  customer_id: string | null
  customer_name: string
  net_sales: string
}

export interface SalespersonCommission {
  salesperson_id: string
  display_name: string
  commission_rate_pct: string
  net_sales: string
  commission_due: string
  spiffs_accrued: string
  spiffs_paid: string
  paid_total: string
  unpaid: string
  by_customer: CommissionByCustomer[]
}

export interface CommissionReport {
  start: string
  end: string
  rows: SalespersonCommission[]
}

export interface CommissionPayment {
  id: string
  org_id: string
  salesperson_id: string
  period_start: string
  period_end: string
  amount: string
  note: string | null
  paid_at: string
  created_at: string
}

export interface PayCommissionResponse {
  payment: CommissionPayment
  row: SalespersonCommission}

export interface PricePreviewLine {
  product_id: string
  description: string
  qty: string
  unit_price: Money
  line_total: Money
  tax_amount: Money
  eco_fee_amount: Money
  /** Promotion that set this line's price, when one beat the
   *  matrix/level price (migration 0030). */
  promotion_id?: string | null
  promotion_name?: string | null
  /** The discount card set this line's price (#15). */
  discount_card_applied?: boolean
}

export interface PricePreview {
  lines: PricePreviewLine[]
  subtotal: Money
  tax_total: Money
  eco_fee_total: Money
  pos_fee_total: Money
  grand_total: Money
  /** Valid tax-exempt cert (own or group, Wave 8 #23) zeroed tax. */
  tax_exempt?: boolean
  tax_exempt_cert?: string | null
  /** Expired cert / retired group: tax applies, warn staff. */
  tax_exempt_warning?: string | null
  /** Discount card presented for this cart (#15), named
   * whether or not it beat the level/promo price. */
  discount_card_number?: string | null
  discount_card_name?: string | null
  discount_card_pct?: string | null
  discount_card_applied?: boolean
}

export interface PaymentResult {
  status: 'Approved' | 'Declined' | 'Voided'
  authorization: string | null
  reference: string
  amount: Money
  surcharge: Money
  tender: TenderKind
}

export interface CompletedSale {
  transaction_id: string
  doc_number: string
  subtotal: Money
  tax_total: Money
  eco_fee_total: Money
  pos_fee_total: Money
  grand_total: Money
  change_due: Money
  payments: PaymentResult[]
  receipt_printed: boolean
  /** Return reason pick (Wave 7 #27); null on sales. */
  return_reason_code_id?: string | null
  fulfilment_mode?: string | null
  required_by?: string | null
  fulfilment_state?: string | null
  tax_exempt?: boolean
  tax_exempt_warning?: string | null
  /** Discount card that set a line's price (#15). */
  discount_card_number?: string | null
  discount_card_name?: string | null
  discount_card_pct?: string | null
  discount_card_applied?: boolean
}

/** One open fulfilment-queue row (Wave 7 #21/#26). */
export interface FulfilmentQueueEntry {
  transaction_id: string
  doc_number: string
  doc_type: string
  status: string
  fulfillment_mode: string
  required_by: string | null
  fulfilment_state: string
  customer_id: string | null
  customer_name: string | null
  customer_account_number: string | null
  job_name: string | null
  po_number: string | null
  grand_total: string
  deposit_paid: string
  created_at: string
  ship_to: ShipToAddress | null
  ship_to_source: string
  directions_url: string | null
  bucket: 'overdue' | 'due_today' | 'upcoming' | 'no_date'
}

export interface OrderPackingSlip {
  transaction_id: string
  doc_number: string
  customer_id: string | null
  fulfilment_mode: string
  required_by: string | null
  ship_to: ShipToAddress | null
  ship_to_source: string
  directions_url: string | null
  billing_address: ShipToAddress | null
  lines: { product_id: string; description: string; qty: string; uom: string }[]
  text: string
  zpl: string
}

/** One return reason code (Wave 7 #27, migration 0033). */
export interface ReturnReasonCode {
  id: string
  org_id: string
  code: string
  name: string
  active: boolean
  sort_order: number
  created_at: string
}

/** One tax-exempt group (Wave 8 #23, migration 0036). */
export interface TaxExemptGroup {
  id: string
  org_id: string
  name: string
  cert_number: string
  expires_on: string | null
  active: boolean
  created_at: string
  member_count: number
}

/** A customer's resolved exemption (own override vs group). */
export interface EffectiveTaxExemption {
  customer_id: string | null
  group_id: string | null
  group_name: string | null
  source: 'customer' | 'group' | 'none'
  cert_number: string | null
  expires_on: string | null
  exempt: boolean
  expired: boolean
  group_inactive: boolean
}

/** One discount / loyalty card (Wave 8 #15, migration 0037). */
export interface DiscountCard {
  id: string
  org_id: string
  number: string
  name: string | null
  /** Percent off the entered unit price (10 = 10% off). */
  discount_pct: string
  customer_id: string | null
  active: boolean
  expires_on: string | null
  created_at: string
}

/** Merge preview/outcome (Wave 9 #12, Admin only). Money and
 * quantities are exact decimal strings. */
export interface MergeTableCount {
  table: string
  survivor_rows: number
  duplicate_rows: number
}

export interface MergeTotals {
  ar_balance: string
  invoice_count: number
  on_hand: string
}

export interface MergeCollisions {
  job_code_renames: number
  statement_period_merges: number
  count_snapshot_merges: number
  product_uom_drops: number
  reorder_point_merges: number
  prompt_assignment_drops: number
  pos_holds_rewritten: number
  tax_exempt_group_inherited: boolean
}

export interface MergePreview {
  kind: 'customer' | 'product'
  survivor_id: string
  duplicate_id: string
  survivor_label: string
  duplicate_label: string
  tables: MergeTableCount[]
  survivor_totals: MergeTotals
  duplicate_totals: MergeTotals
  combined_totals: MergeTotals
  collisions: MergeCollisions
}

export interface MergeOutcome {
  merge_log_id: string
  preview: MergePreview
  moved: { table: string; moved_rows: number }[]
}

/** A prompt that applies to a product (till modal, #28). */
export interface ApplicableItemPrompt {
  id: string
  group_id: string
  group_name: string
  text: string
  required: boolean
  sort_order: number
}

/** One prompt definition inside a group (#28). */
export interface ItemPrompt {
  id: string
  org_id: string
  group_id: string
  text: string
  required: boolean
  sort_order: number
  active: boolean
  created_at: string
}

/** A group assigned to a product or a category (#28). */
export interface PromptAssignment {
  id: string
  org_id: string
  group_id: string
  product_id: string | null
  category: string | null
  created_at: string
}

/** Prompt group with prompts + assignments (admin, #28). */
export interface PromptGroupView {
  id: string
  org_id: string
  name: string
  active: boolean
  created_at: string
  prompts: ItemPrompt[]
  assignments: PromptAssignment[]
}

export interface TillSession {
  id: string
  org_id: string
  store_id: string
  cashier_id: string
  opened_at: string
  closed_at: string | null
  opening_float: string
  counted_cash: string | null
  expected_cash: string | null
  status: string
}

export interface ZReport {
  till_id: string
  opened_at: string
  closed_at: string
  expected_cash: Money
  counted_cash: Money
  over_short: Money
  sale_count: number
  gross_sales: Money
  tax_total: Money
  cash_sales: Money
  card_sales: Money
  charge_sales: Money
  return_count: number
  return_total: Money
  /** Signed cash payments on completed returns (negative for a cash refund). */
  cash_returns: Money
  /** Cash paid out of the till before close-out. */
  total_payouts: Money
  /** Petty cash taken in from the safe (in) / spent (out). */
  total_petty_cash_in: Money
  total_petty_cash_out: Money
  /** Tomorrow's float kept in the drawer at close-out. */
  retained_float: Money
  /** Cash to deposit at the bank: counted cash less the retained float. */
  bank_deposit: Money
}

export interface DenominationCount {
  /** Decimal as a string, e.g. "20" or "0.25". */
  denomination: string
  count: number
}

export interface PayoutCode {
  id: string
  org_id: string
  store_id: string
  code: string
  description: string
  is_active: boolean
  created_at: string
}

export interface TillPayout {
  id: string
  org_id: string
  store_id: string
  till_session_id: string
  payout_code_id: string
  amount: string
  payee: string
  note: string | null
  created_by: string
  created_at: string
}

export interface TillPayoutView extends TillPayout {
  code: string
  code_description: string
}

export interface PettyCashEntry {
  id: string
  org_id: string
  store_id: string
  till_session_id: string
  /** 'in' | 'out' */
  kind: string
  amount: string
  description: string
  created_by: string
  created_at: string
}

export interface TillCloseoutView extends ZReport {
  id: string
  denominations: DenominationCount[]
  notes: string | null
  payouts: TillPayoutView[]
  petty_cash: PettyCashEntry[]
}

export interface PayoutCodeTotal {
  code: string
  description: string
  count: number
  total: Money
}

export interface BankDepositReport {
  till_id: string
  opened_at: string
  closed_at: string
  opening_float: Money
  cash_sales: Money
  cash_returns: Money
  total_payouts: Money
  payouts_by_code: PayoutCodeTotal[]
  total_petty_cash_in: Money
  total_petty_cash_out: Money
  expected_cash: Money
  counted_cash: Money
  over_short: Money
  retained_float: Money
  bank_deposit: Money
  denominations: DenominationCount[]
}

export interface SyncState {
  store_id: string
  last_batch_id: string | null
  last_synced_at: string | null
  pending_count: number
  dead_letter_count?: number
}

export interface ApplyReport {
  applied: number
  duplicates: number
  applied_ids?: string[]
  conflict_ids?: string[]
}

export interface ScanResult {
  barcode: string
  qty: string
  uom_code: string
}

// --- Counter-UI port: product / customer / invoice / tinting -----------

/** Raw wire shape of `GET /pos/transactions/{id}` (a `Transaction`
 * row flattened, with its lines — each carrying the resolved SKU —
 * and payments). Decimals are strings; datetimes are ISO strings.
 * The UI does not render this directly today; `getTransaction` is
 * kept correctly typed for the day it does. */
export interface TransactionViewLine {
  id: string
  transaction_id: string
  line_no: number
  product_id: string
  description: string
  qty: string
  uom_code: string
  unit_price: string
  base_unit_cost: string
  tint_unit_cost: string
  discount_amount: string
  tax_amount: string
  eco_fee_amount: string
  line_total: string
  tint_formula_id: string | null
  prompts_json: unknown
  vertical_spec_json: unknown
  linked_po_line_id: string | null
  fulfilled_qty: string
  sku: string | null
}

export interface TransactionViewPayment {
  id: string
  transaction_id: string
  tender: string
  amount: string
  reference: string
  authorization: string | null
  created_at: string
}

export interface TransactionView {
  id: string
  org_id: string
  store_id: string
  till_session_id: string | null
  doc_number: string
  doc_type: string
  status: string
  customer_id: string | null
  job_id: string | null
  po_number: string | null
  job_name: string | null
  salesperson_id: string | null
  cashier_id: string | null
  currency: string
  subtotal: string
  tax_total: string
  eco_fee_total: string
  pos_fee_total: string
  grand_total: string
  deposit_paid: string
  fulfillment_mode: string
  scheduled_at: string | null
  completed_at: string | null
  created_at: string
  lines: TransactionViewLine[]
  payments: TransactionViewPayment[]
}

export interface ProductSearchResult {
  product_id: string
  sku: string
  name: string
  base_uom: string
  list_price: string // decimal string
  standard_cost: string // decimal string
  msrp: string | null
  map: string | null
  manufacturer_code: string | null
  container_volume_ml: number | null
  upc: string | null
  category: string | null
  line_code: string | null
  color_name: string | null
  size_code: string | null
  source_metadata: Record<string, string> | null
  on_hand: string | null
}

export interface PriceLevel {
  id: string
  code: string
  name: string
  discount_pct: string // e.g. "0.20"
}

export interface CustomerSearchResult {
  id: string
  account_number: string
  customer_type: string
  company_name: string | null
  first_name: string | null
  last_name: string | null
  email: string | null
  phone: string | null
  address_line1?: string | null
  address_line2?: string | null
  city?: string | null
  province?: string | null
  postal_code?: string | null
  notes?: string | null
  price_level_id: string | null
  tax_exempt_cert?: string | null
  tax_exempt_expires?: string | null
  tax_exempt_group_id?: string | null
  charge_enabled: boolean
  credit_limit: Money
  payment_terms: string | null
  terms_days?: number | null
  finance_rate_pct_monthly?: string | null
  credit_hold: boolean
  require_po_number?: boolean
  require_job_name?: boolean
  portal_enabled?: boolean
}

export interface CustomerInputPayload {
  account_number?: string | null
  customer_type?: string | null
  company_name?: string | null
  first_name?: string | null
  last_name?: string | null
  email?: string | null
  phone?: string | null
  address_line1?: string | null
  address_line2?: string | null
  city?: string | null
  province?: string | null
  postal_code?: string | null
  notes?: string | null
  /** Saved ship-to; omitted = unchanged, all-blank = clear. */
  ship_to?: ShipToAddress | null
  price_level_id?: string | null
  tax_exempt_cert?: string | null
  tax_exempt_expires?: string | null
  tax_exempt_group_id?: string | null
  require_po_number?: boolean
  require_job_name?: boolean
  charge_enabled?: boolean
  credit_limit?: string | null
  payment_terms?: string | null
  terms_days?: number | null
  finance_rate_pct_monthly?: string | null
  credit_hold?: boolean
  portal_enabled?: boolean
}

export interface ArCustomerSummary {
  customer_id: string
  account_number: string
  company_name: string | null
  customer_type: string
  charge_enabled: boolean
  credit_limit: Money
  credit_hold: boolean
  balance: Money
  entry_count: number
  oldest_due_date: string | null
}

export interface CustomerTransactionLine {
  product_id?: string
  sku: string
  description: string
  qty: string
  uom?: string
  unit_price: Money
  line_total?: Money
  amount?: Money
  size_label?: string | null
  tint?: string | null
  /** Item-prompt answers on this line (#28). */
  prompt_answers?: {
    prompt_id?: string | null
    group_name?: string | null
    text: string
    required: boolean
    answer: string
  }[]
}

export interface CustomerTransaction {
  id: string
  transaction_id?: string
  doc_number: string
  created_at: string
  job_name?: string | null
  po_number?: string | null
  grand_total: Money
  total?: Money
  lines: CustomerTransactionLine[]
}

export interface InvoiceLine {
  sku: string
  description: string
  qty: string
  uom: string
  unit_price: Money
  disc_pct?: string | null
  amount: Money
  size_label?: string | null
  tint?: string | null
  /** Item-prompt answers on this line (#28). */
  prompt_answers?: {
    prompt_id?: string | null
    group_name?: string | null
    text: string
    required: boolean
    answer: string
  }[]
}

export interface InvoiceTender {
  kind: TenderKind
  label?: string
  amount: Money
  tendered?: Money | null
  change?: Money | null
  reference?: string | null
}

export interface InvoiceTotals {
  subtotal: Money
  discounts: Money
  eco_fee_total: Money
  delivery: Money
  gst: Money
  pst: Money
  grand_total: Money
  change_due: Money
  charge?: {
    previous_balance: Money
    charged: Money
    new_balance: Money
    credit_limit: Money
    available_credit: Money
  } | null
}

/** One technical note on an invoice (Wave 4 #7): internal staff
 * context. Never printed on the customer copy. */
export interface InvoiceNote {
  id: string
  transaction_id: string
  author_user_id: string
  author_name?: string | null
  body: string
  created_at: string
}

/** One summary row of invoice-history search. */
export interface InvoiceSearchRow {
  id: string
  doc_number: string
  doc_type: string
  status: string
  created_at: string
  customer_id?: string | null
  customer_name?: string | null
  customer_account_number?: string | null
  grand_total: Money
  line_count: number
  note_count: number
}

export interface InvoiceSearchPage {
  rows: InvoiceSearchRow[]
  total: number
  page: number
  page_size: number
}

export interface InvoiceData {
  /** Transaction id, when the payload came from the edge. */
  id?: string | null
  /** Technical notes, oldest first — internal, print-hidden. */
  notes?: InvoiceNote[]
  store_name: string
  doc_number: string
  created_at: string
  customer: {
    name: string
    account_number?: string | null
    email?: string | null
    address?: string | null
    billing_address?: ShipToAddress | null
  } | null
  job_name: string | null
  po_number: string | null
  fulfilment_mode: string | null
  required_by?: string | null
  ship_to?: ShipToAddress | null
  ship_to_source?: string | null
  sale_number?: string | null
  clerk?: string | null
  terms?: string | null
  note?: string | null
  /** Till-captured signature (feature #6), when the sale took one. */
  signature?: {
    signer_name: string
    captured_at: string
    image_b64: string
  } | null
  lines: InvoiceLine[]
  /** Discount card that applied to this sale (#15). */
  discount_card?: {
    number: string
    name?: string | null
    discount_pct: string
    label: string
  } | null
  tenders: InvoiceTender[]
  totals: InvoiceTotals
}

export interface TintColorantAmount {
  code: string
  oz: string
  shots?: number
}

export interface TintColorEntry {
  id?: string
  color_code: string
  color_name: string
  manufacturer?: string | null
  collection?: string | null
  rgb_hex?: string | null
  recommended_base?: string | null
}

export interface TintColorantEntry {
  colorant_id?: string
  system_name?: string
  code: string
  name: string
  cost_per_fl_oz?: string
  shots_per_fl_oz?: number
}

export interface TintFormulaEntry {
  id?: string
  customer_id?: string | null
  color_code: string
  color_name: string
  base_product_id?: string | null
  container_volume_ml?: number | null
  colorants: TintColorantAmount[]
}

/** Tint recorded on a cart line. Ounces are real (stored formula or
 * clerk-entered from the BM formula source) — never seeded/hashed. */
export interface TintInfo {
  colorCode: string
  colorName: string
  colorHex?: string | null
  base: string
  formula: TintColorantAmount[]
}

export interface CartLine {
  key: string
  product_id: string
  sku: string
  description: string
  qty: string
  uom: string
  /** List (retail) unit price, decimal string. */
  unit_price: string
  unit_cost: string
  /** Line discount %, "0"–"90". Applied to unit_price when sending. */
  discPct: string
  /** Why the line was discounted (slice 22 parity with egui):
   * required when discPct > 0, recorded on the price exception. */
  discReason?: string
  sizeLabel?: string
  containerVolumeMl?: number | null
  tint?: TintInfo | null
  /** Item-prompt answers collected for this line (#28).
   * Answered lines are not re-prompted (holds included). */
  promptAnswers?: CartPromptAnswer[]
}

export interface TenderRow {
  key: string
  kind: TenderKind
  /** Applied amount, decimal string. '' = remaining balance (legacy). */
  amount: string
  /** Cash only: amount actually tendered (may exceed applied). */
  tendered?: string
}

/** The UI builds Money in the store row's live currency (GET
 * /admin/store, cached in storeCurrency.ts — 'Cad' until the first
 * fetch after login). The edge server rejects money in any other
 * currency ("line prices must use the store currency"), so every
 * UI-built amount goes through `cad()`. The name is historical
 * (this store started CAD-only); the currency it stamps is
 * whatever the store row says. */
export function cad(amount: string): Money {
  return { amount, currency: getStoreCurrency() }
}

/** Display-only formatting (2 decimals); all math stays server-side. */
export function fmtMoney(m: Money | null | undefined): string {
  if (!m) return '$0.00'
  const n = Number(m.amount)
  const symbol = m.currency === 'Cad' ? 'CA$' : '$'
  const sign = n < 0 ? '-' : ''
  return `${sign}${symbol}${Math.abs(n).toFixed(2)}`
}

export function fmtQty(qty: string): string {
  const n = Number(qty)
  return Number.isInteger(n) ? String(n) : String(n)
}

/**
 * Exact decimal math for the one client-side price transform:
 * since slice 22 the discounted price is sent as
 * manual_unit_price (final, no stacking) with list in
 * unit_price, matching the egui till; the server stays
 * authoritative for tax, eco fees and totals. Integer
 * (BigInt) arithmetic on 4-decimal-place units — no floats.
 */
export function discountedPrice(listPrice: string, discPct: string): string {
  const pct = Number(discPct || '0')
  if (!Number.isFinite(pct) || pct <= 0) return listPrice
  if (pct >= 100) return '0.0000'
  const parse4 = (s: string): bigint => {
    const neg = s.trim().startsWith('-')
    const [i, f = ''] = s.trim().replace('-', '').split('.')
    const v = BigInt(i || '0') * 10000n + BigInt((f + '0000').slice(0, 4) || '0')
    return neg ? -v : v
  }
  const price4 = parse4(listPrice)
  // pct in hundredths of a percent, exact for up to 2dp inputs.
  const pct100 = BigInt(Math.round(pct * 100))
  const num = price4 * (10000n - pct100)
  // Round half-up to 4dp units.
  const rounded = (num + 5000n) / 10000n
  const sign = rounded < 0n ? '-' : ''
  const abs = rounded < 0n ? -rounded : rounded
  return `${sign}${(abs / 10000n).toString()}.${(abs % 10000n).toString().padStart(4, '0')}`
}

/** Decimal-string addition (exact, 4dp) for display sums of inputs. */
export function addDecimals(a: string, b: string): string {
  const parse4 = (s: string): bigint => {
    const neg = s.trim().startsWith('-')
    const [i, f = ''] = s.trim().replace('-', '').split('.')
    const v = BigInt(i || '0') * 10000n + BigInt((f + '0000').slice(0, 4) || '0')
    return neg ? -v : v
  }
  const sum = parse4(a) + parse4(b)
  const sign = sum < 0n ? '-' : ''
  const abs = sum < 0n ? -sum : sum
  return `${sign}${(abs / 10000n).toString()}.${(abs % 10000n).toString().padStart(4, '0')}`
}

/** Exact decimal multiplication (4dp in, 4dp out, half-up) — display sums only. */
export function mulDecimals(a: string, b: string): string {
  const parse4 = (s: string): bigint => {
    const neg = s.trim().startsWith('-')
    const [i, f = ''] = s.trim().replace('-', '').split('.')
    const v = BigInt(i || '0') * 10000n + BigInt((f + '0000').slice(0, 4) || '0')
    return neg ? -v : v
  }
  const prod = parse4(a) * parse4(b) // 8dp units
  const rounded = (prod + 5000n) / 10000n // back to 4dp units, half-up
  const sign = rounded < 0n ? '-' : ''
  const abs = rounded < 0n ? -rounded : rounded
  return `${sign}${(abs / 10000n).toString()}.${(abs % 10000n).toString().padStart(4, '0')}`
}

/** Short size label from a container volume (ml), per the invoice spec. */
export function sizeLabelForVolume(ml: number | null | undefined, uom: string): string | undefined {
  if (ml == null) return undefined
  if (ml >= 17000) return '5-gal pail'
  if (ml >= 3000) return 'Gallon'
  if (ml >= 800) return 'Quart'
  if (ml > 0) return 'Sample pot'
  return undefined
}

/** Decimal-string compare: -1 | 0 | 1. */
export function cmpDecimal(a: string, b: string): number {
  const n = (s: string): bigint => {
    const neg = s.trim().startsWith('-')
    const [i, f = ''] = s.trim().replace('-', '').split('.')
    const v = BigInt(i || '0') * 10000n + BigInt((f + '0000').slice(0, 4) || '0')
    return neg ? -v : v
  }
  const d = n(a) - n(b)
  return d < 0n ? -1 : d > 0n ? 1 : 0
}

// --- Product import (ported from web-backoffice types.ts) -----------------
// One parsed row of a vendor price list (.xls / .xlsx / .csv). All
// core fields (including Product UPC, Category, Line, Color, Size,
// MSRP, MAP) and every raw spreadsheet column (`source_metadata`)
// are preserved on import.
export interface ProductImportRow {
  row: number
  sku: string
  name: string
  category: string
  line: string
  color: string
  size: string
  upc: string
  msrp: string
  map: string
  net_price: string
  list_price: string
  brand_code: string
  /** Lossless map of every non-empty column from the source sheet. */
  source_metadata?: Record<string, string>
}

export interface ProductImportFailure {
  row: number
  sku: string
  reason: string
}

export interface ProductImportResponse {
  created: number
  updated: number
  failed: number
  failures: ProductImportFailure[]
}

// --- BI dashboards (ported from web-backoffice types.ts) -----------------
// Shapes mirror the edge JSON (rp-reports kpi). Decimals serialize as
// strings; Money as {amount, currency}.
export interface KpiSales {
  sale_count: number
  return_count: number
  gross_sales: Money
  returns: Money
  net_sales: Money
  tax_total: Money
  eco_fee_total: Money
  grand_total: Money
  avg_ticket: Money | null
}

export interface KpiMargin {
  revenue: Money
  cogs: Money
  gross_profit: Money
  margin_pct: string | null
}

export interface KpiInventory {
  on_hand_value: Money
  avg_inventory_value: Money
  turns: string | null
}

export interface FormulaColorUsage {
  color_code: string
  color_name: string
  formulas: number
}

export interface FormulaUsage {
  formulas_created: number
  per_color: FormulaColorUsage[]
  total_tint_cost: Money
}

export interface AgingSummary {
  current: Money
  days_31_60: Money
  days_61_90: Money
  days_91_120: Money
  over_120: Money
}

export interface KpiDashboard {
  org_id: string
  store_id: string
  start: string
  end: string
  /** IANA timezone days were bucketed by (store-local). */
  timezone: string
  as_of: string
  currency: 'Usd' | 'Cad'
  sales: KpiSales
  margin: KpiMargin
  inventory: KpiInventory
  ar_aging: AgingSummary
  total_open_ar: Money
  formulas: FormulaUsage
}

// --- Dashboard aggregate (GET /bi/dashboard contract) --------------------
export interface DashboardAggregate {
  store_id: string
  start: string
  end: string
  /** IANA timezone daily rows were bucketed by (store-local). */
  timezone: string
  sales: {
    sale_count: number
    return_count: number
    gross_sales: Money
    net_sales: Money
    grand_total: Money
    avg_ticket: Money | null
  }
  daily: { date: string; net_sales: Money; sale_count: number }[]
  by_category: { category: string; net_sales: Money; share_pct: number }[]
  tenders: { tender: string; amount: Money; count: number; share_pct: number }[]
  top_products: { product_id: string; sku: string; name: string; qty: string; revenue: Money }[]
  top_customers: { customer_id: string; name: string; net_sales: Money; sale_count: number }[]
  tint: {
    formulas_created: number
    total_tint_cost: Money
    per_color: FormulaColorUsage[]
  }
  low_stock: { product_id: string; sku: string; name: string; on_hand: string; min_qty: string | null }[]
}
