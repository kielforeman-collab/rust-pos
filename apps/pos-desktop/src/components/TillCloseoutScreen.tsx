// Till close-out — the real end-of-day flow (idea #4):
// float count by denomination, payouts from the till, petty
// cash, close-out with retained float, and the bank deposit
// report, plus close-out history and payout-code management.
//
// The demo-only cash-count mockup totalled denominations and
// closed nothing; this screen wires the real edge API: every
// payout and petty-cash entry nets into the expected cash, and
// closing writes a closeout row the deposit report reads back.

import { useCallback, useEffect, useState } from 'react'
import {
  closeTill,
  createPayoutCode,
  getCashOnHand,
  getCloseoutCsv,
  getCurrentTill,
  getDepositReport,
  getDepositReportCsv,
  getXReport,
  getXReportCsv,
  listCloseouts,
  listPayoutCodes,
  listPayouts,
  listPettyCash,
  recordPayout,
  recordPettyCash,
  setPayoutCodeActive,
} from '../api'
import type {
  BankDepositReport,
  DenominationCount,
  PayoutCode,
  PettyCashEntry,
  TillCloseoutView,
  TillPayoutView,
  TillSession,
} from '../types'
import { cad, fmtMoney } from '../types'
import type { XReport } from '../backofficeTypes'
import { hasAnyPermission, isForbidden, permissionNote } from '../rbac'

/** Canadian till denominations: [value, label, cents]. */
const DENOMINATIONS: [string, string, number][] = [
  ['100', '$100 bill', 10000],
  ['50', '$50 bill', 5000],
  ['20', '$20 bill', 2000],
  ['10', '$10 bill', 1000],
  ['5', '$5 bill', 500],
  ['2', '$2 coin', 200],
  ['1', '$1 coin', 100],
  ['0.25', '$0.25 coin', 25],
  ['0.10', '$0.10 coin', 10],
  ['0.05', '$0.05 coin', 5],
]

function fmtDate(iso: string | null): string {
  if (!iso) return '—'
  return new Date(iso).toLocaleString()
}

function moneyStr(amount: string): string {
  return fmtMoney(cad(amount))
}

function saveCsv(csv: string, filename: string) {
  const url = URL.createObjectURL(new Blob([csv], { type: 'text/csv' }))
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  a.click()
  URL.revokeObjectURL(url)
}

function countedTotal(counts: Record<string, string>): { cents: number; lines: DenominationCount[] } {
  let cents = 0
  const lines: DenominationCount[] = []
  for (const [value, , valueCents] of DENOMINATIONS) {
    const n = parseInt(counts[value] || '0', 10)
    if (Number.isFinite(n) && n > 0) {
      cents += n * valueCents
      lines.push({ denomination: value, count: n })
    }
  }
  return { cents, lines }
}

export default function TillCloseoutScreen({
  userRole,
  onToast,
}: {
  userRole?: string
  onToast: (msg: string) => void
}) {
  // Close-out history / X / deposit reports are ReportView
  // (Manager/Admin); the till itself is PosTillManage, which a
  // Cashier holds — the screen must work without the reports.
  const canReports = hasAnyPermission(userRole, 'ReportView')
  const [till, setTill] = useState<TillSession | null>(null)
  const [cashOnHand, setCashOnHand] = useState<string | null>(null)
  const [codes, setCodes] = useState<PayoutCode[]>([])
  const [payouts, setPayouts] = useState<TillPayoutView[]>([])
  const [petty, setPetty] = useState<PettyCashEntry[]>([])
  const [history, setHistory] = useState<TillCloseoutView[]>([])
  const [selected, setSelected] = useState<TillCloseoutView | null>(null)
  const [deposit, setDeposit] = useState<BankDepositReport | null>(null)
  const [xReport, setXReport] = useState<XReport | null>(null)
  const [counts, setCounts] = useState<Record<string, string>>({})
  const [retained, setRetained] = useState('')
  const [notes, setNotes] = useState('')
  const [payoutCodeId, setPayoutCodeId] = useState('')
  const [payoutAmount, setPayoutAmount] = useState('')
  const [payoutPayee, setPayoutPayee] = useState('')
  const [payoutNote, setPayoutNote] = useState('')
  const [pettyKind, setPettyKind] = useState<'in' | 'out'>('out')
  const [pettyAmount, setPettyAmount] = useState('')
  const [pettyDesc, setPettyDesc] = useState('')
  const [newCode, setNewCode] = useState('')
  const [newCodeDesc, setNewCodeDesc] = useState('')
  const [loading, setLoading] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [historyNote, setHistoryNote] = useState<string | null>(null)

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    // Primary (PosTillManage): current till + payout codes.
    // Secondary (ReportView): close-out history. Loaded
    // separately so a Cashier's 403 on history cannot poison
    // the till screen.
    const [currentRes, codesRes, historyRes] = await Promise.allSettled([
      getCurrentTill(),
      listPayoutCodes(true),
      canReports ? listCloseouts(20) : Promise.resolve(null),
    ])
    try {
      if (currentRes.status === 'rejected') throw currentRes.reason
      const current = currentRes.value
      setTill(current.till)
      const codeList = codesRes.status === 'fulfilled' ? codesRes.value : []
      if (codesRes.status === 'rejected') {
        setError(
          `Payout codes unavailable: ${codesRes.reason instanceof Error ? codesRes.reason.message : String(codesRes.reason)}`,
        )
      }
      setCodes(codeList)
      if (!canReports) {
        setHistory([])
        setHistoryNote(permissionNote('Close-out history and X/deposit reports', 'ReportView'))
      } else if (historyRes.status === 'fulfilled' && historyRes.value) {
        const closeouts = historyRes.value
        setHistory(closeouts)
        setHistoryNote(null)
        setSelected((prev) =>
          prev ? closeouts.find((c) => c.id === prev.id) ?? null : null,
        )
      } else if (historyRes.status === 'rejected') {
        setHistory([])
        setHistoryNote(
          isForbidden(historyRes.reason)
            ? permissionNote('Close-out history', 'ReportView')
            : `Close-out history unavailable: ${historyRes.reason instanceof Error ? historyRes.reason.message : String(historyRes.reason)}`,
        )
      }
      const openTill = current.till
      if (openTill) {
        const [payoutRes, pettyRes, onHandRes] = await Promise.allSettled([
          listPayouts(openTill.id),
          listPettyCash(openTill.id),
          getCashOnHand(openTill.id),
        ])
        if (payoutRes.status === 'fulfilled') setPayouts(payoutRes.value)
        if (pettyRes.status === 'fulfilled') setPetty(pettyRes.value)
        if (onHandRes.status === 'fulfilled') setCashOnHand(onHandRes.value.cash_on_hand.amount)
        const secondaryFailed = [payoutRes, pettyRes, onHandRes].find(
          (r) => r.status === 'rejected',
        )
        if (secondaryFailed && secondaryFailed.status === 'rejected') {
          setError(
            `Some till detail unavailable: ${secondaryFailed.reason instanceof Error ? secondaryFailed.reason.message : String(secondaryFailed.reason)}`,
          )
        }
        setRetained((prev) => prev || openTill.opening_float)
        setPayoutCodeId((prev) => {
          const active = codeList.filter((c) => c.is_active)
          if (prev && active.some((c) => c.id === prev)) return prev
          return active[0]?.id ?? ''
        })
      } else {
        setPayouts([])
        setPetty([])
        setCashOnHand(null)
        setXReport(null)
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [canReports])

  useEffect(() => {
    void load()
  }, [load])

  const { cents: countedCents, lines: denomLines } = countedTotal(counts)
  const countedStr = (countedCents / 100).toFixed(4)
  const retainedCents = Math.round(Number(retained || '0') * 100)
  const depositStr = Number.isFinite(retainedCents)
    ? moneyStr(((countedCents - retainedCents) / 100).toFixed(4))
    : moneyStr(countedStr)

  async function doPayout() {
    if (!till || !payoutCodeId || !payoutAmount || !payoutPayee.trim()) return
    setBusy(true)
    setError(null)
    try {
      await recordPayout(till.id, payoutCodeId, cad(payoutAmount), payoutPayee, payoutNote || undefined)
      setPayoutAmount('')
      setPayoutPayee('')
      setPayoutNote('')
      onToast('Payout recorded.')
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function doPetty() {
    if (!till || !pettyAmount || !pettyDesc.trim()) return
    setBusy(true)
    setError(null)
    try {
      await recordPettyCash(till.id, pettyKind, cad(pettyAmount), pettyDesc)
      setPettyAmount('')
      setPettyDesc('')
      onToast(`Petty cash ${pettyKind === 'in' ? 'in' : 'out'} recorded.`)
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function doClose() {
    if (!till) return
    setBusy(true)
    setError(null)
    try {
      const view = await closeTill(till.id, cad(countedStr), {
        denominations: denomLines,
        retained_float: retained ? cad(retained) : undefined,
        notes: notes.trim() || undefined,
      })
      setSelected(view)
      setDeposit(null)
      setCounts({})
      setNotes('')
      onToast(
        `Till closed — counted ${fmtMoney(view.counted_cash)}, over/short ${fmtMoney(view.over_short)}, deposit ${fmtMoney(view.bank_deposit)}.`,
      )
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function doShowDeposit(view: TillCloseoutView) {
    setSelected(view)
    setError(null)
    try {
      setDeposit(await getDepositReport(view.till_id))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function doXReport() {
    if (!till) return
    setError(null)
    try {
      setXReport(await getXReport(till.id))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function doDownloadCsv(
    name: string,
    fetchCsv: () => Promise<string>,
  ) {
    setError(null)
    try {
      saveCsv(await fetchCsv(), name)
      onToast('CSV downloaded.')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  async function doCreateCode() {
    if (!newCode.trim() || !newCodeDesc.trim()) return
    setBusy(true)
    setError(null)
    try {
      await createPayoutCode(newCode, newCodeDesc)
      setNewCode('')
      setNewCodeDesc('')
      onToast('Payout code added.')
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function doToggleCode(code: PayoutCode) {
    setBusy(true)
    setError(null)
    try {
      await setPayoutCodeActive(code.id, !code.is_active)
      await load()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const activeCodes = codes.filter((c) => c.is_active)
  const payoutTotal = payouts.reduce((sum, p) => sum + Number(p.amount), 0)
  const pettyIn = petty.filter((e) => e.kind === 'in').reduce((sum, e) => sum + Number(e.amount), 0)
  const pettyOut = petty.filter((e) => e.kind === 'out').reduce((sum, e) => sum + Number(e.amount), 0)

  return (
    <section className="screen" aria-label="Till close-out">
      <div className="screen-head">
        <h2>Till close-out</h2>
        <button type="button" className="screen-btn" disabled={loading} onClick={() => void load()}>
          Refresh
        </button>
      </div>
      {error && (
        <div className="error" role="alert">
          {error}
        </div>
      )}
      {loading && <p>Loading…</p>}

      {!till ? (
        <div className="screen-panel">
          <h3>No till open</h3>
          <p>
            Open a till at the counter first — float count, payouts, and petty cash all attach to
            the open till. Closed tills are listed in the history below.
          </p>
        </div>
      ) : (
        <>
          <div className="screen-panel">
            <h3>
              Open till — float {moneyStr(till.opening_float)} · opened {fmtDate(till.opened_at)}
            </h3>
            <p>
              Cash on hand{' '}
              <strong>{cashOnHand === null ? '…' : moneyStr(cashOnHand)}</strong>
              {payouts.length > 0 && <> · payouts {moneyStr(payoutTotal.toFixed(4))}</>}
              {(pettyIn > 0 || pettyOut > 0) && (
                <>
                  {' '}· petty in {moneyStr(pettyIn.toFixed(4))} / out{' '}
                  {moneyStr(pettyOut.toFixed(4))}
                </>
              )}
            </p>
            <div className="screen-form-row">
              {canReports ? (
                <button
                  type="button"
                  className="screen-btn"
                  disabled={busy}
                  onClick={() => void doXReport()}
                >
                  X report (mid-shift read)
                </button>
              ) : (
                <span className="screen-note-inline">
                  X / deposit reports need ReportView (Manager/Admin).
                </span>
              )}
              {xReport && (
                <button
                  type="button"
                  className="screen-btn"
                  onClick={() =>
                    void doDownloadCsv(`x-report-${till.id}.csv`, () =>
                      getXReportCsv(till.id),
                    )
                  }
                >
                  Download X CSV
                </button>
              )}
            </div>
            {xReport && (
              <>
                <p className="screen-note">
                  X read at {fmtDate(xReport.generated_at)} — non-resetting:
                  nothing was closed, reset, or written. Expected cash is the
                  figure the close-out will check the count against.
                </p>
                <table className="screen-table">
                  <tbody>
                    <tr>
                      <td>Sales</td>
                      <td>{xReport.sale_count} · {fmtMoney(xReport.gross_sales)}</td>
                      <td>Subtotal / tax</td>
                      <td className="num">{fmtMoney(xReport.subtotal)} / {fmtMoney(xReport.tax_total)}</td>
                    </tr>
                    <tr>
                      <td>Eco / POS fees</td>
                      <td className="num">{fmtMoney(xReport.eco_fee_total)} / {fmtMoney(xReport.pos_fee_total)}</td>
                      <td>Opening float</td>
                      <td className="num">{fmtMoney(xReport.opening_float)}</td>
                    </tr>
                    <tr>
                      <td>Returns</td>
                      <td>{xReport.return_count} · {fmtMoney(xReport.return_total)}</td>
                      <td>Voids</td>
                      <td>{xReport.void_count} · {fmtMoney(xReport.void_total)}</td>
                    </tr>
                    <tr>
                      <td>Payouts</td>
                      <td>{xReport.payout_count} · {fmtMoney(xReport.total_payouts)}</td>
                      <td>Petty cash in / out</td>
                      <td className="num">{fmtMoney(xReport.total_petty_cash_in)} / {fmtMoney(xReport.total_petty_cash_out)}</td>
                    </tr>
                    <tr>
                      <td><strong>Expected cash</strong></td>
                      <td className="num"><strong>{fmtMoney(xReport.expected_cash)}</strong></td>
                      <td>Cash returns</td>
                      <td className="num">{fmtMoney(xReport.cash_returns)}</td>
                    </tr>
                  </tbody>
                </table>
                <h4>Tenders (signed — returns reduce their tender)</h4>
                {xReport.tenders.length === 0 ? (
                  <p>No tenders recorded yet.</p>
                ) : (
                  <table className="screen-table">
                    <thead>
                      <tr><th>Tender</th><th className="num">Count</th><th className="num">Total</th></tr>
                    </thead>
                    <tbody>
                      {xReport.tenders.map((t) => (
                        <tr key={t.tender}>
                          <td>{t.tender}</td>
                          <td className="num">{t.count}</td>
                          <td className="num">{fmtMoney(t.total)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
              </>
            )}
          </div>

          <div className="screen-split">
            <div className="screen-panel">
              <h3>Float count</h3>
              <p>Count the drawer by denomination — the total below is the counted cash.</p>
              <div className="screen-form-row">
                {DENOMINATIONS.map(([value, label]) => (
                  <label key={value}>
                    {label}
                    <input
                      type="number"
                      min="0"
                      step="1"
                      className="screen-input"
                      value={counts[value] || ''}
                      placeholder="0"
                      onChange={(e) => setCounts((prev) => ({ ...prev, [value]: e.target.value }))}
                    />
                  </label>
                ))}
              </div>
              <p>
                Counted cash: <strong>{moneyStr(countedStr)}</strong>
              </p>
              <div className="screen-form-row">
                <label>
                  Retained float (tomorrow&apos;s float, kept in the drawer)
                  <input
                    type="text"
                    inputMode="decimal"
                    className="screen-input"
                    value={retained}
                    onChange={(e) => setRetained(e.target.value)}
                  />
                </label>
                <label>
                  Notes
                  <input
                    type="text"
                    className="screen-input"
                    value={notes}
                    placeholder="End of day"
                    onChange={(e) => setNotes(e.target.value)}
                  />
                </label>
              </div>
              <button
                type="button"
                className="screen-btn screen-btn-primary"
                disabled={busy || countedCents <= 0}
                onClick={() => void doClose()}
              >
                Close till — deposit {depositStr}
              </button>
            </div>

            <div className="screen-panel">
              <h3>Payouts from the till</h3>
              {payouts.length === 0 ? (
                <p>No payouts recorded on this till.</p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>Code</th>
                      <th>Payee</th>
                      <th>Amount</th>
                    </tr>
                  </thead>
                  <tbody>
                    {payouts.map((p) => (
                      <tr key={p.id}>
                        <td>
                          {p.code} — {p.code_description}
                          {p.note ? <div>{p.note}</div> : null}
                        </td>
                        <td>{p.payee}</td>
                        <td className="num">{moneyStr(p.amount)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <div className="screen-form-row">
                <label>
                  Code
                  <select
                    className="screen-input"
                    value={payoutCodeId}
                    onChange={(e) => setPayoutCodeId(e.target.value)}
                  >
                    {activeCodes.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.code} — {c.description}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  Amount
                  <input
                    type="text"
                    inputMode="decimal"
                    className="screen-input"
                    value={payoutAmount}
                    onChange={(e) => setPayoutAmount(e.target.value)}
                  />
                </label>
                <label>
                  Payee
                  <input
                    type="text"
                    className="screen-input"
                    value={payoutPayee}
                    onChange={(e) => setPayoutPayee(e.target.value)}
                  />
                </label>
                <label>
                  Note
                  <input
                    type="text"
                    className="screen-input"
                    value={payoutNote}
                    onChange={(e) => setPayoutNote(e.target.value)}
                  />
                </label>
              </div>
              <button
                type="button"
                className="screen-btn"
                disabled={busy || !payoutCodeId || !payoutAmount || !payoutPayee.trim()}
                onClick={() => void doPayout()}
              >
                Record payout
              </button>

              <h4>Petty cash</h4>
              {petty.length === 0 ? (
                <p>No petty-cash entries on this till.</p>
              ) : (
                <table className="screen-table">
                  <thead>
                    <tr>
                      <th>Kind</th>
                      <th>Description</th>
                      <th>Amount</th>
                    </tr>
                  </thead>
                  <tbody>
                    {petty.map((e) => (
                      <tr key={e.id}>
                        <td>{e.kind === 'in' ? 'In (top-up)' : 'Out (spend)'}</td>
                        <td>{e.description}</td>
                        <td className="num">{moneyStr(e.amount)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <div className="screen-form-row">
                <label>
                  Kind
                  <select
                    className="screen-input"
                    value={pettyKind}
                    onChange={(e) => setPettyKind(e.target.value as 'in' | 'out')}
                  >
                    <option value="out">Out (spend)</option>
                    <option value="in">In (top-up from safe)</option>
                  </select>
                </label>
                <label>
                  Amount
                  <input
                    type="text"
                    inputMode="decimal"
                    className="screen-input"
                    value={pettyAmount}
                    onChange={(e) => setPettyAmount(e.target.value)}
                  />
                </label>
                <label>
                  Description
                  <input
                    type="text"
                    className="screen-input"
                    value={pettyDesc}
                    onChange={(e) => setPettyDesc(e.target.value)}
                  />
                </label>
              </div>
              <button
                type="button"
                className="screen-btn"
                disabled={busy || !pettyAmount || !pettyDesc.trim()}
                onClick={() => void doPetty()}
              >
                Record petty cash
              </button>
            </div>
          </div>
        </>
      )}

      {selected && (
        <div className="screen-panel">
          <h3>
            Close-out — {fmtDate(selected.closed_at)}
            {deposit ? ' · bank deposit report' : ''}
          </h3>
          <table className="screen-table">
            <tbody>
              <tr>
                <td>Gross sales</td>
                <td className="num">{fmtMoney(selected.gross_sales)}</td>
                <td>Cash sales</td>
                <td className="num">{fmtMoney(selected.cash_sales)}</td>
              </tr>
              <tr>
                <td>Card sales</td>
                <td className="num">{fmtMoney(selected.card_sales)}</td>
                <td>Charge sales</td>
                <td className="num">{fmtMoney(selected.charge_sales)}</td>
              </tr>
              <tr>
                <td>Cash returns</td>
                <td className="num">{fmtMoney(selected.cash_returns)}</td>
                <td>Payouts</td>
                <td className="num">{fmtMoney(selected.total_payouts)}</td>
              </tr>
              <tr>
                <td>Petty cash in / out</td>
                <td>
                  {fmtMoney(selected.total_petty_cash_in)} /{' '}
                  {fmtMoney(selected.total_petty_cash_out)}
                </td>
                <td>Expected cash</td>
                <td className="num">{fmtMoney(selected.expected_cash)}</td>
              </tr>
              <tr>
                <td>Counted cash</td>
                <td className="num">{fmtMoney(selected.counted_cash)}</td>
                <td>Over / short</td>
                <td className="num">{fmtMoney(selected.over_short)}</td>
              </tr>
              <tr>
                <td>Retained float</td>
                <td className="num">{fmtMoney(selected.retained_float)}</td>
                <td>
                  <strong>Bank deposit</strong>
                </td>
                <td>
                  <strong>{fmtMoney(selected.bank_deposit)}</strong>
                </td>
              </tr>
            </tbody>
          </table>
          {selected.notes && <p>Notes: {selected.notes}</p>}
          {selected.denominations.length > 0 && (
            <p>
              Counted as:{' '}
              {selected.denominations
                .map((d) => `${d.count} × $${d.denomination}`)
                .join(', ')}
            </p>
          )}
          {deposit && deposit.payouts_by_code.length > 0 && (
            <p>
              Payouts by code:{' '}
              {deposit.payouts_by_code
                .map((p) => `${p.code} ${p.count}× ${fmtMoney(p.total)}`)
                .join('; ')}
            </p>
          )}
          <div className="screen-form-row">
            <button
              type="button"
              className="screen-btn"
              onClick={() =>
                void doDownloadCsv(`closeout-z-${selected.till_id}.csv`, () =>
                  getCloseoutCsv(selected.till_id),
                )
              }
            >
              Download Z / close-out CSV
            </button>
            <button
              type="button"
              className="screen-btn"
              onClick={() =>
                void doDownloadCsv(`deposit-${selected.till_id}.csv`, () =>
                  getDepositReportCsv(selected.till_id),
                )
              }
            >
              Download deposit CSV
            </button>
            <button
              type="button"
              className="screen-btn"
              onClick={() => {
                setSelected(null)
                setDeposit(null)
              }}
            >
              Dismiss
            </button>
          </div>
        </div>
      )}

      <div className="screen-panel">
        <h3>Close-out history</h3>
        {historyNote ? (
          <p className="screen-note">{historyNote}</p>
        ) : history.length === 0 ? (
          <p>No tills closed yet.</p>
        ) : (
          <table className="screen-table">
            <thead>
              <tr>
                <th>Closed</th>
                <th>Expected</th>
                <th>Counted</th>
                <th>Over / short</th>
                <th>Deposit</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {history.map((c) => (
                <tr key={c.id}>
                  <td>{fmtDate(c.closed_at)}</td>
                  <td className="num">{fmtMoney(c.expected_cash)}</td>
                  <td className="num">{fmtMoney(c.counted_cash)}</td>
                  <td className="num">{fmtMoney(c.over_short)}</td>
                  <td className="num">{fmtMoney(c.bank_deposit)}</td>
                  <td>
                    <button
                      type="button"
                      className="screen-btn"
                      onClick={() => void doShowDeposit(c)}
                    >
                      Deposit report
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="screen-panel">
        <h3>Payout codes</h3>
        <table className="screen-table">
          <thead>
            <tr>
              <th>Code</th>
              <th>Description</th>
              <th>Active</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {codes.map((c) => (
              <tr key={c.id}>
                <td>{c.code}</td>
                <td>{c.description}</td>
                <td>{c.is_active ? 'Yes' : 'No'}</td>
                <td>
                  <button
                    type="button"
                    className="screen-btn"
                    disabled={busy}
                    onClick={() => void doToggleCode(c)}
                  >
                    {c.is_active ? 'Deactivate' : 'Activate'}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="screen-form-row">
          <label>
            New code
            <input
              type="text"
              className="screen-input"
              value={newCode}
              placeholder="COURIER"
              onChange={(e) => setNewCode(e.target.value)}
            />
          </label>
          <label>
            Description
            <input
              type="text"
              className="screen-input"
              value={newCodeDesc}
              placeholder="Same-day courier"
              onChange={(e) => setNewCodeDesc(e.target.value)}
            />
          </label>
        </div>
        <button
          type="button"
          className="screen-btn"
          disabled={busy || !newCode.trim() || !newCodeDesc.trim()}
          onClick={() => void doCreateCode()}
        >
          Add payout code
        </button>
      </div>
    </section>
  )
}
