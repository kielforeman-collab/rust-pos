import { useCallback, useEffect, useState } from 'react'
import { createActivity, getKpis, listActivities, recordQuote } from './api'
import { discountedUnitPrice, isValidDiscountPct } from './catalog'
import { CustomerPicker, ProductPicker } from './pickers'
import type {
  CrmActivity,
  CustomerSearchResult,
  MobileKpis,
  ProductSearchResult,
  SaleLineInput,
} from './types'
import { fmtMoney, money } from './types'

function useNotice() {
  const [msg, setMsg] = useState<{ kind: 'ok' | 'error'; text: string } | null>(null)
  const show = useCallback((kind: 'ok' | 'error', text: string) => {
    setMsg({ kind, text })
  }, [])
  const node = msg ? <div className={msg.kind}>{msg.text}</div> : null
  return { show, node }
}

export default function Sales({
  storeId,
  currency,
}: {
  storeId: string
  currency: string
}) {
  return (
    <div>
      <Kpis storeId={storeId} />
      <Activities />
      <QuoteBuilder currency={currency} />
    </div>
  )
}

function Kpis({ storeId }: { storeId: string }) {
  const [kpis, setKpis] = useState<MobileKpis | null>(null)
  const [error, setError] = useState<string | null>(null)
  const { show, node } = useNotice()

  const refresh = useCallback(async () => {
    try {
      setKpis(await getKpis(storeId))
      setError(null)
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err))
    }
  }, [storeId])

  useEffect(() => {
    void refresh()
  }, [refresh])

  return (
    <section className="card">
      <h2>Today — {kpis?.date ?? '…'}</h2>
      {node}
      {error && <div className="error">{error}</div>}
      {kpis && (
        <div className="kpi-grid">
          <div className="kpi">
            <div className="label">Sales today</div>
            <div className="value">{fmtMoney(kpis.sales_today)}</div>
            <div className="note">
              {kpis.sales_today_count} sale{kpis.sales_today_count === 1 ? '' : 's'}
            </div>
          </div>
          <div className="kpi">
            <div className="label">Open AR</div>
            <div className="value">{fmtMoney(kpis.ar_open_total)}</div>
            <div className="note">charge-account balance</div>
          </div>
          <div className="kpi">
            <div className="label">Open quotes</div>
            <div className="value">{kpis.open_quotes}</div>
            <div className="note">waiting on customers</div>
          </div>
          <div className="kpi">
            <div className="label">Open orders</div>
            <div className="value">{kpis.open_orders}</div>
            <div className="note">portal + BOPIS, not completed</div>
          </div>
          <div className="kpi">
            <div className="label">Deliveries out</div>
            <div className="value">{kpis.deliveries_out_today}</div>
            <div className="note">out for delivery today</div>
          </div>
        </div>
      )}
      <div className="row" style={{ marginTop: 10 }}>
        <button className="btn secondary" onClick={() => void refresh()}>
          Refresh
        </button>
      </div>
    </section>
  )
}

const ACTIVITY_TYPES = ['call', 'visit', 'email', 'note', 'follow_up']

function Activities() {
  const [activities, setActivities] = useState<CrmActivity[]>([])
  const [customer, setCustomer] = useState<CustomerSearchResult | null>(null)
  const [type, setType] = useState('call')
  const [subject, setSubject] = useState('')
  const [notes, setNotes] = useState('')
  const [busy, setBusy] = useState(false)
  const { show, node } = useNotice()

  const refresh = useCallback(async () => {
    try {
      setActivities(
        await listActivities(customer ? { customer_id: customer.id } : undefined),
      )
    } catch (err) {
      show('error', err instanceof Error ? err.message : String(err))
    }
  }, [customer, show])

  useEffect(() => {
    void refresh()
  }, [refresh])

  async function add() {
    if (!subject.trim()) {
      show('error', 'Enter a subject for the activity.')
      return
    }
    setBusy(true)
    try {
      const res = await createActivity({
        customer_id: customer?.id ?? null,
        activity_type: type,
        subject: subject.trim(),
        notes: notes.trim() || null,
      })
      if (res.queued) {
        show('ok', 'Offline — activity queued in the outbox. Sync when back online.')
      } else {
        show('ok', 'Activity logged.')
        setSubject('')
        setNotes('')
      }
      await refresh()
    } catch (err) {
      show('error', err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="card">
      <h2>CRM Activities</h2>
      {node}
      <CustomerPicker
        label="Customer"
        value={customer}
        onChange={setCustomer}
        noneLabel="all customers"
      />
      {activities.length === 0 ? (
        <p className="muted">No activities for this customer yet.</p>
      ) : (
        activities.slice(0, 20).map((a) => (
          <div className="list-item" key={a.id}>
            <div className="row">
              <span className="title">{a.subject}</span>
              <span className={`status ${a.completed_at ? 'delivered' : 'open'}`}>
                {a.completed_at ? 'done' : a.activity_type}
              </span>
            </div>
            {a.notes && <div className="muted">{a.notes}</div>}
            <div className="muted">{new Date(a.created_at).toLocaleString()}</div>
          </div>
        ))
      )}
      <h3>Log an activity</h3>
      <label className="field">
        Type
        <select value={type} onChange={(e) => setType(e.target.value)}>
          {ACTIVITY_TYPES.map((t) => (
            <option key={t} value={t}>
              {t}
            </option>
          ))}
        </select>
      </label>
      <label className="field">
        Subject
        <input type="text" value={subject} onChange={(e) => setSubject(e.target.value)} placeholder="e.g. Called about White Dove quote" />
      </label>
      <label className="field">
        Notes
        <textarea value={notes} onChange={(e) => setNotes(e.target.value)} />
      </label>
      <button className="btn" onClick={() => void add()} disabled={busy}>
        Log activity
      </button>
    </section>
  )
}

interface QuoteLine {
  product: ProductSearchResult | null
  qty: string
  /** Manual discount percent (decimal string); '' = none. */
  discountPct: string
  /** Why discounted (slice 22 parity): required when
   * discountPct is set, recorded on the price exception
   * when the quote converts to a sale. */
  discountReason: string
}

function QuoteBuilder({ currency }: { currency: string }) {
  const [customer, setCustomer] = useState<CustomerSearchResult | null>(null)
  const [poNumber, setPoNumber] = useState('')
  const [lines, setLines] = useState<QuoteLine[]>([
    { product: null, qty: '1', discountPct: '', discountReason: '' },
  ])
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<string | null>(null)
  const { show, node } = useNotice()

  function addLine() {
    setLines((ls) => [
      ...ls,
      { product: null, qty: '1', discountPct: '', discountReason: '' },
    ])
  }

  function updateLine(i: number, patch: Partial<QuoteLine>) {
    setLines((ls) => ls.map((l, j) => (j === i ? { ...l, ...patch } : l)))
  }

  function removeLine(i: number) {
    setLines((ls) => ls.filter((_, j) => j !== i))
  }

  async function submit() {
    const saleLines: SaleLineInput[] = []
    for (const l of lines) {
      const qty = l.qty.trim()
      if (!l.product || !qty || Number(qty) <= 0) continue
      const pct = l.discountPct.trim()
      if (pct && !isValidDiscountPct(pct)) {
        show('error', `Discount for ${l.product.sku} must be above 0% and below 100%.`)
        return
      }
      const reason = l.discountReason.trim()
      if (pct && !reason) {
        show('error', `Discount for ${l.product.sku} needs a reason.`)
        return
      }
      const discounted = pct ? discountedUnitPrice(l.product.list_price, pct) : l.product.list_price
      saleLines.push({
        product_id: l.product.product_id,
        sku: l.product.sku,
        description: l.product.name,
        qty,
        uom: l.product.base_uom,
        // Slice 22 parity with both tills: list in unit_price,
        // discounted price as manual_unit_price (final, no
        // level/contract/promo stacking), % + reason recorded.
        unit_price: money(l.product.list_price, currency),
        unit_cost: money(l.product.standard_cost, currency),
        list_unit_price: pct ? money(l.product.list_price, currency) : null,
        manual_discount_pct: pct || null,
        manual_discount_reason: pct ? reason : null,
        manual_unit_price: pct ? money(discounted, currency) : null,
        prompt_answers: [],
      })
    }
    if (!saleLines.length) {
      show('error', 'Pick a product and a positive quantity on at least one line.')
      return
    }
    setBusy(true)
    setResult(null)
    try {
      const res = await recordQuote({
        customer_id: customer?.id ?? null,
        job_id: null,
        lines: saleLines,
        tenders: [],
        po_number: poNumber.trim() || null,
      })
      if (res.queued) {
        show('ok', 'Offline — quote queued in the outbox. Sync when back online.')
      } else {
        setResult(`Quote recorded — transaction ${res.data.transaction_id}.`)
      }
    } catch (err) {
      show('error', err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="card">
      <h2>New Quote</h2>
      {node}
      {result && <div className="ok">{result}</div>}
      <CustomerPicker
        label="Customer"
        value={customer}
        onChange={setCustomer}
        noneLabel="walk-in / none"
      />
      <label className="field">
        PO number (optional)
        <input type="text" value={poNumber} onChange={(e) => setPoNumber(e.target.value)} />
      </label>
      {lines.map((l, i) => (
        <div key={i} style={{ marginBottom: 12 }}>
          <ProductPicker
            label={`Line ${i + 1} product`}
            value={l.product}
            currency={currency}
            onChange={(product) => updateLine(i, { product })}
          />
          <div className="row">
            <label className="field" style={{ flex: 1 }}>
              Qty
              <input
                type="number"
                min="0"
                step="any"
                inputMode="decimal"
                placeholder="Qty"
                value={l.qty}
                onChange={(e) => updateLine(i, { qty: e.target.value })}
                aria-label={`Quote line ${i + 1} quantity`}
              />
            </label>
            <label className="field" style={{ flex: 1 }}>
              Discount % (optional)
              <input
                type="number"
                min="0"
                max="99"
                step="any"
                inputMode="decimal"
                placeholder="0"
                value={l.discountPct}
                onChange={(e) => updateLine(i, { discountPct: e.target.value })}
                aria-label={`Quote line ${i + 1} manual discount percent`}
              />
            </label>
            {l.discountPct.trim() && (
              <label className="field" style={{ flex: 1 }}>
                Discount reason (required)
                <input
                  type="text"
                  maxLength={200}
                  placeholder="Why discounted?"
                  value={l.discountReason}
                  onChange={(e) =>
                    updateLine(i, { discountReason: e.target.value })
                  }
                  aria-label={`Quote line ${i + 1} discount reason`}
                />
              </label>
            )}
            {lines.length > 1 && (
              <button className="btn secondary small" onClick={() => removeLine(i)} aria-label={`Remove line ${i + 1}`}>
                ✕
              </button>
            )}
          </div>
          {l.product && (
            <p className="muted">
              {l.product.sku}: list {fmtMoney(money(l.product.list_price, currency))}
              {l.discountPct.trim() && isValidDiscountPct(l.discountPct)
                ? ` → ${fmtMoney(money(discountedUnitPrice(l.product.list_price, l.discountPct), currency))} after ${l.discountPct.trim()}% off`
                : ''}
            </p>
          )}
        </div>
      ))}
      <div className="row">
        <button className="btn secondary" onClick={addLine}>
          + Add line
        </button>
        <button className="btn" onClick={() => void submit()} disabled={busy}>
          Record quote
        </button>
      </div>
      <p className="muted">
        Quotes are open transactions (no tender, no outbox entry) — they show up in the
        open-quotes KPI once recorded. Prices are in {currency}.
      </p>
    </section>
  )
}
