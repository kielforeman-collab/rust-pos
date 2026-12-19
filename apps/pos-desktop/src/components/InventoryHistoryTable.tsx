// Inventory transaction history table (Wave 6 #20), shared by the
// product drawer's Movement history tab (one product, one store)
// and the Reports view (filterable across products/stores).
// Quantities are exact decimal strings from the server; the
// running balance is the on-hand balance after each movement.

import type {
  InventoryHistoryReport,
  InventoryMovementType,
} from '../backofficeTypes'
import { fmtQty } from '../types'

export const MOVEMENT_TYPE_LABELS: [InventoryMovementType, string][] = [
  ['receipt', 'Receipt'],
  ['sale', 'Sale'],
  ['return', 'Return'],
  ['transfer', 'Transfer'],
  ['adjustment', 'Adjustment'],
  ['order', 'Order (committed)'],
  ['migration', 'Migration (opening)'],
  ['other', 'Other'],
]

export function movementTypeLabel(type: InventoryMovementType): string {
  return MOVEMENT_TYPE_LABELS.find(([id]) => id === type)?.[1] ?? type
}

/** Signed qty for display: "+5.5" / "-2.25" / "0". */
export function fmtSignedQty(qty: string): string {
  const formatted = fmtQty(qty)
  return formatted.startsWith('-') || formatted === '0'
    ? formatted
    : `+${formatted}`
}

export default function InventoryHistoryTable({
  report,
  showProduct,
  showStore,
}: {
  report: InventoryHistoryReport
  showProduct: boolean
  showStore: boolean
}) {
  if (report.movements.length === 0) {
    return <p className="screen-empty">No stock movements match.</p>
  }
  return (
    <>
      <p className="screen-meta">
        {report.summary.count} movement{report.summary.count === 1 ? '' : 's'}
        {' · net on-hand delta '}
        {fmtSignedQty(report.summary.net_delta_on_hand)}
        {report.summary.net_delta_in_transit !== '0' &&
          ` · net in-transit delta ${fmtSignedQty(report.summary.net_delta_in_transit)}`}
        {report.summary.net_delta_committed !== '0' &&
          ` · net committed delta ${fmtSignedQty(report.summary.net_delta_committed)}`}
        {report.summary.net_delta_on_order !== '0' &&
          ` · net on-order delta ${fmtSignedQty(report.summary.net_delta_on_order)}`}
      </p>
      <div className="screen-scroll-pane">
        <table className="screen-table">
          <thead>
            <tr>
              <th>Date (UTC)</th>
              {showStore && <th>Store</th>}
              {showProduct && <th>Product</th>}
              <th>Movement</th>
              <th>Reference</th>
              <th>Clerk</th>
              <th>Reason</th>
              <th className="num">Qty delta</th>
              <th className="num">Running balance</th>
            </tr>
          </thead>
          <tbody>
            {report.movements.map((r) => (
              <tr key={r.id}>
                <td className="mono">
                  {r.created_at.slice(0, 10)}
                  <br />
                  <span className="screen-note-inline">
                    {r.created_at.slice(11, 19)}
                  </span>
                </td>
                {showStore && <td>{r.store_code ?? '—'}</td>}
                {showProduct && (
                  <td>
                    <span className="mono">{r.sku ?? '—'}</span>
                    <br />
                    <span className="screen-note-inline">
                      {r.product_name ?? ''}
                    </span>
                  </td>
                )}
                <td>
                  {movementTypeLabel(r.movement_type)}
                  {r.reason_type !== r.movement_type && (
                    <>
                      <br />
                      <span className="screen-note-inline mono">
                        {r.reason_type}
                      </span>
                    </>
                  )}
                </td>
                <td className="mono">{r.reference_label ?? '—'}</td>
                <td>{r.clerk_name ?? '—'}</td>
                <td>{r.reason ?? '—'}</td>
                <td className="num">{fmtSignedQty(r.qty_delta)}</td>
                <td className="num">{fmtQty(r.running_balance)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="screen-meta">
        Oldest first. Running balance is the on-hand balance for that
        product at that store after the movement — it includes movements
        before the date range and movement types filtered out of this
        view, so it reconciles to the on-hand count. Receipts and
        transfers record no clerk in the ledger.
      </p>
    </>
  )
}
