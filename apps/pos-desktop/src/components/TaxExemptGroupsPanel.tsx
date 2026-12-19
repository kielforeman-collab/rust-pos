// Tax-exempt groups (Wave 8 #23, migration 0036): customers
// sharing one exemption certificate join a group and inherit
// its cert + expiry unless their own cert overrides it.
// Retiring a group stops the exemption for members without
// deleting membership. Management is Manager/Admin
// server-side (PricingManage); membership is picked on the
// customer form.

import { useCallback, useEffect, useState } from 'react'
import {
  createTaxExemptGroup,
  listTaxExemptGroups,
  updateTaxExemptGroup,
} from '../api'
import type { TaxExemptGroup } from '../types'

export default function TaxExemptGroupsPanel({
  onToast,
}: {
  onToast: (msg: string) => void
}) {
  const [groups, setGroups] = useState<TaxExemptGroup[]>([])
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [cert, setCert] = useState('')
  const [expires, setExpires] = useState('')

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setGroups(await listTaxExemptGroups(true))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load])

  function resetForm() {
    setEditingId(null)
    setName('')
    setCert('')
    setExpires('')
  }

  async function doSave() {
    setSaving(true)
    setError(null)
    try {
      if (editingId) {
        const updated = await updateTaxExemptGroup(editingId, {
          name: name.trim(),
          cert_number: cert.trim(),
          expires_on: expires.trim() || null,
        })
        onToast(`Tax-exempt group “${updated.name}” saved.`)
      } else {
        const created = await createTaxExemptGroup({
          name: name.trim(),
          cert_number: cert.trim(),
          expires_on: expires.trim() || null,
        })
        onToast(`Tax-exempt group “${created.name}” created.`)
      }
      resetForm()
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setSaving(false)
    }
  }

  async function doToggleActive(row: TaxExemptGroup) {
    setError(null)
    try {
      await updateTaxExemptGroup(row.id, { active: !row.active })
      onToast(
        row.active
          ? `Tax-exempt group ${row.name} retired — members will be taxed.`
          : `Tax-exempt group ${row.name} reactivated.`,
      )
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div className="screen-panel">
      <div className="screen-head" style={{ marginBottom: 8 }}>
        <h3>Tax-exempt groups ({groups.length})</h3>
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
        Members inherit the group certificate and expiry unless the
        customer has their own certificate, which overrides the group.
        An expired certificate is taxed at the till with a warning.
        Assign members on the customer form.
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
          Group name
          <input
            className="screen-input"
            value={name}
            placeholder="e.g. School District 44"
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <label>
          Certificate #
          <input
            className="screen-input"
            value={cert}
            placeholder="e.g. PST-998877"
            onChange={(e) => setCert(e.target.value)}
          />
        </label>
        <label>
          Expires (blank = never)
          <input
            type="date"
            className="screen-input"
            value={expires}
            onChange={(e) => setExpires(e.target.value)}
          />
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={saving || !name.trim() || !cert.trim()}
          onClick={() => void doSave()}
        >
          {editingId ? 'Save group' : 'Add group'}
        </button>
        {editingId && (
          <button type="button" className="screen-btn" onClick={resetForm}>
            Cancel edit
          </button>
        )}
      </div>

      {groups.length === 0 ? (
        <p className="screen-empty">No tax-exempt groups yet.</p>
      ) : (
        <table className="screen-table">
          <thead>
            <tr>
              <th>Name</th>
              <th>Certificate</th>
              <th>Expires</th>
              <th className="num">Members</th>
              <th>Status</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {groups.map((row) => (
              <tr key={row.id}>
                <td>{row.name}</td>
                <td>{row.cert_number}</td>
                <td>{row.expires_on ?? 'Never'}</td>
                <td className="num">{row.member_count}</td>
                <td>{row.active ? 'Active' : 'Retired'}</td>
                <td>
                  <button
                    type="button"
                    className="screen-btn"
                    onClick={() => {
                      setEditingId(row.id)
                      setName(row.name)
                      setCert(row.cert_number)
                      setExpires(row.expires_on ?? '')
                    }}
                  >
                    Edit
                  </button>{' '}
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
