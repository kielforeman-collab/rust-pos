// UI-side mirror of the backend RBAC matrix (crates/rp-auth
// `Role::permissions` + the route gates in
// crates/rp-edge/src/http/mod.rs). The backend still enforces
// every gate — this only decides what to show, so a Cashier is
// not offered a Reports screen that can only 403, and a
// Warehouse sign-in is not landed on a register it cannot run.
// Keep in sync with rbac.rs when permissions change.

export type Permission =
  | 'PosCheckout'
  | 'PosVoid'
  | 'PosPriceOverride'
  | 'PosTillManage'
  | 'InventoryView'
  | 'InventoryAdjust'
  | 'PoCreate'
  | 'PoReceive'
  | 'ArView'
  | 'ArPayment'
  | 'ArStatementRun'
  | 'CustomerManage'
  | 'PricingManage'
  | 'UserManage'
  | 'ReportView'
  | 'SystemAdmin'
  | 'SchedulingView'
  | 'SchedulingManage'
  | 'SyncIngest'

const ROLE_PERMISSIONS: Record<string, Permission[]> = {
  cashier: ['PosCheckout', 'PosTillManage', 'CustomerManage', 'SchedulingView'],
  salesassociate: [
    'PosCheckout',
    'PosTillManage',
    'CustomerManage',
    'InventoryView',
    'ArView',
    'SchedulingView',
  ],
  warehouse: ['InventoryView', 'InventoryAdjust', 'PoReceive', 'SchedulingView'],
  driver: ['InventoryView', 'SchedulingView'],
  manager: [
    'PosCheckout',
    'PosVoid',
    'PosPriceOverride',
    'PosTillManage',
    'InventoryView',
    'InventoryAdjust',
    'PoCreate',
    'PoReceive',
    'ArView',
    'ArPayment',
    'ArStatementRun',
    'CustomerManage',
    'PricingManage',
    'ReportView',
    'SchedulingView',
    'SchedulingManage',
    'SyncIngest',
  ],
  admin: [
    'PosCheckout',
    'PosVoid',
    'PosPriceOverride',
    'PosTillManage',
    'InventoryView',
    'InventoryAdjust',
    'PoCreate',
    'PoReceive',
    'ArView',
    'ArPayment',
    'ArStatementRun',
    'CustomerManage',
    'PricingManage',
    'UserManage',
    'ReportView',
    'SystemAdmin',
    'SchedulingView',
    'SchedulingManage',
    'SyncIngest',
  ],
  portalcontractor: [],
}

/** True when `role` holds at least one of `permissions` (the
 * backend gates are `AnyOf`). An unknown/absent role holds
 * nothing — fail closed in the UI; the backend decides anyway. */
export function hasAnyPermission(
  role: string | null | undefined,
  ...permissions: Permission[]
): boolean {
  if (!role) return false
  const held = ROLE_PERMISSIONS[role.trim().toLowerCase()] ?? []
  return permissions.some((p) => held.includes(p))
}

export function isManagerOrAdmin(role: string | null | undefined): boolean {
  const r = (role ?? '').trim().toLowerCase()
  return r === 'manager' || r === 'admin'
}

/** A 403 from the edge, however the client surfaced it: the
 * `status` the http helpers attach, an `HTTP 403` message, or
 * the gate's own wording. Used so a permission failure renders
 * as a permission note, never as an empty list. */
export function isForbidden(e: unknown): boolean {
  if (!e || typeof e !== 'object') return false
  const status = (e as { status?: unknown }).status
  if (status === 403) return true
  const message = e instanceof Error ? e.message : ''
  return /\b403\b|forbidden|permission denied|not permitted/i.test(message)
}

/** Plain-language note for a section the signed-in role cannot
 * read. Names the permission so support can act on it. */
export function permissionNote(what: string, permission: Permission): string {
  return `${what} needs the ${permission} permission — your role does not hold it, so this section is unavailable (not empty). Ask a Manager or Admin.`
}
