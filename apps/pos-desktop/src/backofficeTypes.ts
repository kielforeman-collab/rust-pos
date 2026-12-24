// Back-office domain types absorbed into pos-desktop (counts, shelf tags,
// matrix pricing rules, CRM, deliveries/POD, EDI intake/832, reports/BI,
// and Scheduling+). Mirrors rp-edge JSON shapes verbatim.

import type { AgingSummary, Money } from './types'

// --- Physical counts -------------------------------------------------------

export interface CountLineView {
  product_id: string
  counted_qty: string
  system_qty: string
  variance_qty: string
  unit_cost: string
  reason: string | null
}

/// One count-sheet line: a product in scope at count start, with
/// its frozen snapshot quantity and the counted quantity once
/// recorded (`null` while uncounted).
export interface CountSnapshotLine {
  product_id: string
  sku: string
  name: string
  snapshot_qty: string
  unit_cost: string
  counted_qty: string | null
  variance_qty: string | null
  reason: string | null
}

export interface CountVarianceSummary {
  counted_lines: number
  uncounted_lines: number
  lines_with_variance: number
  over_qty: string
  under_qty: string
  over_value: string
  under_value: string
  net_value: string
}

export interface CountAdjustment {
  product_id: string
  on_hand_before: string
  counted_qty: string
  adjustment: string
  snapshot_qty: string
  reason: string | null
}

export interface PhysicalCount {
  id: string
  store_id: string
  status: string
  name: string | null
  filter_category: string | null
  filter_line: string | null
  filter_vendor_id: string | null
  lines: CountLineView[]
  adjustments: CountAdjustment[]
  snapshot_lines: CountSnapshotLine[]
  variance: CountVarianceSummary
  created_at: string
  counted_at: string | null
}

export interface CountVarianceReport {
  count_id: string
  store_id: string
  status: string
  name: string | null
  filter_category: string | null
  filter_line: string | null
  filter_vendor_id: string | null
  lines: CountSnapshotLine[]
  summary: CountVarianceSummary
  created_at: string
  counted_at: string | null
}

export interface CountReconcileResponse {
  count_id: string
  store_id: string
  status: string
  adjustments: CountAdjustment[]
}

// --- Shelf tags & bulk matrix pricing --------------------------------------

export interface ShelfTagResponse {
  product_id: string
  sku: string
  name: string
  price: Money
  barcode: string
  zpl: string
}

// --- Barcode labels (Avery 5160 sheet + ZPL roll print) ---------------------

export interface BarcodeLabelItem {
  product_id: string
  copies: number
}

export interface BarcodeLabelsRequest {
  items: BarcodeLabelItem[]
  start_row: number
  start_column: number
}

export interface BarcodeLabelsResponse {
  labels: ShelfTagResponse[]
  total_labels: number
  start_offset: number
}

export interface PrintBarcodeLabelsResponse {
  labels_printed: number
  printer: string
}

// --- Promotional pricing (migration 0030) -----------------------------------

export interface Promotion {
  id: string
  org_id: string
  name: string
  /** Product scope — exactly one of product_id / category. */
  product_id: string | null
  /** Category scope (free text, matches the product category). */
  category: string | null
  /** Fixed promo unit price (decimal string) — exactly one of
   *  promo_price / pct_off. */
  promo_price: string | null
  /** Percent off list (decimal string, 25 = 25% off). */
  pct_off: string | null
  start_date: string
  end_date: string
  active: boolean
  created_at: string
}

export interface CreatePromotionRequest {
  name: string
  product_id?: string | null
  category?: string | null
  promo_price?: string | null
  pct_off?: string | null
  start_date: string
  end_date: string
}

export interface PricingRuleRow {
  id: string
  org_id: string
  priority: number
  customer_id: string | null
  job_id: string | null
  price_level_id: string | null
  product_id: string | null
  product_line_id: string | null
  class_id: string | null
  department_id: string | null
  vendor_id: string | null
  min_qty: string
  calc_method: string
  calc_value: string
  min_margin_floor: string | null
  effective_from: string | null
  effective_to: string | null
}

// --- Price-list matrix -----------------------------------------------------

export interface MatrixLevelPrice {
  price_level_id: string
  code: string
  name: string
  price_basis: string
  price: string
  margin_pct: string | null
  rule_id: string | null
  floor_applied: boolean
  min_margin_floor: string | null
}

export interface PriceMatrixRow {
  product_id: string
  sku: string
  name: string
  category: string | null
  line_code: string | null
  manufacturer_code: string | null
  base_uom: string
  list_price: string
  standard_cost: string
  min_margin_pct: string | null
  levels: MatrixLevelPrice[]
}

export interface PriceMatrixPage {
  rows: PriceMatrixRow[]
  total: number
  page: number
  page_size: number
}

export interface BulkMatrixChange {
  kind: 'percent' | 'amount'
  value: string
}

export interface BulkMatrixUpdateRequest {
  q?: string | null
  category?: string | null
  line_code?: string | null
  manufacturer_code?: string | null
  product_ids?: string[] | null
  cost_change?: BulkMatrixChange | null
  list_change?: BulkMatrixChange | null
}

export interface BulkMatrixSample {
  product_id: string
  sku: string
  name: string
  old_cost: string
  new_cost: string
  old_list: string
  new_list: string
  levels_before: MatrixLevelPrice[]
  levels_after: MatrixLevelPrice[]
  skip_reason: string | null
}

export interface BulkMatrixPreview {
  affected_count: number
  samples: BulkMatrixSample[]
}

export interface BulkMatrixSkipped {
  product_id: string
  sku: string
  reason: string
}

export interface BulkMatrixResult {
  updated: number
  skipped: BulkMatrixSkipped[]
}

// --- CRM -------------------------------------------------------------------

export interface CrmActivity {
  id: string
  org_id: string
  store_id: string
  customer_id: string | null
  activity_type: string
  subject: string
  notes: string | null
  created_by: string | null
  due_at: string | null
  completed_at: string | null
  snoozed_until: string | null
  created_at: string
}

export interface Appointment {
  id: string
  org_id: string
  store_id: string
  customer_id: string | null
  staff_id: string | null
  title: string
  starts_at: string
  ends_at: string
  status: string
  notes: string | null
  created_at: string
}

export interface CrmSavedView {
  id: string
  org_id: string
  store_id: string
  name: string
  filter_json: unknown
  created_at: string
}

export interface SavedViewCustomer {
  customer_id: string
  account_number: string
  company_name: string | null
  customer_type: string
  charge_enabled: boolean
  credit_hold: boolean
  balance: Money
  last_purchase_at: string | null
}

export interface LapsedContractor {
  customer_id: string
  account_number: string
  company_name: string | null
  status: 'lapsed' | 'never_purchased'
  last_purchase_at: string | null
  trailing_spend: string
  ar_balance: string
}

export interface LapsedReport {
  store_id: string
  as_of: string
  inactive_days: number
  include_never_purchased: boolean
  customers: LapsedContractor[]
}

// --- Delivery & Proof of Delivery ------------------------------------------

export interface DeliveryEvent {
  id: string
  delivery_id: string
  from_status: string
  to_status: string
  actor_user_id: string
  note: string | null
  created_at: string
}

export interface DeliveryPod {
  id: string
  delivery_id: string
  signature_sha256: string
  signature_b64: string
  photo_ref: string | null
  photo_sha256: string | null
  photo_at: string | null
  received_by: string
  signed_at: string
  created_at: string
}

export interface DeliveryView {
  id: string
  org_id: string
  store_id: string
  transaction_id: string | null
  customer_id: string | null
  driver_id: string | null
  status: string
  address_json: unknown
  scheduled_date: string | null
  priority: number
  vehicle: string | null
  pod: DeliveryPod | null
  events: DeliveryEvent[]
  created_at: string
  updated_at: string
}

export interface PackingSlipLine {
  product_id: string
  description: string
  qty: string
  uom: string
}

export interface PackingSlipView {
  delivery_id: string
  transaction_id: string | null
  doc_number: string | null
  customer_id: string | null
  address_json: unknown
  scheduled_date: string | null
  status: string
  lines: PackingSlipLine[]
  text: string
  zpl: string
  ship_to?: import('./types').ShipToAddress | null
  ship_to_source?: string
  directions_url?: string | null
}

// --- EDI intake, 832 price review & catalog CSV ----------------------------

export interface AckLineResult {
  line_no: number
  vendor_sku: string
  ack_code: string
  po_qty: string
  ack_qty: string
  qty_difference: string
  unit_cost_changed: boolean
}

export interface AckApplication {
  po_number: string
  accepted_lines: number
  rejected_lines: number
  changed_lines: number
  line_results: AckLineResult[]
  unmatched_skus: string[]
}

export interface IntakeResponse {
  doc_id: string
  doc_type: string
  parsed: boolean
  related_po_id: string | null
  parsed_json: unknown
  note: string
  ack_application?: AckApplication | null
  price_application_id?: string | null
}

export interface AppliedPriceLine {
  vendor_sku: string
  action: string
  old_cost: string | null
  old_list_price: string | null
  new_cost: string | null
  new_list_price: string | null
  result: string
  note: string
}

export interface PriceCatalogApplicationRow {
  id: string
  application: {
    id: string
    vendor_id: string
    catalog_id: string
    catalog_date: string
    status: string
    reviewed_by: string | null
    lines: AppliedPriceLine[]
  }
  applied_at: string | null
}

export interface CatalogItem {
  vendor_sku: string
  description: string
  cost: string
  list_price: string
  uom: string
  barcode: string | null
}

export interface CatalogImportResponse {
  imported: number
  items: CatalogItem[]
  errors: { row: number; message: string }[]
}

// --- Reports & BI (Phase 2 + Phase 6) --------------------------------------

export interface DailyUsageReport {
  store_id: string
  org_id: string
  date: string
  currency: 'Usd' | 'Cad'
  /** IANA timezone the date was bucketed by (store-local day). */
  timezone: string
  formulas_recorded: number
  per_color: { color_code: string; color_name: string; tints: number }[]
  colorant_used: {
    colorant_id: string | null
    code: string
    name: string
    fl_oz: string
    cost: Money
  }[]
  total_tint_cost: Money
  sales: {
    sale_count: number
    return_count: number
    subtotal: Money
    tax_total: Money
    eco_fee_total: Money
    pos_fee_total: Money
    grand_total: Money
  }
}

export interface LowStockReport {
  store_id: string
  date: string
  products: {
    product_id: string
    description: string
    on_hand: string
    min_level: string
    shortfall: string
    suggested_order_qty: string
  }[]
  /** Draft PO suggestions only — nothing ordered or persisted. */
  suggested_purchase_orders: {
    id: string
    po_number: string
    vendor_id: string
    store_id: string
    status: string
    lines: {
      line_no: number
      product_id: string
      vendor_sku: string
      description: string
      qty: string
      uom: string
      unit_cost: string
    }[]
    created_at: string
  }[]
}

// --- Standard reports -------------------------------------------------------
// Sales breakdown / gross margin / returns by reason / open
// layaway-hold-quote aging / shrinkage. Periods are store-local
// days; `timezone` names the zone actually used. Amounts are
// exact decimal strings / Money; margin_pct is null at zero
// revenue (never an invented percent).

export type SalesDimension = 'department' | 'vendor' | 'clerk' | 'category'

export interface SalesBreakdownRow {
  key: string
  label: string
  transaction_count: number
  line_count: number
  qty: string
  revenue: Money
  cogs: Money
  margin: Money
  margin_pct: string | null
}

export interface SalesBreakdownReport {
  org_id: string
  store_id: string
  from: string
  to: string
  timezone: string
  dimension: SalesDimension
  rows: SalesBreakdownRow[]
  total: SalesBreakdownRow
}

export type GrossMarginReport = SalesBreakdownReport

export interface ReturnsByReasonRow {
  reason_code_id: string | null
  reason_code: string
  reason_name: string
  clerk_id: string | null
  clerk_name: string
  return_count: number
  qty: string
  amount: Money
  grand_amount: Money
}

export interface ReturnsByReasonReport {
  org_id: string
  store_id: string
  from: string
  to: string
  timezone: string
  rows: ReturnsByReasonRow[]
  total: ReturnsByReasonRow
}

export interface OpenDocumentRow {
  kind: 'layaway' | 'quote' | 'hold' | string
  id: string
  doc_number: string
  customer_id: string | null
  customer_name: string
  created_at: string
  age_days: number
  bucket: string
  total: Money
  /** Holds only: parked lines at parked prices, pre-tax. */
  total_is_estimate: boolean
  deposits_applied: Money
  balance_owing: Money
  expiry: string | null
}

export interface OpenDocumentsAgingReport {
  org_id: string
  store_id: string
  as_of: string
  timezone: string
  rows: OpenDocumentRow[]
  buckets: { bucket: string; count: number; balance_owing: Money }[]
  total_count: number
  total_balance_owing: Money
}

export interface ShrinkageRow {
  store_id: string
  store_code: string
  reason_type: string
  reason: string
  entry_count: number
  qty_delta: string
  value_at_cost: Money
}

export interface ShrinkageReport {
  org_id: string
  /** Null is every store (bucketed UTC, labelled as such). */
  store_id: string | null
  from: string
  to: string
  timezone: string
  rows: ShrinkageRow[]
  total: ShrinkageRow
}

/** Mid-shift X read: non-resetting, no state change. */
export interface XReport {
  till_id: string
  store_id: string
  cashier_id: string
  status: string
  opened_at: string
  generated_at: string
  opening_float: Money
  sale_count: number
  subtotal: Money
  tax_total: Money
  eco_fee_total: Money
  pos_fee_total: Money
  gross_sales: Money
  tenders: { tender: string; count: number; total: Money }[]
  return_count: number
  return_total: Money
  return_tax_total: Money
  cash_returns: Money
  void_count: number
  void_total: Money
  payout_count: number
  total_payouts: Money
  total_petty_cash_in: Money
  total_petty_cash_out: Money
  expected_cash: Money
}

export interface EcoJurisdictionRow {
  country_code: string
  region_code: string
  eco_fee_category: string | null
  store_id: string
  store_code: string
  transaction_count: number
  line_count: number
  units: string
  eco_fee_total: Money
}

export interface EcoRemittanceReport {
  org_id: string
  start: string
  end: string
  currency: 'Usd' | 'Cad'
  rows: EcoJurisdictionRow[]
  total: Money
}

// Tax remittance (Wave 7 #24): stored line tax split by
// jurisdiction/tax code; exempt sales report at zero tax.
// Preset rates (and the BC eco-fee preset) are unverified —
// the report carries that warning in `notes`.
export interface TaxJurisdictionRow {
  country_code: string
  region_code: string
  store_id: string
  store_code: string
  tax_code: string
  /** Preset rate fraction as a decimal string; null = UNSPECIFIED. */
  rate: string | null
  transaction_count: number
  line_count: number
  base_amount: Money
  tax_collected: Money
}

export interface TaxRemittanceReport {
  org_id: string
  start: string
  end: string
  currency: 'Usd' | 'Cad'
  rows: TaxJurisdictionRow[]
  taxable_sales_total: Money
  exempt_sales_total: Money
  exempt_tax_total: Money
  total: Money
  preset_rates_unverified: boolean
  notes: string[]
}

/** Tax-exempt cert expiry warnings (Wave 8 #23). */
export interface TaxExemptExpiryRow {
  entity_type: 'group' | 'customer'
  entity_id: string
  name: string
  account_number: string | null
  group_id: string | null
  group_name: string | null
  source: string
  cert_number: string
  expires_on: string
  days_until_expiry: number
  status: 'expired' | 'expiring_soon'
  member_count: number | null
}

export interface TaxExemptExpiryReport {
  org_id: string
  as_of: string
  within_days: number
  rows: TaxExemptExpiryRow[]
  expired_count: number
  expiring_soon_count: number
}

export interface InquiryRow {
  transaction_id: string
  doc_number: string
  doc_type: string
  status: string
  created_at: string
  customer_id: string | null
  subtotal: Money
  tax_total: Money
  eco_fee_total: Money
  grand_total: Money
  line_count: number
  product_ids: string[]
}

// --- Slow-moving stock & inventory turns (decompile idea #13) -------------
export interface SlowStockRow {
  product_id: string
  sku: string
  name: string
  on_hand: string
  on_hand_value: Money
  last_sale_date: string | null
  days_since_last_sale: number | null
  status: 'current' | 'slow' | 'dead'
  qty_sold_12m: string
  revenue_12m: Money
  cogs_12m: Money
  avg_value_12m: Money
  turns_12m: string | null
}

export interface SlowStockSummary {
  slow_count: number
  dead_count: number
  slow_value: Money
  dead_value: Money
  total_on_hand_value: Money
  overall_turns_12m: string | null
}

export interface SlowStockReport {
  store_id: string
  as_of: string
  slow_months: number
  dead_months: number
  slow_stock: SlowStockRow[]
  turns: SlowStockRow[]
  summary: SlowStockSummary
}

// --- Credit-hold report (Wave 4 #16) --------------------------------------
// balance is the ledger sum (may be negative); overdue / aging are
// allocation-aware, so unallocated payments can make the buckets sum
// to more than balance.
export interface CreditHoldRow {
  customer_id: string
  account_number: string
  company_name: string | null
  first_name: string | null
  last_name: string | null
  email: string | null
  phone: string | null
  charge_enabled: boolean
  credit_limit: Money
  terms_days: number | null
  balance: Money
  overdue: Money
  aging: AgingSummary
  oldest_due_date: string | null
  available_credit: Money
}

export interface CreditHoldSummary {
  count: number
  total_balance: Money
  total_overdue: Money
}

export interface CreditHoldReport {
  org_id: string
  as_of: string
  customers: CreditHoldRow[]
  summary: CreditHoldSummary
}

// --- Daily price exception report (Wave 5 #18) -----------------------------
// One row per manually discounted sale line. Prices are Money;
// margin_pct is null when the final price is zero. discount_amount
// is (original - edited) * qty — what the manual edit gave away.
export interface PriceExceptionRow {
  id: string
  store_id: string
  transaction_id: string
  doc_number: string
  cashier_id: string | null
  cashier_name: string | null
  product_id: string
  sku: string
  description: string
  qty: string
  original_unit_price: Money
  edited_unit_price: Money
  final_unit_price: Money
  unit_cost: Money
  margin_amount: Money
  margin_pct: string | null
  discount_pct: string
  discount_amount: Money
  created_at: string
}

export interface PriceExceptionSummary {
  count: number
  total_discount_amount: Money
}

export interface PriceExceptionReport {
  org_id: string
  store_id: string | null
  from: string
  to: string
  exceptions: PriceExceptionRow[]
  summary: PriceExceptionSummary
}

// --- Sales reports set (Wave 5 #14) ----------------------------------------
// Basis: completed `sale` documents only — returns are excluded,
// not netted — and totals are subtotals. Hours are UTC buckets.
export interface SalesByRepRow {
  salesperson_id: string | null
  salesperson_name: string
  sale_count: number
  total_sales: Money
}

export interface SalesByHourRow {
  hour: number
  sale_count: number
  total_sales: Money
}

export interface TopCustomerSalesRow {
  customer_id: string
  account_number: string
  customer_name: string
  sale_count: number
  total_sales: Money
}

export interface LapsedCustomerRow {
  customer_id: string
  account_number: string
  customer_name: string
  email: string | null
  phone: string | null
  last_purchase_date: string | null
  never_purchased: boolean
  days_since_last_purchase: number | null
}

export interface SalesReports {
  org_id: string
  store_id: string
  from: string
  to: string
  months: number
  /** IANA timezone hours/dates were bucketed by (store-local). */
  timezone: string
  by_rep: SalesByRepRow[]
  by_hour: SalesByHourRow[]
  top_customers: TopCustomerSalesRow[]
  lapsed_customers: LapsedCustomerRow[]
}

// --- Inventory transaction history (Wave 6 #20) ----------------------------
// One row per append-only-ledger movement, oldest first. Quantities are
// exact decimal strings; running_balance is the on-hand balance for the
// row's (store, product) after the movement (opening balance and
// filtered-out movement types included). clerk/reason are null where
// the schema records no actor/note (receipts, transfers).
export type InventoryMovementType =
  | 'receipt'
  | 'sale'
  | 'return'
  | 'transfer'
  | 'adjustment'
  | 'order'
  | 'migration'
  | 'other'

export interface InventoryHistoryRow {
  id: string
  store_id: string
  store_code: string | null
  store_name: string | null
  product_id: string
  sku: string | null
  product_name: string | null
  base_uom: string | null
  lot_number: string | null
  movement_type: InventoryMovementType
  reason_type: string
  qty_delta: string
  delta_committed: string
  delta_on_order: string
  delta_in_transit: string
  running_balance: string
  unit_cost: string
  reference_id: string
  reference_label: string | null
  clerk_id: string | null
  clerk_name: string | null
  reason: string | null
  created_at: string
}

export interface InventoryHistorySummary {
  count: number
  net_delta_on_hand: string
  net_delta_committed: string
  net_delta_on_order: string
  net_delta_in_transit: string
}

export interface InventoryHistoryReport {
  org_id: string
  store_id: string | null
  product_id: string | null
  from: string | null
  to: string | null
  movement_type: InventoryMovementType | null
  movements: InventoryHistoryRow[]
  summary: InventoryHistorySummary
}

// --- Inventory valuation + stock status (Wave 6 #25) ---------------------
// On-hand balances valued at cost (avg_cost) and at list price, grouped by
// category/vendor. Negative on-hand is flagged (negative_stock, status
// 'negative') and valued with its sign. Rows list products with a non-zero
// balance component; summary status counts cover every product.
export type StockStatus = 'in_stock' | 'out_of_stock' | 'negative'

export interface InventoryValuationRow {
  product_id: string
  sku: string
  name: string
  base_uom: string
  category: string | null
  vendor_id: string | null
  vendor_name: string | null
  on_hand: string
  committed: string
  on_order: string
  in_transit: string
  available: string
  unit_cost: Money
  list_price: Money
  extended_cost: Money
  extended_retail: Money
  status: StockStatus
  negative_stock: boolean
}

export interface InventoryValuationGroup {
  group: string
  product_count: number
  negative_count: number
  total_qty: string
  extended_cost: Money
  extended_retail: Money
}

export interface InventoryValuationSummary {
  row_count: number
  total_products: number
  in_stock_count: number
  out_of_stock_count: number
  negative_count: number
  total_qty: string
  total_extended_cost: Money
  total_extended_retail: Money
  potential_margin: Money
}

export interface InventoryValuationReport {
  org_id: string
  store_id: string
  currency: 'Usd' | 'Cad'
  rows: InventoryValuationRow[]
  by_category: InventoryValuationGroup[]
  by_vendor: InventoryValuationGroup[]
  summary: InventoryValuationSummary
}

export interface EmailDelivery {
  id: string
  report_kind: string
  recipient: string
  subject: string
  file_name: string
  file_sha256: string
  scheduled_at: string
  created_at: string
  status: string
  sent_at?: string | null
  error?: string | null
}

export interface FailedDelivery {
  id: string
  recipient: string
  file_name: string
  reason: string
}

export interface SendQueuedMailSummary {
  smtp_configured: boolean
  total: number
  sent: number
  failed: FailedDelivery[]
  skipped: number
}

/** In-app email sent log (Wave 8 #19). Status is real:
 * `sent` only after the SMTP transport accepted it;
 * `queued` with the not-configured note when no SMTP is
 * set up — never a fake sent. */
export interface EmailLogEntry {
  id: string
  org_id: string
  store_id: string | null
  customer_id: string | null
  transaction_id: string | null
  recipient: string
  subject: string
  body: string
  attachment_type: 'invoice' | 'statement' | 'none'
  attachment_ref: string | null
  attachment_file_name: string | null
  status: 'queued' | 'sent' | 'failed'
  error: string | null
  attempts: number
  queued_by: string | null
  created_at: string
  last_attempt_at: string | null
  sent_at: string | null
}

export interface FailedEmailLogDelivery {
  id: string
  recipient: string
  reason: string
}

export interface EmailLogSendSummary {
  smtp_configured: boolean
  total: number
  sent: number
  failed: FailedEmailLogDelivery[]
}

/** Same-store sales + new accounts (Wave 8 #29). Prior-year
 * figures are null (N/A) when a store had no prior-period
 * activity — never an invented zero; change_pct is a
 * decimal string, null when prior is N/A or zero. */
export interface SameStoreRow {
  store_id: string
  store_code: string
  store_name: string
  comparable: boolean
  current_net_sales: Money
  current_sale_count: number
  current_return_count: number
  prior_net_sales: Money | null
  prior_sale_count: number
  prior_return_count: number
  change: Money | null
  change_pct: string | null
}

export interface NewAccountRow {
  customer_id: string
  account_number: string
  customer_name: string
  email: string | null
  opened_on: string
}

export interface NewAccountsMonthRow {
  month: string
  opened_count: number
}

export interface SameStoreReport {
  org_id: string
  store_id: string | null
  from: string
  to: string
  prior_from: string
  prior_to: string
  rows: SameStoreRow[]
  store_count: number
  comparable_store_count: number
  current_total_all_stores: Money
  same_store_current: Money
  same_store_prior: Money | null
  same_store_change: Money | null
  same_store_change_pct: string | null
  new_accounts: NewAccountRow[]
  new_accounts_prior_12_months: NewAccountRow[]
  new_accounts_by_month: NewAccountsMonthRow[]
  total_customers: number
  unknown_opened_count: number
}

// --- Scheduling+ (Phase 6) -------------------------------------------------

export interface ShiftTemplate {
  id: string
  org_id: string
  store_id: string
  name: string
  weekday: number
  starts_at: string
  ends_at: string
  role: string | null
  staff_id: string | null
  required_count: number
  is_active: boolean
}

export interface StaffShift {
  id: string
  org_id: string
  store_id: string
  template_id: string | null
  staff_id: string
  shift_date: string
  starts_at: string
  ends_at: string
  status: string
  notes: string | null
}

export interface TimeclockEntry {
  id: string
  org_id: string
  store_id: string
  staff_id: string
  clock_in: string
  clock_out: string | null
  source: string
}

export interface HourBucket {
  hour: number
  avg_txns: string
  avg_sales: string
  required_hours: string
}

export interface DayForecast {
  date: string
  weekday: number
  forecast_txns: string
  forecast_sales: string
  required_hours: string
  hourly: HourBucket[]
}

export interface ForecastReport {
  store_id: string
  generated_at: string
  history_days: number
  history_txns: number
  history_sales: string
  history_labor_hours: string
  sales_per_labor_hour: string
  ratio_from_history: boolean
  days: DayForecast[]
}

export interface CoverageCheck {
  date: string
  forecast_hours: string | null
  scheduled_hours: string
  delta_hours: string | null
  status: 'adequate' | 'under' | 'over' | 'unknown'
}

// --- Sync dead-letters & Edge Admin (Store, Users, Service Tokens) ---------

export interface DeadLetterEntry {
  id: string
  store_id: string
  aggregate_type: string
  aggregate_id: string
  payload: unknown
  created_at: string
  synced_at: string | null
  retry_count: number
  last_error: string | null
  quarantined_at: string | null
  quarantine_reason: string | null
}

export interface DeadLetterActionResponse {
  id: string
  updated: boolean
}

// One row of HQ `sync_conflicts` (post-v1.3.0, roadmap item 4) —
// a reference version superseded by a newer one, or a transaction
// re-sent with different content. Listed through the edge proxy
// (`GET /pos/sync/conflicts`); resolved with an operator note.
export interface HqSyncConflict {
  entry_id: string
  store_id: string
  aggregate_type: string
  aggregate_id: string
  reason: string
  payload: unknown
  created_at: string
  resolved_at: string | null
  resolution_note: string | null
}

export interface TaxPresetComponentView {
  kind: string
  /** Exact decimal fraction, e.g. "0.0725" for 7.25%. */
  rate: string
}

export interface TaxJurisdictionPresetView {
  country_code: string
  region_code: string
  total_rate: string
  components: TaxPresetComponentView[]
  eco_fee_rule_count: number
}

export interface StoreProfile {
  id: string
  org_id: string
  code: string
  name: string
  country_code: string
  region_code: string
  postal_code: string
  currency: string
  tax_zone_id: string
  timezone: string
  is_warehouse: boolean
}

export interface StoreSettingsResponse {
  store: StoreProfile
  active_tax_preset: TaxJurisdictionPresetView | null
  active_eco_fee_rule_count: number
  available_presets: TaxJurisdictionPresetView[]
}

export interface UpdateStoreSettingsRequest {
  code?: string
  name?: string
  country_code?: string
  region_code?: string
  postal_code?: string
  currency?: string
  timezone?: string
  is_warehouse?: boolean
}

// --- Hardware & terminal settings (post-v1.3.0 roadmap item 1) -------------
// Mirrors rp-db `HardwareSettings` + rp-edge `HardwareSettingsResponse`
// verbatim. Every field is nullable: null means "unset — env var /
// default governs". The Stripe secret key is deliberately absent: it
// stays env-only on the server and is never stored or returned.

export interface HardwareSettings {
  store_id: string
  receipt_printer_host: string | null
  receipt_printer_port: number | null
  zpl_printer_host: string | null
  zpl_printer_port: number | null
  terminal_provider: string | null
  terminal_reader_id: string | null
  terminal_location_id: string | null
}

export interface HardwareApplyOutcome {
  terminal_provider: string
  terminal_provider_source: string
  terminal_reader_id: string | null
  terminal_reader_source: string
  fell_back_to_mock: boolean
  note: string
  receipt_printer: string | null
  zpl_printer: string | null
}

export interface HardwareSettingsResponse {
  settings: HardwareSettings
  effective_terminal_provider: string
  terminal_provider_source: string
  effective_terminal_reader_id: string | null
  terminal_reader_source: string
  effective_terminal_location_id: string | null
  terminal_location_source: string
  stripe_secret_configured: boolean
  applied: HardwareApplyOutcome | null
}

export interface UpdateHardwareSettingsRequest {
  receipt_printer_host?: string | null
  receipt_printer_port?: number | null
  zpl_printer_host?: string | null
  zpl_printer_port?: number | null
  terminal_provider?: string | null
  terminal_reader_id?: string | null
  terminal_location_id?: string | null
}

export interface AdminUserSummary {
  id: string
  org_id: string
  email: string
  display_name: string
  role: string
  active: boolean
  has_password: boolean
  has_pin: boolean
  has_badge: boolean
  portal_customer_id: string | null
}

export interface CreateAdminUserRequest {
  email: string
  display_name?: string
  role: string
  password?: string
  pin?: string
  badge_token?: string
  portal_customer_id?: string | null
  active?: boolean
}

export interface UpdateAdminUserRequest {
  display_name?: string
  role?: string
  active?: boolean
  password?: string
  pin?: string
  clear_pin?: boolean
  badge_token?: string
  clear_badge?: boolean
  portal_customer_id?: string | null
}

export interface RevokeUserSessionsResponse {
  user_id: string
  revoked_count: number
}

export interface ServiceTokenSummary {
  id: string
  org_id: string
  store_id: string
  label: string
  scopes: string[]
  created_at: string
  expires_at: string | null
  revoked_at: string | null
  last_used_at: string | null
}

export interface CreateServiceTokenResponse extends ServiceTokenSummary {
  token: string
}

export interface RevokeServiceTokenResponse {
  id: string
  revoked: boolean
}

// --- User log / audit trail (Wave 6 #22) -----------------------------------
// One append-only row per choke-point action (login/logout, override,
// void, refund, till open/close, price edit, customer/product edits).
// Actor is always the session user server-side; names are joined for
// display and are null if that user row is gone.
export interface AuditLogEntry {
  id: string
  org_id: string
  store_id: string | null
  actor_user_id: string
  actor_name: string | null
  actor_email: string | null
  approver_user_id: string | null
  approver_name: string | null
  action: string
  entity_type: string
  entity_id: string
  reason_code: string | null
  before_json: Record<string, unknown> | null
  after_json: Record<string, unknown> | null
  created_at: string
}

// --- Voided orders + duplicate invoices (Wave 7 #27) ----------------------
// Void actor fields come from the audit trail and are null for voids
// recorded before it existed. Duplicate groups carry their reasons:
// 'duplicate_doc_number' and/or 'same_customer_date_amount'.
export interface VoidedOrderRow {
  transaction_id: string
  store_id: string
  doc_number: string
  doc_type: string
  customer_id: string | null
  customer_name: string | null
  cashier_id: string | null
  grand_total: Money
  created_at: string
  voided_at: string | null
  voided_by_user_id: string | null
  voided_by_name: string | null
  voided_by_email: string | null
  approver_user_id: string | null
  approver_name: string | null
}

export interface VoidedOrdersReport {
  org_id: string
  store_id: string | null
  from: string
  to: string
  voided: VoidedOrderRow[]
  summary: { count: number; total_grand_total: Money }
}

export interface DuplicateInvoiceRow {
  transaction_id: string
  store_id: string
  doc_number: string
  customer_id: string | null
  customer_name: string | null
  cashier_id: string | null
  grand_total: Money
  created_at: string
}

export interface DuplicateInvoiceGroup {
  reasons: string[]
  doc_number: string | null
  customer_id: string | null
  customer_name: string | null
  date: string | null
  grand_total: Money | null
  transactions: DuplicateInvoiceRow[]
}

export interface DuplicateInvoicesReport {
  org_id: string
  store_id: string | null
  from: string
  to: string
  groups: DuplicateInvoiceGroup[]
  summary: { group_count: number; transaction_count: number }
}
