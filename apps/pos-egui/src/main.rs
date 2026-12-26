//! Rust POS — egui interface (Daily Work, Till, Inventory,
//! Customers, Purchasing, Reports, Settings). Audit group C
//! v0.30.0: below-cost override is a scoped single-use token
//! (5 min, bound to cashier/session/store/action, consumed in
//! the sale transaction — no reusable audit window); Tint MCP
//! command view/edit/test is Manager/Admin-only and only
//! colorx-mcp/tint-mcp binaries are accepted; saved SMTP
//! password plaintext-in-database warning stated in Settings;
//! MCP children are reaped (kill + wait); `lp` print and MCP
//! test buttons run off the render thread (general edge HTTP
//! and Till MCP lookups remain synchronous — deferred).
//! Slice 5 adds Daily
//! Work queues, real allocated/on-order stock states, customer
//! Contacts/Special Pricing/Email History from the real tables
//! (crm_activities / pricing_rules / email_sent_log), and a unified
//! colour search in the Till search field (local colour index,
//! sub-5 ms target; slice 6 wires ColorX MCP stdio
//! get_formula fetch + tint_formulas snapshot history; slice 8
//! wires Open Sansin Tint tint-mcp (long-lived stdio child,
//! search_colours merged into the index with full identity,
//! get_formula at 48 shots/fl oz). Honest failure when no MCP
//! command is configured). Slice 6 also:
//! tender card pinned Complete (below-fold fix), AR statements +
//! CCP export preview, integrated-payments stub labelled honest. Day-end cash summary / GL ledger layouts
//! await Kiel's screenshots and are labelled pending, never invented.
//! Slice 21 v0.23.0 counter/audit: per-line discount/price
//! override at Till (percent off list or set unit price, reason
//! required; the manual price IS the final price — level/
//! contract/promo do not stack; below cost needs a manager
//! override PIN, enforced in the GUI and by the edge, which
//! validates the approver (audit C: scoped single-use token)
//! and stamps reason + approver on the price exception,
//! migration 0046), contract/special pricing visible at Till
//! (customer job picker sends job_id; edge preview line prices
//! + contract/manual labels on cart lines; tender/split run
//! against the preview total), cash denominations + Complete
//! pinned visible at 1366x768 (only split/sign-in scroll), and
//! store-local date defaults (rp-jobs report date, rp-server
//! CLI, BI handlers, HQ low-stock/AR-aging).
//! Slice 20 v0.22.0 counter completeness: F3 Misc (entered
//! description/qty/unit price on the catalog MISC item — clear
//! error when no MISC item exists; entered price is list, edge
//! price-level matrix + store tax apply, labelled), F10 Map
//! (customer / saved ship-to / job site addresses, copy +
//! open-in-maps only when an address exists), salesperson
//! picker from the real salespeople table (default = cashier
//! fallback, labelled; sent as salesperson_id), Order Type
//! Sale/Quote/Hold routing to the existing actions, cash
//! denominations $5/$10/$20/$50/$100 + Exact, and a customer
//! balance/overdue callout from ar_ledger/ar_allocations
//! (allocation-aware, read-only).
//! Slice 22 v0.24.0 closes slice-21 gaps: F-key rail fully
//! on-screen at 1366 (exact width budget, wider rail, grid/stock
//! columns fit their allocation instead of pushing the rail off
//! the right edge), Tauri + mobile send manual_discount_reason /
//! manual_unit_price with below-cost approver parity, and
//! migration 0046 verified upgrading a pre-0046 DB with data.
//! Slice 23 v0.25.0 integrates the parallel OpenCode
//! worktrees (reviewed/fixed in integration):
//! price-level % editing (Settings > Pricing over
//! POST /pricing/levels/{id}, matrix rule synced in the same
//! transaction so pricing moves) and format.rs unit tests.
//! Slice 24 v0.26.0 tender modal: Complete Sale (F4/button) opens
//! a centred non-resizable modal with Amount Owing, Cash / Visa /
//! Mastercard / Amex / Debit / Interac e-Transfer / On Account
//! (letter keys C/V/M/A/D/E/O only when no text field has focus),
//! cash amount tendered with exact change / still due, card amount
//! to key into Moneris, split tender inside the modal, and the old
//! permanent tender pane / cash denominations removed. Payment kind
//! indices are now 0 Cash, 1 Visa, 2 Mastercard, 3 Amex, 4 Debit,
//! 5 E-Transfer, 6 On Account; draft version 2 migrates v1
//! 0->0, 1(Card)->1(Visa), 2(Charge)->6(On Account). The totals
//! pane keeps compact subtotal/GST/PST/eco/total, status, Override
//! PIN, sign-in and Complete with no ScrollArea. F-key rail is
//! narrower (80px), full Till height, own painter icons, reserved
//! first so narrowing never hides it; search results and tender
//! extras no longer scroll (only the cart list does); search field
//! capped, Enter adds exact SKU/UPC or top match; invoice number
//! (last completed, else "assigned on Complete") in Till header.
//! Slice 27 v0.29.0 (Kiel live corrections + alternate UOMs):
//! Select Tender is a DROPDOWN like Decor Express; split tender
//! is TWO parallel payment columns side by side, each Amount
//! Tendered above its Select Tender dropdown, Amount Owing on
//! top, no tendered summary below; letter keys C/V/M/A/D/E/O
//! act on the focused column. F10 Map removed entirely (F9/F10
//! do nothing); the visible F-key rail is replaced by a
//! hamburger Menu at the top of the Till (items labelled with
//! F shortcuts, F1-F8/F11/F12 still work, width reclaimed).
//! Till strip labels Job Name + Customer PO (customer PO, wired
//! draft/checkout/invoice/guardrail as before). Alternate UOMs
//! are real: product_uoms factor + optional explicit list price
//! (migration 0049), exact Decimal, server-authoritative
//! pricing, stock/eco/spiff in base units, item-record editor,
//! Till UM dropdown per line. 1100x700 Find/Discount clipping
//! fixed (holds bar wraps, grid columns compress to floors,
//! fonts unchanged).
//! Slice 26 v0.28.0: Settings > Tax & eco becomes an editable
//! rate editor (GET /admin/tax-rates + per-row POST, exact Decimal
//! strings validated client-side, BC EHF UNVERIFIED label stays
//! prominent — editing does not verify a rate) and Settings >
//! Data / backup gains an SMTP editor beside sync/email status
//! (GET+POST /admin/smtp-settings; password write-only, masked,
//! blank = keep, never displayed or logged; queued mail is
//! labelled queued, never claimed sent). Validation strictness
//! and queued-honest wording follow the desktop Hy audit
//! (opencode-slice26), adapted to Decimal strings so rates like
//! QST 9.975% (0.09975) are not rejected.
//! Slice 25 v0.27.0: Till customer strip wraps columns below
//! ~1150px so Salesperson never clips (1100px screenshot); keyboard
//! audit rest of screens (modal Esc/Enter, modal Tab layer lock,
//! F-keys gated behind modals/text fields); Settings >
//! Hardware test print over POST /pos/hardware/test-print (honest
//! printed/error, labelled NOT A SALE); pricing rule editor syncs
//! back to price-level fraction for unscoped pct_off_list rules;
//! parked draft.rs tests integrated vs draft v2.
//! Slice 19 v0.21.0 price import + labels + EDI honest GUI:
//! Purchasing gains Price import (CSV load/preview old->new,
//! apply in batches via POST /pos/inventory/import; pricing
//! rules/special pricing untouched, blank fields never clear,
//! avg_cost preserved on re-import, type/UOM opt-in), Labels
//! (queue, shelf-tag ZPL via rp-hw, save to Downloads or send
//! to ZPL host:port — bytes accepted is not proof of print),
//! and EDI (850 stage/intake/documents/3-way/832 review/
//! catalog/transport over /edi/*). EDI transport is the
//! LocalSftpStandIn file drop ONLY — no vendor delivery;
//! 832 mark-applied reprices nothing; BM Retailer Gateway is
//! portal-only; 850 out / 810 back, no 846 — all labelled.
//! Slice 18 v0.20.0 inventory/purchasing depth: suggested orders
//! (min/max + velocity, editable qty, add-to-lines or create PO),
//! min/max levels, vendor records CRUD, cycle/physical counts
//! (start/scan/variance/reconcile-confirm) over existing edge APIs.
//! Slice 17 v0.19.0 contractor depth: multi-contacts (migration 0045 +
//! edge CRUD + Contacts tab), CCP charge-sales CSV capture (local only,
//! not submitted), statement PDF save + email queue, post-sale CRM note.
//! Slice 9 (v0.11.0) "Hand over the ticket": F8 invoice / F7 packing
//! slip preview+print from the last completed transaction (edge
//! GET /pos/transactions/{id}/invoice, reused not rebuilt), F12
//! email via POST /pos/email/queue (real queued/sent/failed status,
//! never fake-sent), ticket autosave to a local draft file with
//! recovery prompt on launch, F6 void confirm + reason, real
//! price_level_id sent (level discount no longer mislabelled as
//! manual_discount_pct; entered unit price is list, the edge matrix
//! rule applies the level), customer price level auto-applied on
//! attach, and require-PO / require-job / credit-hold enforcement
//! at Complete.
//! Slice 10 (v0.12.0): split tender (multiple tenders on one sale,
//! edge validates; cash may overpay for change, card/charge may
//! not exceed the balance), F11 Deposit (layaway deposit on the
//! current ticket via POST /pos/layaways), and manager override
//! PIN (POST /pos/auth/override-verify; approver picked from
//! Manager/Admin users loaded read-only, PIN never stored, approval
//! is one-shot and bypasses the slice-9 guardrail block for this
//! ticket only — the edge audit-logs it).
//! Slice 11 (v0.13.0) "Daily Work actions act on the row": every
//! Daily Work row carries its id and acts on THAT item — Resume
//! that hold into the Till cart, Convert that quote (closes it;
//! abandoning the ticket loses it, like a resumed hold), Pay
//! that layaway (further payment dialog; payoff completes it
//! and posts stock), Picked up / Delivered on the split
//! Will-Call/Pickup and Deliveries queues, Receive opens
//! Purchasing with that PO preselected (never auto-receives).
//! Actions need edge + sign-in like every other write; clicking
//! while read-only says so plainly. F1 Help overlay (F-keys +
//! screens) and a cart-line backorder warning when qty exceeds
//! available fold in.
//! Slice 16 (v0.18.0) modular screens split: main.rs 12,786 ->
//! ~1,450 lines; screens are `impl App` blocks under
//! src/screens/ (till/till_ops/till_ticket/modals/colour/
//! daily_work/customers/inventory/purchasing/reports/settings),
//! plus draft.rs, db_load.rs, selftest.rs, app_common.rs —
//! verbatim moves, pub(crate) only. Audit gap folded in: a
//! paid-in-full layaway ($0 balance) now completes from Daily
//! Work (stock posts, no payment row; $0 card refused).
//! Slice 15 (v0.17.0) "Colour-first Till": picking a colour with
//! no base line selected parks it as the pending colour and
//! suggests matching bases (vendor by system, recommended base
//! when known); adding a base attaches the formula automatically.
//! Customers appear in the same Till search field and attach on
//! click. Colour rows show their swatch (rgb_hex) and a Colour
//! history modal lists stored formulas (edge when signed in,
//! local tint_formulas read-only otherwise) — picking one parks
//! that (system, code) colour, never auto-picked by name.
//! Modular split step 4: model.rs extracted verbatim.
//! Slice 14 (v0.16.0) "Inventory tabs depth + partial receive":
//! item-record tabs are real — Properties (local + edge product),
//! Purchasing & Stocking (balances + min/max reorder points,
//! editable via POST /inventory/reorder-points), Store
//! Availability (balances), Sales Summary/Detail (read-only local
//! transaction lines), History (GET /inventory/history movements).
//! Purchasing receive is per-line entered quantities: partial
//! receives post what arrived, the rest stays on backorder.
//! Modular split step 3: mcp.rs extracted verbatim.
//! Slice 13 (v0.15.0) "Reports tables/CSV + till closeout":
//! reports render as real tables when the edge returns rows
//! (flattened lines otherwise), Save CSV writes the table (or
//! the backend CSV for X/Z/deposit) to Downloads, and a Till
//! closeout tab opens the till, runs the non-resetting X read,
//! closes with counted/retained/notes for the Z close-out view,
//! deposit report and recent closeouts — all existing edge
//! endpoints. Day-end cash summary / GL ledger layouts still
//! await Kiel's screenshots and are labelled, never invented.
//! Modular split step 2: format.rs extracted verbatim.
//! Slice 12 (v0.14.0) "Settings depth + first-run setup": Settings
//! is nine tabs (Store, Tax & eco, Users & roles, Hardware,
//! Pricing, Tint MCP, Data/backup, Appearance, About) wired to the
//! real edge admin endpoints — users create/edit/deactivate/PIN
//! (hashes never shown), hardware printer/terminal config +
//! (Hardware tab has diagnostics plus a labelled test print with
//! honest printed/error status), price
//! levels + pricing-rule edit, backups + staged restore with
//! confirm, audit-log viewer, sync/email status. Tint MCP commands
//! are GUI-editable and persisted to the config file (env still
//! overrides, GUI beats autodiscovery). Tax/eco rates are backend
//! presets with no edit endpoint — displayed and labelled
//! unverified (BC EHF table unverified), never invented. First
//! run: a fresh DB path (or COPY/live edge reporting
//! needs_setup) shows a GUI setup screen (store defaults CA/BC/
//! CAD/America/Vancouver + first admin typed by the user, password
//! never logged/stored in plaintext); a DB with users never
//! triggers it, and read-only launch with no edge only banners.
//! Catalog/customers read READ-ONLY from the store DB. Checkout goes
//! through the embedded rp-edge HTTP API on 127.0.0.1 (same shape as
//! Tauri) and only against an explicit DB COPY (--checkout-db):
//! Edge::open migrates/seeds, so it never opens Kiel's real DB here.
//! Money is integer cents / Decimal — never float.

use eframe::egui;
use std::time::Instant;

// Modular split step 1 (slice 12, see MODULAR-SPLIT.md): theme,
// config persistence, and the embedded-edge HTTP client live in
// their own modules; code moved verbatim, pub(crate) visibility.
mod app_common;
mod config;
mod db_load;
mod draft;
mod edge_client;
mod format;
mod mcp;
mod model;
mod screens;
mod selftest;
mod theme;

use config::*;
use db_load::*;
use draft::*;
use edge_client::*;
use format::*;
use mcp::*;
use model::*;
use selftest::*;
use theme::*;

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    DailyWork,
    Till,
    Inventory,
    Customers,
    Purchasing,
    Reports,
    Settings,
}

/// Slice 12 Settings tabs, in display order.
const SETTINGS_TABS: [&str; 9] = [
    "Store",
    "Tax & eco",
    "Users & roles",
    "Hardware",
    "Pricing",
    "Tint MCP",
    "Data / backup",
    "Appearance",
    "About",
];
const USER_ROLES: [&str; 6] = [
    "Cashier",
    "SalesAssociate",
    "Warehouse",
    "Driver",
    "Manager",
    "Admin",
];

/// One `/admin/users` row as shown — id/label/role/active only,
/// never any hash (the endpoint does not return hashes).
#[derive(Clone)]
struct AdminUserRow {
    id: String,
    email: String,
    name: String,
    role: String,
    active: bool,
    has_password: bool,
    has_pin: bool,
}

#[derive(Clone)]
struct BackupRow {
    name: String,
    created: String,
    size_bytes: u64,
}

#[derive(Clone)]
struct PricingRuleLite {
    id: String,
    label: String,
    calc_method: String,
    calc_value: String,
    min_margin: String,
}

/// Slice 26: one editable tax component from
/// `GET /admin/tax-rates` (`rate` is an exact Decimal
/// fraction string, e.g. "0.05" = 5%, kept as text for editing).
#[derive(Clone)]
struct TaxRateEdit {
    id: String,
    kind: String,
    rate_text: String,
    orig_text: String, // as loaded; Save posts only changed rows
}

/// Slice 26: one editable eco-fee band from the same endpoint
/// (`fee` is an exact Decimal amount string).
#[derive(Clone)]
struct EcoRateEdit {
    id: String,
    category: String,
    min_volume_ml: i64,
    max_volume_ml: i64,
    fee_text: String,
    orig_text: String,
}

struct App {
    products: Vec<Product>,
    customers: Vec<Customer>,
    vendors: Vec<String>,
    #[allow(dead_code)]
    db_path: String,
    db_load_ms: f64,
    store_name: String,
    screen: Screen,
    // till
    till_search: String,
    cart: Vec<CartLine>,
    price_level: usize, // 0 retail, 1 gold, 2 ws, 3 platinum
    till_customer: Option<usize>,
    job_name: String,
    po_number: String,
    selected_line: Option<usize>,
    tender_kind: usize, // slice 24: index into PAYMENT_KINDS (0 Cash..6 On Account)
    /// Tender column 1 amount text (blank = exact / remainder).
    cash_text: String,
    /// Slice 27 Decor Express two-column tender: column 2 is
    /// the optional parallel payment (blank amount = single
    /// payment). `tender_focus_col` is which column the
    /// single-letter keys act on (last focused/clicked).
    tender2_kind: usize,
    tender2_text: String,
    tender_focus_col: usize,
    /// Slice 24: Complete Sale tender modal is open.
    tender_open: bool,
    /// Slice 24: one-shot focus setup when the tender modal opens
    /// (cash amount field, else no text field so letters work).
    tender_focus_pending: bool,
    // slice 20: order type, salesperson, F3 dialog, AR callout
    order_type: usize,                  // 0 Sale, 1 Quote, 2 Hold
    salespeople: Vec<(String, String)>, // (salespeople.id, label)
    salesperson_pick: Option<usize>,    // None = cashier fallback
    misc_open: bool,
    misc_desc: String,
    misc_qty: String,
    misc_price: String,
    ar_cache: Option<(String, Option<(i64, i64, i64)>)>, // customer_id -> (balance, overdue, open) cents
    // slice 21: line discount dialog, customer job pick
    // (contract pricing), preview line prices
    disc_open: bool,
    disc_mode: usize, // 0 percent off list, 1 set unit price
    disc_pct_text: String,
    disc_price_text: String,
    disc_reason: String,
    job_pick: Option<String>,                           // customer_jobs.id
    job_cache: Option<(String, Vec<(String, String)>)>, // customer_id -> (job_id, label)
    preview_lines: Vec<(i64, bool, bool)>, // (unit cents, rule won, manual) per cart line
    status_msg: Option<(bool, String)>,    // (is_error, text)
    // price-preview from edge (authoritative totals when present)
    preview: Option<(i64, i64, i64, i64, i64)>, // subtotal, tax, eco, pos fee, grand
    preview_sig: String,
    // holds / quotes / returns
    hold_ids: Vec<String>,
    hold_pick: usize,
    return_doc: String,
    return_hits: Vec<(String, String, String)>, // id, doc, total
    return_tx: Option<(String, String)>,        // (transaction id, doc number)
    reason_codes: Vec<(String, String)>,        // id, label
    reason_pick: usize,
    // embedded edge checkout (DB copy only)
    edge_base: Option<String>,
    checkout_db_label: Option<String>,
    store_id: String,
    org_id: String,
    live_mode: bool,
    login_email: String,
    login_password: String,
    session: Option<(String, String)>, // (bearer token, display name)
    /// Signed-in role name from the login response (audit S4:
    /// gates Tint MCP command editing to Manager/Admin).
    session_role: String,
    /// Background status jobs (audit P5): lp print + MCP test
    /// buttons run off the render thread and report here.
    bg_status_rx: Option<std::sync::mpsc::Receiver<(bool, String)>>,
    bg_status_label: String,
    // inventory
    inv_search: String,
    inv_vendor: String, // "All vendors" or a vendor name
    inv_filtered: Vec<usize>,
    inv_filter_ms: f64,
    inv_dirty: bool,
    inv_detail: Option<usize>,
    // slice 14: item-record tabs + reorder point buffers
    inv_tab: usize,
    inv_tab_lines: Vec<String>,
    reorder_min: String,
    reorder_max: String,
    reorder_qty: String,
    // customers
    cust_search: String,
    cust_filtered: Vec<usize>,
    cust_dirty: bool,
    cust_detail: Option<usize>,
    cust_tab: usize,
    cust_tab_lines: Vec<String>,
    cust_form: Option<Option<usize>>, // Some(None)=new, Some(Some(i))=edit
    cf_name: String,
    cf_contact: String,
    cf_type: String,
    cf_phone: String,
    cf_email: String,
    cf_address: String,
    cf_city: String,
    cf_province: String,
    cf_postal: String,
    cf_terms: String,
    cf_notes: String,
    job_code: String,
    job_name_new: String,
    // slice 17 contractor: multi-contacts + post-sale CRM note
    contact_rows: Vec<(String, String, String, String, String, bool)>, // id,name,role,email,phone,primary
    contact_edit_id: String,
    ct_name: String,
    ct_role: String,
    ct_email: String,
    ct_phone: String,
    ct_primary: bool,
    crm_note_open: bool,
    crm_note_text: String,
    // purchasing
    po_vendor: String,
    po_search: String,
    po_lines: Vec<(usize, i64)>,
    po_list: Vec<(String, String, String, String)>, // id, number, vendor/status, total
    po_pick: usize,
    // slice 14: partial receive rows (line_id, product_id, label,
    // ordered, already received, entered qty text)
    po_recv_lines: Vec<(String, String, String, i64, i64, String)>,
    po_recv_for: String,
    // slice 18: suggested orders / vendors / counts
    po_tab: usize,
    sugg_days: String,
    sugg_lead: String,
    sugg_groups: Vec<(
        String,
        String,
        Vec<(
            String,
            String,
            String,
            String,
            String,
            i64,
            String,
            String,
            String,
            String,
            String,
        )>,
    )>,
    minmax_lines: Vec<String>,
    vendor_rows: Vec<(
        String,
        String,
        String,
        String,
        String,
        String,
        bool,
        i64,
        i64,
    )>,
    vendor_edit_id: String,
    vf_name: String,
    vf_contact: String,
    vf_email: String,
    vf_phone: String,
    inv_mode: usize,
    count_name: String,
    count_id: String,
    count_status: String,
    count_search: String,
    count_qty: String,
    count_pick: Option<usize>,
    count_lines: Vec<String>,
    count_confirm: bool,
    // slice 19: price import / labels / EDI
    imp_path: String,
    imp_refresh_type_uom: bool,
    imp_rows: Vec<crate::screens::price_ops::ImportPreviewRow>,
    imp_result_lines: Vec<String>,
    label_search: String,
    label_queue: Vec<crate::screens::price_ops::LabelQueueRow>,
    label_host: String,
    label_port: String,
    edi_vendor: String,
    edi_out_dir: String,
    edi_doc_type: usize,
    edi_intake_path: String,
    edi_intake_text: String,
    edi_price_app_id: String,
    edi_reviewed_by: String,
    edi_catalog_path: String,
    edi_lines: Vec<String>,
    // inventory stock filter: 0 all, 1 on hand, 2 zero, 3 negative, 4 no UPC, 5 no cost
    inv_stock_filter: usize,
    // reports
    report_pick: usize,
    report_from: String,
    report_to: String,
    report_title: String,
    report_lines: Vec<String>,
    // slice 13: report tables/CSV + till closeout X/Z
    report_tab: usize, // 0 reports, 1 till closeout
    report_table: Option<(Vec<String>, Vec<Vec<String>>)>,
    session_user_id: String,
    till_id: String,
    till_line: String,
    opening_float_text: String,
    counted_text: String,
    retained_text: String,
    close_notes: String,
    closeout_lines: Vec<String>,
    closeout_csv: Option<(String, String)>, // (file name, content)
    close_confirm: bool,
    // settings buffers (store row; saved via POST /admin/store in COPY MODE)
    sf_code: String,
    sf_name: String,
    sf_country: String,
    sf_region: String,
    sf_postal: String,
    sf_currency: String,
    sf_timezone: String,
    settings_tax_line: String,
    // inventory edit buffers (detail item index they belong to)
    inv_edit_for: Option<usize>,
    inv_edit_name: String,
    inv_edit_list: String,
    inv_edit_cost: String,
    inv_edit_upc: String,
    inv_edit_category: String,
    inv_edit_uom: String,
    /// Slice 27 alternate-UOM editor buffers (item record).
    alt_uom_code: String,
    alt_uom_factor: String,
    alt_uom_price: String,
    alt_uom_sellable: bool,
    alt_uom_purchasable: bool,
    /// Screenshot harness: render hamburger menu open.
    demo_menu_open: bool,
    nav_top: bool,
    theme: Theme,
    // slice 5: Daily Work + unified colour index
    daily: DailyWork,
    colours: Vec<Colour>,
    colour_query_cached: String,
    colour_hits: Vec<usize>,
    // slice 15: colour-first pending colour + history modal
    pending_colour: Option<Colour>,
    colour_history_open: bool,
    colour_history_lines: Vec<(String, String, String)>, // label, system, code
    colour_ms: f64,
    sansin_mcp: Option<SansinMcp>,
    sansin_mcp_failed: bool,
    sansin_queried: Vec<String>,
    // slice 9: last completed txn (F7/F8/F12), doc preview,
    // void confirm, ticket autosave/recovery
    last_txn: Option<LastTxn>,
    doc_view: Option<DocView>,
    void_open: bool,
    void_reason: String,
    draft_prompt: Option<DraftTicket>,
    draft_sig: String,
    // F11 deposit, manager override PIN (split tender is the
    // two-column tender modal state above, slice 27)
    deposit_open: bool,
    deposit_text: String,
    deposit_kind: usize, // 0 cash, 1 card
    override_open: bool,
    override_users: Vec<(String, String)>, // (user_id, label)
    override_pick: usize,
    override_pin: String,
    override_reason: String,
    override_approved: Option<String>, // approver label, one-shot
    override_approver_id: Option<String>, // approver user id (slice 21)
    /// Single-use override token for this ticket (audit S2);
    /// memory only, never persisted in drafts/holds/config.
    override_token: Option<String>,
    guardrail_blocked: Option<String>,
    // slice 11: Daily Work row actions, F1 help
    help_open: bool,
    layaway_pay: Option<QueueRow>, // layaway being paid (dialog)
    layaway_pay_text: String,
    layaway_pay_kind: usize, // 0 cash, 1 card, 2 On Account
    layaway_pay_error: Option<String>,
    // slice 12: Settings tabs + first-run setup
    settings_tab: usize,
    settings_fetched: [bool; 9],
    tax_lines: Vec<String>,
    admin_users: Vec<AdminUserRow>,
    user_sel: Option<usize>,
    uf_email: String,
    uf_name: String,
    uf_role: usize,
    uf_active: bool,
    uf_password: String,
    uf_pin: String,
    hw_receipt_host: String,
    hw_receipt_port: String,
    hw_zpl_host: String,
    hw_zpl_port: String,
    hw_provider: String,
    hw_reader: String,
    hw_location: String,
    hw_lines: Vec<String>,
    price_level_lines: Vec<String>,
    /// Editable `(id, label, percent text)` rows from
    /// `GET /pricing/levels`; edited percent is converted to the
    /// fraction string the edge expects on save.
    price_level_edits: Vec<(String, String, String)>,
    pricing_rules: Vec<PricingRuleLite>,
    rule_sel: Option<usize>,
    rule_method: String,
    rule_value: String,
    rule_margin: String,
    mcp_colorx_text: String,
    mcp_sansin_text: String,
    backups: Vec<BackupRow>,
    backups_dir: String,
    pending_restore: String,
    restore_confirm: Option<String>,
    audit_lines: Vec<String>,
    sync_line: String,
    email_line: String,
    // slice 26: editable tax/eco rates + SMTP settings
    tax_rate_edits: Vec<TaxRateEdit>,
    eco_rate_edits: Vec<EcoRateEdit>,
    tax_eco_unverified: String,
    smtp_host: String,
    smtp_port: String,
    smtp_tls: String, // canonical: off | starttls | tls
    smtp_username: String,
    smtp_password: String, // write-only; blank = keep saved
    smtp_from: String,
    smtp_password_set: bool,
    smtp_configured: bool,
    smtp_status: String,
    needs_setup: bool,
    setup_banner: bool,
    setup_dismissed: bool,
    setup_demo: bool,
    su_store_name: String,
    su_store_code: String,
    su_country: String,
    su_region: String,
    su_currency: String,
    su_timezone: String,
    su_admin_name: String,
    su_admin_email: String,
    su_password: String,
    su_password2: String,
    // screenshot / bench
    screenshot_out: Option<String>,
    frames: u64,
    started: Instant,
    first_frame_ms: Option<f64>,
}

/// (label, % off list, fixed price_levels.id seeded by
/// rp-db::ensure_price_levels — deterministic UUIDv7s, see
/// crates/rp-db/src/repos.rs PRICE_LEVEL_*_ID).
const PRICE_LEVELS: [(&str, i64, &str); 4] = [
    ("Retail", 0, "01a21a4d-4000-7000-8000-000000000001"),
    ("Gold −20%", 20, "01a21a4d-4000-7000-8000-000000000002"),
    ("WS −25%", 25, "01a21a4d-4000-7000-8000-000000000003"),
    ("Platinum −30%", 30, "01a21a4d-4000-7000-8000-000000000004"),
];

fn price_level_uuid(idx: usize) -> Option<uuid::Uuid> {
    PRICE_LEVELS.get(idx).and_then(|(_, _, id)| id.parse().ok())
}

/// The Till selector index for a customer's stored level: by id
/// first (exact), then by name, else Retail.
fn level_index_for_customer(c: &Customer) -> usize {
    if let Some(i) = PRICE_LEVELS
        .iter()
        .position(|(_, _, id)| !c.price_level_id.is_empty() && *id == c.price_level_id)
    {
        return i;
    }
    let name = c.price_level.trim().to_lowercase();
    PRICE_LEVELS
        .iter()
        .position(|(label, _, _)| label.to_lowercase().starts_with(&name) && !name.is_empty())
        .unwrap_or(0)
}

/// Slice 24 payment kinds: label + single-letter keyboard shortcut,
/// in index order used everywhere (`tender_kind`, split rows, draft).
/// "On Account" is never labelled "Charge" in the UI.
const PAYMENT_KINDS: [(&str, char); 7] = [
    ("Cash", 'C'),
    ("Visa", 'V'),
    ("Mastercard", 'M'),
    ("Amex", 'A'),
    ("Debit", 'D'),
    ("E-Transfer", 'E'),
    ("On Account", 'O'),
];

/// Case-insensitive letter shortcut -> payment kind index. Pure for
/// selftest and the tender modal focus model.
fn payment_kind_for_letter(c: char) -> Option<usize> {
    let upper = c.to_ascii_uppercase();
    PAYMENT_KINDS.iter().position(|(_, key)| *key == upper)
}

/// Payment kind index -> the edge's TenderKind (branded cards, not
/// generic Card; On Account maps to ChargeAccount backend kind).
fn payment_tender_kind(kind: usize) -> rp_edge::TenderKind {
    match kind {
        0 => rp_edge::TenderKind::Cash,
        1 => rp_edge::TenderKind::Visa,
        2 => rp_edge::TenderKind::Mastercard,
        3 => rp_edge::TenderKind::Amex,
        4 => rp_edge::TenderKind::Debit,
        5 => rp_edge::TenderKind::ETransfer,
        6 => rp_edge::TenderKind::ChargeAccount,
        _ => rp_edge::TenderKind::Cash,
    }
}

/// Cash tendered for the sale body: empty (or unparseable/zero)
/// means exact total; otherwise the parsed amount (cash may overpay
/// for change, underpay is refused by the modal / edge).
fn cash_tendered_cents(cash_text: &str, total: i64) -> i64 {
    if cash_text.trim().is_empty() {
        total
    } else {
        let c = parse_cents(cash_text);
        if c <= 0 {
            total
        } else {
            c
        }
    }
}

/// Slice 27 Decor Express two-column tender resolution,
/// pure for selftest. Column 1 is the primary payment,
/// column 2 the optional parallel payment (blank/zero =
/// single payment, preserving single-payment simplicity).
/// Amount rules, exact cents:
/// * both amounts blank: column 1 pays the exact total;
/// * column 1 blank, column 2 set: column 1 pays the
///   remainder (total - column 2, must be over $0);
/// * column 2 blank, column 1 set under the total: column
///   2 pays the remainder (Decor Express split flow);
///   column 1 at/over the total: single payment (cash may
///   overpay for change; non-cash must equal the total);
/// * both set: split rules (cash may overpay, non-cash
///   total may not exceed the sale total).
/// Returns the resolved (kind, cents) tenders in column
/// order plus change due, or a plain-language refusal.
fn resolve_two_tenders(
    kind1: usize,
    amount1_text: &str,
    kind2: usize,
    amount2_text: &str,
    total: i64,
) -> Result<(Vec<(usize, i64)>, i64), String> {
    let parse = |text: &str| -> Result<Option<i64>, String> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        let cents = parse_cents(text);
        if cents < 0 {
            return Err("Tender amounts cannot be negative.".into());
        }
        Ok(Some(cents))
    };
    let a1 = parse(amount1_text)?;
    let a2 = parse(amount2_text)?.filter(|c| *c > 0);
    match (a1, a2) {
        (None, None) => Ok((vec![(kind1, total)], 0)),
        (None, Some(c2)) => {
            let rest = total - c2;
            if rest <= 0 {
                return Err(format!(
                    "Second tender {} already covers the total {} — clear it or enter the first amount.",
                    money(c2),
                    money(total)
                ));
            }
            let rows = vec![(kind1, rest), (kind2, c2)];
            let (_, change) = split_tender_check(&rows, total)?;
            Ok((rows, change))
        }
        (Some(c1), None) => {
            if c1 <= 0 {
                return Err("Enter the amount tendered, or leave it blank for exact.".into());
            }
            if c1 < total {
                // Split flow: second column takes the remainder.
                let rows = vec![(kind1, c1), (kind2, total - c1)];
                let (_, change) = split_tender_check(&rows, total)?;
                return Ok((rows, change));
            }
            let rows = vec![(kind1, c1)];
            let (_, change) = split_tender_check(&rows, total)?;
            Ok((rows, change))
        }
        (Some(c1), Some(c2)) => {
            if c1 <= 0 {
                return Err(
                    "First tender amount must be over $0, or blank for the remainder.".into(),
                );
            }
            let rows = vec![(kind1, c1), (kind2, c2)];
            let (_, change) = split_tender_check(&rows, total)?;
            Ok((rows, change))
        }
    }
}

/// Split-tender validation, pure for selftest. Returns
/// (paid_cents, change_cents) or a plain-language refusal.
/// Cash may overpay (change); card/charge rows may not push the
/// non-cash total past the sale total (edge enforces too).
fn split_tender_check(rows: &[(usize, i64)], total: i64) -> Result<(i64, i64), String> {
    if rows.is_empty() {
        return Err("Add at least one tender.".into());
    }
    let mut paid = 0i64;
    let mut non_cash = 0i64;
    for (kind, cents) in rows {
        if *cents <= 0 {
            return Err("Every tender amount must be over $0.".into());
        }
        paid += cents;
        if *kind != 0 {
            non_cash += cents;
        }
    }
    if non_cash > total {
        return Err(format!(
            "Non-cash tenders ({}) exceed the total ({}) — only cash can overpay for change.",
            money(non_cash),
            money(total)
        ));
    }
    if paid < total {
        return Err(format!(
            "Tenders {} are short of the total {} — {} still due.",
            money(paid),
            money(total),
            money(total - paid)
        ));
    }
    Ok((paid, paid - total))
}

/// Customer guardrails enforced at Complete (slice 9). Pure so the
/// selftest can assert every refusal. Charge-only rules (credit
/// hold / charge not enabled / sale alone over the credit limit)
/// do not block cash/card — a held account can still pay cash.
/// Balance/overdue is shown on the Till (slice 20, AR ledger)
/// but does not block here — only the provable checks run; the
/// edge charge-credit check remains authoritative.
fn guardrail_blocker(
    c: &Customer,
    po_number: &str,
    job_name: &str,
    tender_kind: usize, // slice 24: 0 Cash..6 On Account (6 = On Account)
    total_cents: i64,
) -> Option<String> {
    if c.require_po && po_number.trim().is_empty() {
        return Some(format!(
            "{} requires a PO number — enter it in Customer PO before completing.",
            c.name
        ));
    }
    if c.require_job && job_name.trim().is_empty() {
        return Some(format!(
            "{} requires a job name — enter it in Job Name before completing.",
            c.name
        ));
    }
    if tender_kind == 6 {
        if c.credit_hold {
            return Some(format!(
                "{} is on CREDIT HOLD — On Account is blocked. Take cash/card, or have the hold released on the customer record.",
                c.name
            ));
        }
        if !c.charge_enabled {
            return Some(format!(
                "On Account is not enabled for {} — take cash/card, or enable On Account on the customer record.",
                c.name
            ));
        }
        if c.credit_limit_cents > 0 && total_cents > c.credit_limit_cents {
            return Some(format!(
                "This sale ({}) alone exceeds {}'s credit limit ({}) — On Account blocked.",
                money(total_cents),
                c.name,
                money(c.credit_limit_cents)
            ));
        }
    }
    None
}

/// Slice 20 Order Type labels, in selector order.
const ORDER_TYPES: [&str; 3] = ["Sale", "Quote", "Hold"];

/// Where the Till primary action (Complete button / F4) routes.
/// A loaded return always wins over the order type. Pure for
/// selftest.
fn till_primary_action(order_type: usize, returning: bool) -> &'static str {
    if returning {
        "return"
    } else {
        match order_type {
            1 => "quote",
            2 => "hold",
            _ => "sale",
        }
    }
}

/// Keyboard gates (slice 25): global F-keys never fire behind a modal
/// or while typing in a text field.
fn fkey_shortcuts_allowed(any_modal_open: bool, text_edit_focused: bool) -> bool {
    !any_modal_open && !text_edit_focused
}

/// Esc closes a modal window when no dropdown/popup is open (a popup
/// owns Esc first to dismiss itself).
fn modal_escape_pressed(ctx: &egui::Context) -> bool {
    !ctx.any_popup_open()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// Enter submits a dialog/screen primary action only when it cannot
/// steal activation from a focused button (egui activates focused
/// buttons with Enter itself). Text fields and "nothing focused" are
/// the safe submit cases.
fn enter_primary_pressed(ctx: &egui::Context) -> bool {
    let has_focus = ctx.memory(|m| m.focused()).is_some();
    (!has_focus || ctx.text_edit_focused())
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
}

/// Enter for modals: same rule as `enter_primary_pressed`, but ignore
/// Enter while a combo popup owns the keyboard.
fn modal_enter_pressed(ctx: &egui::Context) -> bool {
    !ctx.any_popup_open() && enter_primary_pressed(ctx)
}

/// Limit egui focus/interaction to a shown modal window's layer so Tab
/// cannot walk behind it (takes effect on the next frame).
fn lock_modal_layer<R>(ctx: &egui::Context, response: Option<egui::InnerResponse<Option<R>>>) {
    if let Some(inner) = response {
        ctx.memory_mut(|m| m.set_modal_layer(inner.response.layer_id));
    }
}

/// Index of the catalog MISC item (exact SKU, case-insensitive),
/// or None. Pure over the loaded catalog for selftest.
fn misc_product_index(products: &[Product]) -> Option<usize> {
    products
        .iter()
        .position(|p| p.sku.trim().eq_ignore_ascii_case("MISC"))
}

/// Validate an F3 Misc entry. Returns (description, qty,
/// unit_cents) or a plain-language refusal. Pure for selftest.
fn misc_entry(desc: &str, qty_text: &str, price_text: &str) -> Result<(String, i64, i64), String> {
    let desc = desc.trim().to_string();
    if desc.is_empty() {
        return Err("Misc line needs a description — it prints on the invoice.".into());
    }
    let qty: i64 = qty_text
        .trim()
        .parse()
        .map_err(|_| "Misc quantity must be a whole number.".to_string())?;
    if qty <= 0 {
        return Err("Misc quantity must be at least 1.".into());
    }
    let cents = parse_cents(price_text);
    if cents <= 0 {
        return Err("Misc unit price must be over $0.00.".into());
    }
    Ok((desc, qty, cents))
}

/// Parse a percent like "10" / "12.5" into hundredths of a
/// percent (10% = 1000), exact integer math, no float. Slice 21.
fn parse_pct_x100(s: &str) -> Option<i64> {
    let s = s.trim().trim_end_matches('%').trim();
    if s.is_empty() {
        return None;
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w, f),
        None => (s, ""),
    };
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if !whole.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let frac2 = format!("{frac:0<2}");
    let frac: i64 = frac2[..2].parse().ok()?;
    // Third decimal rounds half-up into hundredths.
    let round = if frac2.len() > 2 && frac2.as_bytes()[2] >= b'5' {
        1
    } else {
        0
    };
    Some(whole * 100 + frac + round)
}

/// Unit cents after `pct_x100` percent off `list_cents`,
/// rounded half-up to the cent. Slice 21.
fn discounted_unit_cents(list_cents: i64, pct_x100: i64) -> i64 {
    let num = list_cents as i128 * (10_000 - pct_x100) as i128;
    ((num + 5_000) / 10_000) as i64
}

/// Percent off (hundredths) implied by list -> unit, half-up.
fn pct_x100_from_prices(list_cents: i64, unit_cents: i64) -> i64 {
    if list_cents <= 0 {
        return 0;
    }
    let num = (list_cents - unit_cents) as i128 * 10_000;
    ((num + (list_cents as i128) / 2) / list_cents as i128) as i64
}

/// Validate a slice 21 discount entry. Mode 0: percent off
/// list; mode 1: set unit price. Reason is required — it is
/// recorded on the price exception. Returns the LineDiscount.
fn discount_entry(
    mode: usize,
    pct_text: &str,
    price_text: &str,
    reason: &str,
    list_cents: i64,
) -> Result<LineDiscount, String> {
    let reason = reason.trim().to_string();
    if reason.is_empty() {
        return Err("Discount needs a reason — it is recorded with the sale.".into());
    }
    if reason.chars().count() > 200 {
        return Err("Discount reason must be 200 characters or fewer.".into());
    }
    if list_cents <= 0 {
        return Err("This line has no list price to discount.".into());
    }
    let (unit_cents, pct_x100) = if mode == 1 {
        let unit = parse_cents(price_text);
        if unit < 0 {
            return Err("Unit price cannot be below $0.00.".into());
        }
        if unit >= list_cents {
            return Err(format!(
                "Unit price {} is not below list {} — no discount to record.",
                money(unit),
                money(list_cents)
            ));
        }
        (unit, pct_x100_from_prices(list_cents, unit))
    } else {
        let pct = parse_pct_x100(pct_text)
            .ok_or_else(|| "Discount percent must be a number like 10 or 12.5.".to_string())?;
        if pct <= 0 || pct > 10_000 {
            return Err("Discount percent must be over 0 and at most 100.".into());
        }
        (discounted_unit_cents(list_cents, pct), pct)
    };
    Ok(LineDiscount {
        unit_cents,
        pct_x100,
        reason,
    })
}

/// Last completed transaction, kept so F7/F8/F12 act on it after
/// the cart has cleared. Customer email/name are snapshotted at
/// completion (the till customer may change before F12).
#[derive(Clone)]
struct LastTxn {
    id: String,
    doc: String,
    customer_id: Option<String>,
    customer_name: String,
    customer_email: String,
}

/// Invoice / packing-slip preview (letter text rendered from the
/// edge InvoiceView). Print goes through the system printer (`lp`)
/// when present; Save writes a .txt — both honest, neither faked.
#[derive(Clone)]
struct DocView {
    title: String,
    file_stem: String,
    text: String,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    fn new(
        db_path: String,
        screen: Screen,
        screenshot_out: Option<String>,
        started: Instant,
        till_search_arg: String,
        inv_detail_arg: bool,
        cust_detail_arg: bool,
        checkout_db: Option<String>,
    ) -> Self {
        let (products, customers, vendors, store_name, store_id, org_id, db_load_ms, sf) =
            load_db(&db_path);
        // Embedded edge ONLY on an explicit DB copy (Edge::open writes)
        // — or on a fresh DB path (missing/empty file), where first-run
        // setup is the whole point and there is no real DB to protect.
        let fresh_path = std::fs::metadata(&db_path)
            .map(|m| m.len() == 0)
            .unwrap_or(true);
        let mut fresh_live = false;
        let (edge_base, checkout_db_label) = match &checkout_db {
            Some(copy_path) => match start_edge(copy_path, &store_id, &org_id, &store_name) {
                Ok(base) => (Some(base), Some(copy_path.clone())),
                Err(e) => {
                    eprintln!("checkout edge failed to start on copy: {e}");
                    (None, Some(format!("{copy_path} (edge failed: {e})")))
                }
            },
            None if fresh_path => match start_edge(&db_path, &store_id, &org_id, &store_name) {
                Ok(base) => {
                    fresh_live = true;
                    (Some(base), Some(format!("LIVE (new database): {db_path}")))
                }
                Err(e) => {
                    eprintln!("first-run edge failed to start on fresh DB: {e}");
                    (None, None)
                }
            },
            None => (None, None),
        };
        // Seed a realistic counter cart from real catalog rows.
        let find = |sku: &str| products.iter().position(|p| p.sku == sku);
        let find_name = |vendor: &str, needle: &str| {
            products
                .iter()
                .position(|p| p.vendor == vendor && p.name.to_lowercase().contains(needle))
        };
        let mut cart = Vec::new();
        if let Some(i) = find("F4031X-001") {
            cart.push(CartLine {
                product: i,
                qty: 2,
                note: Some("Gennex 32 shots/fl oz · OC-130".into()),
                misc: None,
                disc: None,
                uom: None,
            });
        }
        if let Some(i) = find("8110-001") {
            cart.push(CartLine {
                product: i,
                qty: 1,
                note: Some("Sansin · 48 shots/fl oz".into()),
                misc: None,
                disc: None,
                uom: None,
            });
        }
        if let Some(i) = find_name("Bennett", "roller") {
            cart.push(CartLine {
                product: i,
                qty: 1,
                note: None,
                misc: None,
                disc: None,
                uom: None,
            });
        }
        if let Some(i) = find_name("Pintar", "brush") {
            cart.push(CartLine {
                product: i,
                qty: 2,
                note: None,
                misc: None,
                disc: None,
                uom: None,
            });
        }
        let inv_detail = if inv_detail_arg && !products.is_empty() {
            Some(0)
        } else {
            None
        };
        let cust_detail = if cust_detail_arg && !customers.is_empty() {
            Some(0)
        } else {
            None
        };
        let daily = load_daily_work(&db_path);
        let colours = load_colours(&db_path);
        let salespeople = load_salespeople(&db_path);
        let mut app = Self {
            products,
            customers,
            vendors,
            db_path,
            db_load_ms,
            store_name: store_name.clone(),
            screen,
            till_search: till_search_arg,
            cart,
            price_level: 0,
            till_customer: None,
            job_name: String::new(),
            po_number: String::new(),
            selected_line: Some(0),
            tender_kind: 0,
            cash_text: String::new(),
            tender2_kind: 1,
            tender2_text: String::new(),
            tender_focus_col: 0,
            tender_open: false,
            tender_focus_pending: false,
            order_type: 0,
            salespeople,
            salesperson_pick: None,
            misc_open: false,
            misc_desc: String::new(),
            misc_qty: "1".into(),
            misc_price: String::new(),
            ar_cache: None,
            disc_open: false,
            disc_mode: 0,
            disc_pct_text: String::new(),
            disc_price_text: String::new(),
            disc_reason: String::new(),
            job_pick: None,
            job_cache: None,
            preview_lines: Vec::new(),
            status_msg: None,
            preview: None,
            preview_sig: String::new(),
            hold_ids: Vec::new(),
            hold_pick: 0,
            return_doc: String::new(),
            return_hits: Vec::new(),
            return_tx: None,
            reason_codes: Vec::new(),
            reason_pick: 0,
            edge_base,
            checkout_db_label,
            store_id,
            org_id,
            live_mode: fresh_live,
            login_email: String::new(),
            login_password: String::new(),
            session: None,
            session_role: String::new(),
            bg_status_rx: None,
            bg_status_label: String::new(),
            inv_search: String::new(),
            inv_vendor: "All vendors".into(),
            inv_filtered: Vec::new(),
            inv_filter_ms: 0.0,
            inv_dirty: true,
            inv_detail,
            inv_tab: 0,
            inv_tab_lines: Vec::new(),
            reorder_min: String::new(),
            reorder_max: String::new(),
            reorder_qty: String::new(),
            cust_search: String::new(),
            cust_filtered: Vec::new(),
            cust_dirty: true,
            cust_detail,
            cust_tab: 0,
            cust_tab_lines: Vec::new(),
            cust_form: None,
            cf_name: String::new(),
            cf_contact: String::new(),
            cf_type: "retail".into(),
            cf_phone: String::new(),
            cf_email: String::new(),
            cf_address: String::new(),
            cf_city: String::new(),
            cf_province: String::new(),
            cf_postal: String::new(),
            cf_terms: "NET30".into(),
            cf_notes: String::new(),
            job_code: String::new(),
            job_name_new: String::new(),
            contact_rows: Vec::new(),
            contact_edit_id: String::new(),
            ct_name: String::new(),
            ct_role: String::new(),
            ct_email: String::new(),
            ct_phone: String::new(),
            ct_primary: false,
            crm_note_open: false,
            crm_note_text: String::new(),
            po_vendor: String::new(),
            po_search: String::new(),
            po_lines: Vec::new(),
            po_list: Vec::new(),
            po_pick: 0,
            po_recv_lines: Vec::new(),
            po_recv_for: String::new(),
            po_tab: 0,
            sugg_days: "30".into(),
            sugg_lead: "7".into(),
            sugg_groups: Vec::new(),
            minmax_lines: Vec::new(),
            vendor_rows: Vec::new(),
            vendor_edit_id: String::new(),
            vf_name: String::new(),
            vf_contact: String::new(),
            vf_email: String::new(),
            vf_phone: String::new(),
            inv_mode: 0,
            count_name: String::new(),
            count_id: String::new(),
            count_status: String::new(),
            count_search: String::new(),
            count_qty: String::new(),
            count_pick: None,
            count_lines: Vec::new(),
            count_confirm: false,
            imp_path: String::new(),
            imp_refresh_type_uom: false,
            imp_rows: Vec::new(),
            imp_result_lines: Vec::new(),
            label_search: String::new(),
            label_queue: Vec::new(),
            label_host: String::new(),
            label_port: String::new(),
            edi_vendor: String::new(),
            edi_out_dir: String::new(),
            edi_doc_type: 0,
            edi_intake_path: String::new(),
            edi_intake_text: String::new(),
            edi_price_app_id: String::new(),
            edi_reviewed_by: String::new(),
            edi_catalog_path: String::new(),
            edi_lines: Vec::new(),
            inv_stock_filter: 0,
            report_pick: 0,
            report_from: String::new(),
            report_to: String::new(),
            report_title: String::new(),
            report_lines: Vec::new(),
            report_tab: 0,
            report_table: None,
            session_user_id: String::new(),
            till_id: String::new(),
            till_line: String::new(),
            opening_float_text: "150.00".into(),
            counted_text: String::new(),
            retained_text: String::new(),
            close_notes: String::new(),
            closeout_lines: Vec::new(),
            closeout_csv: None,
            close_confirm: false,
            sf_code: sf[0].clone(),
            sf_name: store_name.clone(),
            sf_country: sf[1].clone(),
            sf_region: sf[2].clone(),
            sf_postal: sf[3].clone(),
            sf_currency: sf[4].clone(),
            sf_timezone: sf[5].clone(),
            settings_tax_line: String::new(),
            inv_edit_for: None,
            inv_edit_name: String::new(),
            inv_edit_list: String::new(),
            inv_edit_cost: String::new(),
            inv_edit_upc: String::new(),
            inv_edit_category: String::new(),
            inv_edit_uom: String::new(),
            alt_uom_code: String::new(),
            alt_uom_factor: String::new(),
            alt_uom_price: String::new(),
            alt_uom_sellable: true,
            alt_uom_purchasable: false,
            demo_menu_open: false,
            daily,
            colours,
            colour_query_cached: String::new(),
            colour_hits: Vec::new(),
            pending_colour: None,
            colour_history_open: false,
            colour_history_lines: Vec::new(),
            colour_ms: 0.0,
            sansin_mcp: None,
            sansin_mcp_failed: false,
            sansin_queried: Vec::new(),
            nav_top: load_nav_top(),
            theme: load_theme(),
            last_txn: None,
            doc_view: None,
            void_open: false,
            void_reason: String::new(),
            draft_prompt: load_draft_from(&draft_path()),
            draft_sig: String::new(),
            deposit_open: false,
            deposit_text: String::new(),
            deposit_kind: 0,
            override_open: false,
            override_users: Vec::new(),
            override_pick: 0,
            override_pin: String::new(),
            override_reason: String::new(),
            override_approved: None,
            override_approver_id: None,
            override_token: None,
            guardrail_blocked: None,
            help_open: false,
            layaway_pay: None,
            layaway_pay_text: String::new(),
            layaway_pay_kind: 0,
            layaway_pay_error: None,
            settings_tab: 0,
            settings_fetched: [false; 9],
            tax_lines: Vec::new(),
            admin_users: Vec::new(),
            user_sel: None,
            uf_email: String::new(),
            uf_name: String::new(),
            uf_role: 0,
            uf_active: true,
            uf_password: String::new(),
            uf_pin: String::new(),
            hw_receipt_host: String::new(),
            hw_receipt_port: String::new(),
            hw_zpl_host: String::new(),
            hw_zpl_port: String::new(),
            hw_provider: String::new(),
            hw_reader: String::new(),
            hw_location: String::new(),
            hw_lines: Vec::new(),
            price_level_lines: Vec::new(),
            price_level_edits: Vec::new(),
            pricing_rules: Vec::new(),
            rule_sel: None,
            rule_method: String::new(),
            rule_value: String::new(),
            rule_margin: String::new(),
            mcp_colorx_text: config_get("colorx_mcp").unwrap_or_default(),
            mcp_sansin_text: config_get("sansin_mcp").unwrap_or_default(),
            backups: Vec::new(),
            backups_dir: String::new(),
            pending_restore: String::new(),
            restore_confirm: None,
            audit_lines: Vec::new(),
            sync_line: String::new(),
            email_line: String::new(),
            tax_rate_edits: Vec::new(),
            eco_rate_edits: Vec::new(),
            tax_eco_unverified: String::new(),
            smtp_host: String::new(),
            smtp_port: String::new(),
            smtp_tls: "starttls".into(),
            smtp_username: String::new(),
            smtp_password: String::new(),
            smtp_from: String::new(),
            smtp_password_set: false,
            smtp_configured: false,
            smtp_status: String::new(),
            needs_setup: false,
            setup_banner: false,
            setup_dismissed: false,
            setup_demo: false,
            su_store_name: if store_name == "New store" {
                String::new()
            } else {
                store_name.clone()
            },
            su_store_code: sf[0].clone(),
            su_country: if sf[1].is_empty() {
                "CA".into()
            } else {
                sf[1].clone()
            },
            su_region: if sf[2].is_empty() {
                "BC".into()
            } else {
                sf[2].clone()
            },
            su_currency: if sf[4].is_empty() {
                "CAD".into()
            } else {
                sf[4].clone()
            },
            su_timezone: if sf[5].is_empty() {
                "America/Vancouver".into()
            } else {
                sf[5].clone()
            },
            su_admin_name: String::new(),
            su_admin_email: String::new(),
            su_password: String::new(),
            su_password2: String::new(),
            screenshot_out,
            frames: 0,
            started,
            first_frame_ms: None,
        };
        // Autosave baseline = the seeded cart, so merely launching
        // never writes a draft; the first real mutation does. A
        // pending recovery prompt also blocks autosave until the
        // operator chooses (see autosave_draft).
        app.draft_sig = app.ticket_sig();
        // Screenshot/demo harness (labelled DEMO in the preview):
        // --demo-doc invoice|packing, --demo-void.
        let args: Vec<String> = std::env::args().collect();
        for w in args.windows(2) {
            if w[0] == "--demo-doc" {
                app.demo_doc(&w[1]);
            }
        }
        if args.iter().any(|a| a == "--demo-void") {
            app.void_open = true;
        }
        if args.iter().any(|a| a == "--demo-split") {
            // Slice 27 two-column tender demo: Mastercard +
            // Visa side by side (amounts filled at screenshot
            // time from the seeded cart total by the harness
            // operator; blank = remainder/exact rules apply).
            app.tender_kind = 2; // Mastercard
            app.cash_text = "50.00".into();
            app.tender2_kind = 1; // Visa
            app.tender2_text = String::new();
            app.tender_focus_col = 1;
            app.tender_open = true;
            app.tender_focus_pending = true;
        }
        if args.iter().any(|a| a == "--demo-tender") {
            // Screenshot harness: open the Complete Sale tender modal
            // (labelled demo via --demo-* capture; cart is real seed).
            app.tender_open = true;
            app.tender_focus_pending = true;
        }
        if args.iter().any(|a| a == "--demo-deposit") {
            app.deposit_open = true;
        }
        if args.iter().any(|a| a == "--demo-override") {
            app.open_override();
        }
        if args.iter().any(|a| a == "--demo-crm-note") {
            app.crm_note_open = true;
        }
        if args.iter().any(|a| a == "--demo-contacts") {
            app.screen = Screen::Customers;
            if !app.customers.is_empty() {
                app.cust_detail = Some(0);
                app.cust_tab = 1;
                let c = app.customers[0].clone();
                app.cust_fetch_tab(&c);
            }
        }
        if args.iter().any(|a| a == "--demo-ccp") {
            app.screen = Screen::Reports;
            app.ccp_capture();
        }
        if args.iter().any(|a| a == "--demo-help") {
            app.help_open = true;
        }
        if args.iter().any(|a| a == "--demo-misc") {
            // Screenshot harness (seed/selftest DB): F3 dialog
            // prefilled, first customer attached so the balance
            // callout + salesperson picker show with real rows.
            app.screen = Screen::Till;
            if !app.customers.is_empty() {
                app.till_customer = Some(0);
                app.price_level = level_index_for_customer(&app.customers[0]);
            }
            if !app.salespeople.is_empty() {
                app.salesperson_pick = Some(0);
            }
            app.misc_desc = "Delivery / misc charge (seed demo)".into();
            app.misc_qty = "1".into();
            app.misc_price = "25.00".into();
            app.misc_open = true;
        }
        if args.iter().any(|a| a == "--demo-discount") {
            // Screenshot harness (seed/selftest DB): Till with a
            // manual line discount applied + cash tendered, so
            // denominations/Complete pinned layout shows.
            app.screen = Screen::Till;
            if !app.customers.is_empty() {
                app.till_customer = Some(0);
                app.price_level = level_index_for_customer(&app.customers[0]);
            }
            if app.cart.is_empty() {
                // First priced product (MISC is $0, no discount).
                if let Some(idx) = app.products.iter().position(|pr| pr.list_cents > 0) {
                    app.cart.push(CartLine {
                        product: idx,
                        qty: 1,
                        note: None,
                        misc: None,
                        disc: None,
                        uom: None,
                    });
                }
            }
            if let Some(line) = app.cart.first_mut() {
                let list = app.products[line.product].list_cents;
                line.disc = discount_entry(0, "10", "", "seed demo discount", list).ok();
            }
            app.selected_line = Some(0);
            app.tender_kind = 0;
            app.cash_text = "100.00".into();
            app.draft_sig = app.ticket_sig();
        }
        if args.iter().any(|a| a == "--demo-uom") {
            // Screenshot harness (seed/selftest DB): first priced
            // product gets an in-memory case=12 alternate UOM
            // (labelled demo; nothing written), cart line sells
            // 2 cases, Job Name + Customer PO filled.
            app.screen = Screen::Till;
            if let Some(idx) = app.products.iter().position(|pr| pr.list_cents > 0) {
                if app.products[idx].alt_uoms.is_empty() {
                    app.products[idx].alt_uoms.push(AltUom {
                        id: "demo-case".into(),
                        code: "case".into(),
                        factor: rust_decimal::Decimal::from(12),
                        list_price: None,
                        sellable: true,
                        purchasable: true,
                    });
                }
                app.cart.clear();
                app.cart.push(CartLine {
                    product: idx,
                    qty: 2,
                    note: None,
                    misc: None,
                    disc: None,
                    uom: Some("case".into()),
                });
                app.selected_line = Some(0);
            }
            app.job_name = "Kitchen repaint".into();
            app.po_number = "PO-1042".into();
            app.draft_sig = app.ticket_sig();
        }
        if args.iter().any(|a| a == "--demo-menu") {
            app.screen = Screen::Till;
            app.demo_menu_open = true;
        }
        if args.iter().any(|a| a == "--demo-layaway-pay") {
            // Screenshot harness: open the pay dialog on the first
            // real layaway row from the (seed) DB; labelled demo
            // row only when the DB has none.
            let row = app.daily.layaways.first().cloned().unwrap_or(QueueRow {
                id: String::new(),
                doc: "TX-DEMO".into(),
                detail: "Demo customer (seed data)".into(),
                amount_cents: 11200,
                when: String::new(),
                balance_cents: 9200,
            });
            app.layaway_pay_text = format!(
                "{}.{:02}",
                row.balance_cents / 100,
                (row.balance_cents % 100).abs()
            );
            app.layaway_pay = Some(row);
        }
        // Slice 12: --settings-tab <name> (screenshots), labelled
        // demo rows, and the first-run check. With an edge up
        // (COPY/live/fresh) setup-status is truth: needs_setup is
        // exactly "users table empty", so Kiel's real DB (users
        // exist) can never trigger the setup screen. With no edge,
        // a zero-user DB only banners — read-only browsing is
        // never blocked.
        for w in args.windows(2) {
            if w[0] == "--settings-tab" {
                let want = w[1].to_lowercase();
                if let Some(i) = SETTINGS_TABS
                    .iter()
                    .position(|t| t.to_lowercase().starts_with(&want))
                {
                    app.settings_tab = i;
                    app.screen = Screen::Settings;
                }
            }
        }
        if args
            .iter()
            .any(|a| a == "--demo-reports" || a == "--demo-closeout")
        {
            app.demo_reports_rows(args.iter().any(|a| a == "--demo-closeout"));
        }
        if args.iter().any(|a| a == "--demo-colour") {
            app.demo_colour_rows();
        }
        if args.iter().any(|a| a == "--demo-inventory") {
            app.demo_inventory_rows();
        }
        if args.iter().any(|a| a == "--demo-receive") {
            app.demo_receive_rows();
        }
        if args.iter().any(|a| a == "--demo-suggested") {
            app.demo_suggested_rows();
        }
        if args.iter().any(|a| a == "--demo-count") {
            app.demo_count_rows();
        }
        if args.iter().any(|a| a == "--demo-price-import") {
            app.demo_price_import_rows();
        }
        if args.iter().any(|a| a == "--demo-labels") {
            app.demo_labels_rows();
        }
        if args.iter().any(|a| a == "--demo-edi") {
            app.demo_edi_rows();
        }
        if args.iter().any(|a| a == "--demo-settings") {
            app.demo_settings_rows();
        }
        if args.iter().any(|a| a == "--demo-firstrun") {
            app.needs_setup = true;
            app.setup_demo = true;
        } else if app.edge_base.is_some() {
            app.check_setup_status();
        } else if db_user_count(&app.db_path) == Some(0) {
            app.setup_banner = true;
        }
        app
    }

    /// Slice 20: a cart line's list price — the entered misc
    /// price for an F3 line, else the catalog list. The price
    /// level discount then applies the same way the edge matrix
    /// applies it, so GUI estimate and edge preview agree.
    fn line_list_cents(&self, l: &CartLine) -> i64 {
        match &l.misc {
            Some((_, cents)) => *cents,
            // Slice 27: alternate-UOM list (override, else base
            // list x factor) rounded to cents for display; the
            // payload carries the exact scale-4 Decimal.
            None => decimal_cents(self.line_list_decimal(l)),
        }
    }

    /// Slice 27: the line's selected alternate UOM row, when
    /// one is picked and still exists on the product.
    fn line_alt<'a>(&'a self, l: &CartLine) -> Option<&'a AltUom> {
        let code = l.uom.as_ref()?;
        self.products[l.product]
            .alt_uoms
            .iter()
            .find(|a| a.code.eq_ignore_ascii_case(code))
    }

    /// Exact list price per selected unit (scale 4).
    fn line_list_decimal(&self, l: &CartLine) -> rust_decimal::Decimal {
        let pr = &self.products[l.product];
        match self.line_alt(l) {
            Some(alt) => alt_list_decimal(pr.list_cents, alt.factor, alt.list_price),
            None => rust_decimal::Decimal::new(pr.list_cents, 2),
        }
    }

    /// Exact cost per selected unit: base standard cost x
    /// factor (scale 4), so margin/below-cost math at the
    /// edge compares like with like.
    fn line_cost_decimal(&self, l: &CartLine) -> rust_decimal::Decimal {
        let pr = &self.products[l.product];
        let base = rust_decimal::Decimal::new(pr.cost_cents, 2);
        let mut v = match self.line_alt(l) {
            Some(alt) => base * alt.factor,
            None => base,
        };
        v.rescale(4);
        v
    }

    /// Base units this line moves out of stock: qty x factor,
    /// exact Decimal (qty alone in the base UOM).
    fn line_base_qty(&self, l: &CartLine) -> rust_decimal::Decimal {
        let qty = rust_decimal::Decimal::from(l.qty);
        match self.line_alt(l) {
            Some(alt) => qty * alt.factor,
            None => qty,
        }
    }

    fn line_unit_cents(&self, l: &CartLine) -> i64 {
        // Slice 21: a manual discount/override price IS the
        // final unit price — the level does not stack on it.
        if let Some(d) = &l.disc {
            return d.unit_cents;
        }
        let off = PRICE_LEVELS[self.price_level].1;
        self.line_list_cents(l) * (100 - off) / 100
    }

    /// Pre-surcharge total for the tender amount itself: the
    /// card surcharge is added by the edge on top of the
    /// tendered amount, so tendering the preview grand (which
    /// includes the fee) would over-tender a card.
    fn tender_base_cents(&self) -> i64 {
        match self.preview {
            Some((sub, tax, eco, _, _)) => sub + tax + eco,
            None => self.totals().3,
        }
    }

    fn line_name(&self, l: &CartLine) -> String {
        match &l.misc {
            Some((desc, _)) => desc.clone(),
            None => self.products[l.product].name.clone(),
        }
    }

    /// The catalog MISC item an F3 line rides on, if one exists.
    /// Exact SKU "MISC" (case-insensitive) — never a guess at a
    /// near-match, which could be a real stocked product.
    fn misc_product(&self) -> Option<usize> {
        misc_product_index(&self.products)
    }

    fn refilter_inventory(&mut self) {
        let t = Instant::now();
        let q = self.inv_search.trim().to_lowercase();
        self.inv_filtered = self
            .products
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                let on_hand = parse_decimal(&p.on_hand).unwrap_or_default();
                let stock_ok = match self.inv_stock_filter {
                    1 => on_hand > rust_decimal::Decimal::ZERO,
                    2 => on_hand == rust_decimal::Decimal::ZERO,
                    3 => on_hand < rust_decimal::Decimal::ZERO,
                    4 => p.upc.trim().is_empty(),
                    5 => p.cost_cents == 0,
                    _ => true,
                };
                stock_ok
                    && (self.inv_vendor == "All vendors" || p.vendor == self.inv_vendor)
                    && (q.is_empty() || p.search_text.contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        self.inv_filter_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.inv_dirty = false;
    }

    fn refilter_customers(&mut self) {
        let q = self.cust_search.trim().to_lowercase();
        self.cust_filtered = self
            .customers
            .iter()
            .enumerate()
            .filter(|(_, c)| q.is_empty() || c.search_text.contains(&q))
            .map(|(i, _)| i)
            .collect();
        self.cust_dirty = false;
    }

    fn totals(&self) -> (i64, i64, i64, i64) {
        // Local estimate (GST 5% + PST 7% BC). Checkout response is authoritative.
        let subtotal: i64 = self
            .cart
            .iter()
            .map(|l| self.line_unit_cents(l) * l.qty)
            .sum();
        let gst = subtotal * 5 / 100;
        let pst = subtotal * 7 / 100;
        (subtotal, gst, pst, subtotal + gst + pst)
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let theme = self.theme;
        let ctx = ui.ctx().clone();
        if self.first_frame_ms.is_none() {
            self.first_frame_ms = Some(self.started.elapsed().as_secs_f64() * 1000.0);
            eprintln!(
                "rust-pos-egui: {} products, db load {:.1} ms, first frame {:.1} ms",
                self.products.len(),
                self.db_load_ms,
                self.first_frame_ms.unwrap()
            );
        }
        self.frames += 1;
        self.poll_bg_status(&ctx);
        if self.screenshot_out.is_some() {
            ctx.request_repaint();
            if self.frames == 12 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            if self.frames > 240 {
                // Screenshot reply never arrived (some headless compositors) — never hang.
                eprintln!("screenshot: no reply from compositor, closing");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            let events = ctx.input(|i| i.events.clone());
            for e in events {
                if let egui::Event::Screenshot { image, .. } = e {
                    if let Some(out) = self.screenshot_out.take() {
                        let [w, h] = image.size;
                        let mut buf = image::RgbaImage::new(w as u32, h as u32);
                        for (i, px) in image.pixels.iter().enumerate() {
                            buf.put_pixel(
                                (i % w) as u32,
                                (i / w) as u32,
                                image::Rgba([px.r(), px.g(), px.b(), px.a()]),
                            );
                        }
                        buf.save(&out).expect("save screenshot");
                        eprintln!("screenshot saved: {out} ({w}x{h})");
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        // F1 Help from any screen (slice 11), but never behind another
        // modal or while typing in a text field. F1 still closes Help.
        let f1_modal_blocks = self.any_modal_open() && !self.help_open;
        if fkey_shortcuts_allowed(f1_modal_blocks, ctx.text_edit_focused())
            && ctx.input(|i| i.key_pressed(egui::Key::F1))
        {
            self.help_open = !self.help_open;
        }
        // ---- nav: left rail (default) or top bar; toggle persisted ----
        let daily_total = self.daily.total();
        let nav_items: [(String, Option<Screen>); 7] = [
            (
                if daily_total > 0 {
                    format!("Daily Work ({daily_total})")
                } else {
                    "Daily Work".to_string()
                },
                Some(Screen::DailyWork),
            ),
            ("Point of Sale".into(), Some(Screen::Till)),
            ("Inventory".into(), Some(Screen::Inventory)),
            ("Customers".into(), Some(Screen::Customers)),
            ("Purchasing".into(), Some(Screen::Purchasing)),
            ("Reports".into(), Some(Screen::Reports)),
            ("Settings".into(), Some(Screen::Settings)),
        ];
        if self.nav_top {
            egui::Panel::top(egui::Id::new("nav_top"))
                .exact_size(58.0)
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme.nav_bg)
                        .inner_margin(egui::Margin::symmetric(12, 8)),
                )
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(
                            egui::RichText::new("Rust POS")
                                .size(20.0)
                                .strong()
                                .color(theme.on_accent),
                        );
                        ui.add_space(14.0);
                        for (label, target) in &nav_items {
                            let selected = *target == Some(self.screen);
                            let btn =
                                egui::Button::new(egui::RichText::new(label).size(15.0).color(
                                    if target.is_some() || selected {
                                        theme.on_accent
                                    } else {
                                        theme.nav_muted
                                    },
                                ))
                                .fill(if selected { theme.accent } else { theme.nav_bg })
                                .stroke(egui::Stroke::NONE)
                                .min_size(egui::vec2(106.0, 40.0));
                            if ui.add_enabled(target.is_some(), btn).clicked() {
                                if let Some(t) = target {
                                    self.screen = *t;
                                }
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Nav: Top").clicked() {
                                self.nav_top = false;
                                save_nav_top(false);
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "v{} · {} products",
                                    env!("CARGO_PKG_VERSION"),
                                    self.products.len()
                                ))
                                .size(15.0)
                                .color(theme.nav_text_muted),
                            );
                        });
                    });
                });
        } else {
            egui::Panel::left(egui::Id::new("nav"))
                .exact_size(184.0)
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme.nav_bg)
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Rust POS")
                            .size(22.0)
                            .strong()
                            .color(theme.on_accent),
                    );
                    ui.label(
                        egui::RichText::new(format!("{} · MAIN · CAD", self.store_name))
                            .size(15.0)
                            .color(theme.nav_text_muted),
                    );
                    ui.add_space(18.0);
                    for (label, target) in &nav_items {
                        if nav_item(
                            theme,
                            ui,
                            label,
                            *target == Some(self.screen),
                            target.is_some(),
                        ) {
                            if let Some(t) = target {
                                self.screen = *t;
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Rust POS egui v{}\n{} products · {} customers\nDB load {:.1} ms{}",
                                env!("CARGO_PKG_VERSION"),
                                self.products.len(),
                                self.customers.len(),
                                self.db_load_ms,
                                if self.live_mode {
                                    "\nLIVE mode"
                                } else if self.edge_base.is_some() {
                                    "\nCOPY MODE checkout"
                                } else {
                                    "\nread-only"
                                }
                            ))
                            .size(15.0)
                            .color(theme.nav_text_muted),
                        );
                        if ui.button("Nav: Left").clicked() {
                            self.nav_top = true;
                            save_nav_top(true);
                        }
                    });
                });
        }

        self.autosave_draft();
        // ---- main ----
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme.bg)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ui, |ui| {
                if self.needs_setup && !self.setup_dismissed {
                    self.setup_screen(ui);
                    return;
                }
                if self.setup_banner && self.edge_base.is_none() {
                    egui::Frame::new()
                        .fill(theme.amber_bg)
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "First-run setup is still needed (no users yet). Browsing stays read-only until you enable live mode and create the first admin.",
                                    )
                                    .color(theme.amber_text),
                                );
                                if ui.button("Enable live mode + set up").clicked() {
                                    self.enable_live_mode();
                                }
                            });
                        });
                    ui.add_space(8.0);
                }
                match self.screen {
                Screen::DailyWork => self.daily_work_screen(ui),
                Screen::Till => self.till(ui),
                Screen::Inventory => self.inventory(ui),
                Screen::Customers => self.customers_screen(ui),
                Screen::Purchasing => self.purchasing_screen(ui),
                Screen::Reports => self.reports_screen(ui),
                    Screen::Settings => self.settings_screen(ui),
                }
            });
        self.modals(&ctx);
        self.tender_modal(&ctx);
        self.slice10_modals(&ctx);
        self.slice11_modals(&ctx);
        self.slice20_modals(&ctx);
        self.slice21_modals(&ctx);
    }
}

fn app_icon() -> egui::IconData {
    // Navy rounded square + white ticket band, drawn procedurally so
    // no binary asset / mode problem can recur.
    let (w, h) = (64u32, 64u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let (r, g, b) =
                if (18..46).contains(&x) && (14..50).contains(&y) && !(30..36).contains(&y) {
                    (255, 255, 255)
                } else {
                    (0x1b, 0x3a, 0x5c)
                };
            rgba[i] = r;
            rgba[i + 1] = g;
            rgba[i + 2] = b;
            rgba[i + 3] = 255;
        }
    }
    egui::IconData {
        rgba,
        width: w,
        height: h,
    }
}

fn main() -> eframe::Result {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let mut db_path = format!(
        "{}/pos-desktop.db",
        std::env::var("HOME").unwrap_or_default()
    );
    let mut screen = Screen::Till;
    let mut screenshot_out: Option<String> = None;
    let mut size = [1600.0_f32, 900.0_f32];
    let mut size_given = false;
    let mut till_search_arg = String::new();
    let mut inv_detail_arg = false;
    let mut cust_detail_arg = false;
    let mut checkout_db: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                i += 1;
                db_path = args.get(i).cloned().unwrap_or(db_path);
            }
            "--screen" => {
                i += 1;
                match args.get(i).map(|s| s.as_str()) {
                    Some("inventory") => screen = Screen::Inventory,
                    Some("customers") => screen = Screen::Customers,
                    Some("purchasing") => screen = Screen::Purchasing,
                    Some("reports") => screen = Screen::Reports,
                    Some("settings") => screen = Screen::Settings,
                    Some("daily") => screen = Screen::DailyWork,
                    _ => {}
                }
            }
            "--checkout-db" => {
                i += 1;
                checkout_db = args.get(i).cloned();
            }
            "--cust-detail" => {
                cust_detail_arg = true;
            }
            "--demo-doc" => {
                i += 1; // value read by App::new
            }
            "--demo-void"
            | "--demo-split"
            | "--demo-tender"
            | "--demo-deposit"
            | "--demo-override"
            | "--demo-help"
            | "--demo-layaway-pay"
            | "--demo-settings"
            | "--demo-firstrun"
            | "--demo-reports"
            | "--demo-closeout"
            | "--demo-inventory"
            | "--demo-receive"
            | "--demo-colour"
            | "--demo-crm-note"
            | "--demo-contacts"
            | "--demo-ccp"
            | "--demo-suggested"
            | "--demo-count"
            | "--demo-price-import"
            | "--demo-labels"
            | "--demo-misc"
            | "--demo-discount"
            | "--demo-uom"
            | "--demo-menu"
            | "--demo-edi" => {}
            "--settings-tab" => {
                i += 1; // value read by App::new
            }
            "--nav" | "--theme" => {
                i += 1; // value read by load_nav_top / load_theme
            }
            "--selftest-checkout" => {
                std::process::exit(selftest_checkout());
            }
            "--test-sansin" => {
                // Real tint-mcp: search Cloud Wh, fetch first identity gallon.
                let run = (|| -> Result<String, String> {
                    let p = mcp_call(
                        "Sansin",
                        "search_colours",
                        serde_json::json!({"query": "Cloud Wh", "limit": 25}),
                    )?;
                    let hits = p["results"].as_array().cloned().unwrap_or_default();
                    let h = hits.first().ok_or("no Sansin Cloud White hits")?;
                    let lines = sansin_get_formula_identity(
                        h["interior"].as_bool().unwrap_or(false),
                        h["product"].as_str().unwrap_or(""),
                        h["family"].as_str().unwrap_or(""),
                        h["code"].as_str().unwrap_or(""),
                        h["colour"].as_str().unwrap_or(""),
                        "gallon",
                    )?;
                    Ok(format!(
                        "{} identities, first {} {} {} {} gallon: {}",
                        hits.len(),
                        h["product"].as_str().unwrap_or(""),
                        h["family"].as_str().unwrap_or(""),
                        h["code"].as_str().unwrap_or(""),
                        h["colour"].as_str().unwrap_or(""),
                        lines
                            .iter()
                            .map(|(a, b, d)| format!("{a} {b}x{d}"))
                            .collect::<Vec<_>>()
                            .join(" + ")
                    ))
                })();
                match run {
                    Ok(msg) => println!("SANSIN OK {msg}"),
                    Err(e) => {
                        eprintln!("SANSIN FAIL {e}");
                        std::process::exit(1);
                    }
                }
                return Ok(());
            }
            "--test-colorx" => {
                match mcp_get_formula("Gennex", "OC-130", "F549", "gallon") {
                    Ok(c) => println!(
                        "COLORX OC-130/F549 OK {}",
                        c.iter()
                            .map(|(a, b, d)| format!("{a} {b}x{d}"))
                            .collect::<Vec<_>>()
                            .join(" + ")
                    ),
                    Err(e) => {
                        eprintln!("COLORX FAIL {e}");
                        std::process::exit(1);
                    }
                }
                return Ok(());
            }
            "--version" => {
                println!("rust-pos-egui {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--till-search" => {
                i += 1;
                till_search_arg = args.get(i).cloned().unwrap_or_default();
            }
            "--inv-detail" => {
                inv_detail_arg = true;
            }
            "--screenshot" => {
                i += 1;
                screenshot_out = args.get(i).cloned();
            }
            "--size" => {
                i += 1;
                if let Some((w, h)) = args.get(i).and_then(|s| s.split_once('x')) {
                    size = [w.parse().unwrap_or(1600.0), h.parse().unwrap_or(900.0)];
                    size_given = true;
                }
            }
            other => eprintln!("unknown arg: {other}"),
        }
        i += 1;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_maximized(!size_given && screenshot_out.is_none())
            .with_min_inner_size([1024.0, 640.0])
            .with_title(concat!("Rust POS — egui v", env!("CARGO_PKG_VERSION")))
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Rust POS — egui",
        options,
        Box::new(move |cc| {
            style(&cc.egui_ctx, load_theme());
            Ok(Box::new(App::new(
                db_path,
                screen,
                screenshot_out,
                started,
                till_search_arg,
                inv_detail_arg,
                cust_detail_arg,
                checkout_db,
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fkey_gate_blocks_modals_and_text_fields() {
        assert!(fkey_shortcuts_allowed(false, false));
        assert!(!fkey_shortcuts_allowed(true, false));
        assert!(!fkey_shortcuts_allowed(false, true));
        assert!(!fkey_shortcuts_allowed(true, true));
    }
}
