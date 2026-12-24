import { hasAnyPermission, type Permission } from '../rbac'

interface SidebarProps {
  activeNav: string
  deadLetterCount?: number
  userRole?: string
  onNavigate: (name: string) => void
  onSwitchOperator: () => void
  onSignOut: () => void
}

// Each item names the backend permission(s) its screen's primary
// reads need (route gates in crates/rp-edge/src/http/mod.rs).
// Items the role cannot open are hidden instead of leading to a
// screen of 403s; Manager/Admin hold every permission below
// except UserManage/SystemAdmin-only Admin internals, so they
// see the full nav. Screens with mixed gates (Customers AR
// parts, Products tabs, Till history) gate their sections
// internally — the nav entry only needs the screen's primary
// permission.
export const NAV_GROUPS: {
  title: string
  items: { name: string; permissions: Permission[] }[]
}[] = [
  {
    // Original Decor Fusion organizes by counter job: sell first,
    // daily cash work beside it, maintenance behind.
    title: 'Point of sale',
    items: [
      { name: 'Transactions', permissions: ['PosCheckout'] },
      { name: 'Invoice history', permissions: ['PosCheckout'] },
      { name: 'Till close-out', permissions: ['PosTillManage'] },
      { name: 'Fulfilment queue', permissions: ['PosCheckout', 'InventoryView'] },
      { name: 'Deliveries', permissions: ['PosCheckout', 'InventoryView'] },
      { name: 'Order deposits', permissions: ['PosCheckout'] },
    ],
  },
  {
    title: 'Inventory',
    items: [
      { name: 'Inventory', permissions: ['PosCheckout', 'InventoryView'] },
      { name: 'Transfers', permissions: ['InventoryView'] },
      { name: 'Counts', permissions: ['InventoryAdjust'] },
      { name: 'Labels', permissions: ['InventoryAdjust'] },
      { name: 'Price List', permissions: ['PricingManage'] },
    ],
  },
  {
    title: 'Purchasing',
    items: [
      { name: 'Purchase orders', permissions: ['InventoryView'] },
      { name: 'Vendors', permissions: ['InventoryView'] },
    ],
  },
  {
    title: 'Customers',
    items: [
      // CRM lives as tabs inside Customer Maintenance, as in the
      // original tabbed maintenance form — one customer home.
      { name: 'Customers', permissions: ['CustomerManage'] },
      { name: 'Scheduling', permissions: ['SchedulingView'] },
    ],
  },
  {
    title: 'Reports',
    items: [
      { name: 'Dashboards', permissions: ['ReportView'] },
      { name: 'Reports', permissions: ['ReportView'] },
      { name: 'Commission', permissions: ['ReportView'] },
    ],
  },
  {
    title: 'System',
    items: [
      { name: 'Sync', permissions: ['PosCheckout', 'SyncIngest'] },
      { name: 'Settings', permissions: ['SyncIngest'] },
    ],
  },
]

/** Nav entries this role may open, in sidebar order. */
export function visibleNavItems(userRole?: string): string[] {
  return NAV_GROUPS.flatMap((g) =>
    g.items
      .filter((item) => hasAnyPermission(userRole, ...item.permissions))
      .map((item) => item.name),
  )
}

export default function Sidebar({
  activeNav,
  deadLetterCount = 0,
  userRole,
  onNavigate,
  onSwitchOperator,
  onSignOut,
}: SidebarProps) {
  return (
    <nav className="sidebar" aria-label="Sections">
      {NAV_GROUPS.map((g) => {
        const visible = g.items.filter((item) =>
          hasAnyPermission(userRole, ...item.permissions),
        )
        if (visible.length === 0) return null
        return (
          <div key={g.title} className="nav-group">
            <div className="nav-group-title">{g.title}</div>
            {visible.map((item) => {
              const badge =
                item.name === 'Sync' && deadLetterCount > 0 ? String(deadLetterCount) : undefined
              return (
                <button
                  key={item.name}
                  type="button"
                  className={`nav-item${activeNav === item.name ? ' active' : ''}`}
                  aria-current={activeNav === item.name ? 'page' : undefined}
                  onClick={() => onNavigate(item.name)}
                >
                  <span>{item.name}</span>
                  {badge && <span className="nav-badge" title={`${badge} dead-lettered sync entries`}>{badge}</span>}
                </button>
              )
            })}
          </div>
        )
      })}
      <div className="side-foot">
        <button type="button" className="side-foot-btn" onClick={onSwitchOperator}>
          Switch operator
        </button>
        <button type="button" className="side-foot-btn" onClick={onSignOut}>
          Sign out
        </button>
      </div>
    </nav>
  )
}
