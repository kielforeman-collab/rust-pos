// Back-office HTTP API helpers absorbed into pos-desktop (counts, shelf tags,
// matrix pricing rules, CRM, deliveries/POD, EDI intake/832, reports/BI,
// and Scheduling+). Uses the same Bearer session & 401 handling as api.ts.

import { apiUrl, friendlyNetworkError } from './apiBase'
import {
  UnauthorizedError,
  authHeaders,
  clearSession,
  notifyUnauthorized,
} from './auth'
import type {
  AdminUserSummary,
  AuditLogEntry,
  Appointment,
  BarcodeLabelsRequest,
  BarcodeLabelsResponse,
  BulkMatrixPreview,
  BulkMatrixResult,
  BulkMatrixUpdateRequest,
  CatalogImportResponse,
  CountReconcileResponse,
  CountVarianceReport,
  CoverageCheck,
  CreateAdminUserRequest,
  CreateServiceTokenResponse,
  CreditHoldReport,
  CrmActivity,
  CrmSavedView,
  DailyUsageReport,
  DeadLetterActionResponse,
  DeadLetterEntry,
  DuplicateInvoicesReport,
  DeliveryView,
  EcoRemittanceReport,
  EmailDelivery,
  EmailLogEntry,
  EmailLogSendSummary,
  ForecastReport,
  HardwareSettingsResponse,
  HqSyncConflict,
  InquiryRow,
  InventoryHistoryReport,
  InventoryMovementType,
  InventoryValuationReport,
  IntakeResponse,
  LapsedReport,
  GrossMarginReport,
  LowStockReport,
  OpenDocumentsAgingReport,
  ReturnsByReasonReport,
  SalesBreakdownReport,
  SalesDimension,
  ShrinkageReport,
  PackingSlipView,
  PhysicalCount,
  PriceCatalogApplicationRow,
  PriceMatrixPage,
  PriceMatrixRow,
  PricingRuleRow,
  CreatePromotionRequest,
  PriceExceptionReport,
  Promotion,
  SalesReports,
  SameStoreReport,
  PrintBarcodeLabelsResponse,
  RevokeServiceTokenResponse,
  RevokeUserSessionsResponse,
  SavedViewCustomer,
  SendQueuedMailSummary,
  ServiceTokenSummary,
  ShelfTagResponse,
  ShiftTemplate,
  SlowStockReport,
  TaxRemittanceReport,
  TaxExemptExpiryReport,
  StaffShift,
  StoreSettingsResponse,
  TimeclockEntry,
  UpdateAdminUserRequest,
  UpdateHardwareSettingsRequest,
  UpdateStoreSettingsRequest,
  VoidedOrdersReport,
} from './backofficeTypes'

async function http<T>(path: string, body?: unknown): Promise<T> {
  const res = await fetch(await apiUrl(path), {
    method: body === undefined ? 'GET' : 'POST',
    headers: { 'content-type': 'application/json', ...authHeaders() },
    // Post-v1.2.9 the session is an httpOnly cookie — send it.
    credentials: 'include',
    body: body === undefined ? undefined : JSON.stringify(body),
  }).catch((e: unknown) => {
    throw friendlyNetworkError(e)
  })
  const json = await res.json().catch(() => null)
  if (!res.ok) {
    if (res.status === 401) {
      clearSession()
      notifyUnauthorized()
      throw new UnauthorizedError()
    }
    throw Object.assign(
      new Error(typeof json?.error === 'string' ? json.error : `HTTP ${res.status}`),
      { status: res.status },
    )
  }
  return json as T
}

// --- Physical counts -------------------------------------------------------

export async function startCount(
  storeId: string,
  opts?: {
    name?: string
    category?: string
    line_code?: string
    vendor_id?: string
  },
): Promise<PhysicalCount> {
  return http('/inventory/counts', {
    store_id: storeId,
    name: opts?.name ?? null,
    category: opts?.category ?? null,
    line_code: opts?.line_code ?? null,
    vendor_id: opts?.vendor_id ?? null,
  })
}

export async function listCounts(storeId: string): Promise<PhysicalCount[]> {
  return http(`/inventory/counts?store_id=${encodeURIComponent(storeId)}`)
}

export async function getCountVariance(id: string): Promise<CountVarianceReport> {
  return http(`/inventory/counts/${encodeURIComponent(id)}/variance`)
}

/** Count sheet / variance CSV (uncounted lines stay blank). */
export async function getCountVarianceCsv(id: string): Promise<string> {
  return httpText(`/inventory/counts/${encodeURIComponent(id)}/variance?format=csv`)
}

export async function scanCount(
  id: string,
  productId: string,
  countedQty: string,
  opts?: { increment?: boolean; reason?: string },
): Promise<PhysicalCount> {
  return http(`/inventory/counts/${encodeURIComponent(id)}/scan`, {
    product_id: productId,
    counted_qty: countedQty,
    increment: opts?.increment ?? false,
    reason: opts?.reason ?? null,
  })
}

export async function reconcileCount(id: string): Promise<CountReconcileResponse> {
  return http(`/inventory/counts/${encodeURIComponent(id)}/reconcile`, {})
}

// --- Shelf tags & bulk matrix pricing --------------------------------------

export async function getShelfTag(productId: string): Promise<ShelfTagResponse> {
  return http(`/inventory/shelf-tags?product_id=${encodeURIComponent(productId)}`)
}

// --- Barcode labels ---------------------------------------------------------

export async function previewBarcodeLabels(
  req: BarcodeLabelsRequest,
): Promise<BarcodeLabelsResponse> {
  return http('/inventory/labels/preview', req)
}

export async function printBarcodeLabels(
  req: BarcodeLabelsRequest,
): Promise<PrintBarcodeLabelsResponse> {
  return http('/inventory/labels/print', req)
}

export async function listPricingRules(): Promise<PricingRuleRow[]> {
  return http('/pricing/rules')
}

export async function bulkUpdatePricingRules(
  rules: {
    id: string
    calc_method: string
    calc_value: string
    min_margin_floor: string | null
  }[],
): Promise<PricingRuleRow[]> {
  return http('/pricing/rules', { rules })
}

// --- Promotional pricing -----------------------------------------------------

export async function listPromotions(includeInactive = true): Promise<Promotion[]> {
  return http(`/pricing/promotions${includeInactive ? '?include_inactive=true' : ''}`)
}

export async function createPromotion(body: CreatePromotionRequest): Promise<Promotion> {
  return http('/pricing/promotions', body)
}

export async function updatePromotion(
  id: string,
  body: {
    name?: string
    product_id?: string | null
    category?: string | null
    promo_price?: string | null
    pct_off?: string | null
    start_date?: string
    end_date?: string
    active?: boolean
  },
): Promise<Promotion> {
  return http(`/pricing/promotions/${encodeURIComponent(id)}`, body)
}

export async function endPromotion(id: string): Promise<Promotion> {
  return http(`/pricing/promotions/${encodeURIComponent(id)}/end`, {})
}

// --- Price-list matrix -----------------------------------------------------

export async function getPriceMatrix(params: {
  q?: string
  category?: string
  line_code?: string
  manufacturer_code?: string
  page?: number
  page_size?: number
}): Promise<PriceMatrixPage> {
  const q = new URLSearchParams()
  if (params.q) q.set('q', params.q)
  if (params.category) q.set('category', params.category)
  if (params.line_code) q.set('line_code', params.line_code)
  if (params.manufacturer_code) q.set('manufacturer_code', params.manufacturer_code)
  if (params.page !== undefined) q.set('page', String(params.page))
  if (params.page_size !== undefined) q.set('page_size', String(params.page_size))
  const suffix = q.toString() ? `?${q}` : ''
  return http(`/pricing/matrix${suffix}`)
}

export async function updateMatrixProduct(
  productId: string,
  body: { list_price?: string | null; standard_cost?: string | null },
): Promise<PriceMatrixRow> {
  return http(`/pricing/matrix/products/${encodeURIComponent(productId)}`, body)
}

export async function previewBulkMatrixUpdate(
  body: BulkMatrixUpdateRequest,
): Promise<BulkMatrixPreview> {
  return http('/pricing/matrix/bulk-preview', body)
}

export async function applyBulkMatrixUpdate(
  body: BulkMatrixUpdateRequest,
): Promise<BulkMatrixResult> {
  return http('/pricing/matrix/bulk-update', body)
}

// --- CRM -------------------------------------------------------------------

export async function listActivities(params?: {
  customer_id?: string
  activity_type?: string
  completed?: boolean
}): Promise<CrmActivity[]> {
  const q = new URLSearchParams()
  if (params?.customer_id) q.set('customer_id', params.customer_id)
  if (params?.activity_type) q.set('activity_type', params.activity_type)
  if (params?.completed !== undefined) q.set('completed', String(params.completed))
  const suffix = q.toString() ? `?${q}` : ''
  return http(`/crm/activities${suffix}`)
}

export async function createActivity(body: {
  customer_id?: string | null
  activity_type: string
  subject: string
  notes?: string | null
  due_at?: string | null
}): Promise<CrmActivity> {
  return http('/crm/activities', body)
}

export async function completeActivity(id: string): Promise<CrmActivity> {
  return http(`/crm/activities/${encodeURIComponent(id)}/complete`, {})
}

export async function snoozeActivity(id: string, snoozedUntil: string): Promise<CrmActivity> {
  return http(`/crm/activities/${encodeURIComponent(id)}/snooze`, {
    snoozed_until: snoozedUntil,
  })
}

export async function deleteActivity(id: string): Promise<{ id: string; deleted: boolean }> {
  return http(`/crm/activities/${encodeURIComponent(id)}/delete`, {})
}

export async function listDueReminders(asOf?: string): Promise<CrmActivity[]> {
  const suffix = asOf ? `?as_of=${encodeURIComponent(asOf)}` : ''
  return http(`/crm/reminders/due${suffix}`)
}

export async function listOverdueReminders(asOf?: string): Promise<CrmActivity[]> {
  const suffix = asOf ? `?as_of=${encodeURIComponent(asOf)}` : ''
  return http(`/crm/reminders/overdue${suffix}`)
}

export async function listAppointments(params?: {
  date?: string
  customer_id?: string
  staff_id?: string
}): Promise<Appointment[]> {
  const q = new URLSearchParams()
  if (params?.date) q.set('date', params.date)
  if (params?.customer_id) q.set('customer_id', params.customer_id)
  if (params?.staff_id) q.set('staff_id', params.staff_id)
  const suffix = q.toString() ? `?${q}` : ''
  return http(`/crm/appointments${suffix}`)
}

export async function createAppointment(body: {
  customer_id?: string | null
  staff_id?: string | null
  title: string
  starts_at: string
  ends_at: string
  notes?: string | null
}): Promise<Appointment> {
  return http('/crm/appointments', body)
}

export async function cancelAppointment(id: string): Promise<Appointment> {
  return http(`/crm/appointments/${encodeURIComponent(id)}/cancel`, {})
}

export async function deleteAppointment(id: string): Promise<{ id: string; deleted: boolean }> {
  return http(`/crm/appointments/${encodeURIComponent(id)}/delete`, {})
}

export async function listSavedViews(): Promise<CrmSavedView[]> {
  return http('/crm/saved-views')
}

export async function createSavedView(body: {
  name: string
  filter_json: unknown
}): Promise<CrmSavedView> {
  return http('/crm/saved-views', body)
}

export async function runSavedView(id: string): Promise<CrmActivity[]> {
  return http(`/crm/saved-views/${encodeURIComponent(id)}/run`)
}

export async function runSavedViewCustomers(id: string): Promise<SavedViewCustomer[]> {
  return http(`/crm/saved-views/${encodeURIComponent(id)}/run-customers`)
}

export async function deleteSavedView(id: string): Promise<{ id: string; deleted: boolean }> {
  return http(`/crm/saved-views/${encodeURIComponent(id)}/delete`, {})
}

export async function getLapsedReport(params: {
  store_id?: string
  as_of?: string
  inactive_days?: number
  include_never?: boolean
}): Promise<LapsedReport> {
  const q = new URLSearchParams()
  if (params.store_id) q.set('store_id', params.store_id)
  if (params.as_of) q.set('as_of', params.as_of)
  if (params.inactive_days !== undefined) q.set('inactive_days', String(params.inactive_days))
  if (params.include_never !== undefined) q.set('include_never', String(params.include_never))
  const suffix = q.toString() ? `?${q}` : ''
  return http(`/crm/reports/lapsed${suffix}`)
}

// --- Deliveries & POD ------------------------------------------------------

export async function createDelivery(body: {
  transaction_id?: string | null
  customer_id?: string | null
  address_json: unknown
  scheduled_date?: string | null
  priority?: number
  vehicle?: string | null
}): Promise<DeliveryView> {
  return http('/deliveries', body)
}

export async function listDispatch(params?: {
  status?: string
  driver_id?: string
  scheduled_date?: string
}): Promise<DeliveryView[]> {
  const q = new URLSearchParams()
  if (params?.status) q.set('status', params.status)
  if (params?.driver_id) q.set('driver_id', params.driver_id)
  if (params?.scheduled_date) q.set('scheduled_date', params.scheduled_date)
  const suffix = q.toString() ? `?${q}` : ''
  return http(`/deliveries/dispatch${suffix}`)
}

export async function getDelivery(id: string): Promise<DeliveryView> {
  return http(`/deliveries/${encodeURIComponent(id)}`)
}

export async function assignDelivery(
  id: string,
  body: {
    driver_id: string
    vehicle?: string | null
    actor_user_id?: string | null
    note?: string | null
  },
): Promise<DeliveryView> {
  return http(`/deliveries/${encodeURIComponent(id)}/assign`, body)
}

export async function setDeliveryStatus(
  id: string,
  body: { status: string; actor_user_id?: string | null; note?: string | null },
): Promise<DeliveryView> {
  return http(`/deliveries/${encodeURIComponent(id)}/status`, body)
}

export async function getPackingSlip(id: string): Promise<PackingSlipView> {
  return http(`/deliveries/${encodeURIComponent(id)}/packing-slip`)
}

export async function submitPod(
  id: string,
  body: {
    signature_b64: string
    photo_ref?: string | null
    photo_sha256?: string | null
    received_by: string
    signed_at?: string | null
    actor_user_id?: string | null
  },
): Promise<DeliveryView> {
  return http(`/deliveries/${encodeURIComponent(id)}/pod`, body)
}

// --- EDI intake, 832 price review & catalog CSV ----------------------------

export async function intakeEdi(body: {
  doc_type: string
  raw_text: string
  vendor_id: string
  related_po_id?: string | null
}): Promise<IntakeResponse> {
  return http('/edi/intake', body)
}

export async function getPriceApplication(id: string): Promise<PriceCatalogApplicationRow> {
  return http(`/edi/price-applications/${encodeURIComponent(id)}`)
}

export async function markPriceApplicationApplied(
  id: string,
  reviewedBy: string,
): Promise<PriceCatalogApplicationRow> {
  return http(`/edi/price-applications/${encodeURIComponent(id)}/mark-applied`, {
    reviewed_by: reviewedBy,
  })
}

export async function importEdiCatalog(
  csvText: string,
  vendorId: string,
): Promise<CatalogImportResponse> {
  return http('/edi/catalog/import', { csv_text: csvText, vendor_id: vendorId })
}

// --- Reports & BI ----------------------------------------------------------

export async function getDailyUsageReport(date?: string): Promise<DailyUsageReport> {
  const suffix = date ? `?date=${encodeURIComponent(date)}` : ''
  return http(`/pos/reports/daily-usage${suffix}`)
}

export async function getLowStockReport(date?: string): Promise<LowStockReport> {
  const suffix = date ? `?date=${encodeURIComponent(date)}` : ''
  return http(`/pos/reports/low-stock${suffix}`)
}

export async function getEcoRemittance(start: string, end: string): Promise<EcoRemittanceReport> {
  const q = new URLSearchParams({ start, end })
  return http(`/bi/eco?${q}`)
}

// Tax remittance (Wave 7 #24): org-wide, by jurisdiction/tax
// code over [start, end]; ReportView-gated server-side.
export async function getTaxRemittance(start: string, end: string): Promise<TaxRemittanceReport> {
  const q = new URLSearchParams({ start, end })
  return http(`/bi/tax-remittance?${q}`)
}

export async function getTaxRemittanceCsv(start: string, end: string): Promise<string> {
  const q = new URLSearchParams({ start, end, format: 'csv' })
  return httpText(`/bi/tax-remittance?${q}`)
}

export async function getTaxExemptExpiry(
  withinDays: number,
): Promise<TaxExemptExpiryReport> {
  const q = new URLSearchParams({ within_days: String(withinDays) })
  return http(`/bi/tax-exempt-expiry?${q}`)
}

export async function getTaxExemptExpiryCsv(withinDays: number): Promise<string> {
  const q = new URLSearchParams({ within_days: String(withinDays), format: 'csv' })
  return httpText(`/bi/tax-exempt-expiry?${q}`)
}

export async function getSlowStockReport(params: {
  storeId?: string
  asOf?: string
  slowMonths?: number
  deadMonths?: number
}): Promise<SlowStockReport> {
  const q = new URLSearchParams()
  if (params.storeId) q.set('store_id', params.storeId)
  if (params.asOf) q.set('as_of', params.asOf)
  if (params.slowMonths !== undefined) q.set('slow_months', String(params.slowMonths))
  if (params.deadMonths !== undefined) q.set('dead_months', String(params.deadMonths))
  return http(`/bi/slow-stock?${q}`)
}

export async function getSlowStockCsv(params: {
  storeId?: string
  asOf?: string
  slowMonths?: number
  deadMonths?: number
}): Promise<string> {
  const q = new URLSearchParams({ format: 'csv' })
  if (params.storeId) q.set('store_id', params.storeId)
  if (params.asOf) q.set('as_of', params.asOf)
  if (params.slowMonths !== undefined) q.set('slow_months', String(params.slowMonths))
  if (params.deadMonths !== undefined) q.set('dead_months', String(params.deadMonths))
  const res = await fetch(await apiUrl(`/bi/slow-stock?${q}`), {
    headers: { ...authHeaders() },
    credentials: 'include',
  })
  if (!res.ok) {
    if (res.status === 401) {
      clearSession()
      notifyUnauthorized()
      throw new UnauthorizedError()
    }
    const json = await res.json().catch(() => null)
    throw Object.assign(
      new Error(typeof json?.error === 'string' ? json.error : `HTTP ${res.status}`),
      { status: res.status },
    )
  }
  return res.text()
}

export async function getCreditHoldReport(params: {
  asOf?: string
}): Promise<CreditHoldReport> {
  const q = new URLSearchParams()
  if (params.asOf) q.set('as_of', params.asOf)
  return http(`/bi/credit-hold?${q}`)
}

export async function getCreditHoldCsv(params: { asOf?: string }): Promise<string> {
  const q = new URLSearchParams({ format: 'csv' })
  if (params.asOf) q.set('as_of', params.asOf)
  const res = await fetch(await apiUrl(`/bi/credit-hold?${q}`), {
    headers: { ...authHeaders() },
    credentials: 'include',
  })
  if (!res.ok) {
    if (res.status === 401) {
      clearSession()
      notifyUnauthorized()
      throw new UnauthorizedError()
    }
    const json = await res.json().catch(() => null)
    throw Object.assign(
      new Error(typeof json?.error === 'string' ? json.error : `HTTP ${res.status}`),
      { status: res.status },
    )
  }
  return res.text()
}

/** CSV/text variant of `http` — same auth and error shape, raw body. */
async function httpText(path: string): Promise<string> {
  const res = await fetch(await apiUrl(path), {
    headers: { ...authHeaders() },
    credentials: 'include',
  })
  if (!res.ok) {
    if (res.status === 401) {
      clearSession()
      notifyUnauthorized()
      throw new UnauthorizedError()
    }
    const json = await res.json().catch(() => null)
    throw Object.assign(
      new Error(typeof json?.error === 'string' ? json.error : `HTTP ${res.status}`),
      { status: res.status },
    )
  }
  return res.text()
}

// Daily price exceptions (Wave 5 #18): `date` is one UTC day;
// `from`/`to` a range. Passing both is a 400 server-side, so the UI
// sends exactly one shape. Defaults to today when neither is given.
export async function getPriceExceptions(params: {
  date?: string
  from?: string
  to?: string
  storeId?: string
}): Promise<PriceExceptionReport> {
  const q = new URLSearchParams()
  if (params.date) q.set('date', params.date)
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.storeId) q.set('store_id', params.storeId)
  return http(`/bi/price-exceptions?${q}`)
}

export async function getPriceExceptionsCsv(params: {
  date?: string
  from?: string
  to?: string
  storeId?: string
}): Promise<string> {
  const q = new URLSearchParams({ format: 'csv' })
  if (params.date) q.set('date', params.date)
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.storeId) q.set('store_id', params.storeId)
  return httpText(`/bi/price-exceptions?${q}`)
}

// Sales reports set (Wave 5 #14): completed sales only, returns
// excluded; defaults month-to-date with a 12-month lapsed window.
export async function getSalesReports(params: {
  from?: string
  to?: string
  months?: number
  storeId?: string
}): Promise<SalesReports> {
  const q = new URLSearchParams()
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.months !== undefined) q.set('months', String(params.months))
  if (params.storeId) q.set('store_id', params.storeId)
  return http(`/bi/sales-reports?${q}`)
}

export async function getSalesReportsCsv(params: {
  from?: string
  to?: string
  months?: number
  storeId?: string
}): Promise<string> {
  const q = new URLSearchParams({ format: 'csv' })
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.months !== undefined) q.set('months', String(params.months))
  if (params.storeId) q.set('store_id', params.storeId)
  return httpText(`/bi/sales-reports?${q}`)
}

// Inventory transaction history (Wave 6 #20): all filters optional —
// no storeId is every store, no from/to is the full history (the
// product drawer sends productId + storeId only).
export interface InventoryHistoryParams {
  storeId?: string
  productId?: string
  from?: string
  to?: string
  movementType?: InventoryMovementType
}

function inventoryHistoryQuery(params: InventoryHistoryParams, csv: boolean): URLSearchParams {
  const q = new URLSearchParams()
  if (csv) q.set('format', 'csv')
  if (params.storeId) q.set('store_id', params.storeId)
  if (params.productId) q.set('product_id', params.productId)
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.movementType) q.set('movement_type', params.movementType)
  return q
}

export async function getInventoryHistory(
  params: InventoryHistoryParams,
): Promise<InventoryHistoryReport> {
  return http(`/inventory/history?${inventoryHistoryQuery(params, false)}`)
}

export async function getInventoryHistoryCsv(
  params: InventoryHistoryParams,
): Promise<string> {
  return httpText(`/inventory/history?${inventoryHistoryQuery(params, true)}`)
}

// Inventory valuation + stock status (Wave 6 #25): one store's balances
// valued at cost and list, grouped by category/vendor, negative stock
// flagged. ReportView-gated server-side (it exposes cost).
export async function getInventoryValuation(params: {
  storeId?: string
}): Promise<InventoryValuationReport> {
  const q = new URLSearchParams()
  if (params.storeId) q.set('store_id', params.storeId)
  return http(`/bi/inventory-valuation?${q}`)
}

export async function getInventoryValuationCsv(params: {
  storeId?: string
}): Promise<string> {
  const q = new URLSearchParams({ format: 'csv' })
  if (params.storeId) q.set('store_id', params.storeId)
  return httpText(`/bi/inventory-valuation?${q}`)
}

export async function getEcoRemittanceCsv(start: string, end: string): Promise<string> {
  const q = new URLSearchParams({ start, end, format: 'csv' })
  const res = await fetch(await apiUrl(`/bi/eco?${q}`), {
    headers: { ...authHeaders() },
    credentials: 'include',
  })
  if (!res.ok) {
    if (res.status === 401) {
      clearSession()
      notifyUnauthorized()
      throw new UnauthorizedError()
    }
    const json = await res.json().catch(() => null)
    throw Object.assign(
      new Error(typeof json?.error === 'string' ? json.error : `HTTP ${res.status}`),
      { status: res.status },
    )
  }
  return res.text()
}

export async function runInquiry(params: {
  storeId: string
  start: string
  end: string
  customerId?: string
  productId?: string
  docType?: string
}): Promise<InquiryRow[]> {
  const q = new URLSearchParams({
    store_id: params.storeId,
    start: params.start,
    end: params.end,
  })
  if (params.customerId) q.set('customer_id', params.customerId)
  if (params.productId) q.set('product_id', params.productId)
  if (params.docType) q.set('doc_type', params.docType)
  return http(`/bi/inquiry?${q}`)
}

export async function listEmailOutbox(): Promise<EmailDelivery[]> {
  return http('/bi/email-outbox')
}

export async function sendQueuedMail(): Promise<SendQueuedMailSummary> {
  return http('/bi/email-outbox/send', {})
}

// Same-store sales + new accounts (Wave 8 #29): YoY net
// sales per store (missing prior year is null/N/A, never
// zero) plus accounts opened in the period / prior 12
// months. ReportView-gated server-side.
export async function getSameStoreReport(params: {
  from: string
  to: string
  storeId?: string
}): Promise<SameStoreReport> {
  const q = new URLSearchParams({ from: params.from, to: params.to })
  if (params.storeId) q.set('store_id', params.storeId)
  return http(`/bi/same-store?${q}`)
}

export async function getSameStoreCsv(params: {
  from: string
  to: string
  storeId?: string
}): Promise<string> {
  const q = new URLSearchParams({ from: params.from, to: params.to, format: 'csv' })
  if (params.storeId) q.set('store_id', params.storeId)
  return httpText(`/bi/same-store?${q}`)
}

// In-app email (Wave 8 #19): compose/queue from the invoice
// and customer screens, the sent log, and send-queued.
// CustomerManage/ArView-gated server-side. The returned
// row's status is real — `sent` only when the SMTP
// transport accepted it, `queued` with the not-configured
// note when no SMTP is set up.
export interface QueueEmailRequest {
  recipient?: string | null
  subject: string
  body: string
  customer_id?: string | null
  transaction_id?: string | null
  attachment_type?: 'invoice' | 'statement' | 'none'
  attachment_ref?: string | null
}

export async function queueEmail(request: QueueEmailRequest): Promise<EmailLogEntry> {
  return http('/pos/email/queue', request)
}

export async function listEmailLog(params?: {
  customerId?: string
  transactionId?: string
  limit?: number
}): Promise<EmailLogEntry[]> {
  const q = new URLSearchParams()
  if (params?.customerId) q.set('customer_id', params.customerId)
  if (params?.transactionId) q.set('transaction_id', params.transactionId)
  if (params?.limit !== undefined) q.set('limit', String(params.limit))
  const suffix = q.toString() ? `?${q}` : ''
  return http(`/pos/email/log${suffix}`)
}

export async function sendQueuedEmailLog(): Promise<EmailLogSendSummary> {
  return http('/pos/email/send-queued', {})
}

export type AccountingJournal = 'daily-sales' | 'tax' | 'ar-payments' | 'cogs'
export type AccountingExportFormat = 'csv' | 'iif'

export async function getAccountingExport(params: {
  journal: AccountingJournal
  format: AccountingExportFormat
  storeId?: string
  start: string
  end: string
}): Promise<string> {
  const q = new URLSearchParams({
    journal: params.journal,
    format: params.format,
    start: params.start,
    end: params.end,
  })
  if (params.storeId) q.set('store_id', params.storeId)
  const res = await fetch(await apiUrl(`/bi/accounting-export?${q}`), {
    headers: { ...authHeaders() },
    credentials: 'include',
  })
  if (!res.ok) {
    if (res.status === 401) {
      clearSession()
      notifyUnauthorized()
      throw new UnauthorizedError()
    }
    const json = await res.json().catch(() => null)
    throw Object.assign(
      new Error(typeof json?.error === 'string' ? json.error : `HTTP ${res.status}`),
      { status: res.status },
    )
  }
  return res.text()
}

// --- Scheduling+ -----------------------------------------------------------

export async function listShiftTemplates(): Promise<ShiftTemplate[]> {
  return http('/scheduling/templates')
}

export async function createShiftTemplate(body: {
  name: string
  weekday: number
  starts_at: string
  ends_at: string
  role?: string | null
  staff_id?: string | null
  required_count: number
}): Promise<ShiftTemplate> {
  return http('/scheduling/templates', body)
}

export async function listStaffShifts(date: string): Promise<StaffShift[]> {
  return http(`/scheduling/shifts?date=${encodeURIComponent(date)}`)
}

export async function createStaffShift(body: {
  staff_id: string
  shift_date: string
  starts_at: string
  ends_at: string
  template_id?: string | null
  notes?: string | null
}): Promise<StaffShift> {
  return http('/scheduling/shifts', body)
}

export async function setShiftStatus(id: string, status: string): Promise<StaffShift> {
  return http(`/scheduling/shifts/${encodeURIComponent(id)}/status`, { status })
}

export async function clockIn(staffId: string): Promise<TimeclockEntry> {
  return http('/scheduling/timeclock/clock-in', { staff_id: staffId })
}

export async function clockOut(staffId: string): Promise<TimeclockEntry> {
  return http('/scheduling/timeclock/clock-out', { staff_id: staffId })
}

export async function listTimeclock(date: string): Promise<TimeclockEntry[]> {
  return http(`/scheduling/timeclock?date=${encodeURIComponent(date)}`)
}

export async function getLaborForecast(params: {
  from: string
  days?: number
  salesPerLaborHour?: string
}): Promise<ForecastReport> {
  const q = new URLSearchParams({ from: params.from })
  if (params.days !== undefined) q.set('days', String(params.days))
  if (params.salesPerLaborHour) q.set('sales_per_labor_hour', params.salesPerLaborHour)
  return http(`/scheduling/forecast?${q}`)
}

export async function getLaborCoverage(date: string): Promise<CoverageCheck> {
  return http(`/scheduling/coverage?date=${encodeURIComponent(date)}`)
}

// --- Sync dead-letters & Edge Admin ----------------------------------------

export async function listSyncDeadLetters(limit = 100): Promise<DeadLetterEntry[]> {
  return http(`/pos/sync/dead-letters?limit=${encodeURIComponent(String(limit))}`)
}

export async function requeueSyncDeadLetter(id: string): Promise<DeadLetterActionResponse> {
  return http(`/pos/sync/dead-letters/${encodeURIComponent(id)}/requeue`, {})
}

export async function dismissSyncDeadLetter(
  id: string,
  reason: string,
): Promise<DeadLetterActionResponse> {
  return http(`/pos/sync/dead-letters/${encodeURIComponent(id)}/dismiss`, { reason })
}

// --- HQ sync conflicts (post-v1.3.0, roadmap item 4) ------------------------
// Proxied through the edge to the remote HQ (`GET/POST
// /api/v1/sync/conflicts`); with no remote HQ configured the edge
// answers 503 and the caller sees "no remote HQ configured".
export async function listHqSyncConflicts(
  includeResolved = false,
): Promise<HqSyncConflict[]> {
  return http(`/pos/sync/conflicts?include_resolved=${includeResolved ? 'true' : 'false'}`)
}

export async function resolveHqSyncConflict(
  id: string,
  resolutionNote: string,
): Promise<DeadLetterActionResponse> {
  return http(`/pos/sync/conflicts/${encodeURIComponent(id)}/resolve`, {
    resolution_note: resolutionNote,
  })
}

export async function getStoreSettings(): Promise<StoreSettingsResponse> {
  return http('/admin/store')
}

export async function updateStoreSettings(
  body: UpdateStoreSettingsRequest,
): Promise<StoreSettingsResponse> {
  return http('/admin/store', body)
}

// --- Hardware & terminal settings (post-v1.3.0 roadmap item 1) ------------
// GET /admin/hardware (Manager / Admin) + POST /admin/hardware (Admin
// only). Saving re-applies the settings to the running edge
// immediately — no restart, no env var edit. The Stripe secret key
// stays env-only on the server and is never sent here.
export async function getHardwareSettings(): Promise<HardwareSettingsResponse> {
  return http('/admin/hardware')
}

export async function updateHardwareSettings(
  body: UpdateHardwareSettingsRequest,
): Promise<HardwareSettingsResponse> {
  return http('/admin/hardware', body)
}

export async function listAdminUsers(): Promise<AdminUserSummary[]> {
  return http('/admin/users')
}

export async function createAdminUser(
  body: CreateAdminUserRequest,
): Promise<AdminUserSummary> {
  return http('/admin/users', body)
}

export async function updateAdminUser(
  id: string,
  body: UpdateAdminUserRequest,
): Promise<AdminUserSummary> {
  return http(`/admin/users/${encodeURIComponent(id)}`, body)
}

export async function revokeAdminUserSessions(
  id: string,
): Promise<RevokeUserSessionsResponse> {
  return http(`/admin/users/${encodeURIComponent(id)}/revoke-sessions`, {})
}

export async function listAdminServiceTokens(
  storeId?: string,
): Promise<ServiceTokenSummary[]> {
  const q = storeId ? `?store_id=${encodeURIComponent(storeId)}` : ''
  return http(`/admin/service-tokens${q}`)
}

export async function createAdminServiceToken(body: {
  store_id?: string
  label: string
  ttl_days?: number | null
}): Promise<CreateServiceTokenResponse> {
  return http('/admin/service-tokens', body)
}

export async function revokeAdminServiceToken(
  id: string,
): Promise<RevokeServiceTokenResponse> {
  return http(`/admin/service-tokens/${encodeURIComponent(id)}/revoke`, {})
}

// --- Local SQLite backups (post-v1.2.9, roadmap item 5) ---------------------
// Admin-only (`Permission::SystemAdmin`). A backup is a verified
// copy of the edge SQLite file under `<db dir>/backups/`; a
// restore is STAGED and applies on the next edge restart — the
// live database is never swapped under the running pool.

export interface BackupInfo {
  file_name: string
  size_bytes: number
  created_at: string
  sha256?: string | null
  backups_dir: string
}

export interface PendingRestore {
  backup_name: string
  staged_at: string
  restart_required: boolean
}

// Off-machine backup replication status (post-v1.3.0, roadmap
// item 4) — persisted as `replica-status.json` in the local
// backups directory and embedded in `GET /admin/backups`.
export interface ReplicaTargetOutcome {
  target: string
  ok: boolean
  error?: string | null
}

export interface ReplicaStatus {
  last_attempt_at: string
  last_success_at?: string | null
  file_name?: string | null
  sha256?: string | null
  targets: ReplicaTargetOutcome[]
}

export interface ReplicaReport {
  file_name: string
  sha256: string
  targets: ReplicaTargetOutcome[]
  replicated_any: boolean
}

export interface BackupListResponse {
  backups: BackupInfo[]
  backups_dir: string
  pending_restore: PendingRestore | null
  replication?: ReplicaStatus | null
}

export async function listBackups(): Promise<BackupListResponse> {
  return http('/admin/backups')
}

export async function createBackup(): Promise<BackupInfo> {
  return http('/admin/backups', {})
}

export async function restoreBackup(fileName: string): Promise<PendingRestore> {
  return http(`/admin/backups/${encodeURIComponent(fileName)}/restore`, {})
}

export async function replicateBackup(fileName: string): Promise<ReplicaReport> {
  return http(`/admin/backups/${encodeURIComponent(fileName)}/replicate`, {})
}

// --- Store hardware diagnostics -------------------------------------------
// POST /pos/hardware/diagnostics: ESC/POS printer + drawer, barcode
// scanner (samples resolved against the real product_barcodes table),
// ZPL shelf-tag, and payment-provider readiness. Per-check pass/fail;
// the checks that need a physical step say so and fail without real
// hardware attached, by design.
export interface HardwareCheckView {
  name: string
  passed: boolean
  detail: string
}

export interface HardwareDiagnosticsReport {
  printer: HardwareCheckView[]
  scanner: HardwareCheckView[]
  labels: HardwareCheckView[]
  terminal: HardwareCheckView
  summary: string
}

export async function runHardwareDiagnostics(scannerSamples: string[]): Promise<HardwareDiagnosticsReport> {
  return http<HardwareDiagnosticsReport>('/pos/hardware/diagnostics', { scanner_samples: scannerSamples })
}

// User log / audit trail viewer (Wave 6 #22): Admin only server-side
// (Cashier/Manager get 403). Dates are YYYY-MM-DD whole UTC days,
// `to` inclusive; omitted filters match everything, newest first.
export async function getAuditLogs(params: {
  actorUserId?: string
  action?: string
  entityType?: string
  entityId?: string
  from?: string
  to?: string
  limit?: number
}): Promise<AuditLogEntry[]> {
  const q = new URLSearchParams()
  if (params.actorUserId) q.set('actor_user_id', params.actorUserId)
  if (params.action) q.set('action', params.action)
  if (params.entityType) q.set('entity_type', params.entityType)
  if (params.entityId) q.set('entity_id', params.entityId)
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.limit !== undefined) q.set('limit', String(params.limit))
  return http(`/admin/audit-logs?${q}`)
}

/** Audit log CSV with the same filters (before/after as JSON text). */
export async function getAuditLogsCsv(params: {
  actorUserId?: string
  action?: string
  entityType?: string
  entityId?: string
  from?: string
  to?: string
  limit?: number
}): Promise<string> {
  const q = new URLSearchParams({ format: 'csv' })
  if (params.actorUserId) q.set('actor_user_id', params.actorUserId)
  if (params.action) q.set('action', params.action)
  if (params.entityType) q.set('entity_type', params.entityType)
  if (params.entityId) q.set('entity_id', params.entityId)
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.limit !== undefined) q.set('limit', String(params.limit))
  return httpText(`/admin/audit-logs?${q}`)
}

// Voided orders + duplicate invoices (Wave 7 #27): month-to-date by
// default server-side; the UI sends the shared start/end range.
export interface VoidedDuplicatesParams {
  from?: string
  to?: string
  storeId?: string
}

function voidedDuplicatesQuery(
  params: VoidedDuplicatesParams,
  csv: boolean,
): URLSearchParams {
  const q = new URLSearchParams()
  if (csv) q.set('format', 'csv')
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.storeId) q.set('store_id', params.storeId)
  return q
}

export async function getVoidedOrders(
  params: VoidedDuplicatesParams,
): Promise<VoidedOrdersReport> {
  return http(`/bi/voided-orders?${voidedDuplicatesQuery(params, false)}`)
}

export async function getVoidedOrdersCsv(
  params: VoidedDuplicatesParams,
): Promise<string> {
  return httpText(`/bi/voided-orders?${voidedDuplicatesQuery(params, true)}`)
}

export async function getDuplicateInvoices(
  params: VoidedDuplicatesParams,
): Promise<DuplicateInvoicesReport> {
  return http(`/bi/duplicate-invoices?${voidedDuplicatesQuery(params, false)}`)
}

export async function getDuplicateInvoicesCsv(
  params: VoidedDuplicatesParams,
): Promise<string> {
  return httpText(
    `/bi/duplicate-invoices?${voidedDuplicatesQuery(params, true)}`,
  )
}

// --- Standard reports -------------------------------------------------------
// Sales breakdown / gross margin / returns by reason / open
// layaway-hold-quote aging / shrinkage. ReportView-gated
// server-side; periods are store-local days and every report
// names its timezone. CSV variants carry a TOTAL row.

export interface StandardReportParams {
  from?: string
  to?: string
  storeId?: string
}

function standardQuery(
  params: StandardReportParams & { dimension?: SalesDimension },
  csv: boolean,
): URLSearchParams {
  const q = new URLSearchParams()
  if (csv) q.set('format', 'csv')
  if (params.from) q.set('from', params.from)
  if (params.to) q.set('to', params.to)
  if (params.storeId) q.set('store_id', params.storeId)
  if (params.dimension) q.set('dimension', params.dimension)
  return q
}

export async function getSalesBreakdown(
  params: StandardReportParams & { dimension: SalesDimension },
): Promise<SalesBreakdownReport> {
  return http(`/bi/sales-breakdown?${standardQuery(params, false)}`)
}

export async function getSalesBreakdownCsv(
  params: StandardReportParams & { dimension: SalesDimension },
): Promise<string> {
  return httpText(`/bi/sales-breakdown?${standardQuery(params, true)}`)
}

export async function getGrossMargin(
  params: StandardReportParams & { dimension: 'category' | 'vendor' },
): Promise<GrossMarginReport> {
  return http(`/bi/gross-margin?${standardQuery(params, false)}`)
}

export async function getGrossMarginCsv(
  params: StandardReportParams & { dimension: 'category' | 'vendor' },
): Promise<string> {
  return httpText(`/bi/gross-margin?${standardQuery(params, true)}`)
}

export async function getReturnsByReason(
  params: StandardReportParams,
): Promise<ReturnsByReasonReport> {
  return http(`/bi/returns-by-reason?${standardQuery(params, false)}`)
}

export async function getReturnsByReasonCsv(
  params: StandardReportParams,
): Promise<string> {
  return httpText(`/bi/returns-by-reason?${standardQuery(params, true)}`)
}

export async function getOpenDocumentsAging(params: {
  asOf?: string
  storeId?: string
}): Promise<OpenDocumentsAgingReport> {
  const q = new URLSearchParams()
  if (params.asOf) q.set('as_of', params.asOf)
  if (params.storeId) q.set('store_id', params.storeId)
  return http(`/bi/open-documents?${q}`)
}

export async function getOpenDocumentsAgingCsv(params: {
  asOf?: string
  storeId?: string
}): Promise<string> {
  const q = new URLSearchParams({ format: 'csv' })
  if (params.asOf) q.set('as_of', params.asOf)
  if (params.storeId) q.set('store_id', params.storeId)
  return httpText(`/bi/open-documents?${q}`)
}

export async function getShrinkage(
  params: StandardReportParams,
): Promise<ShrinkageReport> {
  return http(`/bi/shrinkage?${standardQuery(params, false)}`)
}

export async function getShrinkageCsv(
  params: StandardReportParams,
): Promise<string> {
  return httpText(`/bi/shrinkage?${standardQuery(params, true)}`)
}
