// Same-store sales + new accounts (Wave 8 #29): YoY net
// sales per store against the same period twelve months
// earlier, plus accounts opened in the period and in the
// prior 12 months. A store with no prior-period activity
// shows N/A — never an invented zero baseline — and
// accounts whose opened date is unknown (imported /
// pre-audit, no customer_create audit row) are counted as
// unknown, never assigned a date. ReportView-gated
// server-side.

import { useCallback, useEffect, useState } from 'react'
import { getSameStoreCsv, getSameStoreReport } from '../backofficeApi'
import type { SameStoreReport } from '../backofficeTypes'
import { fmtMoney, type Money } from '../types'

function today(): string {
  return new Date().toISOString().slice(0, 10)
}

function monthStart(): string {
  return `${today().slice(0, 7)}-01`
}

function moneyOrNa(m: Money | null): string {
  return m ? fmtMoney(m) : 'N/A'
}

function pctOrNa(pct: string | null): string {
  if (pct === null) return 'N/A'
  const n = Number(pct)
  return Number.isFinite(n) ? `${n.toFixed(2).replace(/\.?0+$/, '')}%` : 'N/A'
}

export default function SameStorePanel({
  storeId,
  onToast,
}: {
  storeId: string | null
  onToast: (msg: string) => void
}) {
  const [report, setReport] = useState<SameStoreReport | null>(null)
  const [from, setFrom] = useState(monthStart())
  const [to, setTo] = useState(today())
  const [allStores, setAllStores] = useState(true)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(
    async (rangeFrom: string, rangeTo: string, scopedStoreId?: string) => {
      setLoading(true)
      setError(null)
      try {
        setReport(
          await getSameStoreReport({
            from: rangeFrom,
            to: rangeTo,
            storeId: scopedStoreId,
          }),
        )
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e))
      } finally {
        setLoading(false)
      }
    },
    [],
  )

  useEffect(() => {
    void load(monthStart(), today())
  }, [load])

  function scopedStoreId(): string | undefined {
    return allStores ? undefined : (storeId ?? undefined)
  }

  async function downloadCsv() {
    try {
      const csv = await getSameStoreCsv({
        from,
        to,
        storeId: scopedStoreId(),
      })
      const url = URL.createObjectURL(new Blob([csv], { type: 'text/csv' }))
      const a = document.createElement('a')
      a.href = url
      a.download = `same-store-${from}-${to}.csv`
      a.click()
      URL.revokeObjectURL(url)
      onToast('Same-store CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div className="screen-panel">
      <h3>Same-store sales + new accounts</h3>
      <p className="screen-note">
        Net sales (completed sales less returns, before tax) against the
        same period twelve months earlier. A store is comparable only
        when it traded in the prior period; otherwise prior, change and
        percent read N/A — never an invented zero. New-account opened
        dates come from the customer-create audit record; imported
        accounts with no such record are counted as unknown below.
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
          Stores
          <select
            className="screen-input"
            value={allStores ? 'all' : 'current'}
            onChange={(e) => setAllStores(e.target.value === 'all')}
          >
            <option value="all">All stores</option>
            <option value="current">This store</option>
          </select>
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={loading}
          onClick={() => void load(from, to, scopedStoreId())}
        >
          {loading ? 'Loading…' : 'Load'}
        </button>
        <button
          type="button"
          className="screen-btn"
          disabled={!report}
          onClick={() => void downloadCsv()}
        >
          Download CSV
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

      {!report ? (
        <p className="screen-empty">No same-store report loaded.</p>
      ) : (
        <>
          <p className="screen-meta">
            {report.from} to {report.to} vs {report.prior_from} to{' '}
            {report.prior_to}: <strong>{report.comparable_store_count}</strong>{' '}
            of {report.store_count} store(s) comparable. Same-store{' '}
            {fmtMoney(report.same_store_current)} vs{' '}
            {moneyOrNa(report.same_store_prior)} (
            {moneyOrNa(report.same_store_change)},{' '}
            {pctOrNa(report.same_store_change_pct)}); all stores current{' '}
            {fmtMoney(report.current_total_all_stores)}.
          </p>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Store</th>
                <th>Comparable</th>
                <th className="num">Current net</th>
                <th className="num">Sales / returns</th>
                <th className="num">Prior net</th>
                <th className="num">Prior sales / returns</th>
                <th className="num">Change</th>
                <th className="num">Change %</th>
              </tr>
            </thead>
            <tbody>
              {report.rows.map((row) => (
                <tr key={row.store_id}>
                  <td>
                    {row.store_code} ({row.store_name})
                  </td>
                  <td>{row.comparable ? 'Yes' : 'No — no prior year'}</td>
                  <td className="num">{fmtMoney(row.current_net_sales)}</td>
                  <td className="num">
                    {row.current_sale_count} / {row.current_return_count}
                  </td>
                  <td className="num">{moneyOrNa(row.prior_net_sales)}</td>
                  <td className="num">
                    {row.comparable
                      ? `${row.prior_sale_count} / ${row.prior_return_count}`
                      : 'N/A'}
                  </td>
                  <td className="num">{moneyOrNa(row.change)}</td>
                  <td className="num">{pctOrNa(row.change_pct)}</td>
                </tr>
              ))}
            </tbody>
          </table>

          <h4>
            New accounts opened {report.from} to {report.to} (
            {report.new_accounts.length})
          </h4>
          {report.new_accounts.length === 0 ? (
            <p className="screen-empty">None opened in this period.</p>
          ) : (
            <table className="screen-table">
              <thead>
                <tr>
                  <th>Opened</th>
                  <th>Account</th>
                  <th>Name</th>
                  <th>Email</th>
                </tr>
              </thead>
              <tbody>
                {report.new_accounts.map((account) => (
                  <tr key={account.customer_id}>
                    <td>{account.opened_on}</td>
                    <td>{account.account_number}</td>
                    <td>{account.customer_name}</td>
                    <td>{account.email ?? '—'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}

          <h4>
            New accounts, prior 12 months (
            {report.new_accounts_prior_12_months.length})
          </h4>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Month</th>
                <th className="num">Opened</th>
              </tr>
            </thead>
            <tbody>
              {report.new_accounts_by_month.map((month) => (
                <tr key={month.month}>
                  <td>{month.month}</td>
                  <td className="num">{month.opened_count}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {report.new_accounts_prior_12_months.length > 0 && (
            <table className="screen-table">
              <thead>
                <tr>
                  <th>Opened</th>
                  <th>Account</th>
                  <th>Name</th>
                  <th>Email</th>
                </tr>
              </thead>
              <tbody>
                {report.new_accounts_prior_12_months.map((account) => (
                  <tr key={account.customer_id}>
                    <td>{account.opened_on}</td>
                    <td>{account.account_number}</td>
                    <td>{account.customer_name}</td>
                    <td>{account.email ?? '—'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="screen-note">
            {report.unknown_opened_count} of {report.total_customers}{' '}
            customer(s) have no recorded opened date (imported or created
            before the audit record) and are not counted above.
          </p>
        </>
      )}
    </div>
  )
}
