// Fulfilment queue (Wave 7 #21 + #26): open will-call /
// delivery / pickup orders, overdue first, then due today,
// future, and undated. Take-now sales never appear. Mark
// fulfilled removes an order from the queue without touching
// its money; the packing slip prints the effective ship-to
// (temp → saved → billing) and directions link out to an
// external map (no embedded maps SDK).

import { useCallback, useEffect, useState } from 'react'
import {
  completeBopisPickup,
  getOrderPackingSlip,
  listFulfilmentQueue,
  markOrderFulfilled,
  updateOrderFulfilment,
} from '../api'
import {
  cad,
  fmtMoney,
  shipToLines,
  type FulfilmentQueueEntry,
  type OrderPackingSlip,
  type ShipToAddress,
} from '../types'

const BUCKET_LABELS: Record<FulfilmentQueueEntry['bucket'], string> = {
  overdue: 'Overdue',
  due_today: 'Due today',
  upcoming: 'Upcoming',
  no_date: 'No date',
}

const MODE_LABELS: Record<string, string> = {
  will_call: 'Will call',
  delivery: 'Delivery',
  pickup: 'Pickup',
}

export default function FulfilmentQueueScreen({
  storeId,
  onToast,
}: {
  storeId: string | null
  onToast: (msg: string) => void
}) {
  const [rows, setRows] = useState<FulfilmentQueueEntry[]>([])
  const [loading, setLoading] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [slip, setSlip] = useState<OrderPackingSlip | null>(null)
  const [editing, setEditing] = useState<string | null>(null)
  const [editRequiredBy, setEditRequiredBy] = useState('')
  const [editShipTo, setEditShipTo] = useState<ShipToAddress>({})

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setRows(await listFulfilmentQueue(storeId))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [storeId])

  useEffect(() => {
    void load()
  }, [load])

  async function doMarkFulfilled(row: FulfilmentQueueEntry) {
    setBusy(true)
    setError(null)
    try {
      await markOrderFulfilled(row.transaction_id)
      onToast(`${row.doc_number} marked fulfilled.`)
      if (slip?.transaction_id === row.transaction_id) setSlip(null)
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  // Pickup orders must complete through BOPIS completion — it is
  // the only path that moves committed stock to sold. Generic
  // mark-fulfilled would leave inventory committed forever.
  async function doCompletePickup(row: FulfilmentQueueEntry) {
    setBusy(true)
    setError(null)
    try {
      await completeBopisPickup(row.transaction_id)
      onToast(`${row.doc_number} pickup completed — stock moved to sold.`)
      if (slip?.transaction_id === row.transaction_id) setSlip(null)
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function doPackingSlip(row: FulfilmentQueueEntry) {
    setBusy(true)
    setError(null)
    try {
      setSlip(await getOrderPackingSlip(row.transaction_id))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  function startEdit(row: FulfilmentQueueEntry) {
    setEditing(row.transaction_id)
    setEditRequiredBy(row.required_by ?? '')
    setEditShipTo(row.ship_to_source === 'temp' ? (row.ship_to ?? {}) : {})
  }

  async function doSaveEdit(row: FulfilmentQueueEntry) {
    setBusy(true)
    setError(null)
    try {
      const hasShip = Object.values(editShipTo).some((v) => v?.trim())
      await updateOrderFulfilment(row.transaction_id, {
        required_by: editRequiredBy || null,
        clear_required_by: !editRequiredBy,
        ship_to: hasShip ? editShipTo : null,
        clear_ship_to: !hasShip,
      })
      setEditing(null)
      onToast(`${row.doc_number} fulfilment updated.`)
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const shipField = (key: keyof ShipToAddress, label: string) => (
    <label>
      {label}
      <input
        className="screen-input"
        value={editShipTo[key] ?? ''}
        aria-label={label}
        onChange={(e) => setEditShipTo({ ...editShipTo, [key]: e.target.value })}
      />
    </label>
  )

  return (
    <section className="screen">
      <div className="screen-head">
        <h2>Fulfilment queue</h2>
        <button type="button" className="screen-btn" disabled={loading} onClick={() => void load()}>
          Refresh
        </button>
      </div>
      <p className="hint">
        Will-call, delivery and pickup orders still to go out, overdue first. Take-now sales
        never queue. Completing a pickup moves its stock to sold; marking other orders
        fulfilled does not change any total.
      </p>
      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
          <button type="button" className="banner-x" aria-label="Dismiss error" onClick={() => setError(null)}>✕</button>
        </div>
      )}
      {loading && <p className="hint">Loading queue…</p>}
      {!loading && rows.length === 0 && <p className="hint">Queue is clear — nothing waiting.</p>}
      {rows.map((row) => (
        <article key={row.transaction_id} className="screen-panel">
          <div className="screen-form-row">
            <strong>{row.doc_number}</strong>
            <span>{MODE_LABELS[row.fulfillment_mode] ?? row.fulfillment_mode}</span>
            <span>
              {BUCKET_LABELS[row.bucket]}
              {row.required_by ? ` · required ${row.required_by}` : ''}
            </span>
            <span>{row.customer_name ?? 'Walk-in'}</span>
            {row.job_name && <span>Job: {row.job_name}</span>}
            <span>{fmtMoney(cad(row.grand_total))}</span>
          </div>
          {row.ship_to && (
            <div>
              <span className="hint">
                Ship to ({row.ship_to_source}):{' '}
              </span>
              {shipToLines(row.ship_to).join(' · ')}
              {row.directions_url && (
                <>
                  {' '}
                  <a href={row.directions_url} target="_blank" rel="noreferrer">
                    Directions
                  </a>
                </>
              )}
            </div>
          )}
          <div className="screen-form-row">
            {row.fulfillment_mode === 'pickup' ? (
              <button
                type="button"
                className="screen-btn screen-btn-primary"
                disabled={busy}
                title="Moves committed stock to sold and completes the pickup order"
                onClick={() => void doCompletePickup(row)}
              >
                Complete pickup
              </button>
            ) : (
              <button type="button" className="screen-btn" disabled={busy} onClick={() => void doMarkFulfilled(row)}>
                Mark fulfilled
              </button>
            )}
            <button type="button" className="screen-btn" disabled={busy} onClick={() => void doPackingSlip(row)}>
              Packing slip
            </button>
            <button type="button" className="screen-btn" disabled={busy} onClick={() => startEdit(row)}>
              Edit required-by / ship-to
            </button>
          </div>
          {editing === row.transaction_id && (
            <div>
              <div className="screen-form-row">
                <label>
                  Required by
                  <input
                    type="date"
                    className="screen-input"
                    value={editRequiredBy}
                    aria-label="Required by"
                    onChange={(e) => setEditRequiredBy(e.target.value)}
                  />
                </label>
                {shipField('name', 'Ship-to name')}
                {shipField('address_line1', 'Street')}
                {shipField('address_line2', 'Suite / unit')}
              </div>
              <div className="screen-form-row">
                {shipField('city', 'City')}
                {shipField('province', 'Province')}
                {shipField('postal_code', 'Postal code')}
                {shipField('phone', 'Phone')}
                {shipField('instructions', 'Instructions')}
              </div>
              <p className="hint">
                Blank ship-to clears the temporary address (saved ship-to / billing
                applies again). Billing never changes.
              </p>
              <div className="screen-form-row">
                <button type="button" className="screen-btn" disabled={busy} onClick={() => void doSaveEdit(row)}>
                  Save
                </button>
                <button type="button" className="screen-btn" disabled={busy} onClick={() => setEditing(null)}>
                  Cancel
                </button>
              </div>
            </div>
          )}
        </article>
      ))}
      {slip && (
        <div className="screen-panel print-area">
          <h3>Packing slip — {slip.doc_number}</h3>
          {slip.directions_url && (
            <p>
              <a href={slip.directions_url} target="_blank" rel="noreferrer">
                Directions to ship-to
              </a>
            </p>
          )}
          <pre className="screen-pre">{slip.text}</pre>
          <div className="screen-form-row print-hidden">
            <button type="button" className="screen-btn" onClick={() => window.print()}>
              Print
            </button>
            <button type="button" className="screen-btn" onClick={() => setSlip(null)}>
              Close
            </button>
          </div>
        </div>
      )}
    </section>
  )
}
