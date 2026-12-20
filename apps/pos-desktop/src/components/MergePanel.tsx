// Merge customers / merge inventory (Wave 9 #12): Admin-only
// two-step flow — pick survivor + duplicate, preview the exact
// per-table row counts and AR/invoice/on-hand totals that will
// fold into the survivor, then confirm. The server executes in
// one transaction, stamps the duplicate merged_into (kept, not
// deleted), and writes merge_log + audit rows. Merged-away rows
// disappear from counter search and are rejected at the till.

import { useEffect, useState } from 'react'
import { executeMerge, previewMerge, searchCustomers, searchProducts } from '../api'
import type { MergeOutcome, MergePreview } from '../types'

type MergeKind = 'customers' | 'products'

interface Pick {
  id: string
  label: string
}

function Picker({
  title,
  kind,
  pick,
  onPick,
}: {
  title: string
  kind: MergeKind
  pick: Pick | null
  onPick: (pick: Pick | null) => void
}) {
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<Pick[]>([])

  useEffect(() => {
    const q = query.trim()
    if (q.length < 2) {
      setResults([])
      return
    }
    const h = window.setTimeout(() => {
      if (kind === 'customers') {
        void searchCustomers(q)
          .then((rows) =>
            setResults(
              rows.map((c) => ({
                id: c.id,
                label: `${c.company_name || [c.first_name, c.last_name].filter(Boolean).join(' ') || c.account_number} (${c.account_number})`,
              })),
            ),
          )
          .catch(() => setResults([]))
      } else {
        void searchProducts({ q })
          .then((rows) =>
            setResults(
              rows.map((p) => ({
                id: p.product_id,
                label: `${p.sku} — ${p.name} (on hand ${p.on_hand ?? '0'})`,
              })),
            ),
          )
          .catch(() => setResults([]))
      }
    }, 250)
    return () => window.clearTimeout(h)
  }, [query, kind])

  return (
    <div className="screen-sub">
      <h4>{title}</h4>
      {pick ? (
        <p className="screen-meta">
          <strong>{pick.label}</strong>{' '}
          <button
            type="button"
            className="screen-btn"
            onClick={() => {
              onPick(null)
              setQuery('')
            }}
          >
            Change
          </button>
        </p>
      ) : (
        <>
          <input
            className="screen-input"
            value={query}
            placeholder={kind === 'customers' ? 'Search name or account…' : 'Search SKU or name…'}
            onChange={(e) => setQuery(e.target.value)}
          />
          {results.length > 0 && (
            <ul className="screen-list">
              {results.map((r) => (
                <li key={r.id}>
                  <button type="button" className="screen-btn" onClick={() => onPick(r)}>
                    {r.label}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </div>
  )
}

function collisionNotes(preview: MergePreview): string[] {
  const c = preview.collisions
  const notes: string[] = []
  if (c.job_code_renames > 0)
    notes.push(`${c.job_code_renames} job code(s) clash — the duplicate's job is renamed with a -MERGED- suffix, job history keeps its id.`)
  if (c.statement_period_merges > 0)
    notes.push(`${c.statement_period_merges} statement period(s) exist on both — totals fold into the survivor's frozen statement.`)
  if (c.count_snapshot_merges > 0)
    notes.push(`${c.count_snapshot_merges} count snapshot(s) exist on both — quantities sum, cost is quantity-weighted.`)
  if (c.product_uom_drops > 0)
    notes.push(`${c.product_uom_drops} UOM(s) exist on both — the survivor's conversion wins.`)
  if (c.reorder_point_merges > 0)
    notes.push(`${c.reorder_point_merges} reorder point(s) exist on both — min/max/reorder quantities sum.`)
  if (c.prompt_assignment_drops > 0)
    notes.push(`${c.prompt_assignment_drops} item-prompt assignment(s) already on the survivor — duplicates dropped.`)
  if (c.pos_holds_rewritten > 0)
    notes.push(`${c.pos_holds_rewritten} parked hold(s) name the duplicate — rewritten to the survivor.`)
  if (c.tax_exempt_group_inherited)
    notes.push('Survivor has no tax-exempt group — it inherits the duplicate\u2019s.')
  return notes
}

export default function MergePanel({
  onToast,
}: {
  onToast: (msg: string) => void
}) {
  const [kind, setKind] = useState<MergeKind>('customers')
  const [survivor, setSurvivor] = useState<Pick | null>(null)
  const [duplicate, setDuplicate] = useState<Pick | null>(null)
  const [preview, setPreview] = useState<MergePreview | null>(null)
  const [outcome, setOutcome] = useState<MergeOutcome | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  function reset(nextKind: MergeKind) {
    setKind(nextKind)
    setSurvivor(null)
    setDuplicate(null)
    setPreview(null)
    setOutcome(null)
    setError(null)
  }

  const picksValid =
    survivor !== null && duplicate !== null && survivor.id !== duplicate.id
  const previewCurrent =
    preview !== null &&
    survivor !== null &&
    duplicate !== null &&
    preview.survivor_id === survivor.id &&
    preview.duplicate_id === duplicate.id

  async function doPreview() {
    if (!survivor || !duplicate) return
    setBusy(true)
    setError(null)
    setOutcome(null)
    try {
      setPreview(await previewMerge(kind, survivor.id, duplicate.id))
    } catch (e) {
      setPreview(null)
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function doMerge() {
    if (!survivor || !duplicate || !previewCurrent) return
    setBusy(true)
    setError(null)
    try {
      const result = await executeMerge(kind, survivor.id, duplicate.id)
      setOutcome(result)
      setPreview(null)
      setDuplicate(null)
      onToast(
        `Merged ${result.preview.duplicate_label} into ${result.preview.survivor_label}.`,
      )
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const moving = preview?.tables.filter((t) => t.duplicate_rows > 0) ?? []

  return (
    <div className="screen-panel">
      <div className="screen-head" style={{ marginBottom: 8 }}>
        <h3>Merge customers / inventory</h3>
        <div className="screen-actions">
          <button
            type="button"
            className={kind === 'customers' ? 'screen-btn active' : 'screen-btn'}
            onClick={() => reset('customers')}
          >
            Customers
          </button>
          <button
            type="button"
            className={kind === 'products' ? 'screen-btn active' : 'screen-btn'}
            onClick={() => reset('products')}
          >
            Products
          </button>
        </div>
      </div>

      <p className="screen-note" style={{ marginBottom: 8 }}>
        Folds a duplicate {kind === 'customers' ? 'customer' : 'product'} into the
        survivor in one transaction: invoices,{' '}
        {kind === 'customers' ? 'AR, jobs, notes and formula history' : 'stock ledger, pricing and reorder points'}{' '}
        move over, and the duplicate is kept but can no longer be transacted
        against. This cannot be undone from the till — preview first. Admin only.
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

      <div className="screen-split">
        <Picker
          title="Survivor (keeps its identity)"
          kind={kind}
          pick={survivor}
          onPick={(p) => {
            setSurvivor(p)
            setPreview(null)
          }}
        />
        <Picker
          title="Duplicate (merged away)"
          kind={kind}
          pick={duplicate}
          onPick={(p) => {
            setDuplicate(p)
            setPreview(null)
          }}
        />
      </div>

      {survivor && duplicate && survivor.id === duplicate.id && (
        <p className="screen-note">Survivor and duplicate are the same row.</p>
      )}

      <div className="screen-actions" style={{ marginTop: 8 }}>
        <button
          type="button"
          className="screen-btn"
          disabled={!picksValid || busy}
          onClick={() => void doPreview()}
        >
          {busy ? 'Working…' : 'Preview merge'}
        </button>
        <button
          type="button"
          className="screen-btn"
          disabled={!previewCurrent || busy}
          onClick={() => void doMerge()}
        >
          Confirm merge
        </button>
      </div>

      {preview && previewCurrent && (
        <div className="screen-sub" style={{ marginTop: 12 }}>
          <h4>
            Preview: {preview.duplicate_label} → {preview.survivor_label}
          </h4>
          {kind === 'customers' ? (
            <p className="screen-meta">
              AR balance {preview.survivor_totals.ar_balance} +{' '}
              {preview.duplicate_totals.ar_balance} ={' '}
              <strong>{preview.combined_totals.ar_balance}</strong> · invoices{' '}
              {preview.survivor_totals.invoice_count} +{' '}
              {preview.duplicate_totals.invoice_count} ={' '}
              <strong>{preview.combined_totals.invoice_count}</strong>
            </p>
          ) : (
            <p className="screen-meta">
              On hand {preview.survivor_totals.on_hand} +{' '}
              {preview.duplicate_totals.on_hand} ={' '}
              <strong>{preview.combined_totals.on_hand}</strong> · invoiced on{' '}
              {preview.survivor_totals.invoice_count} +{' '}
              {preview.duplicate_totals.invoice_count} ={' '}
              <strong>{preview.combined_totals.invoice_count}</strong> transactions
            </p>
          )}
          {moving.length === 0 ? (
            <p className="screen-meta">No referencing rows move.</p>
          ) : (
            <table className="screen-table">
              <thead>
                <tr>
                  <th>Table</th>
                  <th>Survivor rows</th>
                  <th>Rows moving</th>
                </tr>
              </thead>
              <tbody>
                {moving.map((t) => (
                  <tr key={t.table}>
                    <td>{t.table}</td>
                    <td>{t.survivor_rows}</td>
                    <td>{t.duplicate_rows}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {collisionNotes(preview).map((note) => (
            <p key={note} className="screen-note">
              {note}
            </p>
          ))}
        </div>
      )}

      {outcome && (
        <div className="screen-sub" style={{ marginTop: 12 }}>
          <h4>Merged</h4>
          <p className="screen-meta">
            {outcome.preview.duplicate_label} → {outcome.preview.survivor_label}.{' '}
            {outcome.moved.reduce((sum, m) => sum + m.moved_rows, 0)} rows moved
            across {outcome.moved.filter((m) => m.moved_rows > 0).length} tables.
            Merge log {outcome.merge_log_id}.
          </p>
        </div>
      )}
    </div>
  )
}
