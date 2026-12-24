// Reports — operational & BI reports: daily usage, low stock,
// PaintCare / Eco remittance (with CSV download), tax remittance
// by jurisdiction/code (Wave 7 #24), slow-moving stock,
// credit-hold list, daily price exceptions, the sales reports set
// (by rep / hour, top + lapsed customers), inventory transaction
// history (Wave 6 #20), inventory valuation + stock status
// (Wave 6 #25), ad-hoc transaction
// inquiry, scheduled email outbox, and accounting journal exports
// (QuickBooks / Xero CSV + IIF) with queued-mail sending.

import { useCallback, useEffect, useState } from 'react'
import {
  getAccountingExport,
  getCreditHoldCsv,
  getInventoryHistory,
  getInventoryHistoryCsv,
  getInventoryValuation,
  getInventoryValuationCsv,
  getCreditHoldReport,
  getDailyUsageReport,
  getEcoRemittance,
  getEcoRemittanceCsv,
  getLowStockReport,
  getPriceExceptions,
  getPriceExceptionsCsv,
  getSalesReports,
  getSalesReportsCsv,
  getSlowStockCsv,
  getSlowStockReport,
  getTaxRemittance,
  getTaxRemittanceCsv,
  listEmailLog,
  listEmailOutbox,
  runInquiry,
  sendQueuedEmailLog,
  sendQueuedMail,
} from '../backofficeApi'
import type {
  AccountingExportFormat,
  AccountingJournal,
} from '../backofficeApi'
import type {
  CreditHoldReport,
  DailyUsageReport,
  EcoRemittanceReport,
  EmailDelivery,
  EmailLogEntry,
  InquiryRow,
  InventoryHistoryReport,
  InventoryMovementType,
  InventoryValuationGroup,
  InventoryValuationReport,
  StockStatus,
  LowStockReport,
  PriceExceptionReport,
  SalesReports,
  SlowStockReport,
  TaxRemittanceReport,
} from '../backofficeTypes'
import { listStores, searchProducts, type Store } from '../api'
import { fmtMoney, fmtQty, type ProductSearchResult } from '../types'
import InventoryHistoryTable, {
  MOVEMENT_TYPE_LABELS,
} from './InventoryHistoryTable'
import VoidedDuplicatesPanel from './VoidedDuplicatesPanel'
import TaxExemptExpiryPanel from './TaxExemptExpiryPanel'
import SameStorePanel from './SameStorePanel'
import StandardReportsPanel from './StandardReportsPanel'

type ReportTab =
  | 'daily'
  | 'eco'
  | 'tax-remittance'
  | 'tax-exempt-expiry'
  | 'same-store'
  | 'inquiry'
  | 'outbox'
  | 'accounting'
  | 'slow-stock'
  | 'credit-hold'
  | 'price-exceptions'
  | 'sales-reports'
  | 'standard'
  | 'inventory-history'
  | 'inventory-valuation'
  | 'voided-duplicates'

const ACCOUNTING_JOURNALS: [AccountingJournal, string][] = [
  ['daily-sales', 'Daily sales'],
  ['tax', 'Tax collected'],
  ['ar-payments', 'AR payments'],
  ['cogs', 'COGS'],
]

const STOCK_STATUS_LABELS: Record<StockStatus, string> = {
  in_stock: 'In stock',
  out_of_stock: 'Out of stock',
  negative: 'Negative',
}

function today(): string {
  return new Date().toISOString().slice(0, 10)
}

function monthStart(): string {
  return `${today().slice(0, 7)}-01`
}

/** Decimal-string percent for display: "44.4444" -> "44.44%", "10" -> "10%". */
function fmtPct(pct: string | null): string {
  if (pct === null) return '—'
  const n = Number(pct)
  if (!Number.isFinite(n)) return '—'
  return `${n.toFixed(2).replace(/\.?0+$/, '')}%`
}

/** Exact decimal-string rate fraction to percent: "0.09975" -> "9.975%". */
function fmtRate(rate: string | null): string {
  if (rate === null) return '—'
  const [int, frac = ''] = rate.split('.')
  const digits = `${int}${frac.padEnd(2, '0')}`
  const point = int.length + 2
  const whole = digits.slice(0, point).replace(/^0+(?=\d)/, '')
  const trimmed = digits.slice(point).replace(/0+$/, '')
  return trimmed ? `${whole}.${trimmed}%` : `${whole}%`
}

function saveCsv(csv: string, filename: string) {
  const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  a.click()
  URL.revokeObjectURL(url)
}

export default function ReportsScreen({
  storeId,
  onToast,
}: {
  storeId: string | null
  onToast: (msg: string) => void
}) {
  const [tab, setTab] = useState<ReportTab>('daily')
  const [date, setDate] = useState(today())
  const [start, setStart] = useState(monthStart())
  const [end, setEnd] = useState(today())
  const [docType, setDocType] = useState('')
  const [customerId, setCustomerId] = useState('')
  const [productId, setProductId] = useState('')
  const [journal, setJournal] = useState<AccountingJournal>('daily-sales')
  const [exportFormat, setExportFormat] = useState<AccountingExportFormat>('csv')
  const [asOf, setAsOf] = useState(today())
  const [slowMonths, setSlowMonths] = useState(6)
  const [deadMonths, setDeadMonths] = useState(12)
  const [priceDate, setPriceDate] = useState(today())
  const [lapsedMonths, setLapsedMonths] = useState(12)

  const [daily, setDaily] = useState<DailyUsageReport | null>(null)
  const [lowStock, setLowStock] = useState<LowStockReport | null>(null)
  const [eco, setEco] = useState<EcoRemittanceReport | null>(null)
  const [taxRemittance, setTaxRemittance] = useState<TaxRemittanceReport | null>(null)
  const [inquiryRows, setInquiryRows] = useState<InquiryRow[]>([])
  const [outbox, setOutbox] = useState<EmailDelivery[]>([])
  const [emailLog, setEmailLog] = useState<EmailLogEntry[]>([])
  const [slowStock, setSlowStock] = useState<SlowStockReport | null>(null)
  const [creditHold, setCreditHold] = useState<CreditHoldReport | null>(null)
  const [priceExceptions, setPriceExceptions] = useState<PriceExceptionReport | null>(null)
  // Inventory history filters (Wave 6 #20): store '' = all stores
  // (defaults to the current store once known), product picked
  // from search, movement type '' = all.
  const [historyStoreId, setHistoryStoreId] = useState<string | null>(null)
  const [stores, setStores] = useState<Store[]>([])
  const [historyType, setHistoryType] = useState<'' | InventoryMovementType>('')
  const [historyProduct, setHistoryProduct] = useState<ProductSearchResult | null>(null)
  const [historyProductQ, setHistoryProductQ] = useState('')
  const [historyProductResults, setHistoryProductResults] = useState<ProductSearchResult[]>([])
  const [inventoryHistory, setInventoryHistory] = useState<InventoryHistoryReport | null>(null)
  const [salesReports, setSalesReports] = useState<SalesReports | null>(null)
  const [valuation, setValuation] = useState<InventoryValuationReport | null>(null)
  const [valuationStatus, setValuationStatus] = useState<'' | StockStatus>('')

  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const loadDaily = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      const [d, l] = await Promise.all([getDailyUsageReport(date), getLowStockReport(date)])
      setDaily(d)
      setLowStock(l)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [date])

  const loadEco = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setEco(await getEcoRemittance(start, end))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [start, end])

  const loadTaxRemittance = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setTaxRemittance(await getTaxRemittance(start, end))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [start, end])

  const loadInquiry = useCallback(async () => {
    if (!storeId) return
    setLoading(true)
    setError(null)
    try {
      setInquiryRows(
        await runInquiry({
          storeId,
          start,
          end,
          docType: docType || undefined,
          customerId: customerId.trim() || undefined,
          productId: productId.trim() || undefined,
        }),
      )
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [storeId, start, end, docType, customerId, productId])

  const loadOutbox = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setOutbox(await listEmailOutbox())
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
    // The in-app email sent log (Wave 8 #19) loads
    // independently: it exists even with no scheduled-report
    // outbox directory configured.
    try {
      setEmailLog(await listEmailLog({ limit: 100 }))
    } catch {
      setEmailLog([])
    } finally {
      setLoading(false)
    }
  }, [])

  const loadSlowStock = useCallback(async () => {
    if (!storeId) return
    setLoading(true)
    setError(null)
    try {
      setSlowStock(
        await getSlowStockReport({
          storeId,
          asOf,
          slowMonths,
          deadMonths,
        }),
      )
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [storeId, asOf, slowMonths, deadMonths])

  const loadCreditHold = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setCreditHold(await getCreditHoldReport({ asOf }))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [asOf])

  const loadPriceExceptions = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setPriceExceptions(
        await getPriceExceptions({ date: priceDate, storeId: storeId ?? undefined }),
      )
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [priceDate, storeId])

  const loadSalesReports = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setSalesReports(
        await getSalesReports({
          from: start,
          to: end,
          months: lapsedMonths,
          storeId: storeId ?? undefined,
        }),
      )
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [start, end, lapsedMonths, storeId])

  const loadInventoryHistory = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setInventoryHistory(
        await getInventoryHistory({
          storeId: (historyStoreId ?? storeId) || undefined,
          productId: historyProduct?.product_id,
          from: start,
          to: end,
          movementType: historyType || undefined,
        }),
      )
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [historyStoreId, storeId, historyProduct, start, end, historyType])

  const loadValuation = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setValuation(await getInventoryValuation({ storeId: storeId ?? undefined }))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [storeId])

  // Store picker for the history tab; a failed list just leaves
  // the current-store default.
  useEffect(() => {
    if (tab !== 'inventory-history' || stores.length > 0) return
    listStores()
      .then(setStores)
      .catch(() => setStores([]))
  }, [tab, stores.length])

  // Debounced product search for the history product filter.
  useEffect(() => {
    if (!historyProductQ.trim()) {
      setHistoryProductResults([])
      return
    }
    const h = setTimeout(() => {
      searchProducts({ q: historyProductQ.trim(), limit: 8 })
        .then(setHistoryProductResults)
        .catch(() => setHistoryProductResults([]))
    }, 200)
    return () => clearTimeout(h)
  }, [historyProductQ])

  useEffect(() => {
    if (tab === 'daily') void loadDaily()
    else if (tab === 'eco') void loadEco()
    else if (tab === 'tax-remittance') void loadTaxRemittance()
    else if (tab === 'inquiry') void loadInquiry()
    else if (tab === 'slow-stock') void loadSlowStock()
    else if (tab === 'credit-hold') void loadCreditHold()
    else if (tab === 'price-exceptions') void loadPriceExceptions()
    else if (tab === 'sales-reports') void loadSalesReports()
    else if (tab === 'inventory-history') void loadInventoryHistory()
    else if (tab === 'inventory-valuation') void loadValuation()
    else if (tab === 'voided-duplicates') {
      // VoidedDuplicatesPanel loads its own data.
    }
    else void loadOutbox()
  }, [
    tab,
    loadDaily,
    loadEco,
    loadTaxRemittance,
    loadInquiry,
    loadSlowStock,
    loadCreditHold,
    loadPriceExceptions,
    loadSalesReports,
    loadInventoryHistory,
    loadValuation,
    loadOutbox,
  ])

  async function downloadSlowStockCsv() {
    if (!storeId) return
    setError(null)
    try {
      const csv = await getSlowStockCsv({ storeId, asOf, slowMonths, deadMonths })
      const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `slow-stock-${asOf}.csv`
      a.click()
      URL.revokeObjectURL(url)
      onToast('Slow-moving stock CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadCreditHoldCsv() {
    setError(null)
    try {
      const csv = await getCreditHoldCsv({ asOf })
      const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `credit-hold-${asOf}.csv`
      a.click()
      URL.revokeObjectURL(url)
      onToast('Credit-hold CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadPriceExceptionsCsv() {
    setError(null)
    try {
      const csv = await getPriceExceptionsCsv({
        date: priceDate,
        storeId: storeId ?? undefined,
      })
      const from = priceExceptions?.from ?? priceDate
      const to = priceExceptions?.to ?? priceDate
      saveCsv(csv, `price-exceptions-${from}-${to}.csv`)
      onToast('Price exceptions CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadSalesReportsCsv() {
    setError(null)
    try {
      const csv = await getSalesReportsCsv({
        from: start,
        to: end,
        months: lapsedMonths,
        storeId: storeId ?? undefined,
      })
      const from = salesReports?.from ?? start
      const to = salesReports?.to ?? end
      saveCsv(csv, `sales-reports-${from}-${to}.csv`)
      onToast('Sales reports CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadInventoryHistoryCsv() {
    setError(null)
    try {
      const csv = await getInventoryHistoryCsv({
        storeId: (historyStoreId ?? storeId) || undefined,
        productId: historyProduct?.product_id,
        from: start,
        to: end,
        movementType: historyType || undefined,
      })
      saveCsv(csv, `inventory-history-${start}-${end}.csv`)
      onToast('Inventory history CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadValuationCsv() {
    setError(null)
    try {
      const csv = await getInventoryValuationCsv({ storeId: storeId ?? undefined })
      saveCsv(csv, 'inventory-valuation.csv')
      onToast('Inventory valuation CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadEcoCsv() {
    setError(null)
    try {
      const csv = await getEcoRemittanceCsv(start, end)
      const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `eco-remittance-${start}-to-${end}.csv`
      a.click()
      URL.revokeObjectURL(url)
      onToast('Eco remittance CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadTaxRemittanceCsv() {
    setError(null)
    try {
      const csv = await getTaxRemittanceCsv(start, end)
      saveCsv(csv, `tax-remittance-${start}-to-${end}.csv`)
      onToast('Tax remittance CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function downloadAccountingExport() {
    setError(null)
    try {
      const body = await getAccountingExport({
        journal,
        format: exportFormat,
        storeId: storeId ?? undefined,
        start,
        end,
      })
      const blob = new Blob([body], {
        type: exportFormat === 'csv' ? 'text/csv;charset=utf-8' : 'text/plain;charset=utf-8',
      })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `${journal}-${start}-to-${end}.${exportFormat}`
      a.click()
      URL.revokeObjectURL(url)
      onToast(`Accounting export (${journal}, ${exportFormat.toUpperCase()}) downloaded.`)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function handleSendQueuedMail() {
    setError(null)
    setLoading(true)
    try {
      const summary = await sendQueuedMail()
      if (!summary.smtp_configured) {
        onToast(`SMTP not configured — ${summary.total - summary.skipped} deliverable(s) left queued.`)
      } else if (summary.failed.length > 0) {
        setError(
          `${summary.failed.length} of ${summary.total} deliveries failed: ${summary.failed.map((f) => `${f.file_name} (${f.reason})`).join('; ')}`,
        )
      } else {
        onToast(`Sent ${summary.sent} queued email(s).`)
      }
      await loadOutbox()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }

  async function handleSendQueuedEmailLog() {
    setError(null)
    setLoading(true)
    try {
      const summary = await sendQueuedEmailLog()
      if (!summary.smtp_configured) {
        onToast(`SMTP not configured — ${summary.total} in-app email(s) left queued in the sent log.`)
      } else if (summary.failed.length > 0) {
        setError(
          `${summary.failed.length} of ${summary.total} in-app email(s) failed: ${summary.failed.map((f) => `${f.recipient} (${f.reason})`).join('; ')}`,
        )
      } else {
        onToast(`Sent ${summary.sent} queued in-app email(s).`)
      }
      await loadOutbox()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }

  return (
    <section className="screen" aria-label="Reports">
      <div className="screen-head">
        <h2>Reports</h2>
        <div className="screen-tabs" role="tablist">
          {(
            [
              ['daily', 'Daily & low stock'],
              ['eco', 'PaintCare / Eco'],
              ['tax-remittance', 'Tax remittance'],
              ['tax-exempt-expiry', 'Tax-exempt expiry'],
              ['same-store', 'Same-store + new accounts'],
              ['slow-stock', 'Slow-moving stock'],
              ['credit-hold', 'Credit hold'],
              ['price-exceptions', 'Price exceptions'],
              ['sales-reports', 'Sales reports'],
              ['standard', 'Standard reports'],
              ['inventory-history', 'Inventory history'],
              ['inventory-valuation', 'Inventory valuation'],
              ['voided-duplicates', 'Voided & duplicates'],
              ['inquiry', 'Ad-hoc inquiry'],
              ['outbox', 'Email outbox'],
              ['accounting', 'Accounting export'],
            ] as [ReportTab, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={tab === id}
              className={tab === id ? 'active' : ''}
              onClick={() => setTab(id)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
          <button type="button" className="banner-x" aria-label="Dismiss error" onClick={() => setError(null)}>✕</button>
        </div>
      )}

      {tab === 'tax-exempt-expiry' && (
        <TaxExemptExpiryPanel onToast={onToast} />
      )}

      {tab === 'same-store' && (
        <SameStorePanel storeId={storeId} onToast={onToast} />
      )}

      {tab === 'standard' && (
        <StandardReportsPanel storeId={storeId} onToast={onToast} />
      )}

      {tab === 'voided-duplicates' && (
        <VoidedDuplicatesPanel storeId={storeId} onToast={onToast} />
      )}

      {tab === 'daily' && (
        <>
          <div className="screen-form-row">
            <label>
              Report date
              <input type="date" className="screen-input" value={date} onChange={(e) => setDate(e.target.value)} />
            </label>
            <button type="button" className="screen-btn screen-btn-primary" disabled={loading} onClick={() => void loadDaily()}>
              {loading ? 'Loading…' : 'Load'}
            </button>
          </div>
          <div className="screen-split">
            <div className="screen-panel">
              <h3>Daily sales &amp; tint usage</h3>
              {!daily ? (
                <p className="screen-empty">No daily usage loaded.</p>
              ) : (
                <>
                  <p className="screen-meta">
                    {daily.date} ({daily.timezone}) — store-local day.
                  </p>
                  <table className="screen-table">
                    <tbody>
                      <tr><td>Sales</td><td className="num">{daily.sales.sale_count}</td><td>Returns</td><td className="num">{daily.sales.return_count}</td></tr>
                      <tr><td>Subtotal</td><td className="num">{fmtMoney(daily.sales.subtotal)}</td><td>Tax</td><td className="num">{fmtMoney(daily.sales.tax_total)}</td></tr>
                      <tr><td>Eco fees</td><td className="num">{fmtMoney(daily.sales.eco_fee_total)}</td><td>POS fees</td><td className="num">{fmtMoney(daily.sales.pos_fee_total)}</td></tr>
                      <tr><td><strong>Grand total (net)</strong></td><td className="num"><strong>{fmtMoney(daily.sales.grand_total)}</strong></td><td>Formulas recorded</td><td className="num">{daily.formulas_recorded}</td></tr>
                      <tr><td>Total tint cost</td><td className="num">{fmtMoney(daily.total_tint_cost)}</td><td /><td /></tr>
                    </tbody>
                  </table>
                  <h4>Formulas by colour</h4>
                  {daily.per_color.length === 0 ? (
                    <p className="screen-empty">No tint formulas recorded this day.</p>
                  ) : (
                    <table className="screen-table">
                      <thead><tr><th>Colour</th><th className="num">Tints</th></tr></thead>
                      <tbody>
                        {daily.per_color.map((c) => (
                          <tr key={`${c.color_code}-${c.color_name}`}>
                            <td>{c.color_code} — {c.color_name}</td>
                            <td className="num">{c.tints}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  )}
                  <h4>Colourant used</h4>
                  {daily.colorant_used.length === 0 ? (
                    <p className="screen-empty">No colourant usage recorded this day.</p>
                  ) : (
                    <table className="screen-table">
                      <thead><tr><th>Colourant</th><th className="num">Fl oz</th><th className="num">Cost</th></tr></thead>
                      <tbody>
                        {daily.colorant_used.map((c) => (
                          <tr key={c.code}>
                            <td>{c.code} — {c.name}</td>
                            <td className="num">{fmtQty(c.fl_oz)}</td>
                            <td className="num">{fmtMoney(c.cost)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  )}
                </>
              )}
            </div>
            <div className="screen-panel">
              <h3>Low stock</h3>
              {!lowStock ? (
                <p className="screen-empty">No low-stock report loaded.</p>
              ) : lowStock.products.length === 0 ? (
                <p className="screen-empty">Nothing below minimum on {lowStock.date}.</p>
              ) : (
                <>
                  <p className="screen-meta">
                    {lowStock.products.length} product(s) below minimum on {lowStock.date}.
                    Suggested purchase orders are drafts — nothing is ordered.
                  </p>
                  <table className="screen-table">
                    <thead>
                      <tr>
                        <th>Product</th>
                        <th className="num">On hand</th>
                        <th className="num">Minimum</th>
                        <th className="num">Shortfall</th>
                        <th className="num">Suggested order</th>
                      </tr>
                    </thead>
                    <tbody>
                      {lowStock.products.map((prod) => (
                        <tr key={prod.product_id}>
                          <td>{prod.description}</td>
                          <td className="num">{fmtQty(prod.on_hand)}</td>
                          <td className="num">{fmtQty(prod.min_level)}</td>
                          <td className="num">{fmtQty(prod.shortfall)}</td>
                          <td className="num">{fmtQty(prod.suggested_order_qty)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                  {lowStock.suggested_purchase_orders.length > 0 && (
                    <>
                      <h4>Suggested purchase orders (drafts)</h4>
                      {lowStock.suggested_purchase_orders.map((po) => (
                        <div key={po.id}>
                          <p className="screen-meta">
                            {po.po_number} — vendor {po.vendor_id} ({po.status})
                          </p>
                          <table className="screen-table">
                            <thead>
                              <tr>
                                <th>Vendor SKU</th>
                                <th>Description</th>
                                <th className="num">Qty</th>
                                <th>UOM</th>
                                <th className="num">Unit cost</th>
                              </tr>
                            </thead>
                            <tbody>
                              {po.lines.map((line) => (
                                <tr key={line.line_no}>
                                  <td className="mono">{line.vendor_sku}</td>
                                  <td>{line.description}</td>
                                  <td className="num">{fmtQty(line.qty)}</td>
                                  <td>{line.uom}</td>
                                  <td className="num">{line.unit_cost}</td>
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                      ))}
                    </>
                  )}
                </>
              )}
            </div>
          </div>
        </>
      )}

      {tab === 'eco' && (
        <div className="screen-panel">
          <h3>PaintCare / Eco remittance</h3>
          <p className="screen-note">
            BC eco-fee preset is unverified against the official BC schedule — verify
            before filing.
          </p>
          <div className="screen-form-row">
            <label>
              Start
              <input type="date" className="screen-input" value={start} onChange={(e) => setStart(e.target.value)} />
            </label>
            <label>
              End
              <input type="date" className="screen-input" value={end} onChange={(e) => setEnd(e.target.value)} />
            </label>
            <button type="button" className="screen-btn screen-btn-primary" disabled={loading} onClick={() => void loadEco()}>
              Load
            </button>
            <button type="button" className="screen-btn" onClick={() => void downloadEcoCsv()}>
              Download CSV
            </button>
          </div>
          {!eco || eco.rows.length === 0 ? (
            <p className="screen-empty">No eco-fee transactions in this range.</p>
          ) : (
            <>
              <p className="screen-meta">Total eco fees: <strong>{fmtMoney(eco.total)}</strong></p>
              <table className="screen-table">
                <thead>
                  <tr>
                    <th>Jurisdiction</th>
                    <th>Store</th>
                    <th>Category</th>
                    <th className="num">Txns</th>
                    <th className="num">Units</th>
                    <th className="num">Total</th>
                  </tr>
                </thead>
                <tbody>
                  {eco.rows.map((r, idx) => (
                    <tr key={`${r.store_id}-${r.eco_fee_category ?? 'none'}-${idx}`}>
                      <td>{r.country_code}-{r.region_code}</td>
                      <td className="mono">{r.store_code}</td>
                      <td>{r.eco_fee_category ?? '—'}</td>
                      <td className="num">{r.transaction_count}</td>
                      <td className="num">{fmtQty(r.units)}</td>
                      <td className="num">{fmtMoney(r.eco_fee_total)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
        </div>
      )}

      {tab === 'tax-remittance' && (
        <div className="screen-panel">
          <h3>Tax remittance</h3>
          <p className="screen-note">
            Preset tax rates are sample values, unverified against official schedules,
            and the BC eco-fee preset is likewise unverified — verify both before
            filing. Totals are the stored tax on completed sales less returns;
            exempt customers show $0.00 tax.
          </p>
          <div className="screen-form-row">
            <label>
              Start
              <input type="date" className="screen-input" value={start} onChange={(e) => setStart(e.target.value)} />
            </label>
            <label>
              End
              <input type="date" className="screen-input" value={end} onChange={(e) => setEnd(e.target.value)} />
            </label>
            <button type="button" className="screen-btn screen-btn-primary" disabled={loading} onClick={() => void loadTaxRemittance()}>
              Load
            </button>
            <button type="button" className="screen-btn" disabled={!taxRemittance} onClick={() => void downloadTaxRemittanceCsv()}>
              Download CSV
            </button>
          </div>
          {!taxRemittance || taxRemittance.rows.length === 0 ? (
            <p className="screen-empty">No tax transactions in this range.</p>
          ) : (
            <>
              <p className="screen-meta">
                Total tax collected: <strong>{fmtMoney(taxRemittance.total)}</strong>
                {' · '}taxable sales {fmtMoney(taxRemittance.taxable_sales_total)}
                {' · '}exempt sales {fmtMoney(taxRemittance.exempt_sales_total)} (tax{' '}
                {fmtMoney(taxRemittance.exempt_tax_total)})
              </p>
              <table className="screen-table">
                <thead>
                  <tr>
                    <th>Jurisdiction</th>
                    <th>Store</th>
                    <th>Tax code</th>
                    <th className="num">Rate</th>
                    <th className="num">Txns</th>
                    <th className="num">Base</th>
                    <th className="num">Tax collected</th>
                  </tr>
                </thead>
                <tbody>
                  {taxRemittance.rows.map((r) => (
                    <tr key={`${r.store_id}-${r.tax_code}`}>
                      <td>{r.country_code}-{r.region_code}</td>
                      <td className="mono">{r.store_code}</td>
                      <td>{r.tax_code}</td>
                      <td className="num">{fmtRate(r.rate)}</td>
                      <td className="num">{r.transaction_count}</td>
                      <td className="num">{fmtMoney(r.base_amount)}</td>
                      <td className="num">{fmtMoney(r.tax_collected)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {taxRemittance.notes.map((note) => (
                <p key={note} className="screen-note">{note}</p>
              ))}
            </>
          )}
        </div>
      )}

      {tab === 'slow-stock' && (
        <div className="screen-panel">
          <h3>Slow-moving stock &amp; inventory turns</h3>
          <div className="screen-form-row">
            <label>
              As of
              <input type="date" className="screen-input" value={asOf} onChange={(e) => setAsOf(e.target.value)} />
            </label>
            <label>
              Slow after (months)
              <input
                type="number"
                min={1}
                max={119}
                className="screen-input"
                value={slowMonths}
                onChange={(e) => setSlowMonths(Number(e.target.value))}
              />
            </label>
            <label>
              Dead after (months)
              <input
                type="number"
                min={2}
                max={120}
                className="screen-input"
                value={deadMonths}
                onChange={(e) => setDeadMonths(Number(e.target.value))}
              />
            </label>
            <button type="button" className="screen-btn screen-btn-primary" disabled={loading || !storeId} onClick={() => void loadSlowStock()}>
              {loading ? 'Loading…' : 'Load'}
            </button>
            <button type="button" className="screen-btn" disabled={!slowStock} onClick={() => void downloadSlowStockCsv()}>
              Download CSV
            </button>
          </div>
          {!storeId ? (
            <p className="screen-empty">Select a store to run this report.</p>
          ) : !slowStock ? (
            <p className="screen-empty">No slow-moving stock report loaded.</p>
          ) : (
            <>
              <p className="screen-meta">
                {slowStock.summary.dead_count} dead ({fmtMoney(slowStock.summary.dead_value)} tied up)
                {' · '}
                {slowStock.summary.slow_count} slow ({fmtMoney(slowStock.summary.slow_value)})
                {' · '}
                {fmtMoney(slowStock.summary.total_on_hand_value)} on hand
                {' · '}
                overall turns {slowStock.summary.overall_turns_12m === null ? '—' : `${Number(slowStock.summary.overall_turns_12m).toFixed(2)}x`} (trailing 12 months)
              </p>
              <h3>Dead &amp; slow stock</h3>
              {slowStock.slow_stock.length === 0 ? (
                <p className="screen-empty">Nothing has sat unsold past the slow threshold.</p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>SKU</th>
                      <th>Name</th>
                      <th>Status</th>
                      <th>Last sale</th>
                      <th className="num">Days unsold</th>
                      <th className="num">On hand</th>
                      <th className="num">Value</th>
                      <th className="num">Turns (12m)</th>
                    </tr>
                  </thead>
                  <tbody>
                    {slowStock.slow_stock.map((r) => (
                      <tr key={r.product_id}>
                        <td className="mono">{r.sku}</td>
                        <td>{r.name}</td>
                        <td>{r.status === 'dead' ? 'Dead' : 'Slow'}</td>
                        <td className="mono">{r.last_sale_date ?? 'never'}</td>
                        <td className="num">{r.days_since_last_sale ?? '—'}</td>
                        <td className="num">{fmtQty(r.on_hand)}</td>
                        <td className="num">{fmtMoney(r.on_hand_value)}</td>
                        <td className="num">{r.turns_12m === null ? '—' : `${Number(r.turns_12m).toFixed(2)}x`}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <h3>Inventory turns — all stocked lines (slowest first)</h3>
              {slowStock.turns.length === 0 ? (
                <p className="screen-empty">No stock on hand.</p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>SKU</th>
                      <th>Name</th>
                      <th className="num">On hand</th>
                      <th className="num">Value</th>
                      <th className="num">Sold (12m)</th>
                      <th className="num">Revenue (12m)</th>
                      <th className="num">COGS (12m)</th>
                      <th className="num">Turns (12m)</th>
                    </tr>
                  </thead>
                  <tbody>
                    {slowStock.turns.map((r) => (
                      <tr key={r.product_id}>
                        <td className="mono">{r.sku}</td>
                        <td>{r.name}</td>
                        <td className="num">{fmtQty(r.on_hand)}</td>
                        <td className="num">{fmtMoney(r.on_hand_value)}</td>
                        <td className="num">{fmtQty(r.qty_sold_12m)}</td>
                        <td className="num">{fmtMoney(r.revenue_12m)}</td>
                        <td className="num">{fmtMoney(r.cogs_12m)}</td>
                        <td className="num">{r.turns_12m === null ? '—' : `${Number(r.turns_12m).toFixed(2)}x`}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </>
          )}
        </div>
      )}

      {tab === 'credit-hold' && (
        <div className="screen-panel">
          <h3>Customers on credit hold</h3>
          <div className="screen-form-row">
            <label>
              As of
              <input type="date" className="screen-input" value={asOf} onChange={(e) => setAsOf(e.target.value)} />
            </label>
            <button type="button" className="screen-btn screen-btn-primary" disabled={loading} onClick={() => void loadCreditHold()}>
              {loading ? 'Loading…' : 'Load'}
            </button>
            <button type="button" className="screen-btn" disabled={!creditHold} onClick={() => void downloadCreditHoldCsv()}>
              Download CSV
            </button>
          </div>
          {!creditHold ? (
            <p className="screen-empty">No credit-hold report loaded.</p>
          ) : (
            <>
              <p className="screen-meta">
                {creditHold.summary.count} on hold
                {' · '}
                total balance {fmtMoney(creditHold.summary.total_balance)}
                {' · '}
                total overdue {fmtMoney(creditHold.summary.total_overdue)}
              </p>
              {creditHold.customers.length === 0 ? (
                <p className="screen-empty">No customers are on credit hold.</p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>Account</th>
                      <th>Customer</th>
                      <th className="num">Balance</th>
                      <th className="num">Overdue</th>
                      <th>Oldest due</th>
                      <th className="num">Limit</th>
                      <th className="num">Available</th>
                      <th>Contact</th>
                    </tr>
                  </thead>
                  <tbody>
                    {creditHold.customers.map((r) => (
                      <tr key={r.customer_id}>
                        <td className="mono">{r.account_number}</td>
                        <td>
                          {r.company_name ??
                            ([r.first_name, r.last_name].filter(Boolean).join(' ') || '—')}
                        </td>
                        <td className="num">{fmtMoney(r.balance)}</td>
                        <td className="num">{fmtMoney(r.overdue)}</td>
                        <td className="mono">{r.oldest_due_date ?? '—'}</td>
                        <td className="num">{fmtMoney(r.credit_limit)}</td>
                        <td className="num">{fmtMoney(r.available_credit)}</td>
                        <td>{[r.email, r.phone].filter(Boolean).join(' · ') || '—'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <p className="screen-meta">
                Balance is the ledger sum (a credit balance is negative); overdue is allocation-aware, so
                unallocated payments can leave overdue above the balance. Available credit is informational
                while the hold stands — charging is blocked.
              </p>
            </>
          )}
        </div>
      )}

      {tab === 'price-exceptions' && (
        <div className="screen-panel">
          <h3>Daily price exceptions</h3>
          <div className="screen-form-row">
            <label>
              Date
              <input
                type="date"
                className="screen-input"
                value={priceDate}
                onChange={(e) => setPriceDate(e.target.value)}
              />
            </label>
            <button
              type="button"
              className="screen-btn screen-btn-primary"
              disabled={loading}
              onClick={() => void loadPriceExceptions()}
            >
              {loading ? 'Loading…' : 'Load'}
            </button>
            <button
              type="button"
              className="screen-btn"
              disabled={!priceExceptions}
              onClick={() => void downloadPriceExceptionsCsv()}
            >
              Download CSV
            </button>
          </div>
          {!priceExceptions ? (
            <p className="screen-empty">No price exception report loaded.</p>
          ) : (
            <>
              <p className="screen-meta">
                {priceExceptions.summary.count} manually discounted line
                {priceExceptions.summary.count === 1 ? '' : 's'}
                {' · '}
                total discount {fmtMoney(priceExceptions.summary.total_discount_amount)}
              </p>
              {priceExceptions.exceptions.length === 0 ? (
                <p className="screen-empty">
                  No manual discounts were applied on {priceExceptions.from}.
                </p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>Time (UTC)</th>
                      <th>Doc #</th>
                      <th>Clerk</th>
                      <th>SKU</th>
                      <th className="num">Qty</th>
                      <th className="num">Original</th>
                      <th className="num">Edited</th>
                      <th className="num">Final</th>
                      <th className="num">Cost</th>
                      <th className="num">Margin</th>
                      <th className="num">Discount</th>
                    </tr>
                  </thead>
                  <tbody>
                    {priceExceptions.exceptions.map((r) => (
                      <tr key={r.id}>
                        <td className="mono">{r.created_at.slice(11, 19)}</td>
                        <td className="mono">{r.doc_number}</td>
                        <td>{r.cashier_name ?? '—'}</td>
                        <td>
                          <span className="mono">{r.sku}</span>
                          <br />
                          <span className="screen-note-inline">{r.description}</span>
                        </td>
                        <td className="num">{fmtQty(r.qty)}</td>
                        <td className="num">{fmtMoney(r.original_unit_price)}</td>
                        <td className="num">{fmtMoney(r.edited_unit_price)}</td>
                        <td className="num">{fmtMoney(r.final_unit_price)}</td>
                        <td className="num">{fmtMoney(r.unit_cost)}</td>
                        <td className="num">
                          {fmtMoney(r.margin_amount)} ({fmtPct(r.margin_pct)})
                        </td>
                        <td className="num">
                          {fmtPct(r.discount_pct)} ({fmtMoney(r.discount_amount)})
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <p className="screen-meta">
                One row per sale line where the clerk applied a manual discount %. Original is
                the pre-discount unit price, edited is after the manual discount, and final is
                what was actually charged (price-level or promo pricing may differ). Margin is
                per unit at the final price. Dates and times are UTC.
              </p>
            </>
          )}
        </div>
      )}

      {tab === 'sales-reports' && (
        <div className="screen-panel">
          <h3>Sales reports</h3>
          <div className="screen-form-row">
            <label>
              From
              <input
                type="date"
                className="screen-input"
                value={start}
                onChange={(e) => setStart(e.target.value)}
              />
            </label>
            <label>
              To
              <input
                type="date"
                className="screen-input"
                value={end}
                onChange={(e) => setEnd(e.target.value)}
              />
            </label>
            <label>
              Lapsed after (months)
              <input
                type="number"
                min={1}
                max={120}
                className="screen-input"
                value={lapsedMonths}
                onChange={(e) => setLapsedMonths(Number(e.target.value))}
              />
            </label>
            <button
              type="button"
              className="screen-btn screen-btn-primary"
              disabled={loading}
              onClick={() => void loadSalesReports()}
            >
              {loading ? 'Loading…' : 'Load'}
            </button>
            <button
              type="button"
              className="screen-btn"
              disabled={!salesReports}
              onClick={() => void downloadSalesReportsCsv()}
            >
              Download CSV
            </button>
          </div>
          {!salesReports ? (
            <p className="screen-empty">No sales reports loaded.</p>
          ) : (
            <>
              <p className="screen-meta">
                Completed sales only — returns are excluded, not netted — and totals are
                subtotals (before tax and fees). Hours and dates are store-local ({salesReports.timezone}). Lapsed means no completed sale
                in the {salesReports.months} months ending {salesReports.to}.
              </p>

              <h3>Sales by rep</h3>
              {salesReports.by_rep.length === 0 ? (
                <p className="screen-empty">No completed sales in this range.</p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>Salesperson</th>
                      <th className="num">Sales</th>
                      <th className="num">Total sales</th>
                    </tr>
                  </thead>
                  <tbody>
                    {salesReports.by_rep.map((r) => (
                      <tr key={r.salesperson_id ?? 'unassigned'}>
                        <td>{r.salesperson_name}</td>
                        <td className="num">{r.sale_count}</td>
                        <td className="num">{fmtMoney(r.total_sales)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}

              <h3>Sales by hour ({salesReports.timezone})</h3>
              {salesReports.by_hour.every((r) => r.sale_count === 0) ? (
                <p className="screen-empty">No completed sales in this range.</p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>Hour ({salesReports.timezone})</th>
                      <th className="num">Sales</th>
                      <th className="num">Total sales</th>
                    </tr>
                  </thead>
                  <tbody>
                    {salesReports.by_hour
                      .filter((r) => r.sale_count > 0)
                      .map((r) => (
                        <tr key={r.hour}>
                          <td className="mono">{String(r.hour).padStart(2, '0')}:00</td>
                          <td className="num">{r.sale_count}</td>
                          <td className="num">{fmtMoney(r.total_sales)}</td>
                        </tr>
                      ))}
                  </tbody>
                </table>
              )}

              <h3>Top 50 customers</h3>
              {salesReports.top_customers.length === 0 ? (
                <p className="screen-empty">
                  No account-customer sales in this range (walk-ins are excluded).
                </p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th className="num">#</th>
                      <th>Account</th>
                      <th>Customer</th>
                      <th className="num">Sales</th>
                      <th className="num">Total sales</th>
                    </tr>
                  </thead>
                  <tbody>
                    {salesReports.top_customers.map((r, idx) => (
                      <tr key={r.customer_id}>
                        <td className="num">{idx + 1}</td>
                        <td className="mono">{r.account_number}</td>
                        <td>{r.customer_name}</td>
                        <td className="num">{r.sale_count}</td>
                        <td className="num">{fmtMoney(r.total_sales)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}

              <h3>Lapsed customers ({salesReports.lapsed_customers.length})</h3>
              {salesReports.lapsed_customers.length === 0 ? (
                <p className="screen-empty">
                  Every customer has purchased within the last {salesReports.months} months.
                </p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>Account</th>
                      <th>Customer</th>
                      <th>Contact</th>
                      <th>Last purchase</th>
                      <th className="num">Days since</th>
                    </tr>
                  </thead>
                  <tbody>
                    {salesReports.lapsed_customers.map((r) => (
                      <tr key={r.customer_id}>
                        <td className="mono">{r.account_number}</td>
                        <td>{r.customer_name}</td>
                        <td>{[r.email, r.phone].filter(Boolean).join(' · ') || '—'}</td>
                        <td>
                          {r.never_purchased ? (
                            <span className="status-badge status-badge-below">Never purchased</span>
                          ) : (
                            <span className="mono">{r.last_purchase_date ?? '—'}</span>
                          )}
                        </td>
                        <td className="num">{r.days_since_last_purchase ?? '—'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </>
          )}
        </div>
      )}

      {tab === 'inventory-history' && (
        <div className="screen-panel">
          <h3>Inventory transaction history</h3>
          <div className="screen-form-row">
            <label>
              From
              <input
                type="date"
                className="screen-input"
                value={start}
                onChange={(e) => setStart(e.target.value)}
              />
            </label>
            <label>
              To
              <input
                type="date"
                className="screen-input"
                value={end}
                onChange={(e) => setEnd(e.target.value)}
              />
            </label>
            <label>
              Store
              <select
                className="screen-input"
                value={historyStoreId ?? storeId ?? ''}
                aria-label="Store"
                onChange={(e) => setHistoryStoreId(e.target.value)}
              >
                <option value="">All stores</option>
                {stores.map((store) => (
                  <option key={store.id} value={store.id}>
                    {store.code} — {store.name}
                  </option>
                ))}
                {stores.length === 0 && storeId && (
                  <option value={storeId}>Current store</option>
                )}
              </select>
            </label>
            <label>
              Movement type
              <select
                className="screen-input"
                value={historyType}
                aria-label="Movement type"
                onChange={(e) =>
                  setHistoryType(e.target.value as '' | InventoryMovementType)
                }
              >
                <option value="">All movements</option>
                {MOVEMENT_TYPE_LABELS.map(([id, label]) => (
                  <option key={id} value={id}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
            <button
              type="button"
              className="screen-btn screen-btn-primary"
              disabled={loading}
              onClick={() => void loadInventoryHistory()}
            >
              {loading ? 'Loading…' : 'Load'}
            </button>
            <button
              type="button"
              className="screen-btn"
              disabled={!inventoryHistory}
              onClick={() => void downloadInventoryHistoryCsv()}
            >
              Download CSV
            </button>
          </div>
          <div className="screen-form-row">
            <label>
              Product (optional)
              <input
                type="search"
                className="screen-input"
                value={historyProductQ}
                placeholder="Search SKU or name…"
                aria-label="Search product"
                onChange={(e) => setHistoryProductQ(e.target.value)}
              />
            </label>
            {historyProduct && (
              <span className="screen-note-inline">
                {historyProduct.sku} — {historyProduct.name}{' '}
                <button
                  type="button"
                  className="screen-btn screen-btn-ghost"
                  onClick={() => setHistoryProduct(null)}
                >
                  Clear product
                </button>
              </span>
            )}
          </div>
          {historyProductQ.trim() && historyProductResults.length > 0 && (
            <table className="screen-table screen-table-clickable">
              <tbody>
                {historyProductResults.map((r) => (
                  <tr
                    key={r.product_id}
                    onClick={() => {
                      setHistoryProduct(r)
                      setHistoryProductQ('')
                      setHistoryProductResults([])
                    }}
                  >
                    <td className="mono">{r.sku}</td>
                    <td>{r.name}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {!inventoryHistory ? (
            <p className="screen-empty">No inventory history loaded.</p>
          ) : (
            <InventoryHistoryTable
              report={inventoryHistory}
              showProduct={!historyProduct}
              showStore={(historyStoreId ?? storeId ?? '') === ''}
            />
          )}
        </div>
      )}

      {tab === 'inventory-valuation' && (
        <div className="screen-panel">
          <h3>Inventory valuation &amp; stock status</h3>
          <div className="screen-form-row">
            <label>
              Status
              <select
                className="screen-input"
                value={valuationStatus}
                aria-label="Stock status"
                onChange={(e) => setValuationStatus(e.target.value as '' | StockStatus)}
              >
                <option value="">All statuses</option>
                <option value="in_stock">In stock</option>
                <option value="out_of_stock">Out of stock</option>
                <option value="negative">Negative</option>
              </select>
            </label>
            <button
              type="button"
              className="screen-btn screen-btn-primary"
              disabled={loading}
              onClick={() => void loadValuation()}
            >
              {loading ? 'Loading…' : 'Load'}
            </button>
            <button
              type="button"
              className="screen-btn"
              disabled={!valuation}
              onClick={() => void downloadValuationCsv()}
            >
              Download CSV
            </button>
          </div>
          {!valuation ? (
            <p className="screen-empty">No inventory valuation loaded.</p>
          ) : (
            <>
              <p className="screen-meta">
                {valuation.summary.row_count} product
                {valuation.summary.row_count === 1 ? '' : 's'} with a stock balance of{' '}
                {valuation.summary.total_products} in the catalog
                {' · '}
                {valuation.summary.in_stock_count} in stock
                {' · '}
                {valuation.summary.out_of_stock_count} out of stock
                {' · '}
                {valuation.summary.negative_count} negative
                {' · '}
                qty {fmtQty(valuation.summary.total_qty)}
                {' · '}
                cost {fmtMoney(valuation.summary.total_extended_cost)}
                {' · '}
                retail {fmtMoney(valuation.summary.total_extended_retail)}
                {' · '}
                potential margin {fmtMoney(valuation.summary.potential_margin)}
              </p>
              <div className="screen-split">
                {(
                  [
                    ['By category', valuation.by_category],
                    ['By vendor', valuation.by_vendor],
                  ] as [string, InventoryValuationGroup[]][]
                ).map(([label, groups]) => (
                  <div key={label}>
                    <h3>{label}</h3>
                    {groups.length === 0 ? (
                      <p className="screen-empty">Nothing to value.</p>
                    ) : (
                      <table className="screen-table">
                        <thead>
                          <tr>
                            <th>{label === 'By category' ? 'Category' : 'Vendor'}</th>
                            <th className="num">Products</th>
                            <th className="num">Qty</th>
                            <th className="num">Cost</th>
                            <th className="num">Retail</th>
                          </tr>
                        </thead>
                        <tbody>
                          {groups.map((g) => (
                            <tr key={g.group}>
                              <td>
                                {g.group}
                                {g.negative_count > 0 && (
                                  <>
                                    {' '}
                                    <span className="status-badge status-badge-below">
                                      {g.negative_count} negative
                                    </span>
                                  </>
                                )}
                              </td>
                              <td className="num">{g.product_count}</td>
                              <td className="num">{fmtQty(g.total_qty)}</td>
                              <td className="num">{fmtMoney(g.extended_cost)}</td>
                              <td className="num">{fmtMoney(g.extended_retail)}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    )}
                  </div>
                ))}
              </div>
              <h3>Stock status</h3>
              {valuation.rows.filter(
                (r) => valuationStatus === '' || r.status === valuationStatus,
              ).length === 0 ? (
                <p className="screen-empty">
                  {valuation.rows.length === 0
                    ? 'No stock balances at this store.'
                    : `No ${STOCK_STATUS_LABELS[valuationStatus as StockStatus].toLowerCase()} lines.`}
                </p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>SKU</th>
                      <th>Name</th>
                      <th>Category</th>
                      <th>Vendor</th>
                      <th>Status</th>
                      <th className="num">On hand</th>
                      <th className="num">Committed</th>
                      <th className="num">On order</th>
                      <th className="num">In transit</th>
                      <th className="num">Available</th>
                      <th className="num">Unit cost</th>
                      <th className="num">List</th>
                      <th className="num">Extended cost</th>
                      <th className="num">Extended retail</th>
                    </tr>
                  </thead>
                  <tbody>
                    {valuation.rows
                      .filter((r) => valuationStatus === '' || r.status === valuationStatus)
                      .map((r) => (
                        <tr key={r.product_id}>
                          <td className="mono">{r.sku}</td>
                          <td>{r.name}</td>
                          <td>{r.category ?? 'Uncategorized'}</td>
                          <td>{r.vendor_name ?? 'No vendor'}</td>
                          <td>
                            {r.negative_stock ? (
                              <span className="status-badge status-badge-below">Negative</span>
                            ) : (
                              STOCK_STATUS_LABELS[r.status]
                            )}
                          </td>
                          <td className="num">{fmtQty(r.on_hand)}</td>
                          <td className="num">{fmtQty(r.committed)}</td>
                          <td className="num">{fmtQty(r.on_order)}</td>
                          <td className="num">{fmtQty(r.in_transit)}</td>
                          <td className="num">{fmtQty(r.available)}</td>
                          <td className="num">{fmtMoney(r.unit_cost)}</td>
                          <td className="num">{fmtMoney(r.list_price)}</td>
                          <td className="num">{fmtMoney(r.extended_cost)}</td>
                          <td className="num">{fmtMoney(r.extended_retail)}</td>
                        </tr>
                      ))}
                  </tbody>
                </table>
              )}
              <p className="screen-meta">
                Valued at on-hand × average cost and on-hand × list price for the current
                store. Negative lines are valued with their sign, never clamped — they
                usually mean a sale posted before its receipt or a count still owed.
                Products with no stock balance anywhere are counted in the catalog total
                but not listed. The CSV carries a TOTAL row matching these totals.
              </p>
            </>
          )}
        </div>
      )}

      {tab === 'inquiry' && (
        <div className="screen-panel">
          <h3>Ad-hoc transaction inquiry</h3>
          <div className="screen-form-row">
            <label>
              Start
              <input type="date" className="screen-input" value={start} onChange={(e) => setStart(e.target.value)} />
            </label>
            <label>
              End
              <input type="date" className="screen-input" value={end} onChange={(e) => setEnd(e.target.value)} />
            </label>
            <label>
              Doc type
              <select className="screen-input" value={docType} onChange={(e) => setDocType(e.target.value)}>
                <option value="">All</option>
                <option value="sale">Sale</option>
                <option value="return">Return</option>
                <option value="quote">Quote</option>
                <option value="layaway">Layaway</option>
              </select>
            </label>
            <label>
              Customer UUID (optional)
              <input className="screen-input mono" value={customerId} onChange={(e) => setCustomerId(e.target.value)} placeholder="UUID" />
            </label>
            <label>
              Product UUID (optional)
              <input className="screen-input mono" value={productId} onChange={(e) => setProductId(e.target.value)} placeholder="UUID" />
            </label>
            <button type="button" className="screen-btn screen-btn-primary" disabled={loading} onClick={() => void loadInquiry()}>
              Run inquiry
            </button>
          </div>
          {inquiryRows.length === 0 ? (
            <p className="screen-empty">No matching transactions.</p>
          ) : (
            <table className="screen-table">
              <thead>
                <tr>
                  <th>Doc #</th>
                  <th>Type</th>
                  <th>Status</th>
                  <th>Date</th>
                  <th className="num">Lines</th>
                  <th className="num">Grand total</th>
                </tr>
              </thead>
              <tbody>
                {inquiryRows.map((r) => (
                  <tr key={r.transaction_id}>
                    <td className="mono">{r.doc_number}</td>
                    <td>{r.doc_type}</td>
                    <td>{r.status}</td>
                    <td className="mono">{r.created_at.slice(0, 19).replace('T', ' ')}</td>
                    <td className="num">{r.line_count}</td>
                    <td className="num">{fmtMoney(r.grand_total)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}

      {tab === 'outbox' && (
        <div className="screen-panel">
          <h3>Scheduled email outbox ({outbox.length})</h3>
          <div className="screen-form-row">
            <button
              type="button"
              className="screen-btn screen-btn-primary"
              disabled={loading}
              onClick={() => void handleSendQueuedMail()}
            >
              {loading ? 'Sending…' : 'Send queued mail'}
            </button>
            <span className="screen-meta">
              Sends queued entries over SMTP when configured (RP_SMTP_*); otherwise reports them left queued.
            </span>
          </div>
          {outbox.length === 0 ? (
            <p className="screen-empty">No scheduled email deliveries recorded.</p>
          ) : (
            <table className="screen-table">
              <thead>
                <tr>
                  <th>Report</th>
                  <th>Recipient</th>
                  <th>Subject</th>
                  <th>File</th>
                  <th>Status</th>
                  <th>Sent</th>
                  <th>Error</th>
                  <th>Created</th>
                </tr>
              </thead>
              <tbody>
                {outbox.map((m) => (
                  <tr key={m.id}>
                    <td>{m.report_kind}</td>
                    <td>{m.recipient}</td>
                    <td>{m.subject}</td>
                    <td className="mono">{m.file_name}</td>
                    <td>{m.status}</td>
                    <td className="mono">{m.sent_at ? m.sent_at.slice(0, 19).replace('T', ' ') : '—'}</td>
                    <td>{m.error ?? '—'}</td>
                    <td className="mono">{m.created_at.slice(0, 19).replace('T', ' ')}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}

          <h3>In-app email sent log ({emailLog.length})</h3>
          <div className="screen-form-row">
            <button
              type="button"
              className="screen-btn screen-btn-primary"
              disabled={loading}
              onClick={() => void handleSendQueuedEmailLog()}
            >
              {loading ? 'Sending…' : 'Send queued in-app email'}
            </button>
            <span className="screen-meta">
              Email composed on invoice / customer screens. Status is real: queued means not
              sent yet (SMTP not configured, or waiting for the daily send); sent only after
              the SMTP server accepted it.
            </span>
          </div>
          {emailLog.length === 0 ? (
            <p className="screen-empty">No in-app email recorded yet.</p>
          ) : (
            <table className="screen-table">
              <thead>
                <tr>
                  <th>Recipient</th>
                  <th>Subject</th>
                  <th>Attachment</th>
                  <th>Status</th>
                  <th>Attempts</th>
                  <th>Sent</th>
                  <th>Error / note</th>
                  <th>Queued</th>
                </tr>
              </thead>
              <tbody>
                {emailLog.map((m) => (
                  <tr key={m.id}>
                    <td>{m.recipient}</td>
                    <td>{m.subject}</td>
                    <td>
                      {m.attachment_type}
                      {m.attachment_ref ? ` ${m.attachment_ref}` : ''}
                      {m.attachment_file_name ? ` (${m.attachment_file_name})` : ''}
                    </td>
                    <td>{m.status}</td>
                    <td>{m.attempts}</td>
                    <td className="mono">{m.sent_at ? m.sent_at.slice(0, 19).replace('T', ' ') : '—'}</td>
                    <td>{m.error ?? '—'}</td>
                    <td className="mono">{m.created_at.slice(0, 19).replace('T', ' ')}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}

      {tab === 'accounting' && (
        <div className="screen-panel">
          <h3>Accounting export (QuickBooks / Xero)</h3>
          <div className="screen-form-row">
            <label>
              Journal
              <select
                className="screen-input"
                value={journal}
                onChange={(e) => setJournal(e.target.value as AccountingJournal)}
              >
                {ACCOUNTING_JOURNALS.map(([id, label]) => (
                  <option key={id} value={id}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Format
              <select
                className="screen-input"
                value={exportFormat}
                onChange={(e) => setExportFormat(e.target.value as AccountingExportFormat)}
              >
                <option value="csv">CSV</option>
                <option value="iif">QuickBooks IIF</option>
              </select>
            </label>
            <label>
              Start
              <input type="date" className="screen-input" value={start} onChange={(e) => setStart(e.target.value)} />
            </label>
            <label>
              End
              <input type="date" className="screen-input" value={end} onChange={(e) => setEnd(e.target.value)} />
            </label>
            <button type="button" className="screen-btn screen-btn-primary" disabled={loading} onClick={() => void downloadAccountingExport()}>
              Download
            </button>
          </div>
          <p className="screen-meta">
            Daily sales and tax are balanced per-day journals (debits = credits); AR payments export the AR ledger&apos;s
            payment entries; COGS values sale / return stock moves at unit cost. The tax journal is the tax-collected slice of
            the daily-sales journal — post one or the other, never both.
          </p>
        </div>
      )}
    </section>
  )
}
