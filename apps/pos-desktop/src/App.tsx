import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react'
import {
  applicableItemPrompts,
  checkout,
  closeTill,
  getAccountTheme,
  getCustomerSummary,
  getInvoice,
  getTransaction,
  getPriceLevels,
  getStatus,
  isTauri,
  lastReceiptText,
  listHolds,
  listReturnReasonCodes,
  lookupDiscountCard,
  listSalespeople,
  openTill,
  parkHold,
  pricePreview,
  providerSwitchable,
  recordLayaway,
  recordQuote,
  recordReturn,
  resumeHold,
  saveAccountTheme,
  scanBarcode,
  searchProducts,
  setProvider,
  syncRun,
  syncState,
  voidTransaction,
} from './api'
import {
  canPriceOverride,
  canVoid,
  getSession,
  logout,
  restoreTauriSession,
  type AuthSession,
} from './auth'
import Login from './Login'
import OverridePrompt from './OverridePrompt'
import HistoryModal from './components/HistoryModal'
import InvoiceView from './components/InvoiceView'
const AccountsScreen = lazy(() => import('./components/AccountsScreen'))
const AdminScreen = lazy(() => import('./components/AdminScreen'))
const CountsScreen = lazy(() => import('./components/CountsScreen'))
const CrmScreen = lazy(() => import('./components/CrmScreen'))
const CommissionScreen = lazy(() => import('./components/CommissionScreen'))
import CustomerFormModal from './components/CustomerFormModal'
const DashboardsScreen = lazy(() => import('./components/DashboardsScreen'))
const DeliveriesScreen = lazy(() => import('./components/DeliveriesScreen'))
const FulfilmentQueueScreen = lazy(() => import('./components/FulfilmentQueueScreen'))
const LabelsScreen = lazy(() => import('./components/LabelsScreen'))
const InvoiceHistoryScreen = lazy(() => import('./components/InvoiceHistoryScreen'))
const OrderDepositsScreen = lazy(() => import('./components/OrderDepositsScreen'))
const OrdersScreen = lazy(() => import('./components/OrdersScreen'))
const PriceListMatrixScreen = lazy(() => import('./components/PriceListMatrixScreen'))
const ProductsScreen = lazy(() => import('./components/ProductsScreen'))
const ReportsScreen = lazy(() => import('./components/ReportsScreen'))
const SchedulingScreen = lazy(() => import('./components/SchedulingScreen'))
const SyncScreen = lazy(() => import('./components/SyncScreen'))
const TillCloseoutScreen = lazy(() => import('./components/TillCloseoutScreen'))
const TransfersScreen = lazy(() => import('./components/TransfersScreen'))
const VendorsScreen = lazy(() => import('./components/VendorsScreen'))
import PaymentModal from './components/PaymentModal'
import ProductSearch from './components/ProductSearch'
import Sidebar, { visibleNavItems } from './components/Sidebar'
import type { InvoiceSearchRow } from './types'
import Ticket from './components/Ticket'
import TillPanel, { type FulfilmentMode } from './components/TillPanel'
import TintModal from './components/TintModal'
import ItemPromptModal from './components/ItemPromptModal'
import TopBar from './components/TopBar'
import StoreSetupPrompt from './components/StoreSetupPrompt'
import { useTheme } from '../../shared-themes/themes'
import { isUnconfiguredStore, loadStoreCurrency, setStoreCurrency } from './storeCurrency'
import { listCustomerJobs, type CustomerJob } from './jobsApi'
import type { StoreSettingsResponse } from './backofficeTypes'
import { parseScannerInput } from './scan'
import type {
  ApplicableItemPrompt,
  ArCustomerSummary,
  CartLine,
  CartPromptAnswer,
  CompletedSale,
  CustomerSearchResult,
  InvoiceData,
  Money,
  PriceLevel,
  PricePreview,
  ProductSearchResult,
  ReturnReasonCode,
  SaleInput,
  Salesperson,
  SaleLineInput,
  SaleSignatureInput,
  ShipToAddress,
  SyncState,
  TenderInput,
  TenderKind,
  TenderRow,
  TintInfo,
  ZReport,
} from './types'
import {
  TENDER_LABELS,
  addDecimals,
  cmpDecimal,
  discountedPrice,
  fmtMoney,
  mulDecimals,
  sizeLabelForVolume,
  cad,
} from './types'

/**
 * Quick-pick chips — REAL SKUs + REAL list prices, verified against
 * price book 10005510 (EXCEL sheet, effective July 17, 2026).
 * NOTE: the chip prices were originally the MSRP column ($97.99 etc.);
 * the List Price column is what is used here, per the brief.
 * NET is the dealer's cost and backs the below-cost gate.
 */
const RETAIL_LEVEL: PriceLevel = { id: 'retail', code: 'retail', name: 'Retail', discount_pct: '0' }
const DELIVERY_FEE = '25.00'
const SALE_NUMBER_FALLBACK = 'NEW SALE'

let keySeq = 0
const nextKey = () => `k${++keySeq}`

interface LineSnapshot {
  product_id: string
  sku: string
  description: string
  qty: string
  uom: string
  unit_price: string
  unit_cost: string
  discPct: string
  discReason?: string
  sizeLabel?: string
  containerVolumeMl?: number | null
  tint?: TintInfo | null
  promptAnswers?: CartPromptAnswer[]
}

function syntheticProductId(sku: string): string {
  return `00000000-0000-7000-8000-${sku.slice(0, 12).padEnd(12, '0')}`
}

function cartToSaleInput(
  lines: CartLine[],
  tenders: TenderRow[],
  customerId: string,
  poNumber: string,
  opts: {
    priceLevelId?: string | null
    jobName?: string | null
    jobId?: string | null
    salespersonId?: string | null
    signature?: SaleSignatureInput | null
    fulfilmentMode?: FulfilmentMode
    requiredBy?: string
    shipTo?: ShipToAddress
    discountCardNumber?: string | null
    priceOverrideApproverId?: string | null
    priceOverrideToken?: string | null
  },
): SaleInput {
  return {
    customer_id: customerId.trim() || null,
    job_id: opts.jobId ?? null,
    lines: lines.map(
      (l): SaleLineInput => ({
        product_id: l.product_id,
        sku: l.sku,
        description: l.description,
        qty: l.qty,
        uom: l.uom,
        // Slice 22 parity with the egui till: a manual discount
        // sends list in unit_price/list_unit_price, the exact
        // discounted price as manual_unit_price (the final price
        // — level/contract/promo/card do not stack on it), the
        // discount % and the clerk's reason. Before slice 22 the
        // discount was folded into unit_price and pricing could
        // reduce it further; the exception now records
        // original/edited/final + reason + approver identically
        // on both tills. Shared by checkout, preview, holds,
        // quotes and layaways — only a completed sale (or
        // layaway payoff) records an exception.
        unit_price: cad(l.unit_price),
        unit_cost: cad(l.unit_cost),
        list_unit_price: Number(l.discPct) > 0 ? cad(l.unit_price) : null,
        manual_discount_pct: Number(l.discPct) > 0 ? l.discPct : null,
        manual_discount_reason:
          Number(l.discPct) > 0 ? l.discReason?.trim() || null : null,
        manual_unit_price:
          Number(l.discPct) > 0
            ? cad(discountedPrice(l.unit_price, l.discPct))
            : null,
        // Item-prompt answers (#28) ride every SaleInput
        // this builder makes — checkout enforces required
        // prompts, holds/quotes carry the answers along.
        prompt_answers: (l.promptAnswers ?? []).map((a) => ({
          prompt_id: a.prompt_id,
          answer: a.answer,
        })),
      }),
    ),
    tenders: tenders.map(
      (t): TenderInput => ({
        kind: t.kind,
        amount: t.amount.trim() === '' ? null : cad(t.amount),
      }),
    ),
    po_number: poNumber.trim() || null,
    price_level_id: opts.priceLevelId ?? null,
    job_name: opts.jobName?.trim() || null,
    salesperson_id: opts.salespersonId ?? null,
    signature: opts.signature ?? null,
    fulfilment_mode: opts.fulfilmentMode ?? null,
    required_by:
      opts.fulfilmentMode && opts.fulfilmentMode !== 'take_now'
        ? opts.requiredBy?.trim() || null
        : null,
    ship_to:
      opts.fulfilmentMode === 'delivery' &&
      opts.shipTo &&
      Object.values(opts.shipTo).some((v) => v?.trim())
        ? opts.shipTo
        : null,
    discount_card_number: opts.discountCardNumber?.trim() || null,
    price_override_approver_id: opts.priceOverrideApproverId ?? null,
    price_override_token: opts.priceOverrideToken ?? null,
  }
}

/** Fallback invoice built from the just-completed sale when the
 * invoice endpoint is not implemented yet. GST/PST split is unknown
 * here, so the single tax total is shown as GST and PST $0.00 —
 * the server invoice endpoint is the authoritative source. */
function fallbackInvoice(
  sale: CompletedSale,
  lines: CartLine[],
  tenders: TenderRow[],
  customer: CustomerSearchResult | null,
  summary: ArCustomerSummary | null,
  fulfilment: FulfilmentMode,
  deliveryFee: string,
  saleNote: string,
  clerk: string,
  jobName: string,
  requiredBy?: string,
  shipTo?: ShipToAddress,
  storeName?: string,
): InvoiceData {
  const zero = cad('0.0000')
  const discounts = lines.reduce((acc, l) => {
    const perUnit = addDecimals(l.unit_price, `-${discountedPrice(l.unit_price, l.discPct)}`)
    return addDecimals(acc, mulDecimals(perUnit, l.qty || '0'))
  }, '0.0000')
  const chargeTender = tenders.find((t) => t.kind === 'ChargeAccount')
  const charge =
    chargeTender && summary
      ? {
          previous_balance: summary.balance,
          charged: cad(chargeTender.amount || '0.0000'),
          new_balance: cad(addDecimals(summary.balance.amount, chargeTender.amount || '0.0000')),
          credit_limit: summary.credit_limit,
          available_credit: cad(
            addDecimals(
              summary.credit_limit.amount,
              `-${addDecimals(summary.balance.amount, chargeTender.amount || '0.0000')}`,
            ),
          ),
        }
      : null
  const cashTender = tenders.find((t) => t.kind === 'Cash')
  return {
    store_name: storeName?.trim() || 'Rust POS',
    doc_number: sale.doc_number,
    created_at: new Date().toISOString(),
    customer: customer
      ? {
          name:
            customer.company_name ||
            [customer.first_name, customer.last_name].filter(Boolean).join(' ') ||
            customer.account_number,
          account_number: customer.account_number,
          email: customer.email,
        }
      : null,
    job_name: jobName.trim() || null,
    po_number: null,
    fulfilment_mode:
      fulfilment === 'delivery' ? 'Delivery' : fulfilment === 'will_call' ? 'Will call' : 'Take now',
    required_by: requiredBy?.trim() || null,
    ship_to:
      shipTo && Object.values(shipTo).some((v) => v?.trim()) ? shipTo : null,
    ship_to_source: shipTo?.address_line1?.trim() ? 'temp' : null,
    clerk,
    terms: customer?.payment_terms ?? null,
    note: saleNote.trim() || null,
    lines: lines.map((l) => ({
      sku: l.sku,
      description: l.description,
      qty: l.qty,
      uom: l.uom,
      unit_price: cad(l.unit_price),
      disc_pct: l.discPct,
      amount: cad(mulDecimals(discountedPrice(l.unit_price, l.discPct), l.qty || '0')),
      size_label: l.sizeLabel ?? null,
      prompt_answers: (l.promptAnswers ?? []).map((a) => ({
        prompt_id: a.prompt_id,
        group_name: a.group_name ?? null,
        text: a.text ?? '',
        required: a.required ?? false,
        answer: a.answer,
      })),
      tint: l.tint
        ? `TINT: ${l.tint.colorName} ${l.tint.colorCode} · ${l.tint.base} · Formula: ${l.tint.formula
            .map((f) => {
              const parts: string[] = []
              if (Number(f.oz) > 0 || !f.shots) parts.push(`${f.oz} oz`)
              if (f.shots && f.shots > 0) parts.push(`${f.shots} shots`)
              return `${f.code} ${parts.join(' ')}`
            })
            .join(', ')}`
        : null,
    })),
    discount_card:
      sale.discount_card_applied && sale.discount_card_number
        ? {
            number: sale.discount_card_number,
            name: sale.discount_card_name ?? null,
            discount_pct: sale.discount_card_pct ?? '0',
            label: `${sale.discount_card_name ? `${sale.discount_card_name} (${sale.discount_card_number}` : `Discount card ${sale.discount_card_number}`}, ${Number(sale.discount_card_pct ?? 0)}% off${sale.discount_card_name ? ')' : ''}`,
          }
        : null,
    tenders: tenders.map((t) => ({
      kind: t.kind,
      amount: cad(t.amount || '0.0000'),
      tendered: t.tendered ? cad(t.tendered) : null,
      change: t.kind === 'Cash' && t.tendered ? cad(sale.change_due.amount) : null,
    })),
    totals: {
      subtotal: sale.subtotal,
      discounts: cad(discounts),
      eco_fee_total: sale.eco_fee_total,
      delivery: cad(fulfilment === 'delivery' ? deliveryFee : '0.0000'),
      gst: sale.tax_total,
      pst: zero,
      grand_total: sale.grand_total,
      change_due: sale.change_due,
      charge,
    },
  }
}

export default function App() {
  // Phase 7: no session → login screen. The session is restored from
  // localStorage on reload; a 401 from any API call clears it (see
  // api.ts) and the 'rust-pos-unauthorized' listener below returns
  // here.
  const [session, setSession] = useState<AuthSession | null>(() => getSession())
  // Native Tauri: true once the OS-keychain restore attempt has
  // settled (post-v1.3.0 roadmap item 3). Browser mode starts
  // true — there is no keychain to restore from. Authenticated
  // fetches wait for this so a restart does not 401 before the
  // restored token lands in memory.
  const [keychainRestored, setKeychainRestored] = useState(!isTauri)
  const [switching, setSwitching] = useState(false)
  const [overrideRequest, setOverrideRequest] = useState<{
    reason: 'void' | 'price_override'
    label: string
  } | null>(null)
  const [pendingEntry, setPendingEntry] = useState<LineSnapshot | null>(null)
  // Slice 22 + audit S2: manager who PIN-approved a below-cost
  // manual discount plus the single-use token minted for this
  // session; presented on the sale and consumed atomically.
  // Memory only; cleared after checkout/layaway.
  const [priceApproverId, setPriceApproverId] = useState<string | null>(null)
  const [priceOverrideToken, setPriceOverrideToken] = useState<string | null>(null)
  const [pendingCheckout, setPendingCheckout] = useState<{
    tenders: TenderRow[]
    signature?: SaleSignatureInput | null
  } | null>(null)
  const [pendingLayaway, setPendingLayaway] = useState(false)
  const [storeName, setStoreName] = useState('Rust POS')
  const [storeId, setStoreId] = useState<string | null>(null)
  // First-run store setup: the store row fetched after login, shown
  // as a prompt only while it still looks unconfigured. Dismissed
  // for the session via `storeSetupDismissed`.
  const [storeSetup, setStoreSetup] = useState<StoreSettingsResponse | null>(null)
  const [storeSetupDismissed, setStoreSetupDismissed] = useState(false)
  const [provider, setProviderState] = useState('mock')
  const [sync, setSync] = useState<SyncState | null>(null)
  const [tillId, setTillId] = useState<string | null>(null)
  const [openingFloat, setOpeningFloat] = useState('150.0000')
  const [countedCash, setCountedCash] = useState('')
  const [zReport, setZReport] = useState<ZReport | null>(null)

  const [lines, setLines] = useState<CartLine[]>([])
  const [preview, setPreview] = useState<PricePreview | null>(null)
  const [customer, setCustomer] = useState<CustomerSearchResult | null>(null)
  const [customerSummary, setCustomerSummary] = useState<ArCustomerSummary | null>(null)
  const [customerFormMode, setCustomerFormMode] = useState<'create' | 'edit' | null>(null)
  const [poNumber, setPoNumber] = useState('')
  const [jobName, setJobName] = useState('')
  // Contractor job sub-ledger: jobs for the selected customer and
  // the job this ticket is attached to (`null` = account level).
  const [jobs, setJobs] = useState<CustomerJob[]>([])
  const [jobId, setJobId] = useState<string | null>(null)
  const [fulfilment, setFulfilment] = useState<FulfilmentMode>('take_now')
  const [requiredBy, setRequiredBy] = useState('')
  const [shipTo, setShipTo] = useState<ShipToAddress>({})
  const [deliveryFee, setDeliveryFee] = useState('0.00')
  const [saleNote, setSaleNote] = useState('')
  const [internalNote, setInternalNote] = useState('')
  const [priceLevels, setPriceLevels] = useState<PriceLevel[]>([RETAIL_LEVEL])
  const [priceLevelId, setPriceLevelId] = useState('retail')
  const [emailInvoices, setEmailInvoices] = useState(false)

  const [entry, setEntry] = useState({ sku: '', description: '', qty: '1', unit_price: '', unit_cost: '' })
  const [searchText, setSearchText] = useState('')
  const [entryQty, setEntryQty] = useState('1')
  const [lastSale, setLastSale] = useState<CompletedSale | null>(null)
  const [completedSales, setCompletedSales] = useState<CompletedSale[]>([])
  const [voidedSales, setVoidedSales] = useState<CompletedSale[]>([])
  const [receiptText, setReceiptText] = useState<string | null>(null)
  const [holds, setHolds] = useState<string[]>([])
  const [notice, setNotice] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  const [txnTab, setTxnTab] = useState<'sale' | 'held' | 'completed' | 'voided'>('sale')
  const [activeNav, setActiveNav] = useState('Transactions')
  const [salespeople, setSalespeople] = useState<Salesperson[]>([])
  const [salespersonId, setSalespersonId] = useState('')
  const [paymentOpen, setPaymentOpen] = useState(false)
  const [historyOpen, setHistoryOpen] = useState(false)
  const [invoice, setInvoice] = useState<{ data: InvoiceData; reprint: boolean } | null>(null)
  const [tintTarget, setTintTarget] = useState<CartLine | null>(null)
  // Discount card (#15): typed/scanned number vs the applied
  // number sent with the sale (applied only after the server
  // validates it, so a partial number never breaks preview).
  const [discountCardInput, setDiscountCardInput] = useState('')
  const [appliedDiscountCard, setAppliedDiscountCard] = useState<string | null>(null)
  // Item prompts (#28): the line whose modal is open.
  const [promptTarget, setPromptTarget] = useState<{
    key: string
    description: string
    prompts: ApplicableItemPrompt[]
  } | null>(null)

  const [returnTxId, setReturnTxId] = useState('')
  const [returnSku, setReturnSku] = useState('')
  const [returnQty, setReturnQty] = useState('1')
  // Return prefilled from Invoice history: the original sale's
  // doc number + lines (qty editable, capped at the sold qty by
  // the server), so nobody types a transaction UUID at the till.
  const [returnDoc, setReturnDoc] = useState<string | null>(null)
  const [returnLines, setReturnLines] = useState<
    { product_id: string; sku: string; description: string; qty: string; soldQty: string }[]
  >([])
  const [returnOpen, setReturnOpen] = useState(false)
  // Return reason pick (Wave 7 #27): required — the Record
  // return button stays disabled until one is chosen, and the
  // server rejects a missing/retired code.
  const [returnReasonCodes, setReturnReasonCodes] = useState<ReturnReasonCode[]>([])
  const [returnReasonCodeId, setReturnReasonCodeId] = useState('')

  useEffect(() => {
    if (!session) return
    listReturnReasonCodes()
      .then(setReturnReasonCodes)
      .catch(() => setReturnReasonCodes([]))
  }, [session])
  // A role that cannot open the current screen (e.g. Warehouse
  // landing on Transactions) is moved to its first visible
  // section instead of a register that only 403s.
  useEffect(() => {
    if (!session) return
    const visible = visibleNavItems(session.user.role)
    if (visible.length > 0 && !visible.includes(activeNav)) {
      setActiveNav(visible[0])
    }
  }, [session, activeNav])

  const [layawayDeposit, setLayawayDeposit] = useState('')
  const [layawayKind, setLayawayKind] = useState<TenderKind>('Cash')

  // The account's saved theme pick (if any) wins over the local
  // choice, so the theme follows the account to another till;
  // accountKey is the user id, so a counter-switch reloads it.
  const theme = useTheme(
    session
      ? {
          account: { load: getAccountTheme, save: saveAccountTheme },
          accountKey: session.user.id,
        }
      : undefined,
  )
  const searchRef = useRef<HTMLInputElement>(null)

  const clerkName = session?.user.display_name ?? session?.user.email ?? 'Counter staff'
  const customerId = customer?.id ?? ''

  const refreshStatus = useCallback(async () => {
    try {
      const status = await getStatus()
      setStoreName(status.store_name)
      setStoreId(status.store_id)
      if (status.currency) setStoreCurrency(status.currency)
      setProviderState(status.provider)
      const state = await syncState()
      setSync(state)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }, [])

  // Native Tauri only: restore the session token from the OS
  // keychain before any authenticated fetch runs, so a restart
  // does not force a fresh sign-in while the session is still
  // live (post-v1.3.0 roadmap item 3). The session effect below
  // waits on `keychainRestored`.
  useEffect(() => {
    if (keychainRestored) return
    let cancelled = false
    void restoreTauriSession().then(() => {
      if (!cancelled) setKeychainRestored(true)
    })
    return () => {
      cancelled = true
    }
  }, [keychainRestored])

  useEffect(() => {
    if (!session) return
    if (!keychainRestored) return
    refreshStatus()
    // Live store currency + first-run setup: GET /admin/store caches
    // the row's currency for every `cad()` call, and an Admin signing
    // into an unconfigured store gets the setup prompt. A role
    // without SyncIngest (Cashier) gets a 403 here — the 'Cad'
    // default stands and no prompt is shown.
    void loadStoreCurrency()
      .then((resp) => {
        setStoreName(resp.store.name)
        if (session.user.role === 'Admin' && isUnconfiguredStore(resp.store)) {
          setStoreSetup(resp)
        }
      })
      .catch(() => {})
    // The till's rep picker: active reps only. A failed load
    // leaves the picker hidden; the server still defaults the sale
    // to the signed-in cashier's linked rep row.
    void listSalespeople()
      .then(setSalespeople)
      .catch(() => {})
    void getPriceLevels().then((levels) => {
      if (levels.length > 0) {
        setPriceLevels(levels)
        if (!levels.some((l) => l.id === priceLevelId)) {
          const retail = levels.find((l) => l.code === 'retail') ?? levels[0]
          setPriceLevelId(retail.id)
        }
      }
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [refreshStatus, session, keychainRestored])

  useEffect(() => {
    const onUnauthorized = () => {
      setSession(null)
      setError('Session expired — sign in again.')
    }
    window.addEventListener('rust-pos-unauthorized', onUnauthorized)
    return () => window.removeEventListener('rust-pos-unauthorized', onUnauthorized)
  }, [])

  // Live totals: preview with no tenders (surcharge is computed at
  // charge time from the selected tenders; the server is authoritative).
  // The preview reflects the customer, price level and job, so a price
  // level change re-prices the ticket server-side.
  useEffect(() => {
    if (!session) return
    if (lines.length === 0) {
      setPreview(null)
      return
    }
    const handle = setTimeout(() => {
      const input = cartToSaleInput(lines, [], customerId, poNumber, {
        priceLevelId, jobName, jobId, salespersonId,
        discountCardNumber: appliedDiscountCard,
      })
      pricePreview(input)
        .then(setPreview)
        .catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)))
    }, 250)
    return () => clearTimeout(handle)
  }, [lines, session, customerId, poNumber, priceLevelId, jobName, jobId, appliedDiscountCard])

  const say = (msg: string) => {
    setNotice(msg)
    setError(null)
  }
  const fail = (e: unknown) => {
    setError(e instanceof Error ? e.message : String(e))
    setNotice(null)
  }

  function saleInput(
    tenders: TenderRow[],
    signature?: SaleSignatureInput | null,
    approverId?: string | null,
    overrideToken?: string | null,
  ): SaleInput {
    return cartToSaleInput(lines, tenders, customerId, poNumber, {
      priceLevelId, jobName, jobId, salespersonId, signature,
      fulfilmentMode: fulfilment, requiredBy, shipTo,
      discountCardNumber: appliedDiscountCard,
      // Only checkout/layaway present approver + token;
      // holds/quotes/preview omit both (approval is re-verified
      // when money moves; the token is single-use, 5 minutes).
      priceOverrideApproverId: approverId ?? null,
      priceOverrideToken: overrideToken ?? null,
    })
  }

  /** Slice 22: a manual discount needs a reason (egui parity).
   * Returns the offending line, or null when all are labelled. */
  function discountMissingReason(): CartLine | null {
    return (
      lines.find((l) => Number(l.discPct) > 0 && !l.discReason?.trim()) ??
      null
    )
  }

  /** Discounted lines priced below their entered cost. The edge
   * checks max(entered, stored) cost and is authoritative;
   * this only decides when to ask for the manager PIN first. */
  function belowCostDiscountLines(): CartLine[] {
    return lines.filter(
      (l) =>
        Number(l.discPct) > 0 &&
        cmpDecimal(discountedPrice(l.unit_price, l.discPct), l.unit_cost) < 0,
    )
  }

  /** Gate shared by checkout + layaway: reason required, and a
   * below-cost manual discount needs PosPriceOverride or a
   * PIN-verified approver. Returns true when the caller may
   * proceed; false after setting the error / opening the PIN
   * prompt (the pending action resumes on verify). */
  function priceGate(pending: 'checkout' | 'layaway'): boolean {
    const missing = discountMissingReason()
    if (missing) {
      setError(
        `Discount on ${missing.description} needs a reason — type it under the line.`,
      )
      return false
    }
    const below = belowCostDiscountLines()
    if (
      below.length > 0 &&
      !priceApproverId &&
      !canPriceOverride(session?.user.role ?? '')
    ) {
      if (pending === 'checkout') {
        // tenders/signature stashed by doCheckout before calling
      } else {
        setPendingLayaway(true)
      }
      setOverrideRequest({
        reason: 'price_override',
        label: `Manual discount prices ${below
          .map((l) => l.description)
          .join(', ')} below cost. A manager must verify the override with their PIN.`,
      })
      return false
    }
    return true
  }

  function addSnapshot(snapshot: LineSnapshot): { key: string; isNew: boolean } {
    const existing = lines.find(
      (l) =>
        l.product_id === snapshot.product_id &&
        l.discPct === snapshot.discPct &&
        (l.discReason ?? '') === (snapshot.discReason ?? '') &&
        JSON.stringify(l.tint ?? null) === JSON.stringify(snapshot.tint ?? null) &&
        JSON.stringify(l.promptAnswers ?? []) ===
          JSON.stringify(snapshot.promptAnswers ?? []),
    )
    if (existing) {
      setLines((prev) =>
        prev.map((l) =>
          l.key === existing.key ? { ...l, qty: String(Number(l.qty) + Number(snapshot.qty)) } : l,
        ),
      )
      return { key: existing.key, isNew: false }
    }
    const key = nextKey()
    setLines((prev) => [...prev, { key, ...snapshot }])
    return { key, isNew: true }
  }

  /** Item prompts (#28): a newly added line with applicable
   * prompts opens the modal. Merged lines (qty bump on an
   * existing line) are not re-prompted — their answers, or
   * the earlier optional skip, stand. A failed lookup never
   * blocks adding; checkout still enforces required
   * prompts server-side. */
  function maybePromptForLine(snapshot: LineSnapshot, added: { key: string; isNew: boolean }) {
    if (!added.isNew) return
    if ((snapshot.promptAnswers ?? []).length > 0) return
    void applicableItemPrompts(snapshot.product_id)
      .then((prompts) => {
        if (prompts.length > 0) {
          setPromptTarget({
            key: added.key,
            description: snapshot.description,
            prompts,
          })
        }
      })
      .catch(() => {})
  }

  function addSnapshotWithPrompts(snapshot: LineSnapshot) {
    maybePromptForLine(snapshot, addSnapshot(snapshot))
  }

  /** Below-cost gate, preserved: a line priced below its unit cost
   * needs a manager override unless the signer already holds it. */
  function maybeAddSnapshot(snapshot: LineSnapshot) {
    if (
      Number(snapshot.unit_cost) > 0 &&
      Number(snapshot.unit_price) < Number(snapshot.unit_cost) &&
      !canPriceOverride(session?.user.role ?? '')
    ) {
      setPendingEntry(snapshot)
      setOverrideRequest({
        reason: 'price_override',
        label: `Price ${snapshot.unit_price} for ${snapshot.description} is below cost ${snapshot.unit_cost}. A manager must verify the override with their PIN.`,
      })
      return
    }
    addSnapshotWithPrompts(snapshot)
  }

  function snapshotFromProduct(p: ProductSearchResult, qty: string): LineSnapshot {
    return {
      product_id: p.product_id,
      sku: p.sku,
      description: p.name,
      qty,
      uom: p.base_uom,
      unit_price: p.list_price,
      unit_cost: p.standard_cost,
      discPct: '0',
      sizeLabel: sizeLabelForVolume(p.container_volume_ml, p.base_uom),
      containerVolumeMl: p.container_volume_ml,
      tint: null,
    }
  }

  function addSearchProduct(p: ProductSearchResult, qty = '1') {
    maybeAddSnapshot(snapshotFromProduct(p, qty))
  }

  async function resolveScanText(raw: string) {
    const parsed = parseScannerInput(raw)
    if (!parsed) return
    try {
      const result = await scanBarcode(raw)
      const code = result.barcode
      let found = await searchProducts({ barcode: code, limit: 1 })
      if (found.length === 0) found = await searchProducts({ sku: code, limit: 1 })
      if (found.length === 0) throw new Error(`Unknown barcode / SKU: ${code}`)
      addSearchProduct(found[0], String(parsed.qty))
    } catch (e) {
      fail(e)
    }
    searchRef.current?.focus()
  }

  function doAddEntry() {
    const sku = entry.sku.trim()
    if (!sku || !entry.description.trim() || !entry.unit_price) {
      setError('SKU, description and unit price are required to add a line.')
      return
    }
    const snapshot: LineSnapshot = {
      product_id: syntheticProductId(sku),
      sku,
      description: entry.description.trim(),
      qty: entry.qty || '1',
      uom: 'ea',
      unit_price: entry.unit_price,
      unit_cost: entry.unit_cost || '0.0000',
      discPct: '0',
      tint: null,
    }
    maybeAddSnapshot(snapshot)
    setEntry({ sku: '', description: '', qty: '1', unit_price: '', unit_cost: '' })
  }

  async function doCheckout(
    tenders: TenderRow[],
    signature?: SaleSignatureInput | null,
    approverId?: string | null,
    overrideToken?: string | null,
  ) {
    if (lines.length === 0) return
    if (!tillId) {
      setError('Open a till before charging a sale.')
      return
    }
    if (!approverId && !priceGate('checkout')) {
      // Below-cost PIN prompt (or missing reason): stash the
      // tenders so verify resumes this exact checkout.
      if (belowCostDiscountLines().length > 0 && !discountMissingReason()) {
        setPendingCheckout({ tenders, signature })
      }
      return
    }
    setBusy(true)
    const linesSnapshot = [...lines]
    const tendersSnapshot = [...tenders]
    try {
      const sale = await checkout(
        saleInput(tenders, signature, approverId ?? priceApproverId, overrideToken ?? priceOverrideToken),
      )
      setPriceApproverId(null)
      setPriceOverrideToken(null)
      setLastSale(sale)
      setCompletedSales((prev) => [sale, ...prev])
      setLines([])
      // A temp ship-to / required-by belongs to that order
      // only — never leak it onto the next customer's sale.
      setRequiredBy('')
      setShipTo({})
      setFulfilment('take_now')
      setDeliveryFee('0.00')
      setSalespersonId('')
      clearDiscountCard()
      const text = await lastReceiptText()
      setReceiptText(text)
      say(`Sale ${sale.doc_number} complete — ${fmtMoney(sale.grand_total)}${sale.change_due.amount !== '0.0000' ? `, change due ${fmtMoney(sale.change_due)}` : ''}`)
      setPaymentOpen(false)
      // Invoice: server endpoint first, local fallback second.
      let inv: InvoiceData | null = null
      try {
        inv = await getInvoice(sale.transaction_id)
      } catch {
        inv = null
      }
      setInvoice({
        data:
          inv ??
          fallbackInvoice(
            sale,
            linesSnapshot,
            tendersSnapshot,
            customer,
            customerSummary,
            fulfilment,
            deliveryFee,
            saleNote,
            clerkName,
            jobName,
            requiredBy,
            shipTo,
            storeName,
          ),
        reprint: false,
      })
      setSaleNote('')
      setInternalNote('')
      await refreshStatus()
    } catch (e) {
      if (String(e).toLowerCase().includes('override')) {
        setPriceApproverId(null)
        setPriceOverrideToken(null)
      }
      fail(e)
    } finally {
      setBusy(false)
    }
  }

  async function doParkHold() {
    if (lines.length === 0) return
    const missing = discountMissingReason()
    if (missing) {
      setError(
        `Discount on ${missing.description} needs a reason before parking the hold.`,
      )
      return
    }
    try {
      const { hold_id } = await parkHold(saleInput([]))
      setLines([])
      clearDiscountCard()
      setHolds((prev) => [...prev, hold_id])
      say(`Hold parked (${hold_id.slice(0, 8)}).`)
    } catch (e) {
      fail(e)
    }
  }

  async function doResumeHold(holdId: string) {
    try {
      const input = await resumeHold(holdId)
      setLines(
        input.lines.map((l) => ({
          key: nextKey(),
          product_id: l.product_id,
          sku: l.sku,
          description: l.description,
          qty: l.qty,
          uom: l.uom,
          // Restore the pre-discount list price + discount % from
          // the audit pair when the hold carried them, so the
          // resumed ticket re-prices identically and a completed
          // sale still records its price exception. Holds parked
          // before Wave 5 have neither — the (already discounted)
          // unit price stands with no discount, as before.
          unit_price: l.list_unit_price?.amount ?? l.unit_price.amount,
          unit_cost: l.unit_cost.amount,
          // Slice 22: restore the reason too, and derive the %
          // for a set-price hold (egui manual_unit_price with no
          // reported %) so the line re-prices identically.
          discPct:
            l.manual_discount_pct ??
            (l.manual_unit_price &&
            Number(l.list_unit_price?.amount ?? l.unit_price.amount) > 0
              ? String(
                  Math.round(
                    (1 -
                      Number(l.manual_unit_price.amount) /
                        Number(
                          l.list_unit_price?.amount ?? l.unit_price.amount,
                        )) *
                      1000000,
                  ) / 10000,
                )
              : '0'),
          discReason: l.manual_discount_reason ?? '',
          tint: null,
          // Prompt answers ride the hold (#28): restored
          // lines are not re-prompted. Question text is
          // re-derived if the modal reopens.
          promptAnswers: (l.prompt_answers ?? []).map((a) => ({
            prompt_id: a.prompt_id,
            answer: a.answer,
          })),
        })),
      )
      if (input.customer_id) {
        // Customer restore needs the customer record; the hold only
        // carries the id, so re-select is a manual step (noted in UI).
        setCustomerIdOnly(input.customer_id)
      }
      if (input.price_level_id) setPriceLevelId(input.price_level_id)
      if (input.fulfilment_mode === 'will_call' || input.fulfilment_mode === 'delivery') {
        setFulfilment(input.fulfilment_mode)
      }
      setRequiredBy(input.required_by ?? '')
      setShipTo(input.ship_to ?? {})
      setAppliedDiscountCard(input.discount_card_number ?? null)
      setDiscountCardInput('')
      if (input.job_name) setJobName(input.job_name)
      if (input.job_id) setJobId(input.job_id)
      setHolds((prev) => prev.filter((h) => h !== holdId))
      setTxnTab('sale')
      say('Hold resumed.')
    } catch (e) {
      fail(e)
    }
  }

  // Holds carry only the customer id, not the record — keep the id so
  // the sale still charges to the right account; the card re-loads
  // when the clerk re-selects the customer.
  function setCustomerIdOnly(id: string) {
    setCustomer((prev) =>
      prev ?? {
        id,
        account_number: id.slice(0, 8),
        customer_type: '',
        company_name: null,
        first_name: null,
        last_name: null,
        email: null,
        phone: null,
        price_level_id: null,
        charge_enabled: false,
        credit_limit: cad('0.0000'),
        payment_terms: null,
        credit_hold: false,
      },
    )
  }

  async function doQuote() {
    if (lines.length === 0) return
    const missing = discountMissingReason()
    if (missing) {
      setError(
        `Discount on ${missing.description} needs a reason before recording the quote.`,
      )
      return
    }
    try {
      const { transaction_id } = await recordQuote(saleInput([]))
      say(`Quote recorded (${transaction_id.slice(0, 8)}). No inventory moved.`)
    } catch (e) {
      fail(e)
    }
  }

  async function doLayaway(approverId?: string | null, overrideToken?: string | null) {
    if (lines.length === 0 || !layawayDeposit) return
    if (!approverId && !priceGate('layaway')) return
    try {
      const sale = saleInput([], null, approverId ?? priceApproverId, overrideToken ?? priceOverrideToken)
      const { transaction_id } = await recordLayaway(sale, {
        kind: layawayKind,
        amount: cad(layawayDeposit),
      })
      const grand = preview?.grand_total.amount ?? '?'
      say(
        `Layaway ${transaction_id.slice(0, 8)} recorded — deposit ${fmtMoney(cad(layawayDeposit))} of ${fmtMoney(cad(grand))}.`,
      )
      setLines([])
      clearDiscountCard()
      setPriceApproverId(null)
      setPriceOverrideToken(null)
    } catch (e) {
      // Stale single-use override token: force a fresh PIN.
      if (String(e).toLowerCase().includes('override')) {
        setPriceApproverId(null)
        setPriceOverrideToken(null)
      }
      fail(e)
    }
  }

  async function startReturnFromHistory(row: InvoiceSearchRow) {
    try {
      const tx = await getTransaction(row.id)
      if (!tx) throw new Error(`Invoice ${row.doc_number} could not be loaded.`)
      setReturnTxId(tx.id)
      setReturnDoc(tx.doc_number)
      setReturnLines(
        tx.lines.map((l) => ({
          product_id: l.product_id,
          sku: l.sku ?? '',
          description: l.description,
          qty: l.qty,
          soldQty: l.qty,
        })),
      )
      setActiveNav('Transactions')
      setReturnOpen(true)
      say(`Return for ${tx.doc_number} loaded — adjust quantities, pick a reason, record.`)
    } catch (e) {
      fail(e)
    }
  }

  async function doReturn() {
    if (!returnTxId.trim() || !returnReasonCodeId) return
    try {
      let lines: { product_id: string; qty: string }[]
      if (returnLines.length > 0) {
        lines = returnLines
          .filter((l) => Number(l.qty) > 0)
          .map((l) => ({ product_id: l.product_id, qty: l.qty }))
        if (lines.length === 0) throw new Error('Set a return quantity above zero on at least one line.')
      } else {
        if (!returnSku.trim()) return
        const found = await searchProducts({ sku: returnSku.trim(), limit: 1 })
        if (found.length === 0) throw new Error(`Unknown SKU: ${returnSku.trim()}`)
        lines = [{ product_id: found[0].product_id, qty: returnQty }]
      }
      const ret = await recordReturn(returnTxId.trim(), lines, returnReasonCodeId)
      setLastSale(ret)
      say(`Return ${ret.doc_number} recorded — ${fmtMoney(ret.grand_total)}.`)
      setReturnLines([])
      setReturnDoc(null)
      setReturnTxId('')
      await refreshStatus()
    } catch (e) {
      fail(e)
    }
  }
  async function doOpenTill() {
    if (!session?.user.id) {
      fail('Sign in before opening a till.')
      return
    }
    try {
      const till = await openTill(session.user.id, cad(openingFloat || '0.0000'))
      setTillId(till.id)
      say(`Till open — float ${fmtMoney(cad(openingFloat || '0.0000'))}.`)
    } catch (e) {
      fail(e)
    }
  }

  async function doCloseTill() {
    if (!tillId) return
    try {
      const report = await closeTill(tillId, cad(countedCash || '0.0000'))
      setZReport(report)
      setTillId(null)
      say('Till closed — Z-report below.')
    } catch (e) {
      fail(e)
    }
  }

  async function doSync() {
    try {
      const report = await syncRun()
      say(`Sync complete — ${report.applied} applied, ${report.duplicates} duplicates.`)
      await refreshStatus()
    } catch (e) {
      fail(e)
    }
  }

  async function doLogout() {
    await logout()
    setSession(null)
    setTillId(null)
    setLastSale(null)
    setLines([])
    setPreview(null)
    setNotice(null)
    setError(null)
    // A new operator session gets the first-run prompt again if the
    // store is still unconfigured.
    setStoreSetup(null)
    setStoreSetupDismissed(false)
  }

  function handleLoggedIn(next: AuthSession) {
    setSession(next)
    setSwitching(false)
    setNotice(null)
    setError(null)
  }

  async function doVoidSale() {
    const sale = lastSale ?? completedSales[0]
    if (!sale) return
    if (canVoid(session?.user.role ?? '')) {
      try {
        await voidTransaction(sale.transaction_id)
        setVoidedSales((prev) => [sale, ...prev])
        setCompletedSales((prev) => prev.filter((s) => s.transaction_id !== sale.transaction_id))
        if (lastSale?.transaction_id === sale.transaction_id) setLastSale(null)
        if (invoice?.data.doc_number === sale.doc_number) setInvoice(null)
        say(`Sale ${sale.doc_number} voided.`)
      } catch (e) {
        fail(e)
      }
      return
    }
    setOverrideRequest({
      reason: 'void',
      label: `Void sale ${sale.doc_number}. Your role (${session?.user.role ?? 'unknown'}) cannot void — a manager must verify with their PIN.`,
    })
  }

  function applyOverride(managerId: string, overrideToken: string) {
    if (!overrideRequest) return
    if (overrideRequest.reason === 'void') {
      const sale = lastSale ?? completedSales[0]
      setOverrideRequest(null)
      if (sale) {
        void voidTransaction(sale.transaction_id)
          .then(() => {
            setVoidedSales((prev) => [sale, ...prev])
            setCompletedSales((prev) => prev.filter((s) => s.transaction_id !== sale.transaction_id))
            if (lastSale?.transaction_id === sale.transaction_id) setLastSale(null)
            say(`Sale ${sale.doc_number} voided (manager override).`)
          })
          .catch(fail)
      }
      return
    }
    setPriceApproverId(managerId)
    setPriceOverrideToken(overrideToken || null)
    if (pendingEntry) {
      addSnapshotWithPrompts(pendingEntry)
    }
    setPendingEntry(null)
    setOverrideRequest(null)
    say('Price override verified by manager.')
    // Slice 22: resume the checkout/layaway the PIN gated,
    // naming the verified approver on the sale.
    if (pendingCheckout) {
      const { tenders, signature } = pendingCheckout
      setPendingCheckout(null)
      void doCheckout(tenders, signature, managerId, overrideToken || null)
    } else if (pendingLayaway) {
      setPendingLayaway(false)
      void doLayaway(managerId, overrideToken || null)
    }
  }

  function cancelOverride() {
    setOverrideRequest(null)
    setPendingEntry(null)
    setPendingCheckout(null)
    setPendingLayaway(false)
  }

  async function doSwitchProvider(name: string) {
    try {
      const current = await setProvider(name)
      setProviderState(current)
      say(`Payment provider: ${current}.`)
    } catch (e) {
      fail(e)
    }
  }

  function selectCustomer(c: CustomerSearchResult | null) {
    setCustomer(c)
    setCustomerSummary(null)
    if (!c) {
      setPriceLevelId(priceLevels.find((l) => l.code === 'retail')?.id ?? 'retail')
      return
    }
    if (c.price_level_id && priceLevels.some((l) => l.id === c.price_level_id)) {
      setPriceLevelId(c.price_level_id)
    }
    void getCustomerSummary(c.id)
      .then((s) => {
        if (s) setCustomerSummary(s)
      })
      .catch(() => {
        // Summary endpoint unavailable — the card shows the search record.
      })
  }

  // Contractor jobs for the selected customer: reload on customer
  // change, clear the pick with it. Picking a job fills the job-name
  // field from the job (still editable); clearing the pick leaves a
  // hand-typed name alone.
  useEffect(() => {
    setJobId(null)
    if (!customer) {
      setJobs([])
      return
    }
    let cancelled = false
    void listCustomerJobs(customer.id)
      .then((loaded) => {
        if (!cancelled) setJobs(loaded)
      })
      .catch(() => {
        if (!cancelled) setJobs([])
      })
    return () => {
      cancelled = true
    }
  }, [customer])

  function pickJob(id: string | null) {
    setJobId(id)
    if (id) {
      const job = jobs.find((j) => j.id === id)
      if (job) setJobName(job.job_name)
    }
  }

  function selectFulfilment(mode: FulfilmentMode) {
    setFulfilment(mode)
    setDeliveryFee(mode === 'delivery' ? DELIVERY_FEE : '0.00')
  }

  async function applyDiscountCard() {
    const number = discountCardInput.trim()
    if (!number) return
    try {
      const card = await lookupDiscountCard(number, customerId || null)
      setAppliedDiscountCard(card.number)
      setDiscountCardInput('')
      say(
        `Discount card ${card.number} applied — ${Number(card.discount_pct)}% off, lowest price wins.`,
      )
    } catch (e) {
      fail(e)
    }
  }

  function clearDiscountCard() {
    setAppliedDiscountCard(null)
    setDiscountCardInput('')
  }

  async function openPayment() {
    if (lines.length === 0) return
    if (!tillId) {
      setError('Open a till before charging a sale.')
      return
    }
    // Required item prompts (#28) block completion: re-check
    // every line (a resumed hold or a prompt added after the
    // line was) and open the modal on the first gap instead
    // of the payment modal. Answered lines pass silently.
    // The server enforces the same rule at checkout.
    for (const line of lines) {
      let prompts: ApplicableItemPrompt[] = []
      try {
        prompts = await applicableItemPrompts(line.product_id)
      } catch {
        prompts = []
      }
      const answered = new Set(
        (line.promptAnswers ?? [])
          .filter((a) => a.answer.trim())
          .map((a) => a.prompt_id),
      )
      const missing = prompts.filter((p) => p.required && !answered.has(p.id))
      if (missing.length > 0) {
        setPromptTarget({ key: line.key, description: line.description, prompts })
        setError(
          `Item prompt required for ${line.sku}: ${missing[0].text}`,
        )
        return
      }
    }
    setPaymentOpen(true)
  }

  function newSale() {
    setLines([])
    clearDiscountCard()
    setSaleNote('')
    setInternalNote('')
    setInvoice(null)
    setTxnTab('sale')
    searchRef.current?.focus()
  }

  // Keyboard-first: F2 customer, F3 lookup, F4 tint, F5 discount,
  // F7 hold, F9/F12 tender/complete, Esc closes modals, Ctrl+Enter
  // opens the payment modal, `/` focuses the entry search.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement
      const inField = target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT')
      if (e.key === 'Escape') {
        if (tintTarget) setTintTarget(null)
        else if (historyOpen) setHistoryOpen(false)
        else if (invoice) setInvoice(null)
        else if (paymentOpen) setPaymentOpen(false)
        return
      }
      if (e.key === 'F2') {
        e.preventDefault()
        document.getElementById('customer-search')?.focus()
      } else if (e.key === 'F3') {
        e.preventDefault()
        searchRef.current?.focus()
      } else if (e.key === 'F4') {
        e.preventDefault()
        const first = lines.find((l) => l.containerVolumeMl != null)
        if (first) setTintTarget(first)
        else if (lines.length > 0) setTintTarget(lines[0])
      } else if (e.key === 'F5') {
        e.preventDefault()
        document.querySelector<HTMLElement>('.disc-input')?.focus()
      } else if (e.key === 'F7') {
        e.preventDefault()
        void doParkHold()
      } else if (e.key === 'F9' || e.key === 'F12') {
        e.preventDefault()
        if (!paymentOpen) openPayment()
      } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
        e.preventDefault()
        if (!paymentOpen) openPayment()
      } else if (e.key === '/' && !inField) {
        e.preventDefault()
        searchRef.current?.focus()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lines, paymentOpen, historyOpen, invoice, tintTarget, tillId])

  // Phase 7: login / operator-switch / override screens replace the
  // till UI (the till itself is untouched underneath).
  if (!session || switching) {
    return (
      <div className="app app-login">
        <header>
          <h1>{storeName} — Counter POS</h1>
        </header>
        <main className="login-main">
          <Login
            title={switching ? 'Switch operator' : 'Sign in — Counter POS'}
            subtitle={
              switching
                ? 'The new operator signs in with email + password, or with their counter PIN / badge.'
                : 'Sign in with your email + password, or switch operator with a counter PIN / badge.'
            }
            allowPin
            onLoggedIn={handleLoggedIn}
            onCancel={switching ? () => setSwitching(false) : undefined}
          />
        </main>
        <footer>
          <p>Sales work offline against the local edge; sync when HQ is reachable.</p>
        </footer>
      </div>
    )
  }

  if (overrideRequest) {
    return (
      <div className="app app-login">
        <header>
          <h1>{storeName} — Counter POS</h1>
          <div className="status">
            <span>
              {session.user.display_name ?? session.user.email} ({session.user.role})
            </span>
          </div>
        </header>
        <main className="login-main">
          <OverridePrompt
            label={overrideRequest.label}
            reasonCode={overrideRequest.reason}
            onVerified={applyOverride}
            onCancel={cancelOverride}
          />
        </main>
      </div>
    )
  }

  const money = (v: string, onChange: (v: string) => void, placeholder = '0.0000') => (
    <input value={v} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} inputMode="decimal" />
  )

  // Grand due = server grand total + the flat delivery fee (delivery
  // only). The delivery fee has no field in the SaleInput contract,
  // so it is a display add-on here; the server invoice endpoint is
  // authoritative for the printed invoice.
  const grandDue = preview ? addDecimals(preview.grand_total.amount, fulfilment === 'delivery' ? deliveryFee || '0.00' : '0.00') : '0.0000'
  const discountsTotal = lines.reduce((acc, l) => {
    const perUnit = addDecimals(l.unit_price, `-${discountedPrice(l.unit_price, l.discPct)}`)
    return addDecimals(acc, mulDecimals(perUnit, l.qty || '0'))
  }, '0.0000')
  const paintItemCount = lines.filter((l) => l.containerVolumeMl != null).length
  const saleLabel = lastSale?.doc_number ?? SALE_NUMBER_FALLBACK

  return (
    <div className="app">
      <TopBar
        storeName={storeName}
        tillOpen={!!tillId}
        openingFloat={openingFloat}
        clerkName={clerkName}
        onOmniAdd={(p) => addSearchProduct(p, '1')}
        onToast={say}
        themes={theme.allThemes}
        themeId={theme.themeId}
        themeNote={theme.themeDef.note}
        liveMonitors={theme.liveMonitors}
        onSetTheme={theme.setTheme}
        onToggleLiveMonitors={theme.setLiveMonitors}
        onAddCustomTheme={theme.addCustomTheme}
      />
      <Sidebar
        activeNav={activeNav}
        deadLetterCount={sync?.dead_letter_count ?? 0}
        userRole={session.user.role}
        onNavigate={(name) => {
          setActiveNav(name)
          document.documentElement.classList.remove('nav-open')
        }}
        onSwitchOperator={() => setSwitching(true)}
        onSignOut={() => void doLogout()}
      />

      <main className="main">
        <Suspense fallback={<div className="screen-loading">Loading screen…</div>}>
        {activeNav === 'Invoice history' ? (
          <InvoiceHistoryScreen storeName={storeName} onReturn={(row) => void startReturnFromHistory(row)} onToast={say} />
        ) : activeNav === 'Fulfilment queue' ? (
          <FulfilmentQueueScreen storeId={storeId} onToast={say} />
        ) : activeNav === 'Deliveries' ? (
          <DeliveriesScreen onToast={say} />
        ) : activeNav === 'Order deposits' ? (
          <OrderDepositsScreen storeId={storeId} userRole={session.user.role} onToast={say} />
        ) : activeNav === 'Purchase orders' ? (
          <OrdersScreen storeId={storeId} onToast={say} />
        ) : activeNav === 'Transfers' ? (
          <TransfersScreen storeId={storeId} onToast={say} />
        ) : activeNav === 'Counts' ? (
          <CountsScreen storeId={storeId} onToast={say} />
        ) : activeNav === 'Labels' ? (
          <LabelsScreen onToast={say} />
        ) : activeNav === 'Till close-out' ? (
          <TillCloseoutScreen userRole={session.user.role} onToast={say} />
        ) : activeNav === 'Customers' ? (
          <AccountsScreen storeId={storeId} userRole={session.user.role} storeName={storeName} onToast={say} />
        ) : activeNav === 'Inventory' ? (
          <ProductsScreen storeId={storeId} userRole={session.user.role} onToast={say} />
        ) : activeNav === 'Price List' ? (
          <PriceListMatrixScreen onToast={say} />
        ) : activeNav === 'Vendors' ? (
          <VendorsScreen storeId={storeId} onToast={say} />
        ) : activeNav === 'Scheduling' ? (
          <SchedulingScreen onToast={say} />
        ) : activeNav === 'Dashboards' ? (
          <DashboardsScreen storeId={storeId} onToast={say} />
        ) : activeNav === 'Reports' ? (
          <ReportsScreen storeId={storeId} onToast={say} />
        ) : activeNav === 'Commission' ? (
          <CommissionScreen onToast={say} />
        ) : activeNav === 'Sync' ? (
          <SyncScreen userRole={session.user.role} onSyncUpdated={setSync} onToast={say} />
        ) : activeNav === 'Settings' ? (
          <AdminScreen
            currentUserId={session.user.id}
            userRole={session.user.role}
            storeId={storeId}
            onStoreUpdated={(store) => {
              setStoreName(store.name)
              // An Admin currency change in AdminScreen takes effect
              // immediately — no restart.
              setStoreCurrency(store.currency)
            }}
            onToast={say}
            provider={provider}
            providerSwitchable={providerSwitchable}
            onProvider={(name) => void doSwitchProvider(name)}
            onSyncUpdated={setSync}
            themes={theme.allThemes}
            themeId={theme.themeId}
            themeNote={theme.themeDef.note}
            liveMonitors={theme.liveMonitors}
            onSetTheme={theme.setTheme}
            onToggleLiveMonitors={theme.setLiveMonitors}
            onAddCustomTheme={theme.addCustomTheme}
          />
        ) : (
          <>
        <section className="register">
          {error && (
            <div className="error" role="alert">
              <span>{error}</span>
              <button type="button" className="banner-x" aria-label="Dismiss error" onClick={() => setError(null)}>✕</button>
            </div>
          )}
          {notice && (
            <div className="notice">
              <span>{notice}</span>
              <button type="button" className="banner-x" aria-label="Dismiss message" onClick={() => setNotice(null)}>✕</button>
            </div>
          )}

          <div className="txn-tabs" role="tablist" aria-label="Transactions">
            {(
              [
                ['sale', 'Sale', lines.length],
                ['held', 'Held', holds.length],
                ['completed', 'Completed', completedSales.length],
                ['voided', 'Voided', voidedSales.length],
              ] as const
            ).map(([tab, label, count]) => (
              <button
                key={tab}
                type="button"
                role="tab"
                aria-selected={txnTab === tab}
                className={`txn-tab txn-${tab}${txnTab === tab ? ' active' : ''}`}
                onClick={() => setTxnTab(tab)}
              >
                {label} <span className="txn-count">{count}</span>
              </button>
            ))}
            {txnTab === 'sale' && (
              <span className="txn-fields">
                <label className="txn-field">
                  Job
                  <input className="job-input" value={jobName} onChange={(e) => setJobName(e.target.value)} placeholder="Job name (optional)" aria-label="Job name" />
                </label>
                <label className="txn-field">
                  PO
                  <input className="po-input" value={poNumber} onChange={(e) => setPoNumber(e.target.value)} placeholder="Optional" aria-label="PO number" />
                </label>
                <span className="account-chip">
                  {customerSummary
                    ? `Balance ${fmtMoney(customerSummary.balance)} · Available ${fmtMoney(cad((Number(customerSummary.credit_limit.amount) - Number(customerSummary.balance.amount)).toFixed(4)))} · ${customer?.payment_terms ?? 'Terms —'}`
                    : customer
                      ? `${customer.account_number} · select the customer card for balance`
                      : 'Walk-in — no account'}
                </span>
              </span>
            )}
          </div>

          {txnTab === 'sale' && (
            <>
              <div className="entry-row elbow-frame">
                <ProductSearch
                  inputRef={searchRef}
                  placeholder="SKU, UPC, or product name"
                  onPick={(p) => {
                    setSearchText('')
                    addSearchProduct(p, entryQty)
                  }}
                  onManualText={setSearchText}
                  onEnterNoResult={(text) => void resolveScanText(text)}
                  autoFocus
                />
                <label className="qty-label">
                  Qty
                  <input
                    value={entryQty}
                    onChange={(e) => setEntryQty(e.target.value)}
                    inputMode="decimal"
                    aria-label="Quantity for next added line"
                  />
                </label>
                <button
                  type="button"
                  className="add-btn"
                  onClick={() => {
                    if (searchText.trim()) void resolveScanText(searchText.trim())
                    else doAddEntry()
                  }}
                >
                  Add
                </button>
              </div>

              <Ticket
                lines={lines}
                preview={preview}
                onQty={(key, qty) => setLines((prev) => prev.map((x) => (x.key === key ? { ...x, qty } : x)))}
                onDisc={(key, pct) => setLines((prev) => prev.map((x) => (x.key === key ? { ...x, discPct: pct } : x)))}
                onDiscReason={(key, reason) => setLines((prev) => prev.map((x) => (x.key === key ? { ...x, discReason: reason } : x)))}
                onRemove={(key) => setLines((prev) => prev.filter((x) => x.key !== key))}
                onTint={(line) => setTintTarget(line)}
                onClearTint={(key) =>
                  setLines((prev) => prev.map((x) => (x.key === key ? { ...x, tint: null } : x)))
                }
              />

              <details className="manual-entry">
                <summary>Manual entry</summary>
                <div className="entry">
                  <input value={entry.sku} onChange={(e) => setEntry({ ...entry, sku: e.target.value })} placeholder="SKU" />
                  <input value={entry.description} onChange={(e) => setEntry({ ...entry, description: e.target.value })} placeholder="Description" />
                  <input value={entry.qty} onChange={(e) => setEntry({ ...entry, qty: e.target.value })} placeholder="Qty" inputMode="decimal" />
                  {money(entry.unit_price, (v) => setEntry({ ...entry, unit_price: v }), 'Unit price')}
                  {money(entry.unit_cost, (v) => setEntry({ ...entry, unit_cost: v }), 'Unit cost')}
                  <button type="button" onClick={doAddEntry}>Add line</button>
                </div>
              </details>

              <div className="notes">
                <label>
                  Sale note (prints on receipt)
                  <input value={saleNote} onChange={(e) => setSaleNote(e.target.value)} placeholder="e.g. Leave at back door" />
                </label>
                <label>
                  Internal note (never printed)
                  <input value={internalNote} onChange={(e) => setInternalNote(e.target.value)} placeholder="Staff only" />
                </label>
              </div>

              {/* Totals live once, in the Till panel (fixed, always
                  visible) — duplicating them under the cart forced
                  the register to scroll at laptop heights. */}
              {preview?.tax_exempt_warning && (
                <p className="hint preview-strip" role="alert">{preview.tax_exempt_warning}</p>
              )}
              {!tillId && lines.length > 0 && <p className="hint">Open a till (in the Till panel) before charging a sale.</p>}
            </>
          )}

          {txnTab === 'held' && (
            <div className="tab-list">
              <h2>Held sales</h2>
              {holds.length === 0 && <p className="hint">No parked holds.</p>}
              <button type="button" onClick={() => void listHolds().then((r) => setHolds(r.hold_ids)).catch(fail)}>Refresh holds</button>
              {holds.map((h) => (
                <div key={h} className="tab-row">
                  <span>Hold {h.slice(0, 8)}</span>
                  <button type="button" onClick={() => void doResumeHold(h)}>Resume</button>
                </div>
              ))}
            </div>
          )}

          {txnTab === 'completed' && (
            <div className="tab-list">
              <h2>Completed sales</h2>
              {completedSales.length === 0 && <p className="hint">No completed sales this session.</p>}
              {completedSales.map((s) => (
                <div key={s.transaction_id} className="tab-row">
                  <span>{s.doc_number}</span>
                  <span>{fmtMoney(s.grand_total)}</span>
                  <button
                    type="button"
                    onClick={() => {
                      void getInvoice(s.transaction_id).then((inv) => {
                        if (inv) setInvoice({ data: inv, reprint: true })
                        else {
                          setInvoice({
                            data: fallbackInvoice(s, [], [], customer, customerSummary, fulfilment, deliveryFee, saleNote, clerkName, jobName, undefined, undefined, storeName),
                            reprint: true,
                          })
                        }
                      }).catch(fail)
                    }}
                  >
                    Reprint invoice
                  </button>
                </div>
              ))}
              {lastSale && (
                <div className="receipt-mini">
                  <h3>Receipt — {lastSale.doc_number}</h3>
                  {receiptText && <pre>{receiptText}</pre>}
                  <button type="button" onClick={() => void doVoidSale()}>Void this sale</button>
                </div>
              )}
            </div>
          )}

          {txnTab === 'voided' && (
            <div className="tab-list">
              <h2>Voided sales</h2>
              {voidedSales.length === 0 && <p className="hint">No voided sales this session.</p>}
              {voidedSales.map((s) => (
                <div key={s.transaction_id} className="tab-row">
                  <span>{s.doc_number}</span>
                  <span>{fmtMoney(s.grand_total)}</span>
                </div>
              ))}
            </div>
          )}
        </section>

        <aside className="till-aside">
          <TillPanel
            customer={customer}
            summary={customerSummary}
            onSelectCustomer={selectCustomer}
            onNewCustomer={() => setCustomerFormMode('create')}
            onEditCustomer={() => {
              if (customer) setCustomerFormMode('edit')
            }}
            jobs={jobs}
            jobId={jobId}
            onJobId={pickJob}
            salespeople={salespeople}
            salespersonId={salespersonId}
            onSalespersonId={setSalespersonId}
            priceLevels={priceLevels}
            priceLevelId={priceLevelId}
            onPriceLevel={setPriceLevelId}
            emailInvoices={emailInvoices}
            onEmailInvoices={setEmailInvoices}
            onHistory={() => {
              if (!customer) {
                setError('Open a sale on a customer to see purchase history.')
                return
              }
              setHistoryOpen(true)
            }}
            preview={preview}
            discountsTotal={discountsTotal}
            paintItemCount={paintItemCount}
            fulfilment={fulfilment}
            deliveryFee={deliveryFee}
            onDeliveryFee={setDeliveryFee}
            onFulfilment={selectFulfilment}
            requiredBy={requiredBy}
            onRequiredBy={setRequiredBy}
            shipTo={shipTo}
            onShipTo={setShipTo}
            discountCardInput={discountCardInput}
            onDiscountCardInput={setDiscountCardInput}
            appliedDiscountCard={appliedDiscountCard}
            onApplyDiscountCard={() => void applyDiscountCard()}
            onClearDiscountCard={clearDiscountCard}
            showFulfilment={txnTab === 'sale'}
            grandDue={grandDue}
            tillOpen={!!tillId}
            openingFloat={openingFloat}
            onOpeningFloat={setOpeningFloat}
            onOpenTill={() => void doOpenTill()}
            countedCash={countedCash}
            onCountedCash={setCountedCash}
            onCloseTill={() => void doCloseTill()}
            onComplete={() => void openPayment()}
            completeDisabled={busy || lines.length === 0}
            onHold={() => void doParkHold()}
            onQuote={() => void doQuote()}
            onVoid={() => void doVoidSale()}
            onOpenDrawer={() => say('Open drawer is unavailable — no drawer-kick endpoint is wired in this build; the drawer opens on a cash sale or with its key.')}
            pendingSync={sync?.pending_count ?? '?'}
            onSync={() => void doSync()}
            provider={provider}
            providerSwitchable={providerSwitchable}
            zReport={zReport}
            saleEmpty={lines.length === 0}
          />

          <details className="more-section" open={returnOpen} onToggle={(e) => setReturnOpen(e.currentTarget.open)}>
            <summary>Return &amp; layaway</summary>
            <div className="return-box">
              <h3>Return{returnDoc ? ` — ${returnDoc}` : ''}</h3>
              {returnLines.length > 0 ? (
                <>
                  <p className="hint">
                    Lines from the original sale — set each quantity to what came back
                    (0 = not returned). Start from Invoice history to load a different sale.
                  </p>
                  {returnLines.map((l, i) => (
                    <label key={`${l.product_id}-${i}`}>
                      {l.sku} — {l.description} (sold {l.soldQty})
                      <input
                        value={l.qty}
                        inputMode="decimal"
                        aria-label={`Return quantity for ${l.sku}`}
                        onChange={(e) =>
                          setReturnLines((prev) =>
                            prev.map((x, j) => (j === i ? { ...x, qty: e.target.value } : x)),
                          )
                        }
                      />
                    </label>
                  ))}
                  <button
                    type="button"
                    onClick={() => {
                      setReturnLines([])
                      setReturnDoc(null)
                      setReturnTxId('')
                    }}
                  >
                    Clear loaded sale
                  </button>
                </>
              ) : (
                <>
                  <p className="hint">
                    Tip: use Return on an Invoice history row to load the sale and its
                    lines — no transaction id to type.
                  </p>
                  <label>
                    Original transaction id (manual entry)
                    <input value={returnTxId} onChange={(e) => setReturnTxId(e.target.value)} placeholder="UUID of the sale" />
                  </label>
                  <label>
                    Product SKU
                    <input value={returnSku} onChange={(e) => setReturnSku(e.target.value)} placeholder="SKU" />
                  </label>
                  <label>
                    Qty
                    <input value={returnQty} onChange={(e) => setReturnQty(e.target.value)} inputMode="decimal" />
                  </label>
                </>
              )}
              <label>
                Reason (required)
                <select
                  value={returnReasonCodeId}
                  onChange={(e) => setReturnReasonCodeId(e.target.value)}
                  required
                >
                  <option value="">Select a reason…</option>
                  {returnReasonCodes.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name} ({c.code})
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                onClick={() => void doReturn()}
                disabled={
                  !returnTxId.trim() ||
                  !returnReasonCodeId ||
                  (returnLines.length === 0 && !returnSku.trim())
                }
              >
                Record return
              </button>
            </div>
            <div className="layaway">
              <label>
                Layaway deposit
                {money(layawayDeposit, setLayawayDeposit, 'Deposit amount')}
              </label>
              <select value={layawayKind} onChange={(e) => setLayawayKind(e.target.value as TenderKind)}>
                {(Object.keys(TENDER_LABELS) as TenderKind[]).map((k) => (
                  <option key={k} value={k}>{TENDER_LABELS[k]}</option>
                ))}
              </select>
              <button type="button" onClick={() => void doLayaway()} disabled={lines.length === 0 || !layawayDeposit}>
                Create layaway
              </button>
            </div>
            <p className="hint">Mode: {isTauri ? 'Tauri app' : 'dev (HTTP → rp-server edge)'} · Pending sync: {sync?.pending_count ?? '?'}</p>
          </details>
        </aside>
          </>
        )}
        </Suspense>
      </main>

      <footer className="fnbar">
        <div className="fn-keys">
          <button type="button" onClick={() => document.getElementById('customer-search')?.focus()}>F2 customer</button>
          <button type="button" onClick={() => searchRef.current?.focus()}>F3 lookup</button>
          <button
            type="button"
            onClick={() => {
              const first = lines.find((l) => l.containerVolumeMl != null) ?? lines[0]
              if (first) setTintTarget(first)
            }}
          >
            F4 tint
          </button>
          <button type="button" onClick={() => document.querySelector<HTMLElement>('.disc-input')?.focus()}>F5 discount</button>
          <button type="button" onClick={() => void doParkHold()}>F7 hold</button>
          <button type="button" onClick={openPayment}>F9/F12 tender</button>
        </div>
        <span className="fn-status">{saleLabel} · BM PRICE BOOK 10005510 · TAX: GST+PST (BC)</span>
      </footer>

      {paymentOpen && preview && (
        <PaymentModal
          totalDue={grandDue}
          customer={customer}
          summary={customerSummary}
          onClose={() => setPaymentOpen(false)}
          onComplete={(tenders, signature) => void doCheckout(tenders, signature)}
          onToast={say}
        />
      )}
      {historyOpen && customer && (
        <HistoryModal
          storeName={storeName}
          customer={customer}
          onReprint={(inv) => {
            setHistoryOpen(false)
            setInvoice({ data: inv, reprint: true })
          }}
          onClose={() => setHistoryOpen(false)}
          onToast={say}
        />
      )}
      {invoice && (
        <InvoiceView
          storeName={storeName}
          invoice={invoice.data}
          reprint={invoice.reprint}
          autoEmail={emailInvoices && !!customer?.email}
          onClose={() => setInvoice(null)}
          onNewSale={newSale}
          onToast={say}
        />
      )}
      {customerFormMode && (
        <CustomerFormModal
          customer={customerFormMode === 'edit' ? customer : null}
          levels={priceLevels.filter((l) => l.id !== 'retail')}
          userRole={session.user.role}
          onSaved={(saved, created) => {
            setCustomerFormMode(null)
            selectCustomer(saved)
            say(
              created
                ? `Customer ${saved.company_name ?? saved.account_number} (${saved.account_number}) created and attached.`
                : `Customer ${saved.company_name ?? saved.account_number} (${saved.account_number}) updated.`,
            )
          }}
          onClose={() => setCustomerFormMode(null)}
        />
      )}
      {tintTarget && (
        <TintModal
          line={tintTarget}
          customerId={customerId || null}
          onApply={(tint) => {
            setLines((prev) => prev.map((x) => (x.key === tintTarget.key ? { ...x, tint } : x)))
            setTintTarget(null)
          }}
          onClose={() => setTintTarget(null)}
          onToast={say}
        />
      )}
      {promptTarget && (
        <ItemPromptModal
          description={promptTarget.description}
          prompts={promptTarget.prompts}
          initialAnswers={
            lines.find((l) => l.key === promptTarget.key)?.promptAnswers ?? []
          }
          onSave={(answers) => {
            setLines((prev) =>
              prev.map((x) =>
                x.key === promptTarget.key ? { ...x, promptAnswers: answers } : x,
              ),
            )
            setPromptTarget(null)
          }}
          onRemoveItem={() => {
            setLines((prev) => prev.filter((x) => x.key !== promptTarget.key))
            setPromptTarget(null)
          }}
        />
      )}
      {storeSetup && !storeSetupDismissed && (
        <StoreSetupPrompt
          settings={storeSetup}
          onSaved={(store) => {
            setStoreName(store.name)
            setStoreSetup(null)
            say(`Store setup saved (${store.name}).`)
          }}
          onDismiss={() => {
            setStoreSetupDismissed(true)
            setStoreSetup(null)
          }}
        />
      )}
    </div>
  )
}
