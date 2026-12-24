// Standard reports: sales breakdown by department / vendor /
// clerk / price-list category, gross margin by category or
// vendor, returns by reason code + clerk, open
// layaway/hold/quote aging, and shrinkage/adjustments at cost.
// Periods are store-local days; each report names its timezone.
// Sales and margin are net of returns. ReportView-gated
// server-side; every section downloads CSV with a TOTAL row.

import { useCallback, useEffect, useState } from 'react'
import {
  getGrossMargin,
  getGrossMarginCsv,
  getOpenDocumentsAging,
  getOpenDocumentsAgingCsv,
  getReturnsByReason,
  getReturnsByReasonCsv,
  getSalesBreakdown,
  getSalesBreakdownCsv,
  getShrinkage,
  getShrinkageCsv,
} from '../backofficeApi'
import type {
  GrossMarginReport,
  OpenDocumentsAgingReport,
  ReturnsByReasonReport,
  SalesBreakdownReport,
  SalesBreakdownRow,
  SalesDimension,
  ShrinkageReport,
} from '../backofficeTypes'
import { fmtMoney, fmtQty } from '../types'

function today(): string {
  return new Date().toISOString().slice(0, 10)
}

function monthStart(): string {
  return `${today().slice(0, 7)}-01`
}

function fmtPct(pct: string | null): string {
  if (pct === null) return '—'
  const n = Number(pct)
  return Number.isFinite(n) ? `${n.toFixed(2).replace(/\.?0+$/, '')}%` : '—'
}

function saveCsv(csv: string, filename: string) {
  const url = URL.createObjectURL(new Blob([csv], { type: 'text/csv' }))
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  a.click()
  URL.revokeObjectURL(url)
}

const DIMENSION_LABELS: Record<SalesDimension, string> = {
  department: 'Department',
  vendor: 'Vendor',
  clerk: 'Clerk (cashier)',
  category: 'Category (price-list)',
}

function BreakdownTable({
  rows,
  total,
  firstColumn,
}: {
  rows: SalesBreakdownRow[]
  total: SalesBreakdownRow
  firstColumn: string
}) {
  if (rows.length === 0) {
    return <p className="screen-empty">No completed sales or returns in this period.</p>
  }
  const renderRow = (row: SalesBreakdownRow, bold: boolean) => (
    <tr key={bold ? 'TOTAL' : row.key || row.label}>
      <td>{bold ? <strong>{row.label}</strong> : row.label}</td>
      <td className="num">{row.transaction_count}</td>
      <td className="num">{row.line_count}</td>
      <td className="num">{fmtQty(row.qty)}</td>
      <td className="num">{fmtMoney(row.revenue)}</td>
      <td className="num">{fmtMoney(row.cogs)}</td>
      <td className="num">{fmtMoney(row.margin)}</td>
      <td className="num">{fmtPct(row.margin_pct)}</td>
    </tr>
  )
  return (
    <table className="screen-table">
      <thead>
        <tr>
          <th>{firstColumn}</th>
          <th className="num">Docs</th>
          <th className="num">Lines</th>
          <th className="num">Qty (net)</th>
          <th className="num">Revenue</th>
          <th className="num">COGS</th>
          <th className="num">Margin</th>
          <th className="num">Margin %</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => renderRow(row, false))}
        {renderRow(total, true)}
      </tbody>
    </table>
  )
}

export default function StandardReportsPanel({
  storeId,
  onToast,
}: {
  storeId: string | null
  onToast: (msg: string) => void
}) {
  const [from, setFrom] = useState(monthStart())
  const [to, setTo] = useState(today())
  const [asOf, setAsOf] = useState(today())
  const [dimension, setDimension] = useState<SalesDimension>('department')
  const [marginDimension, setMarginDimension] = useState<'category' | 'vendor'>(
    'category',
  )
  const [shrinkageAllStores, setShrinkageAllStores] = useState(false)
  const [breakdown, setBreakdown] = useState<SalesBreakdownReport | null>(null)
  const [margin, setMargin] = useState<GrossMarginReport | null>(null)
  const [returns, setReturns] = useState<ReturnsByReasonReport | null>(null)
  const [openDocs, setOpenDocs] = useState<OpenDocumentsAgingReport | null>(null)
  const [shrinkage, setShrinkage] = useState<ShrinkageReport | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(
    async (opts: {
      from: string
      to: string
      asOf: string
      dimension: SalesDimension
      marginDimension: 'category' | 'vendor'
      shrinkageAllStores: boolean
    }) => {
      if (!storeId) return
      setLoading(true)
      setError(null)
      try {
        const [b, m, r, o, sh] = await Promise.all([
          getSalesBreakdown({
            from: opts.from,
            to: opts.to,
            storeId,
            dimension: opts.dimension,
          }),
          getGrossMargin({
            from: opts.from,
            to: opts.to,
            storeId,
            dimension: opts.marginDimension,
          }),
          getReturnsByReason({ from: opts.from, to: opts.to, storeId }),
          getOpenDocumentsAging({ asOf: opts.asOf, storeId }),
          getShrinkage({
            from: opts.from,
            to: opts.to,
            storeId: opts.shrinkageAllStores ? undefined : storeId,
          }),
        ])
        setBreakdown(b)
        setMargin(m)
        setReturns(r)
        setOpenDocs(o)
        setShrinkage(sh)
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e))
      } finally {
        setLoading(false)
      }
    },
    [storeId],
  )

  useEffect(() => {
    void load({
      from: monthStart(),
      to: today(),
      asOf: today(),
      dimension: 'department',
      marginDimension: 'category',
      shrinkageAllStores: false,
    })
  }, [load])

  async function download(name: string, fetchCsv: () => Promise<string>) {
    setError(null)
    try {
      saveCsv(await fetchCsv(), name)
      onToast('CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  const period = { from, to, storeId: storeId ?? undefined }

  return (
    <div className="screen-panel">
      <h3>Standard reports</h3>
      <p className="screen-note">
        Sales and margin are net of returns (line revenue after discounts,
        before tax and eco fees; COGS at line cost). Category is the
        price-list category. Departments have no name table, so department
        rows are labelled by department id. Periods are store-local days —
        each section names its timezone.
      </p>
      <div className="screen-form-row">
        <label>
          From
          <input
            type="date"
            className="screen-input"
            value={from}
            onChange={(e) => setFrom(e.target.value)}
          />
        </label>
        <label>
          To
          <input
            type="date"
            className="screen-input"
            value={to}
            onChange={(e) => setTo(e.target.value)}
          />
        </label>
        <label>
          Open docs as of
          <input
            type="date"
            className="screen-input"
            value={asOf}
            onChange={(e) => setAsOf(e.target.value)}
          />
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={loading || !storeId}
          onClick={() =>
            void load({ from, to, asOf, dimension, marginDimension, shrinkageAllStores })
          }
        >
          {loading ? 'Loading…' : 'Load'}
        </button>
      </div>

      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
          <button
            type="button"
            className="banner-x"
            aria-label="Dismiss error"
            onClick={() => setError(null)}
          >
            ✕
          </button>
        </div>
      )}

      <h4>Sales breakdown</h4>
      <div className="screen-form-row">
        <label>
          By
          <select
            className="screen-input"
            value={dimension}
            onChange={(e) => setDimension(e.target.value as SalesDimension)}
          >
            {(Object.keys(DIMENSION_LABELS) as SalesDimension[]).map((d) => (
              <option key={d} value={d}>
                {DIMENSION_LABELS[d]}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className="screen-btn"
          disabled={!breakdown}
          onClick={() =>
            void download(`sales-by-${dimension}-${from}-${to}.csv`, () =>
              getSalesBreakdownCsv({ ...period, dimension }),
            )
          }
        >
          Download CSV
        </button>
      </div>
      {!breakdown ? (
        <p className="screen-empty">No sales breakdown loaded.</p>
      ) : (
        <>
          <p className="screen-meta">
            {breakdown.from} to {breakdown.to} ({breakdown.timezone}), by{' '}
            {DIMENSION_LABELS[breakdown.dimension].toLowerCase()}.
          </p>
          <BreakdownTable
            rows={breakdown.rows}
            total={breakdown.total}
            firstColumn={DIMENSION_LABELS[breakdown.dimension]}
          />
        </>
      )}

      <h4>Gross margin</h4>
      <div className="screen-form-row">
        <label>
          By
          <select
            className="screen-input"
            value={marginDimension}
            onChange={(e) =>
              setMarginDimension(e.target.value as 'category' | 'vendor')
            }
          >
            <option value="category">Category (price-list)</option>
            <option value="vendor">Vendor</option>
          </select>
        </label>
        <button
          type="button"
          className="screen-btn"
          disabled={!margin}
          onClick={() =>
            void download(`gross-margin-by-${marginDimension}-${from}-${to}.csv`, () =>
              getGrossMarginCsv({ ...period, dimension: marginDimension }),
            )
          }
        >
          Download CSV
        </button>
      </div>
      {!margin ? (
        <p className="screen-empty">No gross margin report loaded.</p>
      ) : (
        <>
          <p className="screen-meta">
            {margin.from} to {margin.to} ({margin.timezone}), largest margin
            first. Margin % is — at zero revenue.
          </p>
          <BreakdownTable
            rows={margin.rows}
            total={margin.total}
            firstColumn={DIMENSION_LABELS[margin.dimension]}
          />
        </>
      )}

      <h4>Returns by reason</h4>
      <div className="screen-form-row">
        <button
          type="button"
          className="screen-btn"
          disabled={!returns}
          onClick={() =>
            void download(`returns-by-reason-${from}-${to}.csv`, () =>
              getReturnsByReasonCsv(period),
            )
          }
        >
          Download CSV
        </button>
      </div>
      {!returns ? (
        <p className="screen-empty">No returns-by-reason report loaded.</p>
      ) : returns.rows.length === 0 ? (
        <p className="screen-empty">
          No completed returns {returns.from} to {returns.to} ({returns.timezone}).
        </p>
      ) : (
        <>
          <p className="screen-meta">
            {returns.from} to {returns.to} ({returns.timezone}). Amounts are
            positive magnitudes; NO_REASON means no code was stamped.
          </p>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Reason</th>
                <th>Clerk</th>
                <th className="num">Returns</th>
                <th className="num">Qty</th>
                <th className="num">Amount (pre-tax)</th>
                <th className="num">Grand amount</th>
              </tr>
            </thead>
            <tbody>
              {returns.rows.map((row) => (
                <tr
                  key={`${row.reason_code}-${row.clerk_id ?? 'unassigned'}`}
                >
                  <td>
                    {row.reason_code} — {row.reason_name}
                  </td>
                  <td>{row.clerk_name}</td>
                  <td className="num">{row.return_count}</td>
                  <td className="num">{fmtQty(row.qty)}</td>
                  <td className="num">{fmtMoney(row.amount)}</td>
                  <td className="num">{fmtMoney(row.grand_amount)}</td>
                </tr>
              ))}
              <tr>
                <td>
                  <strong>TOTAL</strong>
                </td>
                <td />
                <td className="num">{returns.total.return_count}</td>
                <td className="num">{fmtQty(returns.total.qty)}</td>
                <td className="num">{fmtMoney(returns.total.amount)}</td>
                <td className="num">{fmtMoney(returns.total.grand_amount)}</td>
              </tr>
            </tbody>
          </table>
        </>
      )}

      <h4>Open layaways, holds &amp; quotes — aging</h4>
      <div className="screen-form-row">
        <button
          type="button"
          className="screen-btn"
          disabled={!openDocs}
          onClick={() =>
            void download(`open-documents-${asOf}.csv`, () =>
              getOpenDocumentsAgingCsv({ asOf, storeId: storeId ?? undefined }),
            )
          }
        >
          Download CSV
        </button>
      </div>
      {!openDocs ? (
        <p className="screen-empty">No open-documents report loaded.</p>
      ) : (
        <>
          <p className="screen-meta">
            As of {openDocs.as_of} ({openDocs.timezone}): {openDocs.total_count}{' '}
            open document(s), balance owing {fmtMoney(openDocs.total_balance_owing)}.
            Layaway balances are after deposits applied; hold totals are
            pre-tax estimates at parked prices.
          </p>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Age bucket (days)</th>
                <th className="num">Documents</th>
                <th className="num">Balance owing</th>
              </tr>
            </thead>
            <tbody>
              {openDocs.buckets.map((bucket) => (
                <tr key={bucket.bucket}>
                  <td>{bucket.bucket}</td>
                  <td className="num">{bucket.count}</td>
                  <td className="num">{fmtMoney(bucket.balance_owing)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {openDocs.rows.length === 0 ? (
            <p className="screen-empty">No open layaways, holds, or quotes.</p>
          ) : (
            <table className="screen-table">
              <thead>
                <tr>
                  <th>Kind</th>
                  <th>Document</th>
                  <th>Customer</th>
                  <th className="num">Age (days)</th>
                  <th>Bucket</th>
                  <th className="num">Total</th>
                  <th className="num">Deposits applied</th>
                  <th className="num">Balance owing</th>
                  <th>Expiry</th>
                </tr>
              </thead>
              <tbody>
                {openDocs.rows.map((row) => (
                  <tr key={`${row.kind}-${row.id}`}>
                    <td>{row.kind}</td>
                    <td className="mono">{row.doc_number || '—'}</td>
                    <td>{row.customer_name}</td>
                    <td className="num">{row.age_days}</td>
                    <td>{row.bucket}</td>
                    <td className="num">
                      {fmtMoney(row.total)}
                      {row.total_is_estimate ? ' (est.)' : ''}
                    </td>
                    <td className="num">{fmtMoney(row.deposits_applied)}</td>
                    <td className="num">{fmtMoney(row.balance_owing)}</td>
                    <td>{row.expiry ?? '—'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      )}

      <h4>Shrinkage / adjustments</h4>
      <div className="screen-form-row">
        <label>
          Stores
          <select
            className="screen-input"
            value={shrinkageAllStores ? 'all' : 'current'}
            onChange={(e) => setShrinkageAllStores(e.target.value === 'all')}
          >
            <option value="current">This store</option>
            <option value="all">All stores (UTC days)</option>
          </select>
        </label>
        <button
          type="button"
          className="screen-btn"
          disabled={!shrinkage}
          onClick={() =>
            void download(`shrinkage-${from}-${to}.csv`, () =>
              getShrinkageCsv({
                from,
                to,
                storeId: shrinkageAllStores ? undefined : (storeId ?? undefined),
              }),
            )
          }
        >
          Download CSV
        </button>
      </div>
      {!shrinkage ? (
        <p className="screen-empty">No shrinkage report loaded.</p>
      ) : shrinkage.rows.length === 0 ? (
        <p className="screen-empty">
          No adjustments {shrinkage.from} to {shrinkage.to} ({shrinkage.timezone}).
        </p>
      ) : (
        <>
          <p className="screen-meta">
            {shrinkage.from} to {shrinkage.to} ({shrinkage.timezone}). Signed
            values at cost; sales, returns, receipts, and transfers are
            excluded — count variance and other adjustments only.
          </p>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Store</th>
                <th>Reason type</th>
                <th>Reason note</th>
                <th className="num">Entries</th>
                <th className="num">Qty delta</th>
                <th className="num">Value at cost</th>
              </tr>
            </thead>
            <tbody>
              {shrinkage.rows.map((row, idx) => (
                <tr key={`${row.store_id}-${row.reason_type}-${row.reason}-${idx}`}>
                  <td>{row.store_code}</td>
                  <td className="mono">{row.reason_type}</td>
                  <td>{row.reason || '—'}</td>
                  <td className="num">{row.entry_count}</td>
                  <td className="num">{fmtQty(row.qty_delta)}</td>
                  <td className="num">{fmtMoney(row.value_at_cost)}</td>
                </tr>
              ))}
              <tr>
                <td>
                  <strong>TOTAL</strong>
                </td>
                <td />
                <td />
                <td className="num">{shrinkage.total.entry_count}</td>
                <td className="num">{fmtQty(shrinkage.total.qty_delta)}</td>
                <td className="num">{fmtMoney(shrinkage.total.value_at_cost)}</td>
              </tr>
            </tbody>
          </table>
        </>
      )}
    </div>
  )
}
