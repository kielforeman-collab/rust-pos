// Min/max levels grid (Wave 5 #9): every product that already has a
// reorder point at this store, below-min first, with min / max /
// reorder qty editable in place and saved in one bulk call. The
// bulk endpoint validates all rows before writing any — one invalid
// row rejects the whole batch (error shown verbatim) and nothing is
// written. Products without a reorder point are not listed here;
// the per-product reorder-point form on Catalog & stock is still
// how a point is first created.

import { useCallback, useEffect, useState } from 'react'
import {
  bulkSetReorderPoints,
  listMinMaxLevels,
  type MinMaxLevel,
  type MinMaxStatus,
} from '../api'
import { fmtQty } from '../types'
import { hasAnyPermission } from '../rbac'

interface RowEdit {
  min_qty: string
  max_qty: string
  reorder_qty: string
}

const STATUS_LABEL: Record<MinMaxStatus, string> = {
  below_min: 'Below min',
  at_min: 'At min',
  ok: 'OK',
}

const STATUS_CLASS: Record<MinMaxStatus, string> = {
  below_min: 'status-badge status-badge-below',
  at_min: 'status-badge status-badge-at',
  ok: 'status-badge status-badge-ok',
}

/** Numeric equality so retyping "5" over a stored "5.0000" is not dirty. */
function sameQty(a: string, b: string): boolean {
  const na = Number(a)
  const nb = Number(b)
  return a.trim() !== '' && Number.isFinite(na) && Number.isFinite(nb) && na === nb
}

function isDirty(level: MinMaxLevel, edit: RowEdit | undefined): boolean {
  if (!edit) return false
  return (
    !sameQty(edit.min_qty, level.min_qty) ||
    !sameQty(edit.max_qty, level.max_qty) ||
    !sameQty(edit.reorder_qty, level.reorder_qty)
  )
}

export default function MinMaxLevelsPanel({
  storeId,
  userRole,
  onToast,
}: {
  storeId: string | null
  userRole?: string
  onToast: (msg: string) => void
}) {
  // Reads are InventoryView; bulk save is InventoryAdjust.
  const canAdjust = hasAnyPermission(userRole, 'InventoryAdjust')
  const [levels, setLevels] = useState<MinMaxLevel[]>([])
  const [edits, setEdits] = useState<Record<string, RowEdit>>({})
  const [needsOnly, setNeedsOnly] = useState(false)
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(async () => {
    if (!storeId) return
    setLoading(true)
    setError(null)
    try {
      const rows = await listMinMaxLevels(storeId)
      setLevels(rows)
      setEdits(
        Object.fromEntries(
          rows.map((r) => [
            r.product_id,
            { min_qty: r.min_qty, max_qty: r.max_qty, reorder_qty: r.reorder_qty },
          ]),
        ),
      )
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [storeId])

  useEffect(() => {
    void load()
  }, [load])

  const dirtyLevels = levels.filter((l) => isDirty(l, edits[l.product_id]))
  const visible = needsOnly ? levels.filter((l) => l.needs_reorder) : levels
  const needsCount = levels.filter((l) => l.needs_reorder).length

  function setEdit(productId: string, field: keyof RowEdit, value: string) {
    setEdits((prev) => ({
      ...prev,
      [productId]: { ...prev[productId], [field]: value },
    }))
  }

  async function doSaveAll() {
    if (!storeId || dirtyLevels.length === 0) return
    // Catch blanks/non-numbers locally with the SKU named; quantity
    // rules (min >= 0, max >= min, reorder > 0) are the server's —
    // its rows[<i>] rejection is surfaced verbatim below.
    for (const l of dirtyLevels) {
      const e = edits[l.product_id]
      for (const [field, label] of [
        ['min_qty', 'min'],
        ['max_qty', 'max'],
        ['reorder_qty', 'reorder qty'],
      ] as [keyof RowEdit, string][]) {
        if (e[field].trim() === '' || !Number.isFinite(Number(e[field]))) {
          setError(`${l.sku}: ${label} must be a number before saving.`)
          return
        }
      }
    }
    setSaving(true)
    setError(null)
    try {
      const result = await bulkSetReorderPoints(
        storeId,
        dirtyLevels.map((l) => ({
          product_id: l.product_id,
          min_qty: edits[l.product_id].min_qty.trim(),
          max_qty: edits[l.product_id].max_qty.trim(),
          reorder_qty: edits[l.product_id].reorder_qty.trim(),
        })),
      )
      onToast(
        `Min/max levels saved — ${result.updated} reorder point${result.updated === 1 ? '' : 's'} updated.`,
      )
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="screen-panel">
      <div className="screen-head" style={{ marginBottom: 8 }}>
        <h3>
          Min / max levels ({levels.length})
          {needsCount > 0 ? ` — ${needsCount} need${needsCount === 1 ? 's' : ''} reorder` : ''}
        </h3>
        <div className="screen-actions">
          <label className="screen-check">
            <input
              type="checkbox"
              checked={needsOnly}
              onChange={(e) => setNeedsOnly(e.target.checked)}
            />
            Needs reorder only
          </label>
          <button
            type="button"
            className="screen-btn"
            disabled={loading || saving}
            onClick={() => void load()}
          >
            {loading ? 'Loading…' : 'Refresh'}
          </button>
          <button
            type="button"
            className="screen-btn screen-btn-primary"
            disabled={!canAdjust || saving || dirtyLevels.length === 0}
            onClick={() => void doSaveAll()}
          >
            {saving
              ? 'Saving…'
              : dirtyLevels.length === 0
                ? 'Save all'
                : `Save all (${dirtyLevels.length} changed)`}
          </button>
        </div>
      </div>

      <p className="screen-note" style={{ marginBottom: 8 }}>
        Supply is on hand + on order; a product needs reorder when supply is at or below its
        min. Only products that already have a reorder point appear here — to set one up for a
        new product, use the reorder-point form on Catalog &amp; stock. Saving sends every
        changed row at once; if any row is invalid, nothing is written.
        {!canAdjust && ' Your role can view levels but not change them (InventoryAdjust).'}
      </p>

      {error && (
        <div className="error error-wrap" role="alert">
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

      {!storeId ? (
        <p className="screen-empty">Select a store to see its min/max levels.</p>
      ) : levels.length === 0 ? (
        <p className="screen-empty">
          {loading
            ? 'Loading min/max levels…'
            : 'No reorder points set at this store yet. Add one from a product on Catalog & stock.'}
        </p>
      ) : visible.length === 0 ? (
        <p className="screen-empty">Nothing needs reorder right now.</p>
      ) : (
        <table className="screen-table">
          <thead>
            <tr>
              <th>SKU</th>
              <th>Name</th>
              <th className="num">On hand</th>
              <th className="num">On order</th>
              <th className="num">Supply</th>
              <th className="num">Min</th>
              <th className="num">Max</th>
              <th className="num">Reorder qty</th>
              <th>Status</th>
            </tr>
          </thead>
          <tbody>
            {visible.map((l) => {
              const edit = edits[l.product_id] ?? {
                min_qty: l.min_qty,
                max_qty: l.max_qty,
                reorder_qty: l.reorder_qty,
              }
              const dirty = isDirty(l, edit)
              const rowClass = [
                l.needs_reorder ? 'needs-reorder' : '',
                dirty ? 'row-dirty' : '',
              ]
                .filter(Boolean)
                .join(' ')
              return (
                <tr key={l.product_id} className={rowClass || undefined}>
                  <td className="mono">
                    {dirty && (
                      <span className="dirty-dot" title="Unsaved changes">
                        ●{' '}
                      </span>
                    )}
                    {l.sku}
                  </td>
                  <td>{l.name}</td>
                  <td className="num">{fmtQty(l.on_hand)}</td>
                  <td className="num">{fmtQty(l.on_order)}</td>
                  <td className="num">{fmtQty(l.supply)}</td>
                  <td className="num">
                    <input
                      type="text"
                      inputMode="decimal"
                      className="screen-input screen-qty"
                      value={edit.min_qty}
                      aria-label={`Minimum quantity for ${l.sku}`}
                      onChange={(e) => setEdit(l.product_id, 'min_qty', e.target.value)}
                    />
                  </td>
                  <td className="num">
                    <input
                      type="text"
                      inputMode="decimal"
                      className="screen-input screen-qty"
                      value={edit.max_qty}
                      aria-label={`Maximum quantity for ${l.sku}`}
                      onChange={(e) => setEdit(l.product_id, 'max_qty', e.target.value)}
                    />
                  </td>
                  <td className="num">
                    <input
                      type="text"
                      inputMode="decimal"
                      className="screen-input screen-qty"
                      value={edit.reorder_qty}
                      aria-label={`Reorder quantity for ${l.sku}`}
                      onChange={(e) => setEdit(l.product_id, 'reorder_qty', e.target.value)}
                    />
                  </td>
                  <td>
                    <span className={STATUS_CLASS[l.status]}>{STATUS_LABEL[l.status]}</span>
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
      )}
    </div>
  )
}
