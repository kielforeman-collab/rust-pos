// User log / audit trail viewer (Wave 6 #22) — Admin tab panel.
// Filterable by actor, action, entity type, and date range over
// GET /admin/audit-logs (Admin only server-side; this panel is
// only mounted for Admins, and a 403 still surfaces as an error
// if the role changed under it).

import { useCallback, useEffect, useState } from 'react'
import { getAuditLogs, getAuditLogsCsv, listAdminUsers } from '../backofficeApi'
import type { AdminUserSummary, AuditLogEntry } from '../backofficeTypes'

const ACTIONS = [
  'login',
  'logout',
  'override',
  'void',
  'refund',
  'till_open',
  'till_close',
  'price_edit',
  'customer_create',
  'customer_update',
  'product_create',
  'product_update',
  'product_import',
] as const

const ENTITY_TYPES = [
  'session',
  'user',
  'transaction',
  'order_deposit',
  'till_session',
  'customer',
  'product',
  'promotion',
  'pricing_rules',
  'product_bulk',
  'store',
] as const

function saveCsv(csv: string, filename: string) {
  const url = URL.createObjectURL(new Blob([csv], { type: 'text/csv' }))
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  a.click()
  URL.revokeObjectURL(url)
}

function fmtTime(iso: string): string {
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString()
}

function fmtDetails(entry: AuditLogEntry): string {
  const parts: string[] = []
  if (entry.before_json) parts.push(`before ${JSON.stringify(entry.before_json)}`)
  if (entry.after_json) parts.push(`after ${JSON.stringify(entry.after_json)}`)
  return parts.join(' · ') || '—'
}

export default function AuditLogPanel({ onToast }: { onToast: (msg: string) => void }) {
  const [rows, setRows] = useState<AuditLogEntry[] | null>(null)
  const [users, setUsers] = useState<AdminUserSummary[]>([])
  const [loading, setLoading] = useState(false)
  const [actorUserId, setActorUserId] = useState('')
  const [action, setAction] = useState('')
  const [entityType, setEntityType] = useState('')
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')

  const load = useCallback(async () => {
    setLoading(true)
    try {
      setRows(
        await getAuditLogs({
          actorUserId: actorUserId || undefined,
          action: action || undefined,
          entityType: entityType || undefined,
          from: from || undefined,
          to: to || undefined,
          limit: 500,
        }),
      )
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Could not load the audit log.')
    } finally {
      setLoading(false)
    }
  }, [actorUserId, action, entityType, from, to, onToast])

  useEffect(() => {
    void load()
    listAdminUsers()
      .then(setUsers)
      .catch(() => setUsers([]))
    // Initial load only; filter changes apply via the Load button.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  return (
    <div className="screen-panel">
      <h3>User log</h3>
      <p className="screen-note">
        Append-only audit trail: logins, overrides, voids, refunds, till open/close, price
        edits, and customer/product edits, each attributed to the signed-in user. Newest
        first, up to 500 rows.
      </p>
      <div className="screen-form-row">
        <label>
          Actor
          <select
            className="screen-input"
            value={actorUserId}
            onChange={(e) => setActorUserId(e.target.value)}
          >
            <option value="">All users</option>
            {users.map((u) => (
              <option key={u.id} value={u.id}>
                {u.display_name} ({u.role})
              </option>
            ))}
          </select>
        </label>
        <label>
          Action
          <select
            className="screen-input"
            value={action}
            onChange={(e) => setAction(e.target.value)}
          >
            <option value="">All actions</option>
            {ACTIONS.map((a) => (
              <option key={a} value={a}>
                {a}
              </option>
            ))}
          </select>
        </label>
        <label>
          Entity
          <select
            className="screen-input"
            value={entityType}
            onChange={(e) => setEntityType(e.target.value)}
          >
            <option value="">All entities</option>
            {ENTITY_TYPES.map((t) => (
              <option key={t} value={t}>
                {t}
              </option>
            ))}
          </select>
        </label>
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
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={loading}
          onClick={() => void load()}
        >
          {loading ? 'Loading…' : 'Load'}
        </button>
        <button
          type="button"
          className="screen-btn"
          disabled={loading || !rows}
          onClick={() => {
            getAuditLogsCsv({
              actorUserId: actorUserId || undefined,
              action: action || undefined,
              entityType: entityType || undefined,
              from: from || undefined,
              to: to || undefined,
              limit: 500,
            })
              .then((csv) => {
                saveCsv(csv, 'audit-log.csv')
                onToast('Audit log CSV downloaded.')
              })
              .catch((err) =>
                onToast(
                  err instanceof Error ? err.message : 'Could not download the audit log.',
                ),
              )
          }}
        >
          Download CSV
        </button>
      </div>
      {!rows ? (
        <p className="screen-empty">No audit log loaded.</p>
      ) : rows.length === 0 ? (
        <p className="screen-empty">No audit rows match these filters.</p>
      ) : (
        <>
          <p className="screen-meta">{rows.length} row{rows.length === 1 ? '' : 's'}</p>
          <table className="screen-table">
            <thead>
              <tr>
                <th>Time</th>
                <th>Actor</th>
                <th>Action</th>
                <th>Entity</th>
                <th>Approver / reason</th>
                <th>Details</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.id}>
                  <td className="mono">{fmtTime(r.created_at)}</td>
                  <td>
                    {r.actor_name ?? r.actor_user_id}
                    {r.actor_email && (
                      <>
                        <br />
                        <span className="screen-note-inline">{r.actor_email}</span>
                      </>
                    )}
                  </td>
                  <td className="mono">{r.action}</td>
                  <td>
                    {r.entity_type}
                    <br />
                    <span className="screen-note-inline mono">{r.entity_id}</span>
                  </td>
                  <td>
                    {r.approver_name ?? '—'}
                    {r.reason_code && (
                      <>
                        <br />
                        <span className="screen-note-inline">{r.reason_code}</span>
                      </>
                    )}
                  </td>
                  <td className="mono">{fmtDetails(r)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </div>
  )
}
