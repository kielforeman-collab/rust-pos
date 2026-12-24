// Real search pickers for the mobile PWA — no demo catalog,
// no typed UUIDs. Product/customer search hit the edge
// (PosCheckout / CustomerManage); the warehouse picker reads
// on-hand balances (InventoryView), because a Warehouse sign-in
// does not hold PosCheckout for product search.

import { useEffect, useState } from 'react'
import { inventoryBalances, searchCustomers, searchProducts } from './api'
import {
  customerLabel,
  fmtMoney,
  fmtQty,
  money,
  type CustomerSearchResult,
  type InventoryBalance,
  type ProductSearchResult,
} from './types'

function useDebouncedSearch<T>(
  query: string,
  run: (q: string) => Promise<T[]>,
): { results: T[]; error: string | null; searching: boolean } {
  const [results, setResults] = useState<T[]>([])
  const [error, setError] = useState<string | null>(null)
  const [searching, setSearching] = useState(false)
  useEffect(() => {
    const q = query.trim()
    if (!q) {
      setResults([])
      setError(null)
      return
    }
    let cancelled = false
    setSearching(true)
    const h = setTimeout(() => {
      run(q)
        .then((rows) => {
          if (!cancelled) {
            setResults(rows)
            setError(null)
          }
        })
        .catch((e) => {
          if (!cancelled) {
            setResults([])
            setError(e instanceof Error ? e.message : String(e))
          }
        })
        .finally(() => {
          if (!cancelled) setSearching(false)
        })
    }, 250)
    return () => {
      cancelled = true
      clearTimeout(h)
    }
    // run is a stable module function per picker.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query])
  return { results, error, searching }
}

export function CustomerPicker({
  label,
  value,
  onChange,
  noneLabel,
}: {
  label: string
  value: CustomerSearchResult | null
  onChange: (customer: CustomerSearchResult | null) => void
  /** Shown when nothing is picked, e.g. "All customers". */
  noneLabel: string
}) {
  const [q, setQ] = useState('')
  const { results, error, searching } = useDebouncedSearch(q, searchCustomers)
  return (
    <div>
      <label className="field">
        {label}: {value ? customerLabel(value) : noneLabel}
        <input
          type="search"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="Search name, company, account #…"
          aria-label={`${label} search`}
        />
      </label>
      {error && <div className="error">Customer search unavailable: {error}</div>}
      {searching && <p className="muted">Searching…</p>}
      {q.trim() && !searching && results.length === 0 && !error && (
        <p className="muted">No customers match “{q.trim()}”.</p>
      )}
      {results.map((c) => (
        <div className="list-item" key={c.id}>
          <button
            type="button"
            className="btn secondary small"
            onClick={() => {
              onChange(c)
              setQ('')
            }}
          >
            {customerLabel(c)}
          </button>
        </div>
      ))}
      {value && (
        <button type="button" className="btn secondary small" onClick={() => onChange(null)}>
          Clear customer
        </button>
      )}
    </div>
  )
}

export function ProductPicker({
  label,
  value,
  currency,
  onChange,
}: {
  label: string
  value: ProductSearchResult | null
  currency: string
  onChange: (product: ProductSearchResult) => void
}) {
  const [q, setQ] = useState('')
  const { results, error, searching } = useDebouncedSearch(q, (query) =>
    searchProducts(query, 10),
  )
  return (
    <div>
      <label className="field">
        {label}
        {value ? `: ${value.sku} — ${value.name}` : ' — search to pick'}
        <input
          type="search"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="Search SKU, UPC, or name…"
          aria-label={`${label} search`}
        />
      </label>
      {error && <div className="error">Product search unavailable: {error}</div>}
      {searching && <p className="muted">Searching…</p>}
      {q.trim() && !searching && results.length === 0 && !error && (
        <p className="muted">No products match “{q.trim()}”.</p>
      )}
      {results.map((p) => (
        <div className="list-item" key={p.product_id}>
          <button
            type="button"
            className="btn secondary small"
            onClick={() => {
              onChange(p)
              setQ('')
            }}
          >
            {p.sku} — {p.name} · {fmtMoney(money(p.list_price, currency))}
            {p.on_hand != null ? ` · on hand ${fmtQty(p.on_hand)}` : ''}
          </button>
        </div>
      ))}
    </div>
  )
}

/** Warehouse product picker over on-hand balances, filtered
 * locally. Loads once per store; a 403 (no InventoryView)
 * surfaces as a note, not an empty picker. */
export function BalanceProductPicker({
  label,
  storeId,
  value,
  onChange,
}: {
  label: string
  storeId: string
  value: InventoryBalance | null
  onChange: (product: InventoryBalance) => void
}) {
  const [balances, setBalances] = useState<InventoryBalance[]>([])
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(false)
  const [q, setQ] = useState('')

  useEffect(() => {
    if (!storeId) return
    let cancelled = false
    setLoading(true)
    inventoryBalances(storeId)
      .then((rows) => {
        if (!cancelled) {
          setBalances(rows)
          setError(null)
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setBalances([])
          setError(e instanceof Error ? e.message : String(e))
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [storeId])

  const needle = q.trim().toLowerCase()
  const shown = (
    needle
      ? balances.filter(
          (b) =>
            b.sku.toLowerCase().includes(needle) ||
            b.name.toLowerCase().includes(needle) ||
            (b.upc ?? '').toLowerCase().includes(needle),
        )
      : balances
  ).slice(0, 12)

  return (
    <div>
      <label className="field">
        {label}
        {value ? `: ${value.sku} — ${value.name}` : ' — search to pick'}
        <input
          type="search"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="Filter by SKU, UPC, or name…"
          aria-label={`${label} search`}
        />
      </label>
      {loading && <p className="muted">Loading stock…</p>}
      {error && (
        <div className="error">
          Stock list unavailable ({error}) — the warehouse picker needs InventoryView.
        </div>
      )}
      {!loading && !error && balances.length === 0 && (
        <p className="muted">No stocked products at this store yet.</p>
      )}
      {shown.map((b) => (
        <div className="list-item" key={b.product_id}>
          <button
            type="button"
            className="btn secondary small"
            onClick={() => {
              onChange(b)
              setQ('')
            }}
          >
            {b.sku} — {b.name} · on hand {fmtQty(b.on_hand)}
          </button>
        </div>
      ))}
    </div>
  )
}
