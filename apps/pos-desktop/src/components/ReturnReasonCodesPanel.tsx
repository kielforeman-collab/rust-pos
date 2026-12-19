// Return reason codes (Wave 7 #27, migration 0033): the pick
// list every return must choose from. Generic defaults are
// seeded server-side for a fresh org; retiring a code
// (active = false) keeps it on historical returns but rejects
// it for new ones. There is no delete. Management is
// Manager/Admin server-side (PricingManage).

import { useCallback, useEffect, useState } from 'react'
import {
  createReturnReasonCode,
  listReturnReasonCodes,
  updateReturnReasonCode,
} from '../api'
import type { ReturnReasonCode } from '../types'

export default function ReturnReasonCodesPanel({
  onToast,
}: {
  onToast: (msg: string) => void
}) {
  const [codes, setCodes] = useState<ReturnReasonCode[]>([])
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [code, setCode] = useState('')
  const [name, setName] = useState('')
  const [sortOrder, setSortOrder] = useState('')

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setCodes(await listReturnReasonCodes(true))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load])

  async function doCreate() {
    setSaving(true)
    setError(null)
    try {
      const parsedSort = sortOrder.trim() === '' ? undefined : Number(sortOrder)
      const created = await createReturnReasonCode({
        code: code.trim(),
        name: name.trim(),
        sort_order:
          parsedSort !== undefined && Number.isFinite(parsedSort)
            ? parsedSort
            : undefined,
      })
      onToast(`Return reason “${created.name}” (${created.code}) created.`)
      setCode('')
      setName('')
      setSortOrder('')
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setSaving(false)
    }
  }

  async function doToggleActive(row: ReturnReasonCode) {
    setError(null)
    try {
      await updateReturnReasonCode(row.id, { active: !row.active })
      onToast(
        row.active
          ? `Return reason ${row.code} retired.`
          : `Return reason ${row.code} reactivated.`,
      )
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div className="screen-panel">
      <div className="screen-head" style={{ marginBottom: 8 }}>
        <h3>Return reason codes ({codes.length})</h3>
        <div className="screen-actions">
          <button
            type="button"
            className="screen-btn"
            disabled={loading}
            onClick={() => void load()}
          >
            {loading ? 'Loading…' : 'Refresh'}
          </button>
        </div>
      </div>

      <p className="screen-note" style={{ marginBottom: 8 }}>
        Every return must pick one of these reasons. Retiring a code keeps it
        on past returns but rejects it for new ones.
      </p>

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

      <div className="screen-form-row">
        <label>
          Code
          <input
            className="screen-input"
            value={code}
            placeholder="e.g. TINT_MISMATCH"
            onChange={(e) => setCode(e.target.value)}
          />
        </label>
        <label>
          Name
          <input
            className="screen-input"
            value={name}
            placeholder="e.g. Tint mismatch"
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <label>
          Sort order
          <input
            className="screen-input"
            value={sortOrder}
            inputMode="numeric"
            placeholder="100"
            onChange={(e) => setSortOrder(e.target.value)}
          />
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={saving || !code.trim() || !name.trim()}
          onClick={() => void doCreate()}
        >
          Add code
        </button>
      </div>

      {codes.length === 0 ? (
        <p className="screen-empty">No return reason codes loaded.</p>
      ) : (
        <table className="screen-table">
          <thead>
            <tr>
              <th>Code</th>
              <th>Name</th>
              <th className="num">Sort</th>
              <th>Status</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {codes.map((row) => (
              <tr key={row.id}>
                <td>{row.code}</td>
                <td>{row.name}</td>
                <td className="num">{row.sort_order}</td>
                <td>{row.active ? 'Active' : 'Retired'}</td>
                <td>
                  <button
                    type="button"
                    className="screen-btn"
                    onClick={() => void doToggleActive(row)}
                  >
                    {row.active ? 'Retire' : 'Reactivate'}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  )
}
