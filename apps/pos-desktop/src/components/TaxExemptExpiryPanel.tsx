// Tax-exempt certificate expiry warnings (Wave 8 #23):
// expired and soon-to-expire certs, group rows plus every
// affected customer (effective cert after inheritance /
// override). ReportView-gated server-side.

import { useCallback, useEffect, useState } from 'react'
import { getTaxExemptExpiry, getTaxExemptExpiryCsv } from '../backofficeApi'
import type { TaxExemptExpiryReport } from '../backofficeTypes'

export default function TaxExemptExpiryPanel({
  onToast,
}: {
  onToast: (msg: string) => void
}) {
  const [report, setReport] = useState<TaxExemptExpiryReport | null>(null)
  const [withinDays, setWithinDays] = useState('90')
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(async (days: number) => {
    setLoading(true)
    setError(null)
    try {
      setReport(await getTaxExemptExpiry(days))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load(90)
  }, [load])

  function parsedDays(): number {
    const n = Number(withinDays)
    return Number.isInteger(n) && n >= 0 && n <= 3650 ? n : 90
  }

  async function downloadCsv() {
    try {
      const csv = await getTaxExemptExpiryCsv(parsedDays())
      const url = URL.createObjectURL(
        new Blob([csv], { type: 'text/csv' }),
      )
      const a = document.createElement('a')
      a.href = url
      a.download = 'tax-exempt-expiry.csv'
      a.click()
      URL.revokeObjectURL(url)
      onToast('Tax-exempt expiry CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div className="screen-panel">
      <h3>Tax-exempt expiry warnings</h3>
      <p className="screen-note">
        Certificates already expired (those customers are taxed at the
        till) and certificates expiring within the warning window.
        Group rows show how many members are affected; customer rows
        use the effective certificate — their own if set, otherwise
        the group&apos;s.
      </p>
      <div className="screen-form-row">
        <label>
          Warn within (days)
          <input
            className="screen-input"
            value={withinDays}
            inputMode="numeric"
            onChange={(e) => setWithinDays(e.target.value)}
          />
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={loading}
          onClick={() => void load(parsedDays())}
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

      {!report || report.rows.length === 0 ? (
        <p className="screen-empty">
          No expired or expiring certificates in this window.
        </p>
      ) : (
        <>
          <p className="screen-meta">
            As of {report.as_of}: <strong>{report.expired_count}</strong>{' '}
            expired, <strong>{report.expiring_soon_count}</strong>{' '}
            expiring within {report.within_days} days.
          </p>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Status</th>
                <th>Type</th>
                <th>Name</th>
                <th>Group</th>
                <th>Certificate</th>
                <th>Expires</th>
                <th className="num">Days</th>
                <th className="num">Members</th>
              </tr>
            </thead>
            <tbody>
              {report.rows.map((row) => (
                <tr key={`${row.entity_type}-${row.entity_id}`}>
                  <td>{row.status === 'expired' ? 'Expired' : 'Expiring soon'}</td>
                  <td>{row.entity_type}</td>
                  <td>
                    {row.name}
                    {row.account_number ? ` (${row.account_number})` : ''}
                  </td>
                  <td>{row.group_name ?? '—'}</td>
                  <td>{row.cert_number}</td>
                  <td>{row.expires_on}</td>
                  <td className="num">{row.days_until_expiry}</td>
                  <td className="num">{row.member_count ?? '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </div>
  )
}
