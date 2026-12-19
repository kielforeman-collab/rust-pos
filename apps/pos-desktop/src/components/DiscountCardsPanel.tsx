// Discount / loyalty cards (Wave 8 #15, migration 0037):
// a card scanned or typed at the till offers discount_pct
// off each line's entered price, priced as
// min(level, promo, card) — never stacked, never raised,
// and never a price exception. A card may be bound to one
// customer; retired/expired cards are rejected at the till
// with a clear error. Management is Manager/Admin
// server-side (PricingManage).

import { useCallback, useEffect, useState } from 'react'
import {
  createDiscountCard,
  listDiscountCards,
  searchCustomers,
  updateDiscountCard,
} from '../api'
import type { CustomerSearchResult, DiscountCard } from '../types'

function customerLabel(c: CustomerSearchResult): string {
  const person = [c.first_name, c.last_name].filter(Boolean).join(' ')
  return `${c.company_name || person || c.account_number} (${c.account_number})`
}

export default function DiscountCardsPanel({
  onToast,
}: {
  onToast: (msg: string) => void
}) {
  const [cards, setCards] = useState<DiscountCard[]>([])
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [number, setNumber] = useState('')
  const [name, setName] = useState('')
  const [pct, setPct] = useState('')
  const [expires, setExpires] = useState('')
  const [customerId, setCustomerId] = useState<string | null>(null)
  const [customerLabelText, setCustomerLabelText] = useState('')
  const [custQuery, setCustQuery] = useState('')
  const [custResults, setCustResults] = useState<CustomerSearchResult[]>([])

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      setCards(await listDiscountCards(true))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load])

  useEffect(() => {
    const q = custQuery.trim()
    if (q.length < 2) {
      setCustResults([])
      return
    }
    const h = window.setTimeout(() => {
      void searchCustomers(q)
        .then(setCustResults)
        .catch(() => setCustResults([]))
    }, 250)
    return () => window.clearTimeout(h)
  }, [custQuery])

  function resetForm() {
    setEditingId(null)
    setNumber('')
    setName('')
    setPct('')
    setExpires('')
    setCustomerId(null)
    setCustomerLabelText('')
    setCustQuery('')
    setCustResults([])
  }

  async function doSave() {
    setSaving(true)
    setError(null)
    try {
      const input = {
        number: number.trim(),
        name: name.trim() || null,
        discount_pct: pct.trim(),
        customer_id: customerId,
        expires_on: expires.trim() || null,
      }
      if (editingId) {
        const updated = await updateDiscountCard(editingId, input)
        onToast(`Discount card ${updated.number} saved.`)
      } else {
        const created = await createDiscountCard(input)
        onToast(`Discount card ${created.number} created.`)
      }
      resetForm()
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setSaving(false)
    }
  }

  async function doToggleActive(row: DiscountCard) {
    setError(null)
    try {
      await updateDiscountCard(row.id, { active: !row.active })
      onToast(
        row.active
          ? `Discount card ${row.number} retired — the till will reject it.`
          : `Discount card ${row.number} reactivated.`,
      )
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div className="screen-panel">
      <div className="screen-head" style={{ marginBottom: 8 }}>
        <h3>Discount / loyalty cards ({cards.length})</h3>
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
        Scan or type the card number at the till. The card price
        competes with the customer&apos;s price level and any
        promotion — the lowest wins, discounts never stack. Bind a
        card to a customer to reject it for everyone else.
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
          Card number
          <input
            className="screen-input"
            value={number}
            placeholder="e.g. CARD-1001"
            onChange={(e) => setNumber(e.target.value)}
          />
        </label>
        <label>
          Name (optional)
          <input
            className="screen-input"
            value={name}
            placeholder="e.g. Contractor loyalty"
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <label>
          Discount %
          <input
            className="screen-input"
            value={pct}
            inputMode="decimal"
            placeholder="10"
            onChange={(e) => setPct(e.target.value.replace(/[^0-9.]/g, ''))}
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
        <label>
          Bound customer (optional)
          {customerId ? (
            <span>
              {customerLabelText}{' '}
              <button
                type="button"
                className="screen-btn"
                onClick={() => {
                  setCustomerId(null)
                  setCustomerLabelText('')
                }}
              >
                Unbind
              </button>
            </span>
          ) : (
            <input
              className="screen-input"
              value={custQuery}
              placeholder="Search to bind…"
              aria-label="Search customer to bind card to"
              onChange={(e) => setCustQuery(e.target.value)}
            />
          )}
          {!customerId && custResults.length > 0 && (
            <span className="search-results" role="listbox">
              {custResults.map((c) => (
                <button
                  key={c.id}
                  type="button"
                  className="search-result"
                  onClick={() => {
                    setCustomerId(c.id)
                    setCustomerLabelText(customerLabel(c))
                    setCustQuery('')
                    setCustResults([])
                  }}
                >
                  <span className="sr-name">{customerLabel(c)}</span>
                </button>
              ))}
            </span>
          )}
        </label>
        <button
          type="button"
          className="screen-btn screen-btn-primary"
          disabled={saving || !number.trim() || !pct.trim()}
          onClick={() => void doSave()}
        >
          {editingId ? 'Save card' : 'Add card'}
        </button>
        {editingId && (
          <button type="button" className="screen-btn" onClick={resetForm}>
            Cancel edit
          </button>
        )}
      </div>

      {cards.length === 0 ? (
        <p className="screen-empty">No discount cards yet.</p>
      ) : (
        <table className="screen-table">
          <thead>
            <tr>
              <th>Number</th>
              <th>Name</th>
              <th className="num">Discount</th>
              <th>Bound customer</th>
              <th>Expires</th>
              <th>Status</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {cards.map((row) => (
              <tr key={row.id}>
                <td>{row.number}</td>
                <td>{row.name ?? '—'}</td>
                <td className="num">{row.discount_pct}% off</td>
                <td>{row.customer_id ? row.customer_id.slice(0, 8) : 'Anyone'}</td>
                <td>{row.expires_on ?? 'Never'}</td>
                <td>{row.active ? 'Active' : 'Retired'}</td>
                <td>
                  <button
                    type="button"
                    className="screen-btn"
                    onClick={() => {
                      setEditingId(row.id)
                      setNumber(row.number)
                      setName(row.name ?? '')
                      setPct(row.discount_pct)
                      setExpires(row.expires_on ?? '')
                      setCustomerId(row.customer_id)
                      setCustomerLabelText(
                        row.customer_id ? `Customer ${row.customer_id.slice(0, 8)}` : '',
                      )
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
