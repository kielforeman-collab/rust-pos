// Voided orders + duplicate invoices (Wave 7 #27): voided
// transactions with the void actor from the audit trail, and
// suspected duplicate completed sales (same doc number, or same
// customer/day/amount) for a human to review. Both sections
// share one date range and download as CSV.

import { useCallback, useEffect, useState } from 'react'
import {
  getDuplicateInvoices,
  getDuplicateInvoicesCsv,
  getVoidedOrders,
  getVoidedOrdersCsv,
} from '../backofficeApi'
import type {
  DuplicateInvoicesReport,
  VoidedOrdersReport,
} from '../backofficeTypes'
import { fmtMoney } from '../types'

function today(): string {
  return new Date().toISOString().slice(0, 10)
}

function monthStart(): string {
  return `${today().slice(0, 7)}-01`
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

const REASON_LABELS: Record<string, string> = {
  duplicate_doc_number: 'Duplicate doc number',
  same_customer_date_amount: 'Same customer / day / amount',
}

export default function VoidedDuplicatesPanel({
  storeId,
  onToast,
}: {
  storeId: string | null
  onToast: (msg: string) => void
}) {
  const [from, setFrom] = useState(monthStart())
  const [to, setTo] = useState(today())
  const [voided, setVoided] = useState<VoidedOrdersReport | null>(null)
  const [dupes, setDupes] = useState<DuplicateInvoicesReport | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      const params = { from, to, storeId: storeId ?? undefined }
      const [v, d] = await Promise.all([
        getVoidedOrders(params),
        getDuplicateInvoices(params),
      ])
      setVoided(v)
      setDupes(d)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [from, to, storeId])

  useEffect(() => {
    void load()
  }, [load])

  async function download(kind: 'voided' | 'dupes') {
    setError(null)
    try {
      const params = { from, to, storeId: storeId ?? undefined }
      if (kind === 'voided') {
        saveCsv(await getVoidedOrdersCsv(params), `voided-orders-${from}-${to}.csv`)
        onToast('Voided orders CSV downloaded.')
      } else {
        saveCsv(
          await getDuplicateInvoicesCsv(params),
          `duplicate-invoices-${from}-${to}.csv`,
        )
        onToast('Duplicate invoices CSV downloaded.')
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div>
      <div className="screen-form-row">
        <label>
          From
          <input type="date" className="screen-input" value={from} onChange={(e) => setFrom(e.target.value)} />
        </label>
        <label>
          To
          <input type="date" className="screen-input" value={to} onChange={(e) => setTo(e.target.value)} />
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={loading}
          onClick={() => void load()}
        >
          Refresh
        </button>
      </div>
      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
        </div>
      )}

      <h3>Voided orders</h3>
      <button
        type="button"
        className="screen-btn"
        disabled={!voided}
        onClick={() => void download('voided')}
      >
        Download CSV
      </button>
      {!voided ? (
        <p className="screen-empty">Loading…</p>
      ) : voided.voided.length === 0 ? (
        <p className="screen-empty">No voided transactions in this range.</p>
      ) : (
        <>
          <p className="screen-meta">
            {voided.summary.count} voided transaction
            {voided.summary.count === 1 ? '' : 's'}, total{' '}
            {fmtMoney(voided.summary.total_grand_total)}
          </p>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Voided</th>
                <th>Doc</th>
                <th>Type</th>
                <th>Customer</th>
                <th className="num">Total</th>
                <th>Voided by</th>
                <th>Approver</th>
              </tr>
            </thead>
            <tbody>
              {voided.voided.map((r) => (
                <tr key={r.transaction_id}>
                  <td>{r.voided_at ? r.voided_at.slice(0, 10) : '—'}</td>
                  <td>{r.doc_number}</td>
                  <td>{r.doc_type}</td>
                  <td>{r.customer_name ?? '—'}</td>
                  <td className="num">{fmtMoney(r.grand_total)}</td>
                  <td>{r.voided_by_name ?? r.voided_by_email ?? '—'}</td>
                  <td>{r.approver_name ?? '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}

      <h3>Duplicate invoices</h3>
      <button
        type="button"
        className="screen-btn"
        disabled={!dupes}
        onClick={() => void download('dupes')}
      >
        Download CSV
      </button>
      {!dupes ? (
        <p className="screen-empty">Loading…</p>
      ) : dupes.groups.length === 0 ? (
        <p className="screen-empty">
          No suspected duplicate invoices in this range.
        </p>
      ) : (
        <>
          <p className="screen-meta">
            {dupes.summary.group_count} group
            {dupes.summary.group_count === 1 ? '' : 's'},{' '}
            {dupes.summary.transaction_count} transaction
            {dupes.summary.transaction_count === 1 ? '' : 's'} to review
          </p>
          {dupes.groups.map((group, idx) => (
            <div key={idx}>
              <p className="screen-meta">
                {group.reasons
                  .map((r) => REASON_LABELS[r] ?? r)
                  .join(' + ')}
                {group.doc_number ? ` — ${group.doc_number}` : ''}
                {group.customer_name ? ` — ${group.customer_name}` : ''}
                {group.date ? ` — ${group.date}` : ''}
                {group.grand_total
                  ? ` — ${fmtMoney(group.grand_total)}`
                  : ''}
              </p>
              <table className="screen-table">
                <thead>
                  <tr>
                    <th>Date</th>
                    <th>Doc</th>
                    <th>Customer</th>
                    <th className="num">Total</th>
                  </tr>
                </thead>
                <tbody>
                  {group.transactions.map((r) => (
                    <tr key={r.transaction_id}>
                      <td>{r.created_at.slice(0, 10)}</td>
                      <td>{r.doc_number}</td>
                      <td>{r.customer_name ?? '—'}</td>
                      <td className="num">{fmtMoney(r.grand_total)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ))}
        </>
      )}
    </div>
  )
}
