//! Rust POS — egui interface (Daily Work, Till, Inventory,
//! Customers, Purchasing, Reports, Settings). Slice 5 adds Daily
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
//! Catalog/customers read READ-ONLY from the store DB. Checkout goes
//! through the embedded rp-edge HTTP API on 127.0.0.1 (same shape as
//! Tauri) and only against an explicit DB COPY (--checkout-db):
//! Edge::open migrates/seeds, so it never opens Kiel's real DB here.
//! Money is integer cents / Decimal — never float.

use eframe::egui;
use std::time::Instant;

// ---------- theme tokens ----------
// Token-based theming from the start (Kiel, Dec 24): screens read
// Theme tokens, never hardcoded colours. This slice ships only the
// clean default theme; Expanse/Mono/Dark/LCARS/TOS variants (see
// apps/shared-themes) come later once screens settle.
#[derive(Clone, Copy)]
struct Theme {
    #[allow(dead_code)] // theme variants (LCARS/Expanse) later
    name: &'static str,
    nav_bg: egui::Color32,
    nav_bg_dark: egui::Color32,
    nav_muted: egui::Color32,
    nav_text_muted: egui::Color32,
    accent: egui::Color32,
    accent_dark: egui::Color32,
    success: egui::Color32,
    bg: egui::Color32,
    panel: egui::Color32,
    border: egui::Color32,
    ink: egui::Color32,
    muted: egui::Color32,
    row_alt: egui::Color32,
    row_selected: egui::Color32,
    hover_bg: egui::Color32,
    active_bg: egui::Color32,
    selection_bg: egui::Color32,
    amber_bg: egui::Color32,
    amber_text: egui::Color32,
    error: egui::Color32,
    on_accent: egui::Color32,
    radius: f32,
    card_radius: f32,
    spacing: f32,
    font_body: f32,
    font_small: f32,
    font_heading: f32,
}

const CLEAN_THEME: Theme = Theme {
    name: "Clean",
    nav_bg: egui::Color32::from_rgb(0x1b, 0x3a, 0x5c),
    nav_bg_dark: egui::Color32::from_rgb(0x13, 0x2c, 0x47),
    nav_muted: egui::Color32::from_rgb(0x8f, 0xa6, 0xbb),
    nav_text_muted: egui::Color32::from_rgb(0xb9, 0xcb, 0xdb),
    accent: egui::Color32::from_rgb(0x0e, 0x7c, 0x86),
    accent_dark: egui::Color32::from_rgb(0x0a, 0x63, 0x6b),
    success: egui::Color32::from_rgb(0x1e, 0x8e, 0x4f),
    bg: egui::Color32::from_rgb(0xee, 0xf1, 0xf4),
    panel: egui::Color32::WHITE,
    border: egui::Color32::from_rgb(0xd4, 0xdb, 0xe2),
    ink: egui::Color32::from_rgb(0x1c, 0x27, 0x33),
    muted: egui::Color32::from_rgb(0x5d, 0x6d, 0x7d),
    row_alt: egui::Color32::from_rgb(0xf4, 0xf7, 0xfa),
    row_selected: egui::Color32::from_rgb(0xdc, 0xe9, 0xf5),
    hover_bg: egui::Color32::from_rgb(0xe3, 0xec, 0xf5),
    active_bg: egui::Color32::from_rgb(0xd7, 0xea, 0xec),
    selection_bg: egui::Color32::from_rgb(0xc9, 0xe6, 0xe9),
    amber_bg: egui::Color32::from_rgb(0xff, 0xf4, 0xdb),
    amber_text: egui::Color32::from_rgb(0x7a, 0x5a, 0x00),
    error: egui::Color32::from_rgb(0xb0, 0x23, 0x2a),
    on_accent: egui::Color32::WHITE,
    radius: 6.0,
    card_radius: 8.0,
    spacing: 8.0,
    font_body: 16.0,
    font_small: 15.0,
    font_heading: 22.0,
};

const EXPANSE_THEME: Theme = Theme {
    name: "Expanse Ops",
    nav_bg: egui::Color32::from_rgb(0x0a, 0x14, 0x24),
    nav_bg_dark: egui::Color32::from_rgb(0x05, 0x0b, 0x16),
    nav_muted: egui::Color32::from_rgb(0x6f, 0x8a, 0xa3),
    nav_text_muted: egui::Color32::from_rgb(0xa9, 0xc6, 0xd8),
    accent: egui::Color32::from_rgb(0xe8, 0x6a, 0x17),
    accent_dark: egui::Color32::from_rgb(0xb8, 0x50, 0x0e),
    success: egui::Color32::from_rgb(0x2e, 0xc4, 0x8a),
    bg: egui::Color32::from_rgb(0x0d, 0x18, 0x2a),
    panel: egui::Color32::from_rgb(0x14, 0x24, 0x3c),
    border: egui::Color32::from_rgb(0x2a, 0x44, 0x63),
    ink: egui::Color32::from_rgb(0xe6, 0xf2, 0xfa),
    muted: egui::Color32::from_rgb(0x9d, 0xb8, 0xcc),
    row_alt: egui::Color32::from_rgb(0x18, 0x2c, 0x48),
    row_selected: egui::Color32::from_rgb(0x1f, 0x42, 0x66),
    hover_bg: egui::Color32::from_rgb(0x1c, 0x36, 0x56),
    active_bg: egui::Color32::from_rgb(0x24, 0x44, 0x6a),
    selection_bg: egui::Color32::from_rgb(0x27, 0x52, 0x7d),
    amber_bg: egui::Color32::from_rgb(0x3d, 0x2c, 0x10),
    amber_text: egui::Color32::from_rgb(0xff, 0xc9, 0x7a),
    error: egui::Color32::from_rgb(0xff, 0x7a, 0x7a),
    on_accent: egui::Color32::WHITE,
    radius: 4.0,
    card_radius: 6.0,
    spacing: 8.0,
    font_body: 16.0,
    font_small: 15.0,
    font_heading: 22.0,
};
const LCARS_THEME: Theme = Theme {
    name: "LCARS",
    nav_bg: egui::Color32::from_rgb(0x00, 0x00, 0x00),
    nav_bg_dark: egui::Color32::from_rgb(0x1a, 0x12, 0x2e),
    nav_muted: egui::Color32::from_rgb(0x99, 0x99, 0xcc),
    nav_text_muted: egui::Color32::from_rgb(0xcc, 0x99, 0xcc),
    accent: egui::Color32::from_rgb(0xff, 0x99, 0x00),
    accent_dark: egui::Color32::from_rgb(0xcc, 0x66, 0x66),
    success: egui::Color32::from_rgb(0x99, 0xcc, 0x99),
    bg: egui::Color32::BLACK,
    panel: egui::Color32::from_rgb(0x11, 0x11, 0x22),
    border: egui::Color32::from_rgb(0x66, 0x66, 0x99),
    ink: egui::Color32::from_rgb(0xff, 0xcc, 0x99),
    muted: egui::Color32::from_rgb(0x99, 0x99, 0xcc),
    row_alt: egui::Color32::from_rgb(0x18, 0x18, 0x33),
    row_selected: egui::Color32::from_rgb(0x33, 0x33, 0x66),
    hover_bg: egui::Color32::from_rgb(0x22, 0x22, 0x44),
    active_bg: egui::Color32::from_rgb(0x44, 0x33, 0x55),
    selection_bg: egui::Color32::from_rgb(0x55, 0x44, 0x66),
    amber_bg: egui::Color32::from_rgb(0x33, 0x22, 0x00),
    amber_text: egui::Color32::from_rgb(0xff, 0xcc, 0x66),
    error: egui::Color32::from_rgb(0xff, 0x66, 0x66),
    on_accent: egui::Color32::BLACK,
    radius: 14.0,
    card_radius: 18.0,
    spacing: 8.0,
    font_body: 16.0,
    font_small: 15.0,
    font_heading: 22.0,
};
fn theme_by_name(n: &str) -> Theme {
    match n.to_lowercase().as_str() {
        "lcars" => LCARS_THEME,
        "expanse" | "expanse ops" => EXPANSE_THEME,
        _ => CLEAN_THEME,
    }
}
fn load_theme() -> Theme {
    let args: Vec<String> = std::env::args().collect();
    for w in args.windows(2) {
        if w[0] == "--theme" {
            return theme_by_name(&w[1]);
        }
    }
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.trim()
                    .strip_prefix("theme = ")
                    .map(|v| v.trim_matches('"').to_string())
            })
        })
        .map(|n| theme_by_name(&n))
        .unwrap_or(CLEAN_THEME)
}
fn save_theme(name: &str) {
    // Preserve other config lines (nav etc).
    let path = config_path();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old
        .lines()
        .filter(|l| !l.trim_start().starts_with("theme ="))
        .map(|l| l.to_string())
        .collect();
    lines.push(format!("theme = \"{name}\""));
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&path, lines.join("\n") + "\n");
}

#[derive(Clone)]
struct Product {
    id: String,
    sku: String,
    name: String,
    vendor: String,
    category: String,
    upc: String,
    list_cents: i64,
    cost_cents: i64,
    avg_cost_cents: i64,
    msrp_cents: i64,
    uom: String,
    product_type: String,
    sheen: String,
    paint_base: String,
    color_name: String,
    size_code: String,
    on_hand: String,
    // Real stock states (slice 5): allocated = ledger committed +
    // open layaway lines; on_order = ledger on-order + open PO
    // remaining (ordered - po_receive ledger); available =
    // on_hand - allocated. Will-call/delivery sales already deduct
    // on_hand at checkout, so they are NOT counted in allocated
    // (that would double-subtract); they live in Daily Work.
    allocated: String,
    on_order: String,
    available: String,
    search_text: String,
}

/// One row of the unified colour index. Identity is (system, code),
/// never name alone (three BM "Cloud White"s + Sansin 2003).
/// Shots-per-fluid-ounce travels with the system: Gennex 32,
/// Sansin 48 — never silently converted.
#[derive(Clone)]
struct Colour {
    system: String,
    code: String,
    name: String,
    collection: String,
    // Carried for the MCP formula fetch / swatch rendering step.
    #[allow(dead_code)]
    rgb_hex: String,
    #[allow(dead_code)]
    base: String,
    shots_per_fl_oz: i64, // 0 = unknown system, labelled as such
    search_text: String,
    // Sansin identity (interior, product, family) from tint-mcp
    // search_colours; identity is the whole tuple, never name alone.
    sansin: Option<(bool, String, String)>,
}

#[derive(Clone)]
struct QueueRow {
    /// Hold id / transaction id / PO id — the row action acts on
    /// THIS item (slice 11), never just switches screen.
    id: String,
    doc: String,
    detail: String,
    amount_cents: i64,
    when: String,
    /// Layaways only: grand_total - deposit_paid - pos_fee_total.
    balance_cents: i64,
}

/// Daily Work queues, read-only from the store DB (Decor Daily Work
/// takeaway: pending work is always visible, never buried).
/// Fulfilment is split (slice 11): will-call/pickup at the
/// counter vs deliveries out the door.
#[derive(Clone, Default)]
struct DailyWork {
    holds: Vec<QueueRow>,
    quotes: Vec<QueueRow>,
    layaways: Vec<QueueRow>,
    will_call: Vec<QueueRow>,  // will-call / pickup, open
    deliveries: Vec<QueueRow>, // delivery, open
    purchase_orders: Vec<QueueRow>,
}

impl DailyWork {
    fn total(&self) -> usize {
        self.holds.len()
            + self.quotes.len()
            + self.layaways.len()
            + self.will_call.len()
            + self.deliveries.len()
            + self.purchase_orders.len()
    }
}

#[derive(Clone)]
struct Customer {
    id: String,
    account: String,
    cust_type: String,
    name: String,
    contact: String,
    email: String,
    phone: String,
    address: String,
    city: String,
    province: String,
    postal: String,
    price_level: String,
    price_level_id: String,
    credit_limit_cents: i64,
    charge_enabled: bool,
    credit_hold: bool,
    terms: String,
    require_po: bool,
    require_job: bool,
    notes: String,
    search_text: String,
}

#[derive(Clone)]
struct CartLine {
    product: usize,
    qty: i64,
    note: Option<String>,
}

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
    tender_kind: usize, // 0 cash, 1 card, 2 charge
    cash_text: String,
    status_msg: Option<(bool, String)>, // (is_error, text)
    // price-preview from edge (authoritative totals when present)
    preview: Option<(i64, i64, i64, i64)>, // subtotal, tax, eco+fees, grand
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
    // inventory
    inv_search: String,
    inv_vendor: String, // "All vendors" or a vendor name
    inv_filtered: Vec<usize>,
    inv_filter_ms: f64,
    inv_dirty: bool,
    inv_detail: Option<usize>,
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
    // purchasing
    po_vendor: String,
    po_search: String,
    po_lines: Vec<(usize, i64)>,
    po_list: Vec<(String, String, String, String)>, // id, number, vendor/status, total
    po_pick: usize,
    // inventory stock filter: 0 all, 1 on hand, 2 zero, 3 negative, 4 no UPC, 5 no cost
    inv_stock_filter: usize,
    // reports
    report_pick: usize,
    report_from: String,
    report_to: String,
    report_title: String,
    report_lines: Vec<String>,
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
    nav_top: bool,
    theme: Theme,
    // slice 5: Daily Work + unified colour index
    daily: DailyWork,
    colours: Vec<Colour>,
    colour_query_cached: String,
    colour_hits: Vec<usize>,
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
    // slice 10: split tender, F11 deposit, manager override PIN
    split_on: bool,
    split_rows: Vec<SplitTender>,
    deposit_open: bool,
    deposit_text: String,
    deposit_kind: usize, // 0 cash, 1 card
    override_open: bool,
    override_users: Vec<(String, String)>, // (user_id, label)
    override_pick: usize,
    override_pin: String,
    override_reason: String,
    override_approved: Option<String>, // approver label, one-shot
    guardrail_blocked: Option<String>,
    // slice 11: Daily Work row actions, F1 help
    help_open: bool,
    layaway_pay: Option<QueueRow>, // layaway being paid (dialog)
    layaway_pay_text: String,
    layaway_pay_kind: usize, // 0 cash, 1 card, 2 charge
    layaway_pay_error: Option<String>,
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

/// One split-tender row (slice 10). kind: 0 cash, 1 card, 2 charge.
#[derive(Clone)]
struct SplitTender {
    kind: usize,
    amount_text: String,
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
            "Card/charge tenders ({}) exceed the total ({}) — only cash can overpay for change.",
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
/// Balance/overdue is not loaded in the GUI, so it is not invented
/// here; only the provable checks run.
fn guardrail_blocker(
    c: &Customer,
    po_number: &str,
    job_name: &str,
    tender_kind: usize, // 0 cash, 1 card, 2 charge
    total_cents: i64,
) -> Option<String> {
    if c.require_po && po_number.trim().is_empty() {
        return Some(format!(
            "{} requires a PO number — enter it in Purchase Order before completing.",
            c.name
        ));
    }
    if c.require_job && job_name.trim().is_empty() {
        return Some(format!(
            "{} requires a job name — enter it in Job / Ship To before completing.",
            c.name
        ));
    }
    if tender_kind == 2 {
        if c.credit_hold {
            return Some(format!(
                "{} is on CREDIT HOLD — charge is blocked. Take cash/card, or have the hold released on the customer record.",
                c.name
            ));
        }
        if !c.charge_enabled {
            return Some(format!(
                "Charge is not enabled for {} — take cash/card, or enable charge on the customer record.",
                c.name
            ));
        }
        if c.credit_limit_cents > 0 && total_cents > c.credit_limit_cents {
            return Some(format!(
                "This sale ({}) alone exceeds {}'s credit limit ({}) — charge blocked.",
                money(total_cents),
                c.name,
                money(c.credit_limit_cents)
            ));
        }
    }
    None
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

/// Ticket autosave draft (slice 9): cart + customer/job/PO/tender
/// persisted on every mutation so a crash/power loss never loses
/// the ticket. Local file only — never the store DB.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct DraftLine {
    product_id: String,
    sku: String,
    qty: i64,
    note: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct DraftTicket {
    version: u32,
    saved_unix: u64,
    lines: Vec<DraftLine>,
    customer_id: Option<String>,
    customer_label: String,
    price_level: usize,
    job_name: String,
    po_number: String,
    tender_kind: usize,
    cash_text: String,
}

fn draft_path() -> std::path::PathBuf {
    if let Ok(v) = std::env::var("RP_EGUI_DRAFT_PATH") {
        if !v.trim().is_empty() {
            return std::path::PathBuf::from(v);
        }
    }
    config_path()
        .parent()
        .map(|d| d.join("ticket-draft.json"))
        .unwrap_or_else(|| std::path::PathBuf::from("ticket-draft.json"))
}

fn save_draft_to(path: &std::path::Path, draft: &DraftTicket) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // Write-then-rename so a power cut mid-write cannot leave a
    // torn draft as the only copy.
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(draft).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn load_draft_from(path: &std::path::Path) -> Option<DraftTicket> {
    let text = std::fs::read_to_string(path).ok()?;
    let draft: DraftTicket = serde_json::from_str(&text).ok()?;
    if draft.version == 1 && !draft.lines.is_empty() {
        Some(draft)
    } else {
        None
    }
}

fn clear_draft_file() {
    let _ = std::fs::remove_file(draft_path());
}

/// Format a Decimal-as-JSON (string or number) as $x.xx using
/// string math only — money never goes through float here.
fn fmt_dec_money(v: &serde_json::Value) -> String {
    let raw = v
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| v.to_string());
    let raw = raw.trim();
    let (neg, raw) = match raw.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, raw),
    };
    let (whole, frac) = raw.split_once('.').unwrap_or((raw, ""));
    let mut digits: Vec<u8> = frac.bytes().take(3).collect();
    while digits.len() < 3 {
        digits.push(b'0');
    }
    let mut cents: i64 = whole.parse::<i64>().unwrap_or(0) * 100
        + (digits[0] - b'0') as i64 * 10
        + (digits[1] - b'0') as i64;
    if digits[2] >= b'5' {
        cents += 1; // round half up from the 3rd decimal
    }
    format!(
        "{}${}.{:02}",
        if neg && cents != 0 { "-" } else { "" },
        cents / 100,
        cents % 100
    )
}

fn fmt_dec_qty(v: &serde_json::Value) -> String {
    let raw = v
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| v.to_string());
    let raw = raw.trim().trim_end_matches('0').trim_end_matches('.');
    if raw.is_empty() || raw == "-" {
        "0".into()
    } else {
        raw.to_string()
    }
}

/// Render the edge InvoiceView (GET /pos/transactions/{id}/invoice)
/// as letter-size plain text. Packing slip: same lines, NO prices,
/// totals or tenders. Tint formula rides under its line.
fn render_doc_text(v: &serde_json::Value, packing: bool) -> String {
    let get = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let mut out = String::new();
    out.push_str(&format!("{}\n", get("store_name")));
    out.push_str(if packing {
        "PACKING SLIP\n"
    } else {
        "INVOICE\n"
    });
    let doc = {
        let d = get("invoice_number");
        if d.is_empty() {
            get("doc_number")
        } else {
            d
        }
    };
    out.push_str(&format!("Document: {doc}\n"));
    let created = get("created_at");
    if !created.is_empty() {
        out.push_str(&format!(
            "Date: {}\n",
            &created[..created.len().min(16)].replace('T', " ")
        ));
    }
    let cust = &v["customer"];
    let cname = cust["name"].as_str().unwrap_or("").trim();
    if !cname.is_empty() {
        let acct = cust["account_number"].as_str().unwrap_or("").trim();
        out.push_str(&format!(
            "Customer: {cname}{}\n",
            if acct.is_empty() {
                String::new()
            } else {
                format!(" ({acct})")
            }
        ));
    }
    if let Some(job) = v["job_name"].as_str().filter(|j| !j.trim().is_empty()) {
        out.push_str(&format!("Job: {job}\n"));
    }
    if let Some(po) = v["po_number"].as_str().filter(|j| !j.trim().is_empty()) {
        out.push_str(&format!("PO: {po}\n"));
    }
    if packing {
        if let Some(ship) = v.get("ship_to").filter(|s| !s.is_null()) {
            let parts: Vec<String> = [
                "name",
                "address_line1",
                "address_line2",
                "city",
                "province",
                "postal_code",
            ]
            .iter()
            .filter_map(|k| {
                ship[*k]
                    .as_str()
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
            })
            .collect();
            if !parts.is_empty() {
                out.push_str(&format!("Ship to: {}\n", parts.join(", ")));
            }
        }
    }
    out.push_str(&"-".repeat(72));
    out.push('\n');
    if let Some(lines) = v["lines"].as_array() {
        for l in lines {
            let sku = l["sku"].as_str().unwrap_or("");
            let desc = l["description"].as_str().unwrap_or("");
            let qty = fmt_dec_qty(&l["qty"]);
            let uom = l["uom"].as_str().unwrap_or("");
            if packing {
                out.push_str(&format!("{qty:>6} {uom:<6} {sku:<16} {desc}\n"));
            } else {
                out.push_str(&format!(
                    "{qty:>6} {uom:<6} {sku:<16} {desc}  @ {}  = {}\n",
                    fmt_dec_money(&l["unit_price"]),
                    fmt_dec_money(&l["line_total"])
                ));
            }
            if let Some(tint) = l.get("tint").filter(|t| !t.is_null()) {
                let formula: Vec<String> = tint["formula"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|f| {
                                format!(
                                    "{} {} oz",
                                    f["code"].as_str().unwrap_or("?"),
                                    fmt_dec_qty(&f["oz"])
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "         Tint: {} {}{}\n",
                    tint["color_code"].as_str().unwrap_or(""),
                    tint["color_name"].as_str().unwrap_or(""),
                    if formula.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", formula.join(" + "))
                    }
                ));
            }
            if let Some(prompts) = l["prompt_answers"].as_array() {
                for pa in prompts {
                    let answer = pa["answer"].as_str().unwrap_or("").trim();
                    if !answer.is_empty() {
                        out.push_str(&format!(
                            "         {}: {answer}\n",
                            pa["text"].as_str().unwrap_or("Note")
                        ));
                    }
                }
            }
        }
    }
    out.push_str(&"-".repeat(72));
    out.push('\n');
    if !packing {
        let t = &v["totals"];
        out.push_str(&format!("Subtotal: {}\n", fmt_dec_money(&t["subtotal"])));
        if fmt_dec_money(&t["discounts"]) != "$0.00" {
            out.push_str(&format!("Discounts: -{}\n", fmt_dec_money(&t["discounts"])));
        }
        if fmt_dec_money(&t["eco_fee_total"]) != "$0.00" {
            out.push_str(&format!(
                "Eco fees: {}\n",
                fmt_dec_money(&t["eco_fee_total"])
            ));
        }
        out.push_str(&format!("GST: {}\n", fmt_dec_money(&t["gst"])));
        out.push_str(&format!("PST: {}\n", fmt_dec_money(&t["pst"])));
        out.push_str(&format!("TOTAL: {}\n", fmt_dec_money(&t["grand_total"])));
        if let Some(tenders) = v["tenders"].as_array() {
            for td in tenders {
                out.push_str(&format!(
                    "Paid {}: {}\n",
                    td["label"].as_str().unwrap_or("tender"),
                    fmt_dec_money(&td["amount"])
                ));
            }
        }
        if fmt_dec_money(&t["change_due"]) != "$0.00" {
            out.push_str(&format!(
                "Change due: {}\n",
                fmt_dec_money(&t["change_due"])
            ));
        }
    }
    out.push_str("\nThank you.\n");
    out
}

fn parse_milli(s: &str) -> i64 {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (w, f) = match s.split_once('.') {
        Some((w, f)) => {
            let mut f = f.to_string();
            while f.len() < 3 {
                f.push('0');
            }
            f.truncate(3);
            (w.parse::<i64>().unwrap_or(0), f.parse::<i64>().unwrap_or(0))
        }
        None => (s.parse::<i64>().unwrap_or(0), 0),
    };
    let v = w * 1000 + f;
    if neg {
        -v
    } else {
        v
    }
}

/// MCP stdio get_formula. Returns (code, oz, shots) strings exactly
/// as reported (fractional shots preserved as text).
/// Resolve MCP command: env > config file (colorx_mcp/sansin_mcp) >
/// auto-discovered install (ColorX colorx-mcp / Sansin tint-mcp).
fn mcp_cmd(system: &str) -> Result<String, String> {
    let sansin = system.to_lowercase().contains("sansin");
    let var = if sansin {
        "RP_SANSIN_MCP_CMD"
    } else {
        "RP_COLORX_MCP_CMD"
    };
    if let Ok(v) = std::env::var(var) {
        if !v.trim().is_empty() {
            return Ok(v);
        }
    }
    let key = if sansin {
        "sansin_mcp = "
    } else {
        "colorx_mcp = "
    };
    if let Ok(t) = std::fs::read_to_string(config_path()) {
        if let Some(v) = t.lines().find_map(|l| l.trim().strip_prefix(key)) {
            let v = v.trim().trim_matches('"');
            if !v.is_empty() {
                return Ok(v.to_string());
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let cands: Vec<String> = if sansin {
        vec![
            format!("{home}/workspace/open-sansin-tint/target/release/tint-mcp"),
            format!("{home}/workspace/tint-mcp"),
            format!("{home}/.local/bin/tint-mcp"),
            "/usr/bin/tint-mcp".to_string(),
        ]
    } else {
        vec![
            format!("{home}/workspace/colorx7-rust/target/release/colorx-mcp"),
            format!("{home}/.local/bin/colorx-mcp"),
            "/usr/bin/colorx-mcp".to_string(),
        ]
    };
    for cand in cands {
        if std::path::Path::new(&cand).exists() {
            return Ok(cand);
        }
    }
    if sansin {
        Err("Sansin tint-mcp not found — install Open Sansin Tint tint-mcp or set RP_SANSIN_MCP_CMD / sansin_mcp in config".into())
    } else {
        Err("ColorX MCP not found — install colorx-mcp or set RP_COLORX_MCP_CMD / colorx_mcp in config".into())
    }
}
/// One-shot MCP tools/call over stdio (spawn per selection, never
/// per keystroke). Returns structuredContent; isError -> Err(text).
fn mcp_call(
    system: &str,
    tool: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    use std::io::{BufRead, BufReader, Write};
    let cmd = mcp_cmd(system)?;
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().ok_or("empty MCP command")?;
    let mut child = std::process::Command::new(prog)
        .args(parts)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("MCP spawn {prog}: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("MCP stdin")?;
    let stdout = child.stdout.take().ok_or("MCP stdout")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let send = |stdin: &mut std::process::ChildStdin, v: serde_json::Value| -> Result<(), String> {
        writeln!(stdin, "{v}")
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("MCP write: {e}"))
    };
    let result = (|| {
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":1,
            "method":"initialize","params":{"protocolVersion":"2024-11-05",
            "capabilities":{},"clientInfo":{"name":"rust-pos-egui","version":env!("CARGO_PKG_VERSION")}}}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":2,
            "method":"tools/call","params":{"name":tool,"arguments":args}}),
        )?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(format!("MCP {tool} timed out (3s)"));
            }
            let line = rx
                .recv_timeout(left)
                .map_err(|_| "MCP closed / timed out".to_string())?;
            let v: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if v["id"].as_i64() != Some(2) {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(format!("MCP error: {err}"));
            }
            if v["result"]["isError"].as_bool() == Some(true) {
                let text = v["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or("MCP tool error");
                return Err(text.to_string());
            }
            if !v["result"]["structuredContent"].is_null() {
                return Ok(v["result"]["structuredContent"].clone());
            }
            if let Some(text) = v["result"]["content"][0]["text"].as_str() {
                return Ok(serde_json::from_str(text).unwrap_or(serde_json::json!({"text": text})));
            }
            return Ok(v["result"].clone());
        }
    })();
    let _ = child.kill();
    result
}

/// Sansin size code for a POS can label. Stored formulas only —
/// quart has no Sansin stored size (0=8oz, 0.25=litre, 1=gal, 5=5gal),
/// so it errors honestly instead of silently using the litre formula.
fn sansin_size_oz(can: &str) -> Result<f64, String> {
    match can {
        "gallon" => Ok(1.0),
        "5gallon" => Ok(5.0),
        "8oz" => Ok(0.0),
        "litre" => Ok(0.25),
        other => Err(format!(
            "Sansin has no stored {other} formula size (8oz/litre/gallon/5gallon only) — pick the colour in Open Sansin Tint for exact scaling"
        )),
    }
}

fn sansin_formula_lines(
    payload: &serde_json::Value,
) -> Result<Vec<(String, String, String)>, String> {
    if payload["shots_per_fl_oz"].as_i64() != Some(48) {
        return Err(format!(
            "Sansin MCP payload shots_per_fl_oz={} (expected 48) — refusing, no conversion",
            payload["shots_per_fl_oz"]
        ));
    }
    parse_formula_colorants(payload)
        .ok_or_else(|| format!("Sansin MCP formula had no lines: {payload}"))
}

/// Sansin get_formula for an exact identity tuple (48 shots/fl oz).
fn sansin_get_formula_identity(
    interior: bool,
    product: &str,
    family: &str,
    code: &str,
    colour: &str,
    can: &str,
) -> Result<Vec<(String, String, String)>, String> {
    let size_oz = sansin_size_oz(can)?;
    let payload = mcp_call(
        "Sansin",
        "get_formula",
        serde_json::json!({"interior": interior, "product": product,
            "family": family, "code": code, "colour": colour,
            "size_oz": size_oz, "tint_system": "Sansin", "shots_per_fl_oz": 48}),
    )?;
    sansin_formula_lines(&payload)
}

/// Long-lived Sansin tint-mcp child (spawn once, search per settled
/// query — never spawn per keystroke). Read-only, no listener.
struct SansinMcp {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    rx: std::sync::mpsc::Receiver<String>,
    next_id: i64,
}
impl SansinMcp {
    fn spawn() -> Result<Self, String> {
        use std::io::{BufRead, BufReader, Write};
        let cmd = mcp_cmd("Sansin")?;
        let mut parts = cmd.split_whitespace();
        let prog = parts.next().ok_or("empty MCP command")?.to_string();
        let mut child = std::process::Command::new(&prog)
            .args(parts)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("MCP spawn {prog}: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("MCP stdin")?;
        let stdout = child.stdout.take().ok_or("MCP stdout")?;
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        writeln!(stdin, "{}", serde_json::json!({"jsonrpc":"2.0","id":1,
            "method":"initialize","params":{"protocolVersion":"2024-11-05",
            "capabilities":{},"clientInfo":{"name":"rust-pos-egui","version":env!("CARGO_PKG_VERSION")}}}))
            .and_then(|_| writeln!(stdin, "{}", serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"})))
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("MCP write: {e}"))?;
        Ok(Self {
            child,
            stdin,
            rx,
            next_id: 2,
        })
    }
    fn call(&mut self, tool: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
        use std::io::Write;
        let id = self.next_id;
        self.next_id += 1;
        writeln!(
            self.stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":id,
            "method":"tools/call","params":{"name":tool,"arguments":args}})
        )
        .and_then(|_| self.stdin.flush())
        .map_err(|e| format!("MCP write: {e}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(format!("Sansin MCP {tool} timed out (2s)"));
            }
            let line = self
                .rx
                .recv_timeout(left)
                .map_err(|_| "Sansin MCP closed / timed out".to_string())?;
            let v: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if v["id"].as_i64() != Some(id) {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(format!("MCP error: {err}"));
            }
            if v["result"]["isError"].as_bool() == Some(true) {
                let text = v["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or("MCP tool error");
                return Err(text.to_string());
            }
            if !v["result"]["structuredContent"].is_null() {
                return Ok(v["result"]["structuredContent"].clone());
            }
            return Ok(v["result"].clone());
        }
    }
}
impl Drop for SansinMcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn mcp_get_formula(
    system: &str,
    code: &str,
    product: &str,
    can: &str,
) -> Result<Vec<(String, String, String)>, String> {
    if system.to_lowercase().contains("sansin") {
        // No identity tuple here: search, require a single exact-code
        // identity (never auto-pick among products/families).
        let payload = mcp_call(
            "Sansin",
            "search_colours",
            serde_json::json!({"query": code, "limit": 25}),
        )?;
        let hits: Vec<&serde_json::Value> = payload["results"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|h| {
                        h["code"]
                            .as_str()
                            .map(|c| c.eq_ignore_ascii_case(code))
                            .unwrap_or(false)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let hit = match hits.len() {
            0 => return Err(format!("no Sansin colour with code {code} in tint-mcp")),
            1 => hits[0],
            _ => {
                let list = hits
                    .iter()
                    .map(|h| {
                        format!(
                            "{} {} {} {}",
                            if h["interior"].as_bool() == Some(true) {
                                "Interior"
                            } else {
                                "Exterior"
                            },
                            h["product"].as_str().unwrap_or(""),
                            h["family"].as_str().unwrap_or(""),
                            h["colour"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                return Err(format!(
                    "Sansin code {code} has {} identities ({list}) — search by name in the Till and pick the exact product/family row",
                    hits.len()
                ));
            }
        };
        return sansin_get_formula_identity(
            hit["interior"].as_bool().unwrap_or(false),
            hit["product"].as_str().unwrap_or(""),
            hit["family"].as_str().unwrap_or(""),
            hit["code"].as_str().unwrap_or(code),
            hit["colour"].as_str().unwrap_or(""),
            can,
        );
    }
    use std::io::{BufRead, BufReader, Write};
    let cmd = mcp_cmd(system)?;
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().ok_or("empty MCP command")?;
    let mut child = std::process::Command::new(prog)
        .args(parts)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("MCP spawn {prog}: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("MCP stdin")?;
    let stdout = child.stdout.take().ok_or("MCP stdout")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let send = |stdin: &mut std::process::ChildStdin, v: serde_json::Value| -> Result<(), String> {
        writeln!(stdin, "{v}")
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("MCP write: {e}"))
    };
    let result = (|| {
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":1,
            "method":"initialize","params":{"protocolVersion":"2024-11-05",
            "capabilities":{},"clientInfo":{"name":"rust-pos-egui","version":"0.9.0"}}}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0",
            "method":"notifications/initialized"}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":2,
            "method":"tools/call","params":{"name":"get_formula",
            "arguments":{"color":code,"code":code,"color_code":code,"product":product,"can":can}}}),
        )?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err("MCP get_formula timed out (3s)".into());
            }
            let line = rx
                .recv_timeout(left)
                .map_err(|_| "MCP closed / timed out".to_string())?;
            let v: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if v["id"].as_i64() != Some(2) {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(format!("MCP error: {err}"));
            }
            let payload = if !v["result"]["structuredContent"].is_null() {
                v["result"]["structuredContent"].clone()
            } else if let Some(text) = v["result"]["content"][0]["text"].as_str() {
                serde_json::from_str(text).unwrap_or(serde_json::json!({"text": text}))
            } else {
                v["result"].clone()
            };
            return parse_formula_colorants(&payload)
                .ok_or_else(|| format!("MCP formula had no colorants: {payload}"));
        }
    })();
    let _ = child.kill();
    result
}

fn parse_formula_colorants(v: &serde_json::Value) -> Option<Vec<(String, String, String)>> {
    if let Some(arr) = v.get("lines").and_then(|x| x.as_array()) {
        let out: Vec<_> = arr
            .iter()
            .filter_map(|c| {
                let code = c.get("code")?.as_str()?.to_string();
                // Sansin lines: ounces + shots (48/fl oz) exact strings.
                if let (Some(oz), Some(sh)) = (
                    c.get("ounces").and_then(|x| x.as_str()),
                    c.get("shots").and_then(|x| x.as_str()),
                ) {
                    return Some((code, oz.to_string(), sh.to_string()));
                }
                // amount "0 x 2.5000" = oz x shots; fallback gallon_shots.
                if let Some(amt) = c.get("amount").and_then(|a| a.as_str()) {
                    let parts: Vec<&str> = amt.split('x').map(|x| x.trim()).collect();
                    if parts.len() == 2 {
                        let shots = parts[1].trim_end_matches('0').trim_end_matches('.');
                        return Some((
                            code,
                            parts[0].to_string(),
                            if shots.is_empty() {
                                "0".into()
                            } else {
                                shots.to_string()
                            },
                        ));
                    }
                }
                let shots = c
                    .get("gallon_shots")
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| "0".into());
                Some((code, "0".into(), shots))
            })
            .collect();
        if !out.is_empty() {
            return Some(out);
        }
    }
    if let Some(arr) = v.get("colorants").and_then(|x| x.as_array()) {
        let out: Vec<_> = arr
            .iter()
            .filter_map(|c| {
                let code = c
                    .get("code")
                    .or_else(|| c.get("colorant"))?
                    .as_str()?
                    .to_string();
                let num = |k: &[&str]| {
                    k.iter()
                        .find_map(|k| c.get(k))
                        .map(|x| {
                            x.as_str()
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| x.to_string())
                        })
                        .unwrap_or_else(|| "0".into())
                };
                Some((code, num(&["oz", "ounces"]), num(&["shots"])))
            })
            .collect();
        if !out.is_empty() {
            return Some(out);
        }
    }
    for key in ["formula", "result", "data"] {
        if let Some(inner) = v.get(key) {
            if let Some(out) = parse_formula_colorants(inner) {
                return Some(out);
            }
        }
    }
    None
}

fn parse_cents(s: &str) -> i64 {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (dollars, cents) = match s.split_once('.') {
        Some((d, c)) => {
            let mut c = c.to_string();
            while c.len() < 2 {
                c.push('0');
            }
            c.truncate(2);
            (d.parse::<i64>().unwrap_or(0), c.parse::<i64>().unwrap_or(0))
        }
        None => (s.parse::<i64>().unwrap_or(0), 0),
    };
    let v = dollars * 100 + cents;
    if neg {
        -v
    } else {
        v
    }
}

fn money(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let a = cents.abs();
    format!("{}${}.{:02}", sign, a / 100, a % 100)
}

fn qty_str(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Manager/Admin approvers for the override PIN modal: id +
/// display label only, read-only. Role names live in `roles`;
/// if that table shape differs, fall back to every active user
/// and let the edge refuse non-managers.
fn load_override_users(path: &str) -> Vec<(String, String)> {
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        format!("file:{path}?mode=ro"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    ) else {
        return Vec::new();
    };
    let queries = [
        "SELECT u.id, COALESCE(u.display_name, u.email), r.name FROM users u \
         JOIN roles r ON r.id = u.role_id \
         WHERE u.active = 1 AND lower(r.name) IN ('manager','admin','administrator') \
         ORDER BY u.display_name",
        "SELECT id, COALESCE(display_name, email), '' FROM users WHERE active = 1 ORDER BY display_name",
    ];
    for q in queries {
        if let Ok(mut stmt) = conn.prepare(q) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            }) {
                let out: Vec<(String, String)> = rows
                    .filter_map(|r| r.ok())
                    .map(|(id, name, role)| {
                        if role.is_empty() {
                            (id, name)
                        } else {
                            (id, format!("{name} ({role})"))
                        }
                    })
                    .collect();
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }
    Vec::new()
}

fn load_db(
    path: &str,
) -> (
    Vec<Product>,
    Vec<Customer>,
    Vec<String>,
    String,
    String,
    String,
    f64,
    [String; 6], // code, country, region, postal, currency, timezone
) {
    let t = Instant::now();
    let conn = rusqlite::Connection::open_with_flags(
        format!("file:{}?mode=ro", path),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .unwrap_or_else(|e| panic!("cannot open DB read-only at {path}: {e}"));
    let (store_id, org_id, store_name, store_fields) = conn
        .query_row(
            "SELECT id, org_id, name, COALESCE(code,''), COALESCE(country_code,''), \
             COALESCE(region_code,''), COALESCE(postal_code,''), \
             COALESCE(currency,''), COALESCE(timezone,'') FROM stores LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    [
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                    ],
                ))
            },
        )
        .unwrap_or_else(|_| {
            (
                String::new(),
                String::new(),
                "Store".into(),
                Default::default(),
            )
        });
    let mut stmt = conn
        .prepare(
            "SELECT id, sku, name, COALESCE(json_extract(source_metadata_json,'$.Vendor'),''), \
             COALESCE(category,''), COALESCE(upc,''), COALESCE(list_price,'0'), \
             COALESCE(standard_cost,'0'), COALESCE(avg_cost,'0'), COALESCE(msrp,'0'), \
             COALESCE(base_uom,'Each'), COALESCE(product_type,''), COALESCE(sheen,''), \
             COALESCE(paint_base_code,''), COALESCE(color_name,''), COALESCE(size_code,''), \
             COALESCE((SELECT SUM(CAST(delta_on_hand AS REAL)) FROM inventory_ledger WHERE product_id=products.id),0) \
             FROM products WHERE is_active=1 ORDER BY sku",
        )
        .expect("prepare products");
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, String>(15)?,
                r.get::<_, f64>(16)?,
            ))
        })
        .expect("query products");
    let mut products = Vec::new();
    let mut vendors: Vec<String> = Vec::new();
    for row in rows {
        let (
            id,
            sku,
            name,
            vendor,
            category,
            upc,
            list,
            cost,
            avg_cost,
            msrp,
            uom,
            product_type,
            sheen,
            paint_base,
            color_name,
            size_code,
            on_hand,
        ) = row.expect("product row");
        if !vendor.is_empty() && !vendors.contains(&vendor) {
            vendors.push(vendor.clone());
        }
        let search_text =
            format!("{} {} {} {} {}", sku, name, vendor, category, upc).to_lowercase();
        products.push(Product {
            id,
            sku,
            name,
            vendor,
            category,
            upc,
            list_cents: parse_cents(&list),
            cost_cents: parse_cents(&cost),
            avg_cost_cents: parse_cents(&avg_cost),
            msrp_cents: parse_cents(&msrp),
            uom,
            product_type,
            sheen,
            paint_base,
            color_name,
            size_code,
            on_hand: qty_str(on_hand),
            allocated: "0".into(),
            on_order: "0".into(),
            available: qty_str(on_hand),
            search_text,
        });
    }
    vendors.sort();
    // Real allocated / on-order (slice 5). Each aggregate is
    // best-effort: a DB predating a table yields zeros, not a crash.
    {
        use std::collections::HashMap;
        let agg = |sql: &str| -> HashMap<String, f64> {
            let mut map = HashMap::new();
            if let Ok(mut stmt) = conn.prepare(sql) {
                if let Ok(rows) =
                    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))
                {
                    for row in rows.flatten() {
                        *map.entry(row.0).or_insert(0.0) += row.1;
                    }
                }
            }
            map
        };
        // Allocated: ledger committed (portal/BOPIS reservations)
        // + open layaway lines (layaway posts no ledger entry).
        let committed = agg(
            "SELECT product_id, SUM(CAST(delta_committed AS REAL))              FROM inventory_ledger GROUP BY product_id",
        );
        let layaway = agg(
            "SELECT tl.product_id, SUM(CAST(tl.qty AS REAL))              FROM transaction_lines tl              JOIN transactions t ON t.id = tl.transaction_id              WHERE t.doc_type = 'layaway' AND t.status = 'open'              GROUP BY tl.product_id",
        );
        // On order: ledger on-order + open PO remaining. Received
        // qty is ledger-derived (po_receive), matching rp-db
        // po_received_by_product, so the two can never disagree.
        let ledger_on_order = agg(
            "SELECT product_id, SUM(CAST(delta_on_order AS REAL))              FROM inventory_ledger GROUP BY product_id",
        );
        let po_remaining = agg(
            "SELECT pol.product_id, SUM(CAST(pol.qty AS REAL) - COALESCE((                SELECT SUM(CAST(l.delta_on_hand AS REAL)) FROM inventory_ledger l                WHERE l.reference_id = po.id AND l.reason_type = 'po_receive'                  AND l.product_id = pol.product_id), 0))              FROM purchase_order_lines pol              JOIN purchase_orders po ON po.id = pol.po_id              WHERE po.status NOT IN ('received', 'cancelled')              GROUP BY pol.product_id",
        );
        for pr in products.iter_mut() {
            let allocated = committed.get(&pr.id).copied().unwrap_or(0.0)
                + layaway.get(&pr.id).copied().unwrap_or(0.0);
            let on_order = ledger_on_order.get(&pr.id).copied().unwrap_or(0.0)
                + po_remaining.get(&pr.id).copied().unwrap_or(0.0);
            let on_hand: f64 = pr.on_hand.parse().unwrap_or(0.0);
            pr.allocated = qty_str(allocated);
            pr.on_order = qty_str(on_order);
            pr.available = qty_str(on_hand - allocated);
        }
    }
    // Customers (read-only). Real DB may legitimately have none.
    let mut customers = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT c.id, c.account_number, COALESCE(c.customer_type,''), \
         COALESCE(c.company_name,''), COALESCE(c.first_name,''), COALESCE(c.last_name,''), \
         COALESCE(c.email,''), COALESCE(c.phone,''), COALESCE(c.address_line1,''), \
         COALESCE(c.city,''), COALESCE(c.province,''), COALESCE(c.postal_code,''), \
         COALESCE((SELECT name FROM price_levels WHERE id=c.price_level_id),''), \
         COALESCE(c.price_level_id,''), \
         COALESCE(c.credit_limit,'0'), c.charge_enabled, c.credit_hold, \
         COALESCE(c.payment_terms,''), c.require_po_number, c.require_job_name, \
         COALESCE(c.notes,'') FROM customers c \
         WHERE c.merged_into IS NULL ORDER BY c.account_number",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, i64>(15)?,
                r.get::<_, i64>(16)?,
                r.get::<_, String>(17)?,
                r.get::<_, i64>(18)?,
                r.get::<_, i64>(19)?,
                r.get::<_, String>(20)?,
            ))
        }) {
            for row in rows.flatten() {
                let (
                    id,
                    account,
                    cust_type,
                    company,
                    first,
                    last,
                    email,
                    phone,
                    address,
                    city,
                    province,
                    postal,
                    price_level,
                    price_level_id,
                    credit,
                    charge,
                    hold,
                    terms,
                    req_po,
                    req_job,
                    notes,
                ) = row;
                let contact = format!("{first} {last}").trim().to_string();
                let name = if !company.is_empty() {
                    company
                } else {
                    contact.clone()
                };
                let search_text =
                    format!("{account} {name} {contact} {email} {phone} {city}").to_lowercase();
                customers.push(Customer {
                    id,
                    account,
                    cust_type,
                    name,
                    contact,
                    email,
                    phone,
                    address,
                    city,
                    province,
                    postal,
                    price_level,
                    price_level_id,
                    credit_limit_cents: parse_cents(&credit),
                    charge_enabled: charge != 0,
                    credit_hold: hold != 0,
                    terms,
                    require_po: req_po != 0,
                    require_job: req_job != 0,
                    notes,
                    search_text,
                });
            }
        }
    }
    (
        products,
        customers,
        vendors,
        store_name,
        store_id,
        org_id,
        t.elapsed().as_secs_f64() * 1000.0,
        store_fields,
    )
}

fn open_ro(path: &str) -> Option<rusqlite::Connection> {
    rusqlite::Connection::open_with_flags(
        format!("file:{path}?mode=ro"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .ok()
}

/// Unified colour index (slice 5 stub): color_catalog rows +
/// distinct tint_formulas snapshots, deduped by (system, code).
/// The production index merges ColorX MCP (BM/Gennex 32) and Open
/// Sansin Tint (48) at rp-edge startup; this local index is the
/// GUI stub that proves the one-field search + ranking + timing.
fn load_colours(path: &str) -> Vec<Colour> {
    let mut out: Vec<Colour> = Vec::new();
    let Some(conn) = open_ro(path) else {
        return out;
    };
    let push = |c: Colour, out: &mut Vec<Colour>| {
        let key = (c.system.to_lowercase(), c.code.to_lowercase());
        if !out
            .iter()
            .any(|x| (x.system.to_lowercase(), x.code.to_lowercase()) == key)
        {
            out.push(c);
        }
    };
    if let Ok(mut stmt) = conn.prepare(
        "SELECT manufacturer, color_code, color_name, COALESCE(collection,''),          COALESCE(rgb_hex,''), COALESCE(recommended_base,'') FROM color_catalog          ORDER BY manufacturer, color_code",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) {
            for (mfr, code, name, collection, rgb, base) in rows.flatten() {
                let lower = mfr.to_lowercase();
                let (system, shots) = if lower.contains("sansin") {
                    ("Sansin".to_string(), 48)
                } else if lower.contains("benjamin")
                    || lower.contains("moore")
                    || lower.contains("gennex")
                {
                    ("Benjamin Moore · Gennex".to_string(), 32)
                } else {
                    (mfr.clone(), 0)
                };
                let search_text =
                    format!("{code} {name} {system} {collection}").to_lowercase();
                push(
                    Colour {
                        system,
                        code,
                        name,
                        collection,
                        rgb_hex: rgb,
                        base,
                        shots_per_fl_oz: shots,
                        search_text,
                        sansin: None,
                    },
                    &mut out,
                );
            }
        }
    }
    // Formula history snapshots carry their own system + shots
    // (migration 0043); older DBs without the columns just skip.
    if let Ok(mut stmt) = conn.prepare(
        "SELECT DISTINCT color_code_snapshot, color_name_snapshot,          tint_system, shots_per_fl_oz FROM tint_formulas          ORDER BY color_code_snapshot",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        }) {
            for (code, name, system, shots) in rows.flatten() {
                let search_text = format!("{code} {name} {system}").to_lowercase();
                push(
                    Colour {
                        system,
                        code,
                        name,
                        collection: "formula history".into(),
                        rgb_hex: String::new(),
                        base: String::new(),
                        shots_per_fl_oz: shots,
                        search_text,
                        sansin: None,
                    },
                    &mut out,
                );
            }
        }
    }
    out
}

/// Daily Work queues (slice 5; slice 11 adds row ids, layaway
/// balances, and the will-call/deliveries split), read-only.
/// Every queue is a real table: pos_holds, open quote/layaway
/// transactions, open will-call/pickup and delivery fulfilment,
/// open purchase orders.
fn load_daily_work(path: &str) -> DailyWork {
    let mut dw = DailyWork::default();
    let Some(conn) = open_ro(path) else {
        return dw;
    };
    let cust_name = "COALESCE(NULLIF(c.company_name,''), NULLIF(TRIM(COALESCE(c.first_name,'') || ' ' || COALESCE(c.last_name,'')),''), 'Walk-in')";
    // Holds: payload_json is the parked SaleInput cart.
    if let Ok(mut stmt) =
        conn.prepare("SELECT id, payload_json, created_at FROM pos_holds ORDER BY created_at")
    {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for (id, payload, created) in rows.flatten() {
                let v: serde_json::Value =
                    serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null);
                let lines = v["lines"].as_array().map(|a| a.len()).unwrap_or(0);
                dw.holds.push(QueueRow {
                    doc: format!("Hold {}…", &id[..id.len().min(8)]),
                    detail: format!("{lines} lines parked"),
                    amount_cents: 0,
                    when: created.chars().take(16).collect(),
                    balance_cents: 0,
                    id,
                });
            }
        }
    }
    // Quotes + layaways share the shape; layaways also carry the
    // balance owing (grand - deposit_paid - pos_fee_total: the
    // deposit column excludes card surcharge, grand includes it).
    let tx_queue = |doc_type: &str| -> Vec<QueueRow> {
        let sql = format!(
            "SELECT t.id, t.doc_number, {cust_name}, COALESCE(t.job_name,''),              t.grand_total, t.deposit_paid, t.pos_fee_total, t.created_at              FROM transactions t              LEFT JOIN customers c ON c.id = t.customer_id              WHERE t.doc_type = '{doc_type}' AND t.status = 'open'              ORDER BY t.created_at"
        );
        let mut rows_out = Vec::new();
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            }) {
                for (id, doc, who, job, total, deposit, fees, created) in rows.flatten() {
                    let amount_cents = parse_cents(&total);
                    rows_out.push(QueueRow {
                        id,
                        doc,
                        detail: if job.is_empty() {
                            who
                        } else {
                            format!("{who} · {job}")
                        },
                        amount_cents,
                        when: created.chars().take(10).collect(),
                        balance_cents: amount_cents - parse_cents(&deposit) - parse_cents(&fees),
                    });
                }
            }
        }
        rows_out
    };
    dw.quotes = tx_queue("quote");
    dw.layaways = tx_queue("layaway");
    // Fulfilment, split by mode (slice 11): deliveries out the
    // door vs will-call/pickup at the counter. Dated orders
    // first (required_by), undated after.
    {
        let sql = format!(
            "SELECT t.id, t.doc_number, {cust_name}, t.fulfillment_mode,              COALESCE(t.required_by,''), t.grand_total FROM transactions t              LEFT JOIN customers c ON c.id = t.customer_id              WHERE t.fulfilment_state = 'open'                AND t.fulfillment_mode IN ('will_call','delivery','pickup')                AND t.doc_type IN ('sale','order') AND t.status != 'voided'              ORDER BY (t.required_by IS NULL), t.required_by, t.created_at"
        );
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            }) {
                for (id, doc, who, mode, required_by, total) in rows.flatten() {
                    let row = QueueRow {
                        id,
                        doc,
                        detail: format!("{who} · {}", mode.replace('_', "-")),
                        amount_cents: parse_cents(&total),
                        when: if required_by.is_empty() {
                            "no date".into()
                        } else {
                            format!("by {required_by}")
                        },
                        balance_cents: 0,
                    };
                    if mode == "delivery" {
                        dw.deliveries.push(row);
                    } else {
                        dw.will_call.push(row);
                    }
                }
            }
        }
    }
    if let Ok(mut stmt) = conn.prepare(
        "SELECT po.id, po.po_number, COALESCE(v.name, po.vendor_id), po.status,          po.total, po.created_at FROM purchase_orders po          LEFT JOIN vendors v ON v.id = po.vendor_id          WHERE po.status NOT IN ('received','cancelled')          ORDER BY po.created_at",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) {
            for (id, doc, vendor, status, total, created) in rows.flatten() {
                dw.purchase_orders.push(QueueRow {
                    id,
                    doc,
                    detail: format!("{vendor} · {}", status.replace('_', " ")),
                    amount_cents: parse_cents(&total),
                    when: created.chars().take(10).collect(),
                    balance_cents: 0,
                });
            }
        }
    }
    dw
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
        // Embedded edge ONLY on an explicit DB copy (Edge::open writes).
        let (edge_base, checkout_db_label) = match &checkout_db {
            Some(copy_path) => match start_edge(copy_path, &store_id, &org_id, &store_name) {
                Ok(base) => (Some(base), Some(copy_path.clone())),
                Err(e) => {
                    eprintln!("checkout edge failed to start on copy: {e}");
                    (None, Some(format!("{copy_path} (edge failed: {e})")))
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
            });
        }
        if let Some(i) = find("8110-001") {
            cart.push(CartLine {
                product: i,
                qty: 1,
                note: Some("Sansin · 48 shots/fl oz".into()),
            });
        }
        if let Some(i) = find_name("Bennett", "roller") {
            cart.push(CartLine {
                product: i,
                qty: 1,
                note: None,
            });
        }
        if let Some(i) = find_name("Pintar", "brush") {
            cart.push(CartLine {
                product: i,
                qty: 2,
                note: None,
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
            live_mode: false,
            login_email: String::new(),
            login_password: String::new(),
            session: None,
            inv_search: String::new(),
            inv_vendor: "All vendors".into(),
            inv_filtered: Vec::new(),
            inv_filter_ms: 0.0,
            inv_dirty: true,
            inv_detail,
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
            po_vendor: String::new(),
            po_search: String::new(),
            po_lines: Vec::new(),
            po_list: Vec::new(),
            po_pick: 0,
            inv_stock_filter: 0,
            report_pick: 0,
            report_from: String::new(),
            report_to: String::new(),
            report_title: String::new(),
            report_lines: Vec::new(),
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
            daily,
            colours,
            colour_query_cached: String::new(),
            colour_hits: Vec::new(),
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
            split_on: false,
            split_rows: Vec::new(),
            deposit_open: false,
            deposit_text: String::new(),
            deposit_kind: 0,
            override_open: false,
            override_users: Vec::new(),
            override_pick: 0,
            override_pin: String::new(),
            override_reason: String::new(),
            override_approved: None,
            guardrail_blocked: None,
            help_open: false,
            layaway_pay: None,
            layaway_pay_text: String::new(),
            layaway_pay_kind: 0,
            layaway_pay_error: None,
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
            app.split_on = true;
            app.split_rows = vec![
                SplitTender {
                    kind: 0,
                    amount_text: "50.00".into(),
                },
                SplitTender {
                    kind: 1,
                    amount_text: String::new(),
                },
            ];
        }
        if args.iter().any(|a| a == "--demo-deposit") {
            app.deposit_open = true;
        }
        if args.iter().any(|a| a == "--demo-override") {
            app.open_override();
        }
        if args.iter().any(|a| a == "--demo-help") {
            app.help_open = true;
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
        app
    }

    fn unit_cents(&self, p: &Product) -> i64 {
        let off = PRICE_LEVELS[self.price_level].1;
        p.list_cents * (100 - off) / 100
    }

    fn refilter_inventory(&mut self) {
        let t = Instant::now();
        let q = self.inv_search.trim().to_lowercase();
        self.inv_filtered = self
            .products
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                let on_hand: f64 = p.on_hand.parse().unwrap_or(0.0);
                let stock_ok = match self.inv_stock_filter {
                    1 => on_hand > 0.0,
                    2 => on_hand == 0.0,
                    3 => on_hand < 0.0,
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
            .map(|l| self.unit_cents(&self.products[l.product]) * l.qty)
            .sum();
        let gst = subtotal * 5 / 100;
        let pst = subtotal * 7 / 100;
        (subtotal, gst, pst, subtotal + gst + pst)
    }
}

// ---------- nav orientation config (persisted, plain file) ----------
fn config_path() -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(base)
        .join("rust-pos-egui")
        .join("config.toml")
}
fn load_nav_top() -> bool {
    // --nav top|left overrides for one run (screenshots); not persisted.
    let args: Vec<String> = std::env::args().collect();
    for w in args.windows(2) {
        if w[0] == "--nav" {
            return w[1] == "top";
        }
    }
    std::fs::read_to_string(config_path())
        .map(|t| t.lines().any(|l| l.trim() == "nav = \"top\""))
        .unwrap_or(false)
}
fn save_nav_top(top: bool) {
    let path = config_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old
        .lines()
        .filter(|l| !l.trim_start().starts_with("nav ="))
        .map(|l| l.to_string())
        .collect();
    lines.push(format!("nav = \"{}\"", if top { "top" } else { "left" }));
    let _ = std::fs::write(&path, lines.join("\n") + "\n");
}

// ---------- embedded rp-edge checkout client (DB copy only) ----------
// Same shape as Tauri: Edge + router on 127.0.0.1:0, bearer session.
// Edge::open migrates/seeds (writes), so callers must pass a COPY.
fn start_edge(
    copy_path: &str,
    store_id: &str,
    org_id: &str,
    store_name: &str,
) -> Result<String, String> {
    use std::sync::mpsc;
    let store_uuid: uuid::Uuid = store_id.parse().map_err(|e| format!("store id: {e}"))?;
    let org_uuid: uuid::Uuid = org_id.parse().map_err(|e| format!("org id: {e}"))?;
    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let db_url = format!("sqlite:{copy_path}");
    let name = store_name.to_string();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            let config = rp_edge::EdgeConfig {
                store_id: store_uuid,
                org_id: org_uuid,
                db_url,
                store_name: name,
                currency: rp_domain::Currency::Cad,
                surcharge_rules: rp_edge::EdgeConfig::default_surcharge_rules(
                    rp_domain::Currency::Cad,
                ),
            };
            let edge = match rp_edge::Edge::open(config).await {
                Ok(e) => e,
                Err(e) => {
                    let _ = tx.send(Err(format!("Edge::open: {e}")));
                    return;
                }
            };
            if let Err(e) = edge.ensure_configured_store(Some("CA"), Some("BC")).await {
                let _ = tx.send(Err(format!("ensure store: {e}")));
                return;
            }
            // Standalone terminal: cashier keys card amount on the
            // external terminal. Never a mock-approve provider here.
            edge.set_payment_provider(std::sync::Arc::new(rp_payments::StandaloneTerminal::new()));
            let router = rp_edge::http::router(edge);
            let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
                Ok(l) => l,
                Err(e) => {
                    let _ = tx.send(Err(format!("bind: {e}")));
                    return;
                }
            };
            let addr = listener.local_addr().unwrap();
            let _ = tx.send(Ok(format!("http://127.0.0.1:{}", addr.port())));
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });
    });
    rx.recv_timeout(std::time::Duration::from_secs(30))
        .map_err(|e| format!("edge start timeout: {e}"))?
}

/// Minimal HTTP/1.1 JSON POST to the loopback edge (no extra client dep).
fn http_post(
    base: &str,
    path: &str,
    body: &serde_json::Value,
    token: Option<&str>,
) -> Result<(u16, serde_json::Value), String> {
    use std::io::{Read, Write};
    let host = base.strip_prefix("http://").unwrap_or(base);
    let mut stream =
        std::net::TcpStream::connect(host).map_err(|e| format!("connect edge: {e}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(20)))
        .ok();
    let payload = body.to_string();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\n{auth}Connection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    let status: u16 = raw
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body_text = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    // De-chunk if needed.
    let decoded;
    let body_text = if raw.to_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body_text;
        loop {
            let Some((size_line, after)) = rest.split_once("\r\n") else {
                break;
            };
            let Ok(size) = usize::from_str_radix(size_line.trim(), 16) else {
                break;
            };
            if size == 0 {
                break;
            }
            out.push_str(&after[..size.min(after.len())]);
            rest = &after[size.min(after.len())..];
            rest = rest.strip_prefix("\r\n").unwrap_or(rest);
        }
        decoded = out;
        &decoded
    } else {
        body_text
    };
    let value =
        serde_json::from_str(body_text).unwrap_or_else(|_| serde_json::json!({"raw": body_text}));
    Ok((status, value))
}

fn http_get(
    base: &str,
    path: &str,
    token: Option<&str>,
) -> Result<(u16, serde_json::Value), String> {
    use std::io::{Read, Write};
    let host = base.strip_prefix("http://").unwrap_or(base);
    let mut stream =
        std::net::TcpStream::connect(host).map_err(|e| format!("connect edge: {e}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(20)))
        .ok();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{auth}Connection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    let status: u16 = raw
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body_text = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    let decoded;
    let body_text = if raw.to_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body_text;
        loop {
            let Some((size_line, after)) = rest.split_once("\r\n") else {
                break;
            };
            let Ok(size) = usize::from_str_radix(size_line.trim(), 16) else {
                break;
            };
            if size == 0 {
                break;
            }
            out.push_str(&after[..size.min(after.len())]);
            rest = &after[size.min(after.len())..];
            rest = rest.strip_prefix("\r\n").unwrap_or(rest);
        }
        decoded = out;
        &decoded
    } else {
        body_text
    };
    Ok((
        status,
        serde_json::from_str(body_text).unwrap_or_else(|_| serde_json::json!({"raw": body_text})),
    ))
}

fn money_cents(v: &serde_json::Value) -> i64 {
    // Money serializes as {amount, currency}; Decimal may be string.
    if let Some(a) = v.get("amount") {
        if let Some(t) = a.as_str() {
            return parse_cents(t);
        }
        if let Some(n) = a.as_f64() {
            return (n * 100.0).round() as i64;
        }
    }
    if let Some(t) = v.as_str() {
        return parse_cents(t);
    }
    0
}

fn edge_error(status: u16, v: &serde_json::Value) -> String {
    v.get("error")
        .and_then(|e| e.as_str())
        .map(|e| format!("HTTP {status}: {e}"))
        .unwrap_or_else(|| format!("HTTP {status}: {v}"))
}

/// Counter-plain version of an edge refusal (slice 11): the
/// edge's own message without the HTTP / "invalid input:"
/// plumbing, for dialogs and Daily Work actions.
fn plain_edge_error(status: u16, v: &serde_json::Value) -> String {
    let raw = v
        .get("error")
        .and_then(|e| e.as_str())
        .unwrap_or("the edge refused that");
    let msg = raw
        .strip_prefix("invalid input: ")
        .or_else(|| raw.strip_prefix("not found: "))
        .or_else(|| raw.strip_prefix("payment declined: "))
        .unwrap_or(raw);
    let mut chars = msg.chars();
    match chars.next() {
        Some(first) => format!("{}{} (HTTP {status})", first.to_uppercase(), chars.as_str()),
        None => format!("The edge refused that (HTTP {status})"),
    }
}

/// Disposable-DB end-to-end checkout proof: fresh file, first-admin
/// setup there (throwaway), one seeded product, cash sale through the
/// same HTTP path the GUI uses. Never touches a real store DB.

/// Flatten a report JSON value into readable lines for the Reports
/// screen (generic ReportView/dashboard shapes; capped).
fn flatten_json(v: &serde_json::Value, cap: usize) -> Vec<String> {
    fn walk(v: &serde_json::Value, prefix: &str, out: &mut Vec<String>, cap: usize) {
        if out.len() >= cap {
            return;
        }
        match v {
            serde_json::Value::Object(map) => {
                if map.is_empty() {
                    out.push(format!("{prefix}: {{}}"));
                }
                for (k, val) in map {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    walk(val, &key, out, cap);
                }
            }
            serde_json::Value::Array(rows) => {
                if rows.is_empty() {
                    out.push(format!("{prefix}: (none)"));
                }
                for (i, row) in rows.iter().enumerate() {
                    walk(row, &format!("{prefix}[{i}]"), out, cap);
                }
            }
            other => out.push(format!("{prefix}: {other}")),
        }
    }
    let mut out = Vec::new();
    walk(v, "", &mut out, cap);
    if out.len() >= cap {
        out.push(format!("… truncated at {cap} lines"));
    }
    out
}

fn selftest_checkout() -> i32 {
    let dir = std::env::temp_dir().join("rust-pos-egui-selftest");
    let _ = std::fs::create_dir_all(&dir);
    let db = dir.join("selftest.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", db.display()));
    }
    let store_id = "00000000-0000-0000-0000-00000000a000";
    let org_id = "00000000-0000-0000-0000-00000000b000";
    let base = match start_edge(&db.to_string_lossy(), store_id, org_id, "Selftest Store") {
        Ok(b) => b,
        Err(e) => {
            eprintln!("SELFTEST FAIL edge start: {e}");
            return 1;
        }
    };
    // Seed one product directly in the disposable DB.
    let product_id = uuid::Uuid::now_v7().to_string();
    {
        let conn = rusqlite::Connection::open(&db).expect("open selftest db");
        conn.execute(
            "INSERT INTO products (id, org_id, sku, name, department_id, product_type, \
             base_uom, list_price, standard_cost, avg_cost, tax_class_id, is_active) \
             VALUES (?1, ?2, 'SELFTEST-1', 'Selftest Gallon', ?3, 'paint_base', 'gal', \
             '100.0000', '50.0000', '50.0000', ?4, 1)",
            rusqlite::params![
                product_id,
                org_id,
                uuid::Uuid::now_v7().to_string(),
                uuid::Uuid::now_v7().to_string()
            ],
        )
        .expect("seed product");
    }
    let (status, setup) = http_post(
        &base,
        "/pos/auth/setup",
        &serde_json::json!({
            "email": "selftest@example.invalid",
            "display_name": "Selftest",
            "password": "selftest-throwaway-password",
        }),
        None,
    )
    .expect("setup request");
    if status != 201 && status != 200 {
        eprintln!("SELFTEST FAIL setup: {}", edge_error(status, &setup));
        return 1;
    }
    let token = setup["token"].as_str().unwrap_or_default().to_string();
    let input = rp_edge::SaleInput {
        customer_id: None,
        job_id: None,
        price_level_id: None,
        job_name: None,
        salesperson_id: None,
        lines: vec![rp_edge::SaleLineInput {
            product_id: product_id.parse().unwrap(),
            sku: "SELFTEST-1".into(),
            description: "Selftest Gallon".into(),
            qty: rust_decimal::Decimal::from(1),
            uom: "gal".into(),
            unit_price: rp_domain::Money::new(
                rust_decimal::Decimal::new(10000, 2),
                rp_domain::Currency::Cad,
            ),
            unit_cost: rp_domain::Money::new(
                rust_decimal::Decimal::new(5000, 2),
                rp_domain::Currency::Cad,
            ),
            list_unit_price: None,
            manual_discount_pct: None,
            prompt_answers: Vec::new(),
        }],
        tenders: vec![rp_edge::TenderInput {
            kind: rp_edge::TenderKind::Cash,
            amount: Some(rp_domain::Money::new(
                rust_decimal::Decimal::new(12000, 2),
                rp_domain::Currency::Cad,
            )),
            reference: None,
        }],
        po_number: None,
        signature: None,
        fulfilment_mode: None,
        required_by: None,
        ship_to: None,
        discount_card_number: None,
    };
    let body = serde_json::to_value(&input).expect("serialize sale");
    let (status, sale) =
        http_post(&base, "/pos/transactions", &body, Some(&token)).expect("checkout request");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL checkout: {}", edge_error(status, &sale));
        return 1;
    }
    let doc = sale["doc_number"].as_str().unwrap_or("?").to_string();
    let tx_id = sale["transaction_id"].as_str().unwrap_or("").to_string();
    // Price-preview totals from edge.
    let (status, prev) =
        http_post(&base, "/pos/carts/price-preview", &body, Some(&token)).expect("preview request");
    if status != 200 || money_cents(&prev["grand_total"]) != 11200 {
        eprintln!("SELFTEST FAIL preview: {}", edge_error(status, &prev));
        return 1;
    }
    // Hold park/list/resume.
    let (status, hold) = http_post(&base, "/pos/holds", &body, Some(&token)).expect("hold request");
    let hold_id = hold["hold_id"].as_str().unwrap_or("").to_string();
    if (status != 200 && status != 201) || hold_id.is_empty() {
        eprintln!("SELFTEST FAIL hold: {}", edge_error(status, &hold));
        return 1;
    }
    let (status, holds) = http_get(&base, "/pos/holds", Some(&token)).expect("holds list");
    if status != 200
        || !holds["hold_ids"]
            .as_array()
            .map(|a| a.iter().any(|x| x.as_str() == Some(&hold_id)))
            .unwrap_or(false)
    {
        eprintln!("SELFTEST FAIL holds list: {}", edge_error(status, &holds));
        return 1;
    }
    let (status, resumed) = http_post(
        &base,
        &format!("/pos/holds/{hold_id}/resume"),
        &serde_json::json!({}),
        Some(&token),
    )
    .expect("resume request");
    if status != 200 || resumed["lines"].as_array().map(|a| a.len()) != Some(1) {
        eprintln!("SELFTEST FAIL resume: {}", edge_error(status, &resumed));
        return 1;
    }
    // Quote.
    let (status, quote) =
        http_post(&base, "/pos/quotes", &body, Some(&token)).expect("quote request");
    if (status != 200 && status != 201) || quote["transaction_id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL quote: {}", edge_error(status, &quote));
        return 1;
    }
    // Return lookup + process with seeded reason code.
    let (status, found) = http_get(
        &base,
        &format!("/pos/transactions/search?q={doc}&doc_type=sale"),
        Some(&token),
    )
    .expect("return search");
    if status != 200 || found["rows"].as_array().map(|a| a.len()) != Some(1) {
        eprintln!(
            "SELFTEST FAIL return search: {}",
            edge_error(status, &found)
        );
        return 1;
    }
    let (status, reasons) =
        http_get(&base, "/pos/return-reason-codes", Some(&token)).expect("reasons");
    let reason_id = reasons
        .as_array()
        .and_then(|a| a.first())
        .and_then(|r| r["id"].as_str())
        .unwrap_or("")
        .to_string();
    if status != 200 || reason_id.is_empty() {
        eprintln!("SELFTEST FAIL reasons: {}", edge_error(status, &reasons));
        return 1;
    }
    let (status, ret) = http_post(
        &base,
        &format!("/pos/transactions/{tx_id}/return"),
        &serde_json::json!({"reason_code_id": reason_id,
            "lines": [{"product_id": product_id, "qty": "1"}]}),
        Some(&token),
    )
    .expect("return request");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL return: {}", edge_error(status, &ret));
        return 1;
    }
    // Customer create + job + PO create/receive (slice 3).
    let (status, cust) = http_post(
        &base,
        "/pos/customers",
        &serde_json::json!({"company_name":"Selftest Painters","customer_type":"contractor",
            "email":"crew@example.invalid","payment_terms":"NET30"}),
        Some(&token),
    )
    .expect("customer");
    let cust_id = cust["id"].as_str().unwrap_or("").to_string();
    if (status != 200 && status != 201) || cust_id.is_empty() {
        eprintln!("SELFTEST FAIL customer: {}", edge_error(status, &cust));
        return 1;
    }
    let (status, job) = http_post(
        &base,
        &format!("/pos/customers/{cust_id}/jobs"),
        &serde_json::json!({"job_code":"JOB-1","job_name":"Selftest Site","is_active":true}),
        Some(&token),
    )
    .expect("job");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL job: {}", edge_error(status, &job));
        return 1;
    }
    let (status, po) = http_post(
        &base,
        "/purchasing/orders",
        &serde_json::json!({"vendor_id":"Benjamin Moore","lines":[
            {"product_id":product_id,"qty":"2","uom":"gal","unit_cost":"50.00"}]}),
        Some(&token),
    )
    .expect("po");
    let po_id = po["id"].as_str().unwrap_or("").to_string();
    if (status != 200 && status != 201) || po_id.is_empty() {
        eprintln!("SELFTEST FAIL po: {}", edge_error(status, &po));
        return 1;
    }
    let line_id = po["lines"][0]["id"].clone();
    let (status, recv) = http_post(
        &base,
        &format!("/purchasing/orders/{po_id}/receive"),
        &serde_json::json!({"lines":[{"line_id":line_id,"product_id":product_id,"qty":"2"}]}),
        Some(&token),
    )
    .expect("receive");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL receive: {}", edge_error(status, &recv));
        return 1;
    }
    eprintln!(
        "SELFTEST slice3 customer={} po={} received",
        cust["account_number"], po["po_number"]
    );
    // Slice 4: store settings save + report endpoints the Reports
    // screen runs (same HTTP paths, disposable DB).
    let (status, store) = http_get(&base, "/admin/store", Some(&token)).expect("store get");
    if status != 200 || store["store"]["name"].as_str().is_none() {
        eprintln!("SELFTEST FAIL store get: {}", edge_error(status, &store));
        return 1;
    }
    let (status, saved) = http_post(
        &base,
        "/admin/store",
        &serde_json::json!({"name":"Selftest Store","country_code":"CA","region_code":"BC",
            "currency":"CAD","timezone":"America/Vancouver"}),
        Some(&token),
    )
    .expect("store save");
    if status != 200 || saved["store"]["timezone"].as_str() != Some("America/Vancouver") {
        eprintln!("SELFTEST FAIL store save: {}", edge_error(status, &saved));
        return 1;
    }
    for path in [
        "/pos/reports/daily-usage",
        "/pos/reports/low-stock",
        "/bi/inventory-valuation",
        "/bi/sales-reports",
        "/bi/tax-remittance",
        "/bi/sales-breakdown?dimension=vendor",
    ] {
        let (status, v) = http_get(&base, path, Some(&token)).expect("report");
        if status != 200 {
            eprintln!("SELFTEST FAIL report {path}: {}", edge_error(status, &v));
            return 1;
        }
    }
    eprintln!("SELFTEST slice4 store settings + 6 reports ok");
    // Slice 5: Daily Work queues, real allocated/on-order,
    // customer local tabs, unified colour index. Seed colour
    // catalog (3 BM Cloud Whites + Sansin 2003), a contract
    // pricing rule, an email-log row and a CRM activity for the
    // selftest customer; park a hold, record a layaway, leave a
    // second PO unreceived.
    {
        let conn = rusqlite::Connection::open(&db).expect("open selftest db slice5");
        for (mfr, code, name) in [
            ("Benjamin Moore", "OC-130", "Cloud White"),
            ("Benjamin Moore", "CC-40", "Cloud White"),
            ("Benjamin Moore", "967", "Cloud White"),
            ("Sansin", "2003", "CLOUD WHITE"),
        ] {
            conn.execute(
                "INSERT INTO color_catalog (id, org_id, manufacturer, color_code, color_name) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, mfr, code, name],
            )
            .expect("seed colour");
        }
        conn.execute(
            "INSERT INTO pricing_rules (id, org_id, priority, customer_id, product_id, \
             min_qty, calc_method, calc_value) VALUES (?1, ?2, 1, ?3, ?4, '1', 'fixed', '88.00')",
            rusqlite::params![
                uuid::Uuid::now_v7().to_string(),
                org_id,
                cust_id,
                product_id
            ],
        )
        .expect("seed pricing rule");
        conn.execute(
            "INSERT INTO email_sent_log (id, org_id, customer_id, recipient, subject, body, \
             status, created_at) VALUES (?1, ?2, ?3, 'crew@example.invalid', \
             'Selftest invoice', 'body', 'queued', '2026-12-24T00:00:00Z')",
            rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, cust_id],
        )
        .expect("seed email log");
        conn.execute(
            "INSERT INTO crm_activities (id, org_id, store_id, customer_id, activity_type, \
             subject, created_at) VALUES (?1, ?2, ?3, ?4, 'call', 'Selftest call', \
             '2026-12-24T00:00:00Z')",
            rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, store_id, cust_id],
        )
        .expect("seed crm activity");
    }
    let (status, hold2) = http_post(&base, "/pos/holds", &body, Some(&token)).expect("hold2");
    if (status != 200 && status != 201) || hold2["hold_id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL hold2: {}", edge_error(status, &hold2));
        return 1;
    }
    let mut layaway_sale = body.clone();
    layaway_sale["tenders"] = serde_json::json!([]);
    layaway_sale["customer_id"] = serde_json::json!(cust_id);
    let mut deposit = body["tenders"][0].clone();
    deposit["amount"]["amount"] = serde_json::json!("20.0000");
    let (status, lay) = http_post(
        &base,
        "/pos/layaways",
        &serde_json::json!({"sale": layaway_sale, "deposit": deposit}),
        Some(&token),
    )
    .expect("layaway");
    if (status != 200 && status != 201) || lay["transaction_id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL layaway: {}", edge_error(status, &lay));
        return 1;
    }
    let (status, po2) = http_post(
        &base,
        "/purchasing/orders",
        &serde_json::json!({"vendor_id":"Benjamin Moore","lines":[
            {"product_id":product_id,"qty":"3","uom":"gal","unit_cost":"50.00"}]}),
        Some(&token),
    )
    .expect("po2");
    if (status != 200 && status != 201) || po2["id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL po2: {}", edge_error(status, &po2));
        return 1;
    }
    let dw = load_daily_work(&db.to_string_lossy());
    if dw.holds.len() != 1
        || dw.quotes.len() != 1
        || dw.layaways.len() != 1
        || dw.purchase_orders.len() != 1
    {
        eprintln!(
            "SELFTEST FAIL daily queues holds={} quotes={} layaways={} will_call={} deliveries={} pos={}",
            dw.holds.len(),
            dw.quotes.len(),
            dw.layaways.len(),
            dw.will_call.len(),
            dw.deliveries.len(),
            dw.purchase_orders.len()
        );
        return 1;
    }
    let colours = load_colours(&db.to_string_lossy());
    let cloud: Vec<&Colour> = colours
        .iter()
        .filter(|c| c.search_text.contains("cloud wh"))
        .collect();
    if colours.len() != 4
        || cloud.len() != 4
        || !cloud
            .iter()
            .any(|c| c.code == "OC-130" && c.shots_per_fl_oz == 32)
        || !cloud
            .iter()
            .any(|c| c.code == "2003" && c.shots_per_fl_oz == 48)
    {
        eprintln!(
            "SELFTEST FAIL colours n={} cloud={}",
            colours.len(),
            cloud.len()
        );
        return 1;
    }
    let (products, _, _, _, _, _, _, _) = load_db(&db.to_string_lossy());
    let pr = products
        .iter()
        .find(|x| x.sku == "SELFTEST-1")
        .expect("selftest product reload");
    // On hand: -1 sale +1 return +2 PO receive = 2. Allocated:
    // 1 layaway. On order: 3 unreceived PO. Available: 2-1 = 1.
    if pr.on_hand != "2" || pr.allocated != "1" || pr.on_order != "3" || pr.available != "1" {
        eprintln!(
            "SELFTEST FAIL stock states on_hand={} allocated={} on_order={} available={}",
            pr.on_hand, pr.allocated, pr.on_order, pr.available
        );
        return 1;
    }
    eprintln!("SELFTEST slice5 daily queues + colours(4, 32/48) + stock states ok");
    // Slice 6: fake ColorX MCP stdio server -> get_formula parse
    // (fractional shots) -> snapshot POST -> history list; AR
    // statement preview; payments stub is label-only (no fake auth).
    {
        let fake = db.with_extension("fake-mcp.py");
        std::fs::write(
            &fake,
            concat!(
                "import sys,json\n",
                "for line in sys.stdin:\n",
                " v=json.loads(line)\n",
                " if v.get('id')==2:\n",
                "  print(json.dumps({'jsonrpc':'2.0','id':2,'result':",
                "{'content':[{'type':'text','text':json.dumps({'color':'OC-130 Cloud White','base':'1X','lines':[",
                "{'code':'Y3','name':'OXIDE YELLOW','gallon_shots':2.5,'amount':'0 x 2.5000'},",
                "{'code':'S2','name':'GRAY','gallon_shots':13,'amount':'0 x 13.0000'}]})}]}}),flush=True)\n"
            ),
        )
        .expect("write fake mcp");
        std::env::set_var("RP_COLORX_MCP_CMD", format!("python3 {}", fake.display()));
        let fetched =
            mcp_get_formula("Gennex", "OC-130", "F549", "gallon").expect("fake MCP get_formula");
        if fetched.len() != 2 || fetched[0].2 != "2.5" {
            eprintln!("SELFTEST FAIL mcp fetch {fetched:?}");
            return 1;
        }
        // Slice 8: fake Sansin tint-mcp (search_colours identity +
        // get_formula ounces/shots at 48; quart refused, not scaled).
        {
            let fake_s = db.with_extension("fake-sansin-mcp.py");
            std::fs::write(
                &fake_s,
                concat!(
                    "import sys,json\n",
                    "for line in sys.stdin:\n",
                    " v=json.loads(line)\n",
                    " if v.get('method')=='tools/call':\n",
                    "  name=v['params']['name']; args=v['params']['arguments']\n",
                    "  if name=='search_colours':\n",
                    "   payload={'results':[{'tint_system':'Sansin','shots_per_fl_oz':48,'interior':False,'product':'ENS','family':'SOLID HIDE','base':'WHITE BASE','code':'2003','colour':'CLOUD WHITE','sizes_oz':[0,0.25,1,5],'source':'imported'}]}\n",
                    "  else:\n",
                    "   assert args['shots_per_fl_oz']==48 and args['size_oz']==1, args\n",
                    "   payload={'tint_system':'Sansin','shots_per_fl_oz':48,'code':'2003','colour':'CLOUD WHITE','lines':[{'code':'LTW','ounces':'2','shots':'13.5','total_shots':'109.5'}]}\n",
                    "  print(json.dumps({'jsonrpc':'2.0','id':v['id'],'result':{'content':[{'type':'text','text':json.dumps(payload)}],'structuredContent':payload,'isError':False}}),flush=True)\n"
                ),
            )
            .expect("write fake sansin mcp");
            std::env::set_var("RP_SANSIN_MCP_CMD", format!("python3 {}", fake_s.display()));
            let fetched = sansin_get_formula_identity(
                false,
                "ENS",
                "SOLID HIDE",
                "2003",
                "CLOUD WHITE",
                "gallon",
            )
            .expect("fake sansin get_formula");
            if fetched != vec![("LTW".to_string(), "2".to_string(), "13.5".to_string())] {
                eprintln!("SELFTEST FAIL sansin fetch {fetched:?}");
                return 1;
            }
            // Ambiguous/identity-less path resolves single exact code.
            let fetched2 =
                mcp_get_formula("Sansin", "2003", "", "gallon").expect("fake sansin search+fetch");
            if fetched2 != fetched {
                eprintln!("SELFTEST FAIL sansin search+fetch {fetched2:?}");
                return 1;
            }
            if sansin_get_formula_identity(
                false,
                "ENS",
                "SOLID HIDE",
                "2003",
                "CLOUD WHITE",
                "quart",
            )
            .is_ok()
            {
                eprintln!("SELFTEST FAIL sansin quart must refuse (no stored size)");
                return 1;
            }
            eprintln!("SELFTEST slice8 sansin MCP identity+48+quart-refused ok");
        }
        // Seed colorants so snapshot validates (Gennex 32).
        let conn = rusqlite::Connection::open(&db).expect("open db slice6");
        for code in ["Y3", "S2"] {
            conn.execute(
                "INSERT OR IGNORE INTO colorants (id, org_id, system_name, code, name, \
                 cost_per_fl_oz, shots_per_fl_oz) VALUES (?1,?2,'Gennex',?3,?3,'1.00',32)",
                rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, code],
            )
            .expect("seed colorant");
        }
        drop(conn);
        let (status, v) = http_post(
            &base,
            "/pos/tinting/formulas",
            &serde_json::json!({"customer_id": cust_id, "job_id": null,
                "color_code": "OC-130", "color_name": "Cloud White",
                "base_product_id": product_id, "container_volume_ml": 3785,
                "sheen": null,
                "colorants": [{"code":"Y3","oz":"0.078","shots":0},
                              {"code":"S2","oz":"0.406","shots":0}],
                "external_formula_ref": "Gennex:OC-130",
                "tint_system": "Gennex", "shots_per_fl_oz": 32}),
            Some(&token),
        )
        .expect("snapshot post");
        if status != 200 && status != 201 {
            eprintln!("SELFTEST FAIL snapshot: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/ar/statements?customer_id={cust_id}"),
            Some(&token),
        )
        .expect("statement preview");
        if status != 200 {
            eprintln!("SELFTEST FAIL statement list: {}", edge_error(status, &v));
            return 1;
        }
        eprintln!("SELFTEST slice6 MCP formula + snapshot + statement run/list ok");
    }
    // Slice 9: draft round-trip, void-reason/guardrail refusals,
    // price-level body, invoice/packing render, live invoice fetch
    // + email queue (real status), Gold preview via price_level_id.
    {
        let draft = DraftTicket {
            version: 1,
            saved_unix: 1,
            lines: vec![DraftLine {
                product_id: product_id.clone(),
                sku: "SELFTEST-1".into(),
                qty: 3,
                note: Some("Gennex 32 shots/fl oz · OC-130".into()),
            }],
            customer_id: Some(cust_id.clone()),
            customer_label: "Selftest Painters".into(),
            price_level: 1,
            job_name: "Site A".into(),
            po_number: "PO-9".into(),
            tender_kind: 2,
            cash_text: String::new(),
        };
        let draft_file = dir.join("ticket-draft-selftest.json");
        save_draft_to(&draft_file, &draft).expect("save draft");
        let back = load_draft_from(&draft_file).expect("load draft");
        if back.lines.len() != 1
            || back.lines[0].qty != 3
            || back.customer_id.as_deref() != Some(cust_id.as_str())
            || back.price_level != 1
            || back.po_number != "PO-9"
            || back.tender_kind != 2
        {
            eprintln!("SELFTEST FAIL draft round-trip");
            return 1;
        }
        let cust = Customer {
            id: cust_id.clone(),
            account: "ST-1".into(),
            cust_type: "contractor".into(),
            name: "Selftest Painters".into(),
            contact: String::new(),
            email: "crew@example.invalid".into(),
            phone: String::new(),
            address: String::new(),
            city: String::new(),
            province: String::new(),
            postal: String::new(),
            price_level: "Gold".into(),
            price_level_id: PRICE_LEVELS[1].2.to_string(),
            credit_limit_cents: 50000,
            charge_enabled: true,
            credit_hold: false,
            terms: "NET30".into(),
            require_po: true,
            require_job: true,
            notes: String::new(),
            search_text: String::new(),
        };
        if level_index_for_customer(&cust) != 1
            || price_level_uuid(1).map(|u| u.to_string()).as_deref() != Some(PRICE_LEVELS[1].2)
        {
            eprintln!("SELFTEST FAIL customer price level auto-apply");
            return 1;
        }
        // require-PO refusal, then require-job, then clean pass.
        if guardrail_blocker(&cust, "", "Site A", 0, 10000).map(|m| m.contains("PO number"))
            != Some(true)
            || guardrail_blocker(&cust, "PO-9", "", 0, 10000).map(|m| m.contains("job name"))
                != Some(true)
            || guardrail_blocker(&cust, "PO-9", "Site A", 0, 10000).is_some()
        {
            eprintln!("SELFTEST FAIL require PO/job guardrail");
            return 1;
        }
        let mut held = cust.clone();
        held.credit_hold = true;
        if guardrail_blocker(&held, "PO-9", "Site A", 2, 10000).map(|m| m.contains("CREDIT HOLD"))
            != Some(true)
            || guardrail_blocker(&held, "PO-9", "Site A", 0, 10000).is_some()
        {
            eprintln!("SELFTEST FAIL credit-hold guardrail (charge blocked, cash allowed)");
            return 1;
        }
        // Invoice vs packing render: tint line present in both,
        // prices/totals only on the invoice.
        let inv = serde_json::json!({
            "store_name": "Selftest Store", "invoice_number": doc,
            "doc_number": doc, "created_at": "2026-12-25T10:00:00Z",
            "customer": {"name": "Selftest Painters", "account_number": "ST-1"},
            "job_name": "Site A", "po_number": "PO-9", "ship_to": null,
            "lines": [{"sku": "SELFTEST-1", "description": "Selftest Gallon",
                       "qty": "1", "uom": "gal", "unit_price": "80.0000",
                       "line_total": "80.0000",
                       "tint": {"color_code": "OC-130", "color_name": "Cloud White",
                                "formula": [{"code": "Y3", "oz": "0.078"}]},
                       "prompt_answers": []}],
            "totals": {"subtotal": "80.0000", "discounts": "0", "eco_fee_total": "0",
                       "gst": "4.0000", "pst": "5.6000", "grand_total": "89.6000",
                       "change_due": "0"},
            "tenders": [{"label": "Cash", "amount": "89.6000"}]
        });
        let invoice_text = render_doc_text(&inv, false);
        let packing_text = render_doc_text(&inv, true);
        if !invoice_text.contains("INVOICE")
            || !invoice_text.contains("Tint: OC-130 Cloud White")
            || !invoice_text.contains("TOTAL: $89.60")
            || !packing_text.contains("PACKING SLIP")
            || !packing_text.contains("Tint: OC-130")
            || packing_text.contains('$')
            || packing_text.contains("TOTAL")
            || fmt_dec_money(&serde_json::json!("1.005")) != "$1.01"
        {
            eprintln!("SELFTEST FAIL invoice/packing render:\n{invoice_text}\n---\n{packing_text}");
            return 1;
        }
        // Live edge: invoice fetch for the completed sale, email
        // queue with real status, Gold preview via price_level_id
        // (entered price stays list $100, level rule makes $80).
        let (status, fetched) = http_get(
            &base,
            &format!("/pos/transactions/{tx_id}/invoice"),
            Some(&token),
        )
        .expect("invoice fetch");
        if status != 200 || fetched["doc_number"].as_str() != Some(doc.as_str()) {
            eprintln!(
                "SELFTEST FAIL invoice fetch: {}",
                edge_error(status, &fetched)
            );
            return 1;
        }
        let (status, queued) = http_post(
            &base,
            "/pos/email/queue",
            &serde_json::json!({
                "recipient": "crew@example.invalid",
                "subject": format!("Invoice {doc} — Selftest Store"),
                "body": invoice_text,
                "customer_id": cust_id,
                "transaction_id": tx_id,
                "attachment_type": "invoice",
                "attachment_ref": doc,
            }),
            Some(&token),
        )
        .expect("email queue");
        let row_status = queued["status"].as_str().unwrap_or("");
        if (status != 200 && status != 201) || !matches!(row_status, "queued" | "sent" | "failed") {
            eprintln!("SELFTEST FAIL email queue: {}", edge_error(status, &queued));
            return 1;
        }
        let mut gold = body.clone();
        gold["price_level_id"] = serde_json::json!(PRICE_LEVELS[1].2);
        if !gold["lines"][0]["manual_discount_pct"].is_null() {
            eprintln!("SELFTEST FAIL level sale must not carry manual_discount_pct");
            return 1;
        }
        let (status, prev) = http_post(&base, "/pos/carts/price-preview", &gold, Some(&token))
            .expect("gold preview");
        if status != 200 || money_cents(&prev["subtotal"]) != 8000 {
            eprintln!(
                "SELFTEST FAIL gold preview subtotal={} {}",
                prev["subtotal"],
                edge_error(status, &prev)
            );
            return 1;
        }
        eprintln!(
            "SELFTEST slice9 draft+guardrails+invoice/packing+email({row_status})+gold-level ok"
        );
    }
    // Slice 10: split tender pure checks + a real split sale
    // through the edge (cash $60 + card $52 = $112), and manager
    // override PIN (wrong refused, right approved, audit route).
    {
        if split_tender_check(&[(0, 6000), (1, 5200)], 11200) != Ok((11200, 0))
            || split_tender_check(&[(0, 12000)], 11200) != Ok((12000, 800))
            || split_tender_check(&[(1, 12000)], 11200).is_ok()
            || split_tender_check(&[(0, 5000)], 11200).is_ok()
            || split_tender_check(&[(0, 0), (1, 11200)], 11200).is_ok()
        {
            eprintln!("SELFTEST FAIL split_tender_check");
            return 1;
        }
        let mut split = body.clone();
        split["tenders"] = serde_json::json!([
            {"kind": "Cash", "amount": {"amount": "60.0000", "currency": "Cad"}, "reference": null},
            {"kind": "Card", "amount": {"amount": "52.0000", "currency": "Cad"}, "reference": null},
        ]);
        let (status, split_sale) =
            http_post(&base, "/pos/transactions", &split, Some(&token)).expect("split sale");
        if (status != 200 && status != 201) || money_cents(&split_sale["grand_total"]) != 11356 {
            // 113.56 = 112 + 3% card surcharge on the $52 card portion
            eprintln!(
                "SELFTEST FAIL split sale: {}",
                edge_error(status, &split_sale)
            );
            return 1;
        }
        // Override: give the setup admin a PIN in the disposable
        // DB, then verify wrong/right through the real route.
        let admin_id: String = {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db");
            let id: String = conn
                .query_row("SELECT id FROM users LIMIT 1", [], |r| r.get(0))
                .expect("admin id");
            conn.execute(
                "UPDATE users SET counter_pin_hash = ?1 WHERE id = ?2",
                rusqlite::params![rp_auth::hash_pin("4821").expect("hash pin"), id],
            )
            .expect("set pin");
            id
        };
        let approvers = load_override_users(&db.to_string_lossy());
        if !approvers.iter().any(|(id, _)| *id == admin_id) {
            eprintln!("SELFTEST FAIL override approver list: {approvers:?}");
            return 1;
        }
        let (status, _) = http_post(
            &base,
            "/pos/auth/override-verify",
            &serde_json::json!({"user_id": admin_id, "pin": "0000", "reason_code": "selftest"}),
            Some(&token),
        )
        .expect("override wrong pin");
        if status == 200 {
            eprintln!("SELFTEST FAIL override accepted wrong PIN");
            return 1;
        }
        let (status, ok) = http_post(
            &base,
            "/pos/auth/override-verify",
            &serde_json::json!({"user_id": admin_id, "pin": "4821", "reason_code": "selftest credit hold"}),
            Some(&token),
        )
        .expect("override right pin");
        if status != 200 {
            eprintln!(
                "SELFTEST FAIL override right PIN: {}",
                edge_error(status, &ok)
            );
            return 1;
        }
        eprintln!("SELFTEST slice10 split-tender+deposit(layaway above)+override-pin ok");
    }
    // Slice 11: Daily Work row actions — layaway further
    // payment (partial / overpay refused / gift card refused /
    // payoff completes + stock ledger), quote convert (lines
    // back, leaves queue, second convert refused), will-call +
    // delivery split queues and mark-fulfilled, row ids present.
    // State here: quote + layaway from slice 5 (customer's $88
    // contract rule prices it: $98.56 total, $20 deposit,
    // $78.56 owing), hold, one open PO.
    {
        let quote_id = quote["transaction_id"].as_str().unwrap_or("").to_string();
        let layaway_id = lay["transaction_id"].as_str().unwrap_or("").to_string();
        let dw = load_daily_work(&db.to_string_lossy());
        let ids_ok = [&dw.holds, &dw.quotes, &dw.layaways, &dw.purchase_orders]
            .iter()
            .all(|q| q.iter().all(|r| !r.id.is_empty()));
        if !ids_ok
            || dw.quotes.first().map(|r| r.id.as_str()) != Some(quote_id.as_str())
            || dw.layaways.first().map(|r| r.id.as_str()) != Some(layaway_id.as_str())
            || dw.layaways.first().map(|r| r.balance_cents) != Some(7856)
        {
            eprintln!(
                "SELFTEST FAIL slice11 row ids/balance quote={:?} layaway={:?}",
                dw.quotes.first().map(|r| (&r.id, r.balance_cents)),
                dw.layaways.first().map(|r| (&r.id, r.balance_cents))
            );
            return 1;
        }
        let pay = |kind: &str, amount: &str| {
            http_post(
                &base,
                &format!("/pos/layaways/{layaway_id}/payment"),
                &serde_json::json!({"tender": {"kind": kind,
                    "amount": {"amount": amount, "currency": "Cad"},
                    "reference": null}}),
                Some(&token),
            )
            .expect("layaway payment request")
        };
        // Overpay and gift-card refused before any money moves.
        let (status, v) = pay("Cash", "78.57");
        if status != 400 {
            eprintln!(
                "SELFTEST FAIL layaway overpay accepted: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = pay("GiftCard", "10.00");
        if status != 400 {
            eprintln!(
                "SELFTEST FAIL layaway gift card accepted: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // Partial payment: $32 of $78.56, still open, $46.56 left.
        let (status, v) = pay("Cash", "32.00");
        if status != 200
            || v["completed"].as_bool() != Some(false)
            || parse_cents(v["balance_owing"].as_str().unwrap_or("")) != 4656
        {
            eprintln!("SELFTEST FAIL layaway partial: {}", edge_error(status, &v));
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if dw.layaways.len() != 1 || dw.layaways[0].balance_cents != 4656 {
            eprintln!("SELFTEST FAIL layaway queue after partial");
            return 1;
        }
        // Payoff: completes, leaves the queue, stock ledger posts.
        let (status, v) = pay("Cash", "46.56");
        if status != 200
            || v["completed"].as_bool() != Some(true)
            || parse_cents(v["balance_owing"].as_str().unwrap_or("")) != 0
        {
            eprintln!("SELFTEST FAIL layaway payoff: {}", edge_error(status, &v));
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if !dw.layaways.is_empty() {
            eprintln!("SELFTEST FAIL completed layaway still queued");
            return 1;
        }
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db slice11");
            let (status_col, deposit, completed_at): (String, String, Option<String>) = conn
                .query_row(
                    "SELECT status, deposit_paid, completed_at FROM transactions WHERE id = ?1",
                    rusqlite::params![layaway_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .expect("layaway row");
            let ledger: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM inventory_ledger WHERE reference_id = ?1 \
                     AND reason_type = 'sale' AND CAST(delta_on_hand AS REAL) = -1",
                    rusqlite::params![layaway_id],
                    |r| r.get(0),
                )
                .expect("layaway ledger count");
            let payments: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM payments WHERE transaction_id = ?1",
                    rusqlite::params![layaway_id],
                    |r| r.get(0),
                )
                .expect("layaway payments count");
            if status_col != "completed"
                || parse_cents(&deposit) != 9856
                || completed_at.is_none()
                || ledger != 1
                || payments != 3
            {
                eprintln!(
                    "SELFTEST FAIL layaway completion status={status_col} deposit={deposit} \
                     completed_at={completed_at:?} ledger={ledger} payments={payments}"
                );
                return 1;
            }
        }
        // Quote convert: lines back, leaves open queue, second refused.
        let (status, v) = http_post(
            &base,
            &format!("/pos/quotes/{quote_id}/convert"),
            &serde_json::json!({}),
            Some(&token),
        )
        .expect("quote convert request");
        if status != 200
            || v["lines"].as_array().map(|a| a.len()) != Some(1)
            || v["lines"][0]["product_id"].as_str() != Some(product_id.as_str())
            || v["doc_number"].as_str().is_none()
        {
            eprintln!("SELFTEST FAIL quote convert: {}", edge_error(status, &v));
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if !dw.quotes.is_empty() {
            eprintln!("SELFTEST FAIL converted quote still queued");
            return 1;
        }
        let (status, v) = http_post(
            &base,
            &format!("/pos/quotes/{quote_id}/convert"),
            &serde_json::json!({}),
            Some(&token),
        )
        .expect("quote re-convert request");
        if status != 400 {
            eprintln!(
                "SELFTEST FAIL second convert accepted: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // Will-call + delivery sales land in split queues;
        // mark-fulfilled removes each row.
        let mut fulfil_ids = Vec::new();
        for mode in ["will_call", "delivery"] {
            let mut sale = body.clone();
            sale["fulfilment_mode"] = serde_json::json!(mode);
            let (status, v) = http_post(&base, "/pos/transactions", &sale, Some(&token))
                .expect("fulfilment sale request");
            if (status != 200 && status != 201) || v["transaction_id"].as_str().is_none() {
                eprintln!("SELFTEST FAIL {mode} sale: {}", edge_error(status, &v));
                return 1;
            }
            fulfil_ids.push(v["transaction_id"].as_str().unwrap_or("").to_string());
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if dw.will_call.len() != 1
            || dw.deliveries.len() != 1
            || dw.will_call[0].id != fulfil_ids[0]
            || dw.deliveries[0].id != fulfil_ids[1]
        {
            eprintln!(
                "SELFTEST FAIL fulfilment split will_call={} deliveries={}",
                dw.will_call.len(),
                dw.deliveries.len()
            );
            return 1;
        }
        for id in &fulfil_ids {
            let (status, v) = http_post(
                &base,
                &format!("/pos/orders/{id}/mark-fulfilled"),
                &serde_json::json!({}),
                Some(&token),
            )
            .expect("mark fulfilled request");
            if status != 200 {
                eprintln!("SELFTEST FAIL mark-fulfilled: {}", edge_error(status, &v));
                return 1;
            }
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if !dw.will_call.is_empty() || !dw.deliveries.is_empty() {
            eprintln!("SELFTEST FAIL fulfilled rows still queued");
            return 1;
        }
        eprintln!("SELFTEST slice11 layaway-pay+quote-convert+fulfilment-split+row-ids ok");
    }
    println!(
        "SELFTEST OK doc={} grand_total={} change_due={} preview=112.00 \
              hold+resume ok quote ok return_doc={} refund={} db={}",
        sale["doc_number"],
        sale["grand_total"],
        sale["change_due"],
        ret["doc_number"],
        ret["grand_total"],
        db.display()
    );
    0
}

fn style(ctx: &egui::Context, theme: Theme) {
    let mut v = egui::Visuals::light();
    v.panel_fill = theme.bg;
    v.window_fill = theme.panel;
    v.extreme_bg_color = theme.panel;
    v.faint_bg_color = theme.row_alt;
    v.override_text_color = Some(theme.ink);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, theme.border);
    v.widgets.inactive.bg_fill = theme.panel;
    v.widgets.inactive.weak_bg_fill = theme.row_alt;
    v.widgets.hovered.weak_bg_fill = theme.hover_bg;
    v.widgets.active.weak_bg_fill = theme.active_bg;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, theme.border);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.hovered.bg_fill = theme.hover_bg;
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.open.bg_fill = theme.panel;
    v.widgets.open.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, theme.accent);
    v.widgets.active.bg_fill = theme.active_bg;
    v.selection.bg_fill = theme.selection_bg;
    v.selection.stroke = egui::Stroke::new(1.0, theme.accent_dark);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = egui::CornerRadius::same(theme.radius as u8);
    }
    ctx.set_visuals_of(egui::Theme::Light, v.clone());
    ctx.set_visuals_of(egui::Theme::Dark, v);
    let mut s = (*ctx.style_of(egui::Theme::Light)).clone();
    s.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(theme.font_body, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(theme.font_body, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(theme.font_heading, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(theme.font_small, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(15.0, egui::FontFamily::Monospace),
    );
    s.spacing.item_spacing = egui::vec2(theme.spacing, 5.0);
    s.spacing.button_padding = egui::vec2(12.0, 7.0);
    s.spacing.interact_size.y = 34.0;
    ctx.set_style_of(egui::Theme::Light, s.clone());
    ctx.set_style_of(egui::Theme::Dark, s);
    ctx.set_theme(egui::Theme::Light);
}

fn card<R>(theme: Theme, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme.panel)
        .stroke(egui::Stroke::new(1.0, theme.border))
        .corner_radius(theme.card_radius)
        .inner_margin(egui::Margin::same(12))
        .show(ui, add)
        .inner
}

fn nav_item(theme: Theme, ui: &mut egui::Ui, label: &str, selected: bool, enabled: bool) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 6.0, theme.accent);
    } else if enabled && resp.hovered() {
        painter.rect_filled(rect, 6.0, theme.nav_bg_dark);
    }
    let color = if enabled || selected {
        theme.on_accent
    } else {
        theme.nav_muted
    };
    painter.text(
        rect.left_center() + egui::vec2(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(15.0, egui::FontFamily::Proportional),
        color,
    );
    enabled && resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn col_text(
    ui: &egui::Ui,
    rect: egui::Rect,
    x: f32,
    w: f32,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    right: bool,
) {
    let clip = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + x, rect.min.y),
        egui::vec2(w, rect.height()),
    );
    let painter = ui.painter().with_clip_rect(clip);
    let pos = if right {
        egui::pos2(clip.max.x, clip.center().y)
    } else {
        egui::pos2(clip.min.x, clip.center().y)
    };
    painter.text(
        pos,
        if right {
            egui::Align2::RIGHT_CENTER
        } else {
            egui::Align2::LEFT_CENTER
        },
        text,
        font,
        color,
    );
}

fn col_text_center(
    ui: &egui::Ui,
    rect: egui::Rect,
    x: f32,
    w: f32,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
) {
    let clip = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + x, rect.min.y),
        egui::vec2(w, rect.height()),
    );
    ui.painter().with_clip_rect(clip).text(
        clip.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font,
        color,
    );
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

        // F1 Help from any screen (slice 11).
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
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
            .show(ui, |ui| match self.screen {
                Screen::DailyWork => self.daily_work_screen(ui),
                Screen::Till => self.till(ui),
                Screen::Inventory => self.inventory(ui),
                Screen::Customers => self.customers_screen(ui),
                Screen::Purchasing => self.purchasing_screen(ui),
                Screen::Reports => self.reports_screen(ui),
                Screen::Settings => self.settings_screen(ui),
            });
        self.modals(&ctx);
        self.slice10_modals(&ctx);
        self.slice11_modals(&ctx);
    }
}

impl App {
    fn header(&self, ui: &mut egui::Ui, title: &str, subtitle: &str) {
        let theme = self.theme;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).heading().strong());
            ui.add_space(10.0);
            ui.label(egui::RichText::new(subtitle).color(theme.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let who = self
                    .till_customer
                    .and_then(|i| self.customers.get(i))
                    .map(|c| format!("{} — {}", c.account, c.name))
                    .unwrap_or_else(|| "Walk-in customer".to_string());
                ui.label(egui::RichText::new(who).color(theme.accent).strong());
            });
        });
        ui.add_space(8.0);
    }

    /// Start the embedded edge on the REAL store DB after an explicit
    /// click — same embedded-edge shape the Tauri app uses. Until this
    /// is clicked the GUI is read-only and never writes the real DB.
    fn enable_live_mode(&mut self) {
        if self.edge_base.is_some() {
            return;
        }
        match start_edge(
            &self.db_path,
            &self.store_id,
            &self.org_id,
            &self.store_name,
        ) {
            Ok(base) => {
                self.edge_base = Some(base);
                self.live_mode = true;
                self.checkout_db_label = Some(format!("LIVE: {}", self.db_path));
                self.status_msg = Some((
                    false,
                    "Live mode on. Sign in on Till, then saving writes to the real store database."
                        .into(),
                ));
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Could not enable live mode: {e}")));
            }
        }
    }

    /// Which DB file the read-only views should read: the real
    /// DB in live/read-only mode, the copy in COPY MODE.
    fn view_db_path(&self) -> String {
        if self.live_mode || self.edge_base.is_none() {
            self.db_path.clone()
        } else {
            self.checkout_db_label
                .clone()
                .unwrap_or_else(|| self.db_path.clone())
        }
    }

    /// Re-read the Daily Work queues after a row action.
    fn refresh_daily(&mut self) {
        let path = self.view_db_path();
        self.daily = load_daily_work(&path);
    }

    /// Re-read catalog/customers after a save so lists show new rows.
    fn reload_catalog(&mut self) {
        let path = self.view_db_path();
        let (products, customers, vendors, _, _, _, _, _) = load_db(&path);
        self.products = products;
        self.customers = customers;
        self.vendors = vendors;
        self.daily = load_daily_work(&path);
        self.colours = load_colours(&path);
        self.colour_query_cached.clear();
        self.inv_dirty = true;
        self.cust_dirty = true;
    }

    fn do_login(&mut self) {
        let Some(base) = self.edge_base.clone() else {
            return;
        };
        match http_post(
            &base,
            "/pos/auth/login",
            &serde_json::json!({
                "email": self.login_email.trim(),
                "password": self.login_password,
                "remember_me": false,
            }),
            None,
        ) {
            Ok((200, v)) => {
                let token = v["token"].as_str().unwrap_or_default().to_string();
                let name = v["display_name"]
                    .as_str()
                    .unwrap_or(&self.login_email)
                    .to_string();
                self.session = Some((token, name.clone()));
                self.login_password.clear();
                self.status_msg = Some((false, format!("Signed in as {name}.")));
                self.refresh_holds();
                self.refresh_reasons();
            }
            Ok((status, v)) => {
                self.status_msg =
                    Some((true, format!("Sign-in failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Sign-in failed: {e}"))),
        }
    }

    fn sale_body(&self, with_tender: bool) -> serde_json::Value {
        let (_, _, _, total) = self.totals();
        let tender_cents = match self.tender_kind {
            0 => {
                let c = parse_cents(&self.cash_text);
                if c <= 0 {
                    total
                } else {
                    c
                }
            }
            _ => total,
        };
        let kind = match self.tender_kind {
            0 => rp_edge::TenderKind::Cash,
            1 => rp_edge::TenderKind::Card,
            _ => rp_edge::TenderKind::ChargeAccount,
        };
        let money = |cents: i64| {
            rp_domain::Money::new(
                rust_decimal::Decimal::new(cents, 2),
                rp_domain::Currency::Cad,
            )
        };
        // Slice 9 price-reason fix: entered unit price is LIST and
        // the real price_level_id rides the sale, so the edge
        // matrix rule (Gold 20% off list, seeded by
        // ensure_price_levels) prices the line and the audit trail
        // records a level discount — not a manual one. Sending the
        // already-discounted price here would double-discount.
        let lines: Vec<rp_edge::SaleLineInput> = self
            .cart
            .iter()
            .map(|l| {
                let pr = &self.products[l.product];
                rp_edge::SaleLineInput {
                    product_id: pr.id.parse().unwrap_or_default(),
                    sku: pr.sku.clone(),
                    description: pr.name.clone(),
                    qty: rust_decimal::Decimal::from(l.qty),
                    uom: if pr.uom.is_empty() {
                        "Each".into()
                    } else {
                        pr.uom.clone()
                    },
                    unit_price: money(pr.list_cents),
                    unit_cost: money(pr.cost_cents),
                    list_unit_price: None,
                    manual_discount_pct: None,
                    prompt_answers: Vec::new(),
                }
            })
            .collect();
        let input = rp_edge::SaleInput {
            customer_id: self
                .till_customer
                .and_then(|i| self.customers.get(i))
                .and_then(|c| c.id.parse().ok()),
            job_id: None,
            price_level_id: price_level_uuid(self.price_level),
            job_name: if self.job_name.trim().is_empty() {
                None
            } else {
                Some(self.job_name.trim().to_string())
            },
            salesperson_id: None,
            lines,
            tenders: if with_tender && self.split_on {
                self.split_rows
                    .iter()
                    .map(|r| rp_edge::TenderInput {
                        kind: match r.kind {
                            0 => rp_edge::TenderKind::Cash,
                            1 => rp_edge::TenderKind::Card,
                            _ => rp_edge::TenderKind::ChargeAccount,
                        },
                        amount: Some(money(parse_cents(&r.amount_text))),
                        reference: None,
                    })
                    .collect()
            } else if with_tender {
                vec![rp_edge::TenderInput {
                    kind,
                    amount: Some(money(tender_cents)),
                    reference: None,
                }]
            } else {
                Vec::new()
            },
            po_number: if self.po_number.trim().is_empty() {
                None
            } else {
                Some(self.po_number.trim().to_string())
            },
            signature: None,
            fulfilment_mode: None,
            required_by: None,
            ship_to: None,
            discount_card_number: None,
        };
        serde_json::to_value(&input).unwrap_or_default()
    }

    /// Signature of everything the draft persists; autosave writes
    /// only when it changes (every mutation, no per-frame IO).
    fn ticket_sig(&self) -> String {
        format!(
            "{:?}|{:?}|{}|{}|{}|{}|{}",
            self.cart
                .iter()
                .map(|l| (l.product, l.qty, l.note.clone()))
                .collect::<Vec<_>>(),
            self.till_customer,
            self.price_level,
            self.job_name,
            self.po_number,
            self.tender_kind,
            self.cash_text
        )
    }

    fn current_draft(&self) -> DraftTicket {
        let cust = self.till_customer.and_then(|i| self.customers.get(i));
        DraftTicket {
            version: 1,
            saved_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            lines: self
                .cart
                .iter()
                .map(|l| {
                    let pr = &self.products[l.product];
                    DraftLine {
                        product_id: pr.id.clone(),
                        sku: pr.sku.clone(),
                        qty: l.qty,
                        note: l.note.clone(),
                    }
                })
                .collect(),
            customer_id: cust.map(|c| c.id.clone()),
            customer_label: cust
                .map(|c| format!("{} — {}", c.account, c.name))
                .unwrap_or_else(|| "Walk-in".into()),
            price_level: self.price_level,
            job_name: self.job_name.clone(),
            po_number: self.po_number.clone(),
            tender_kind: self.tender_kind,
            cash_text: self.cash_text.clone(),
        }
    }

    /// Persist the ticket on every mutation; an emptied cart
    /// removes the draft. Blocked while a recovery prompt is up
    /// (the seeded cart must never overwrite the crashed ticket).
    fn autosave_draft(&mut self) {
        if self.draft_prompt.is_some() {
            return;
        }
        let sig = self.ticket_sig();
        if sig == self.draft_sig {
            return;
        }
        self.draft_sig = sig;
        if self.cart.is_empty() {
            clear_draft_file();
        } else if let Err(e) = save_draft_to(&draft_path(), &self.current_draft()) {
            self.status_msg = Some((true, format!("Ticket autosave failed: {e}")));
        }
    }

    fn apply_draft(&mut self, draft: DraftTicket) {
        let mut cart = Vec::new();
        let mut missing = 0;
        for l in &draft.lines {
            match self.products.iter().position(|p| p.id == l.product_id) {
                Some(i) => cart.push(CartLine {
                    product: i,
                    qty: l.qty.max(1),
                    note: l.note.clone(),
                }),
                None => missing += 1,
            }
        }
        self.cart = cart;
        self.selected_line = if self.cart.is_empty() { None } else { Some(0) };
        self.till_customer = draft
            .customer_id
            .as_ref()
            .and_then(|id| self.customers.iter().position(|c| &c.id == id));
        self.price_level = draft.price_level.min(PRICE_LEVELS.len() - 1);
        self.job_name = draft.job_name;
        self.po_number = draft.po_number;
        self.tender_kind = draft.tender_kind.min(2);
        self.cash_text = draft.cash_text;
        self.return_tx = None;
        self.preview = None;
        // Draft file stays until Complete/Void/Hold or the next
        // mutation rewrites it — a second crash still recovers.
        self.draft_sig = self.ticket_sig();
        self.status_msg = Some((
            missing > 0,
            format!(
                "Recovered unsaved ticket — {} lines{}.",
                self.cart.len(),
                if missing > 0 {
                    format!(", {missing} unknown products skipped")
                } else {
                    String::new()
                }
            ),
        ));
    }

    /// Screenshot/demo preview from the current cart, labelled
    /// DEMO — never presented as a real completed sale.
    fn demo_doc(&mut self, kind: &str) {
        let packing = kind == "packing";
        let (sub, gst, pst, total) = self.totals();
        let dec = |cents: i64| format!("{}.{:02}", cents / 100, (cents % 100).abs());
        let lines: Vec<serde_json::Value> = self
            .cart
            .iter()
            .map(|l| {
                let pr = &self.products[l.product];
                let unit = self.unit_cents(pr);
                serde_json::json!({
                    "sku": pr.sku, "description": pr.name, "qty": l.qty.to_string(),
                    "uom": if pr.uom.is_empty() { "Each".into() } else { pr.uom.clone() },
                    "unit_price": dec(unit), "line_total": dec(unit * l.qty),
                    "tint": l.note.as_ref().map(|n| serde_json::json!({
                        "color_code": "", "color_name": n, "formula": [] })),
                    "prompt_answers": []
                })
            })
            .collect();
        let v = serde_json::json!({
            "store_name": self.store_name, "invoice_number": "DEMO",
            "doc_number": "DEMO", "created_at": "",
            "customer": {"name": "Demo customer", "account_number": "DEMO"},
            "job_name": null, "po_number": null, "ship_to": null,
            "lines": lines,
            "totals": {"subtotal": dec(sub), "discounts": "0", "eco_fee_total": "0",
                       "gst": dec(gst), "pst": dec(pst), "grand_total": dec(total),
                       "change_due": "0"},
            "tenders": [{"label": "Cash", "amount": dec(total)}]
        });
        self.doc_view = Some(DocView {
            title: if packing {
                "Packing slip — DEMO preview".into()
            } else {
                "Invoice — DEMO preview".into()
            },
            file_stem: "demo".into(),
            text: render_doc_text(&v, packing),
        });
    }

    /// F8 invoice / F7 packing slip for the last completed
    /// transaction, rendered from the edge InvoiceView.
    fn fetch_doc(&mut self, packing: bool) {
        let what = if packing { "Packing slip" } else { "Invoice" };
        let Some(last) = self.last_txn.clone() else {
            self.status_msg = Some((
                true,
                format!("{what}: no completed sale yet this session — complete a sale first (F4)."),
            ));
            return;
        };
        let Some((base, token)) = self.edge_auth(what) else {
            return;
        };
        match http_get(
            &base,
            &format!("/pos/transactions/{}/invoice", last.id),
            Some(&token),
        ) {
            Ok((200, v)) => {
                self.doc_view = Some(DocView {
                    title: format!("{what} — {}", last.doc),
                    file_stem: format!(
                        "{}-{}",
                        if packing { "packing" } else { "invoice" },
                        last.doc
                    ),
                    text: render_doc_text(&v, packing),
                });
            }
            Ok((status, v)) => {
                self.status_msg =
                    Some((true, format!("{what} failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("{what} failed: {e}"))),
        }
    }

    /// F12: email the last invoice via the edge email queue. The
    /// returned row's real status is reported — queued (no SMTP)
    /// is never dressed up as sent.
    fn email_last(&mut self) {
        let Some(last) = self.last_txn.clone() else {
            self.status_msg = Some((
                true,
                "Email: no completed sale yet this session — complete a sale first (F4).".into(),
            ));
            return;
        };
        let email = if !last.customer_email.trim().is_empty() {
            last.customer_email.trim().to_string()
        } else {
            self.till_customer
                .and_then(|i| self.customers.get(i))
                .map(|c| c.email.trim().to_string())
                .unwrap_or_default()
        };
        if email.is_empty() || !email.contains('@') {
            self.status_msg = Some((
                true,
                format!(
                    "Email: {} has no email address on file — add one on the customer record, or print with F8.",
                    last.customer_name
                ),
            ));
            return;
        }
        let Some((base, token)) = self.edge_auth("Email") else {
            return;
        };
        let body_text = match http_get(
            &base,
            &format!("/pos/transactions/{}/invoice", last.id),
            Some(&token),
        ) {
            Ok((200, v)) => render_doc_text(&v, false),
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Email failed: {}", edge_error(status, &v))));
                return;
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Email failed: {e}")));
                return;
            }
        };
        let payload = serde_json::json!({
            "recipient": email,
            "subject": format!("Invoice {} — {}", last.doc, self.store_name),
            "body": body_text,
            "customer_id": last.customer_id,
            "transaction_id": last.id,
            "attachment_type": "invoice",
            "attachment_ref": last.doc,
        });
        match http_post(&base, "/pos/email/queue", &payload, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let row_status = v["status"].as_str().unwrap_or("queued").to_string();
                let err = v["error"].as_str().unwrap_or("").trim().to_string();
                self.status_msg = Some((
                    row_status == "failed",
                    match row_status.as_str() {
                        "sent" => format!("Invoice {} emailed to {email}.", last.doc),
                        "failed" => format!(
                            "Invoice {} email to {email} failed: {err} (kept in the sent log for retry).",
                            last.doc
                        ),
                        _ => format!(
                            "Invoice {} queued for {email} — not sent yet{}.",
                            last.doc,
                            if err.is_empty() {
                                String::new()
                            } else {
                                format!(" ({err})")
                            }
                        ),
                    },
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Email failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Email failed: {e}"))),
        }
    }

    fn open_void(&mut self) {
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Nothing to void — cart is empty.".into()));
            return;
        }
        if self.reason_codes.is_empty() {
            self.refresh_reasons();
        }
        self.void_reason.clear();
        self.void_open = true;
    }

    fn confirm_void(&mut self) {
        let reason = self.void_reason.trim().to_string();
        if reason.is_empty() {
            self.status_msg = Some((true, "Void needs a reason.".into()));
            return;
        }
        let n = self.cart.len();
        self.cart.clear();
        self.selected_line = None;
        self.return_tx = None;
        self.preview = None;
        self.void_open = false;
        clear_draft_file();
        self.draft_sig = self.ticket_sig();
        // The ticket was never persisted to the store DB, so there
        // is no transaction to void server-side; the reason is
        // recorded in the status line the operator sees.
        self.status_msg = Some((
            false,
            format!("Sale voided — {n} lines cleared. Reason: {reason}"),
        ));
    }

    /// Slice 9 modals: recovery prompt, void confirm, doc preview.
    fn modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if let Some(draft) = self.draft_prompt.clone() {
            let mut recover = false;
            let mut discard = false;
            egui::Window::new("Recover unsaved ticket?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(format!(
                        "A ticket was autosaved and never completed: {} lines, customer {}.",
                        draft.lines.len(),
                        draft.customer_label
                    ));
                    for l in draft.lines.iter().take(8) {
                        ui.label(
                            egui::RichText::new(format!("  {} x {}", l.qty, l.sku))
                                .color(theme.muted),
                        );
                    }
                    if draft.lines.len() > 8 {
                        ui.label(
                            egui::RichText::new(format!("  …and {} more", draft.lines.len() - 8))
                                .color(theme.muted),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("Recover ticket").color(theme.on_accent),
                                )
                                .fill(theme.success),
                            )
                            .clicked()
                        {
                            recover = true;
                        }
                        if ui
                            .add_sized([200.0, 38.0], egui::Button::new("Discard ticket"))
                            .clicked()
                        {
                            discard = true;
                        }
                    });
                });
            if recover {
                self.draft_prompt = None;
                self.screen = Screen::Till;
                self.apply_draft(draft);
            } else if discard {
                self.draft_prompt = None;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.status_msg = Some((false, "Unsaved ticket discarded.".into()));
            }
        }
        if self.void_open {
            let mut confirm = false;
            let mut cancel = false;
            let presets: Vec<String> = if self.reason_codes.is_empty() {
                [
                    "Customer changed mind",
                    "Wrong items",
                    "Duplicate ticket",
                    "Other",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect()
            } else {
                self.reason_codes.iter().map(|(_, n)| n.clone()).collect()
            };
            egui::Window::new("Void this sale?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(format!(
                        "{} lines will be cleared. Pick or type a reason — void is never one accidental keypress.",
                        self.cart.len()
                    ));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for preset in &presets {
                            let selected = &self.void_reason == preset;
                            if ui.selectable_label(selected, preset).clicked() {
                                self.void_reason = preset.clone();
                            }
                        }
                    });
                    ui.add_sized(
                        [440.0, 34.0],
                        egui::TextEdit::singleline(&mut self.void_reason)
                            .hint_text("Reason (required)"),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("Void sale").color(theme.on_accent),
                                )
                                .fill(theme.error),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .add_sized([200.0, 38.0], egui::Button::new("Keep sale"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.confirm_void();
            } else if cancel {
                self.void_open = false;
            }
        }
        if let Some(doc) = self.doc_view.clone() {
            let mut close = false;
            let mut print = false;
            let mut save = false;
            egui::Window::new(&doc.title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(720.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .max_height(520.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&doc.text)
                                    .font(egui::FontId::new(13.5, egui::FontFamily::Monospace))
                                    .color(theme.ink),
                            );
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("Print").color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            print = true;
                        }
                        if ui
                            .add_sized([200.0, 38.0], egui::Button::new("Save .txt"))
                            .clicked()
                        {
                            save = true;
                        }
                        if ui
                            .add_sized([200.0, 38.0], egui::Button::new("Close"))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            if print {
                use std::io::Write;
                let result = std::process::Command::new("lp")
                    .arg("-t")
                    .arg(&doc.title)
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .and_then(|mut child| {
                        if let Some(stdin) = child.stdin.as_mut() {
                            let _ = stdin.write_all(doc.text.as_bytes());
                        }
                        child.wait_with_output()
                    });
                self.status_msg = Some(match result {
                    Ok(out) if out.status.success() => {
                        (false, format!("Sent {} to the system printer.", doc.title))
                    }
                    Ok(out) => (
                        true,
                        format!(
                            "Print failed: {} — use Save .txt.",
                            String::from_utf8_lossy(&out.stderr).trim()
                        ),
                    ),
                    Err(_) => (
                        true,
                        "No system printer command (lp) available — use Save .txt.".into(),
                    ),
                });
            }
            if save {
                let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
                    .join("Downloads");
                let _ = std::fs::create_dir_all(&dir);
                let path = dir.join(format!("{}.txt", doc.file_stem));
                self.status_msg = Some(match std::fs::write(&path, &doc.text) {
                    Ok(()) => (false, format!("Saved {}", path.display())),
                    Err(e) => (true, format!("Save failed: {e}")),
                });
            }
            if close {
                self.doc_view = None;
            }
        }
    }

    fn slice10_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if self.deposit_open {
            let (_, _, _, total) = self.totals();
            let mut take = false;
            let mut cancel = false;
            egui::Window::new("F11 Deposit — layaway")
                .collapsible(false).resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(format!("Ticket total {}. Deposit now, balance owing on the layaway (Daily Work). No stock moves yet.", money(total)));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Deposit $");
                        ui.add_sized([120.0, 34.0],
                            egui::TextEdit::singleline(&mut self.deposit_text).hint_text("0.00"));
                        for pct in [25i64, 50] {
                            if ui.small_button(format!("{pct}%")).clicked() {
                                let c = total * pct / 100;
                                self.deposit_text = format!("{}.{:02}", c / 100, c % 100);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        for (k, label) in ["Cash", "Card"].iter().enumerate() {
                            let b = egui::Button::new(*label).fill(
                                if self.deposit_kind == k { theme.accent } else { theme.panel });
                            if ui.add_sized([90.0, 32.0], b).clicked() { self.deposit_kind = k; }
                        }
                    });
                    if self.deposit_kind == 1 {
                        ui.label(egui::RichText::new("Card: standalone terminal — key the deposit amount there.")
                            .size(15.0).color(theme.muted));
                    }
                    let cents = parse_cents(&self.deposit_text);
                    if cents > 0 && cents <= total {
                        ui.label(egui::RichText::new(format!("Balance owing after deposit: {}", money(total - cents)))
                            .color(theme.success).strong());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_sized([200.0, 38.0],
                            egui::Button::new(egui::RichText::new("Take deposit").color(theme.on_accent)).fill(theme.success)).clicked() {
                            take = true;
                        }
                        if ui.add_sized([200.0, 38.0], egui::Button::new("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            if take {
                self.take_deposit();
            } else if cancel {
                self.deposit_open = false;
            }
        }
        if self.override_open {
            let mut verify = false;
            let mut cancel = false;
            egui::Window::new("Manager override PIN")
                .collapsible(false).resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label("A Manager/Admin approves this ticket only. The edge audit-logs the approval; the PIN is never stored.");
                    ui.add_space(6.0);
                    if self.override_users.is_empty() {
                        ui.label(egui::RichText::new("No Manager/Admin user found in the store DB.")
                            .color(theme.error).strong());
                    } else {
                        let current = self.override_users
                            .get(self.override_pick)
                            .map(|(_, l)| l.clone())
                            .unwrap_or_default();
                        egui::ComboBox::from_label("Approver")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (i, (_, label)) in self.override_users.iter().enumerate() {
                                    ui.selectable_value(&mut self.override_pick, i, label);
                                }
                            });
                    }
                    ui.add_sized([440.0, 34.0],
                        egui::TextEdit::singleline(&mut self.override_pin).password(true).hint_text("Manager PIN"));
                    ui.add_sized([440.0, 34.0],
                        egui::TextEdit::singleline(&mut self.override_reason).hint_text("Reason (required, audit-logged)"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_sized([200.0, 38.0],
                            egui::Button::new(egui::RichText::new("Approve").color(theme.on_accent)).fill(theme.success)).clicked() {
                            verify = true;
                        }
                        if ui.add_sized([200.0, 38.0], egui::Button::new("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            if verify {
                self.verify_override();
            } else if cancel {
                self.override_open = false;
                self.override_pin.clear();
            }
        }
    }

    /// Slice 11 modals: layaway payment dialog + F1 Help.
    fn slice11_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if let Some(row) = self.layaway_pay.clone() {
            let mut take = false;
            let mut cancel = false;
            egui::Window::new(format!("Layaway payment — {}", row.doc))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(format!(
                        "{} · total {} · balance owing {}",
                        row.detail,
                        money(row.amount_cents),
                        money(row.balance_cents)
                    ));
                    ui.label(
                        egui::RichText::new(
                            "Paying the full balance completes the layaway and posts the stock — hand over the goods then.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Payment $");
                        ui.add_sized(
                            [120.0, 34.0],
                            egui::TextEdit::singleline(&mut self.layaway_pay_text)
                                .hint_text("0.00"),
                        );
                        if ui.small_button("Full balance").clicked() {
                            self.layaway_pay_text = format!(
                                "{}.{:02}",
                                row.balance_cents / 100,
                                (row.balance_cents % 100).abs()
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        for (k, label) in ["Cash", "Card", "Charge"].iter().enumerate() {
                            let b = egui::Button::new(*label).fill(if self.layaway_pay_kind == k {
                                theme.accent
                            } else {
                                theme.panel
                            });
                            if ui.add_sized([90.0, 32.0], b).clicked() {
                                self.layaway_pay_kind = k;
                            }
                        }
                    });
                    if self.layaway_pay_kind == 1 {
                        ui.label(
                            egui::RichText::new(
                                "Card: standalone terminal — key the payment amount there. A card surcharge may apply.",
                            )
                            .size(15.0)
                            .color(theme.muted),
                        );
                    }
                    let cents = parse_cents(&self.layaway_pay_text);
                    if cents > 0 && cents < row.balance_cents {
                        ui.label(
                            egui::RichText::new(format!(
                                "Balance owing after this payment: {}",
                                money(row.balance_cents - cents)
                            ))
                            .color(theme.success)
                            .strong(),
                        );
                    } else if cents == row.balance_cents && cents > 0 {
                        ui.label(
                            egui::RichText::new("This pays it off — layaway completes.")
                                .color(theme.success)
                                .strong(),
                        );
                    }
                    if let Some(err) = &self.layaway_pay_error {
                        ui.label(
                            egui::RichText::new(err)
                                .color(theme.error)
                                .strong()
                                .size(15.0),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("Take payment").color(theme.on_accent),
                                )
                                .fill(theme.success),
                            )
                            .clicked()
                        {
                            take = true;
                        }
                        if ui.add_sized([200.0, 38.0], egui::Button::new("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            if take {
                self.take_layaway_payment();
            } else if cancel {
                self.layaway_pay = None;
                self.layaway_pay_error = None;
            }
        }
        if self.help_open {
            let mut open = true;
            egui::Window::new("Help — F1")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(540.0);
                    ui.label(
                        egui::RichText::new("Till F-keys")
                            .strong()
                            .color(theme.accent),
                    );
                    for line in [
                        "F1 Help (this overlay) · F2 Search field",
                        "F4 Complete sale · F5 Save (hold) · F6 Void ticket",
                        "F7 Packing slip · F8 Print invoice · F12 Email invoice",
                        "F11 Deposit — layaway deposit on the current ticket",
                        "F3 Misc and F10 Map are not wired yet.",
                    ] {
                        ui.label(line);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Screens")
                            .strong()
                            .color(theme.accent),
                    );
                    for line in [
                        "Daily Work — holds, quotes, layaways, will-call/pickup, deliveries, POs. Row buttons act on that item.",
                        "Point of Sale — till: search/scan, colours, tender, split tender, returns.",
                        "Inventory — stock states, item record, pricing/costs.",
                        "Customers — records, jobs, statements, charge accounts.",
                        "Purchasing — create POs, receive selected PO.",
                        "Reports — standard edge reports (day-end/GL pending).",
                        "Settings — store, tax display, appearance, about.",
                    ] {
                        ui.label(line);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Writes need sign-in: Enable live mode (Customers) or COPY MODE, then sign in on Till. Default launch is read-only. Converting a quote or resuming a hold closes it — abandoning the ticket loses it.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
            if !open {
                self.help_open = false;
            }
        }
    }

    fn edge_auth(&mut self, what: &str) -> Option<(String, String)> {
        match (self.edge_base.clone(), self.session.clone()) {
            (Some(b), Some((t, _))) => Some((b, t)),
            _ => {
                self.status_msg = Some((
                    true,
                    format!(
                        "{what} needs sign-in. Use \"Enable live mode\" on Customers                          (or COPY MODE) and sign in on Till first."
                    ),
                ));
                None
            }
        }
    }

    /// Authoritative totals from POST /pos/carts/price-preview,
    /// refreshed only when the cart signature changes.
    fn refresh_preview(&mut self) {
        if self.cart.is_empty() || self.return_tx.is_some() {
            self.preview = None;
            self.preview_sig.clear();
            return;
        }
        let sig = format!(
            "{}|{}|{:?}|{}",
            self.price_level,
            self.till_customer.map(|i| i as i64).unwrap_or(-1),
            self.cart
                .iter()
                .map(|l| (l.product, l.qty))
                .collect::<Vec<_>>(),
            self.tender_kind
        );
        if sig == self.preview_sig {
            return;
        }
        self.preview_sig = sig;
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            self.preview = None;
            return;
        };
        let body = self.sale_body(true);
        match http_post(&base, "/pos/carts/price-preview", &body, Some(&token)) {
            Ok((200, v)) => {
                self.preview = Some((
                    money_cents(&v["subtotal"]),
                    money_cents(&v["tax_total"]),
                    money_cents(&v["eco_fee_total"]) + money_cents(&v["pos_fee_total"]),
                    money_cents(&v["grand_total"]),
                ));
            }
            Ok((status, v)) => {
                self.preview = None;
                self.status_msg = Some((
                    true,
                    format!("Price preview failed: {}", edge_error(status, &v)),
                ));
            }
            Err(e) => {
                self.preview = None;
                self.status_msg = Some((true, format!("Price preview failed: {e}")));
            }
        }
    }

    fn refresh_holds(&mut self) {
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            return;
        };
        if let Ok((200, v)) = http_get(&base, "/pos/holds", Some(&token)) {
            self.hold_ids = v["hold_ids"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            self.hold_pick = 0;
        }
    }

    fn refresh_reasons(&mut self) {
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            return;
        };
        if let Ok((200, v)) = http_get(&base, "/pos/return-reason-codes", Some(&token)) {
            if let Some(a) = v.as_array() {
                self.reason_codes = a
                    .iter()
                    .filter_map(|r| {
                        Some((
                            r["id"].as_str()?.to_string(),
                            r["name"]
                                .as_str()
                                .unwrap_or(r["code"].as_str()?)
                                .to_string(),
                        ))
                    })
                    .collect();
            }
        }
    }

    fn park_hold(&mut self) {
        let Some((base, token)) = self.edge_auth("Hold") else {
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty — nothing to hold.".into()));
            return;
        }
        let body = self.sale_body(false);
        match http_post(&base, "/pos/holds", &body, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let id = v["hold_id"].as_str().unwrap_or("?").to_string();
                self.cart.clear();
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.selected_line = None;
                self.preview = None;
                self.refresh_holds();
                self.status_msg = Some((
                    false,
                    format!(
                        "Held — hold {}… ({} parked). Resume from the Holds list.",
                        &id[..id.len().min(8)],
                        self.hold_ids.len()
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Hold failed: {}", edge_error(status, &v))))
            }
            Err(e) => self.status_msg = Some((true, format!("Hold failed: {e}"))),
        }
    }

    fn resume_hold(&mut self) {
        let Some(id) = self.hold_ids.get(self.hold_pick).cloned() else {
            // Still route through edge_auth so a signed-out click
            // explains itself instead of silently doing nothing.
            if self.edge_auth("Resume hold").is_some() {
                self.status_msg = Some((true, "No parked holds.".into()));
            }
            return;
        };
        self.resume_hold_id(&id);
    }

    /// Resume THAT hold (slice 11: Daily Work row action; the
    /// Till holds dropdown calls this too) into the Till cart,
    /// with its customer / job / PO, and switch to Till.
    /// Resuming removes the hold — abandoning the ticket loses
    /// it, same as quote convert.
    fn resume_hold_id(&mut self, id: &str) {
        let Some((base, token)) = self.edge_auth("Resume hold") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/holds/{id}/resume"),
            &serde_json::json!({}),
            Some(&token),
        ) {
            Ok((200, v)) => {
                let mut cart = Vec::new();
                let mut missing = 0;
                if let Some(lines) = v["lines"].as_array() {
                    for l in lines {
                        let pid = l["product_id"].as_str().unwrap_or("");
                        let qty: i64 = l["qty"]
                            .as_str()
                            .and_then(|q| q.parse::<rust_decimal::Decimal>().ok())
                            .map(|q| {
                                use rust_decimal::prelude::ToPrimitive;
                                q.round().to_i64().unwrap_or(1)
                            })
                            .or_else(|| l["qty"].as_i64())
                            .unwrap_or(1);
                        match self.products.iter().position(|p| p.id == pid) {
                            Some(i) => cart.push(CartLine {
                                product: i,
                                qty: qty.max(1),
                                note: None,
                            }),
                            None => missing += 1,
                        }
                    }
                }
                self.cart = cart;
                self.selected_line = if self.cart.is_empty() { None } else { Some(0) };
                self.return_tx = None;
                self.apply_ticket_customer(
                    v["customer_id"].as_str(),
                    v["job_name"].as_str(),
                    v["po_number"].as_str(),
                );
                self.refresh_holds();
                self.refresh_daily();
                self.screen = Screen::Till;
                self.status_msg = Some((
                    missing > 0,
                    format!(
                        "Hold resumed — {} lines{} on Till. The hold is closed; complete or re-hold it.",
                        self.cart.len(),
                        if missing > 0 {
                            format!(", {missing} unknown products skipped")
                        } else {
                            String::new()
                        }
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Resume failed: {}", plain_edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Resume failed: {e}"))),
        }
    }

    /// Attach a ticket's customer (by id, applying their price
    /// level like a manual attach) plus job / PO text. Shared by
    /// hold resume and quote convert (slice 11). Returns false
    /// when a customer id was given but is not in the loaded
    /// customer list (ticket loads as walk-in, caller warns).
    fn apply_ticket_customer(
        &mut self,
        customer_id: Option<&str>,
        job_name: Option<&str>,
        po_number: Option<&str>,
    ) -> bool {
        self.job_name = job_name.unwrap_or_default().to_string();
        self.po_number = po_number.unwrap_or_default().to_string();
        match customer_id {
            Some(cid) if !cid.is_empty() => match self.customers.iter().position(|c| c.id == cid) {
                Some(i) => {
                    self.till_customer = Some(i);
                    self.price_level = level_index_for_customer(&self.customers[i]);
                    true
                }
                None => {
                    self.till_customer = None;
                    self.price_level = 0;
                    false
                }
            },
            _ => {
                self.till_customer = None;
                self.price_level = 0;
                true
            }
        }
    }

    /// Convert THAT quote (slice 11): the edge closes it
    /// (`converted`) and returns lines + customer/job/PO, which
    /// load into the Till cart. Abandoning the ticket loses the
    /// quote — the status line says so.
    fn convert_quote_id(&mut self, id: &str) {
        let Some((base, token)) = self.edge_auth("Convert quote") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/quotes/{id}/convert"),
            &serde_json::json!({}),
            Some(&token),
        ) {
            Ok((200, v)) => {
                let doc = v["doc_number"].as_str().unwrap_or("Quote").to_string();
                let mut cart = Vec::new();
                let mut missing = 0;
                if let Some(lines) = v["lines"].as_array() {
                    for l in lines {
                        let pid = l["product_id"].as_str().unwrap_or("");
                        let qty: i64 = l["qty"]
                            .as_str()
                            .and_then(|q| q.parse::<rust_decimal::Decimal>().ok())
                            .map(|q| {
                                use rust_decimal::prelude::ToPrimitive;
                                q.round().to_i64().unwrap_or(1)
                            })
                            .unwrap_or(1);
                        match self.products.iter().position(|p| p.id == pid) {
                            Some(i) => cart.push(CartLine {
                                product: i,
                                qty: qty.max(1),
                                note: None,
                            }),
                            None => missing += 1,
                        }
                    }
                }
                self.cart = cart;
                self.selected_line = if self.cart.is_empty() { None } else { Some(0) };
                self.return_tx = None;
                let cust_ok = self.apply_ticket_customer(
                    v["customer_id"].as_str(),
                    v["job_name"].as_str(),
                    v["po_number"].as_str(),
                );
                self.refresh_daily();
                self.screen = Screen::Till;
                let mut msg = format!(
                    "Quote {doc} converted and closed — {} lines on Till. Complete or Hold it; abandoning the ticket loses the quote.",
                    self.cart.len()
                );
                if missing > 0 {
                    msg.push_str(&format!(" {missing} unknown products skipped."));
                }
                if !cust_ok {
                    msg.push_str(" Customer not in the loaded list — loaded as walk-in.");
                }
                self.status_msg = Some((missing > 0 || !cust_ok, msg));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Convert failed: {}", plain_edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Convert failed: {e}"))),
        }
    }

    /// Open the pay dialog for THAT layaway (slice 11). Needs
    /// edge + sign-in first, like every other write — a
    /// read-only click explains itself, never silently no-ops.
    fn open_layaway_pay(&mut self, row: QueueRow) {
        if self.edge_auth("Layaway payment").is_none() {
            return;
        }
        self.layaway_pay_text = format!(
            "{}.{:02}",
            row.balance_cents / 100,
            (row.balance_cents % 100).abs()
        );
        self.layaway_pay_kind = 0;
        self.layaway_pay_error = None;
        self.layaway_pay = Some(row);
    }

    /// Take the layaway payment from the dialog (slice 11).
    /// Errors stay in the dialog in plain language; success
    /// refreshes the queues and reports the new balance (or
    /// completion, with stock posted by the edge).
    fn take_layaway_payment(&mut self) {
        let Some(row) = self.layaway_pay.clone() else {
            return;
        };
        let cents = parse_cents(&self.layaway_pay_text);
        if cents <= 0 {
            self.layaway_pay_error = Some("Enter a payment over $0.".into());
            return;
        }
        if cents > row.balance_cents {
            self.layaway_pay_error = Some(format!(
                "That is more than the balance owing {} — no change due on a layaway.",
                money(row.balance_cents)
            ));
            return;
        }
        let Some((base, token)) = self.edge_auth("Layaway payment") else {
            self.layaway_pay = None;
            return;
        };
        let kind = ["Cash", "Card", "ChargeAccount"][self.layaway_pay_kind.min(2)];
        let body = serde_json::json!({"tender": {
            "kind": kind,
            "amount": {"amount": format!("{}.{:02}", cents / 100, cents % 100),
                       "currency": "Cad"},
            "reference": null,
        }});
        match http_post(
            &base,
            &format!("/pos/layaways/{}/payment", row.id),
            &body,
            Some(&token),
        ) {
            Ok((200, v)) => {
                let completed = v["completed"].as_bool().unwrap_or(false);
                let balance = parse_cents(v["balance_owing"].as_str().unwrap_or("0"));
                self.layaway_pay = None;
                self.layaway_pay_error = None;
                if completed {
                    // Stock posted — reload catalog + queues.
                    self.reload_catalog();
                } else {
                    self.refresh_daily();
                }
                self.status_msg = Some((
                    false,
                    if completed {
                        format!(
                            "Layaway {} paid in full and completed — stock posted. Hand over the goods.",
                            row.doc
                        )
                    } else {
                        format!(
                            "Payment {} taken on layaway {} — {} still owing.",
                            money(cents),
                            row.doc,
                            money(balance)
                        )
                    },
                ));
            }
            Ok((status, v)) => {
                self.layaway_pay_error = Some(plain_edge_error(status, &v));
            }
            Err(e) => {
                self.layaway_pay_error = Some(format!("Payment failed: {e}"));
            }
        }
    }

    /// Mark THAT will-call/pickup or delivery fulfilled
    /// (slice 11) via the existing edge route; money untouched.
    fn mark_fulfilled_id(&mut self, id: &str, doc: &str, done_label: &str) {
        let Some((base, token)) = self.edge_auth("Marking fulfilled") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/orders/{id}/mark-fulfilled"),
            &serde_json::json!({}),
            Some(&token),
        ) {
            Ok((200, _)) => {
                self.refresh_daily();
                self.status_msg =
                    Some((false, format!("{doc} marked {done_label} — off the queue.")));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!(
                        "Could not mark {doc} {done_label}: {}",
                        plain_edge_error(status, &v)
                    ),
                ))
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Could not mark {doc} {done_label}: {e}")))
            }
        }
    }

    /// Open Purchasing with THAT PO preselected (slice 11).
    /// Never auto-receives — Receive Selected stays the
    /// operator's explicit click.
    fn receive_po_from_daily(&mut self, id: &str, doc: &str) {
        if self.edge_auth("Receiving a PO").is_none() {
            return;
        }
        self.screen = Screen::Purchasing;
        self.po_refresh();
        match self.po_list.iter().position(|(pid, _, _, _)| pid == id) {
            Some(i) => {
                self.po_pick = i;
                self.status_msg = Some((
                    false,
                    format!(
                        "{doc} selected — check it, then Receive Selected. Nothing received yet."
                    ),
                ));
            }
            None => {
                self.status_msg = Some((
                    true,
                    format!("{doc} is not in the PO list anymore — refresh and check its status."),
                ));
            }
        }
    }

    fn record_quote(&mut self) {
        let Some((base, token)) = self.edge_auth("Quote") else {
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty — nothing to quote.".into()));
            return;
        }
        let body = self.sale_body(false);
        match http_post(&base, "/pos/quotes", &body, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let id = v["transaction_id"].as_str().unwrap_or("?").to_string();
                self.cart.clear();
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.selected_line = None;
                self.preview = None;
                self.status_msg = Some((
                    false,
                    format!(
                        "Quote saved — {}… Recorded in DB copy only.",
                        &id[..id.len().min(8)]
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Quote failed: {}", edge_error(status, &v))))
            }
            Err(e) => self.status_msg = Some((true, format!("Quote failed: {e}"))),
        }
    }

    fn find_return(&mut self) {
        let Some((base, token)) = self.edge_auth("Return lookup") else {
            return;
        };
        let q = self.return_doc.trim().to_string();
        if q.is_empty() {
            self.status_msg = Some((true, "Enter a document number to return.".into()));
            return;
        }
        let enc: String = q
            .chars()
            .map(|c| match c {
                'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' => c.to_string(),
                _ => format!("%{:02X}", c as u32),
            })
            .collect();
        match http_get(
            &base,
            &format!("/pos/transactions/search?q={enc}&doc_type=sale&page_size=8"),
            Some(&token),
        ) {
            Ok((200, v)) => {
                self.return_hits = v["rows"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|r| {
                                Some((
                                    r["id"].as_str()?.to_string(),
                                    r["doc_number"].as_str()?.to_string(),
                                    r["grand_total"].as_str().unwrap_or("?").to_string(),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.status_msg = Some((
                    self.return_hits.is_empty(),
                    format!(
                        "{} sale(s) match — pick one to load its lines.",
                        self.return_hits.len()
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Return lookup failed: {}", edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Return lookup failed: {e}"))),
        }
    }

    fn load_return(&mut self, tx_id: &str, doc: &str) {
        let Some((base, token)) = self.edge_auth("Return") else {
            return;
        };
        match http_get(&base, &format!("/pos/transactions/{tx_id}"), Some(&token)) {
            Ok((200, v)) => {
                let mut cart = Vec::new();
                if let Some(lines) = v["lines"].as_array() {
                    for l in lines {
                        let pid = l["product_id"].as_str().unwrap_or("");
                        let qty: i64 = l["qty"]
                            .as_str()
                            .and_then(|q| q.parse::<f64>().ok())
                            .or_else(|| l["qty"].as_f64())
                            .map(|q| q.round() as i64)
                            .unwrap_or(1);
                        if let Some(i) = self.products.iter().position(|p| p.id == pid) {
                            cart.push(CartLine {
                                product: i,
                                qty: qty.max(1),
                                note: Some(format!("Return of {doc}")),
                            });
                        }
                    }
                }
                if cart.is_empty() {
                    self.status_msg = Some((
                        true,
                        "That sale has no returnable lines in the catalog.".into(),
                    ));
                    return;
                }
                self.cart = cart;
                self.selected_line = Some(0);
                self.return_tx = Some((tx_id.to_string(), doc.to_string()));
                self.return_hits.clear();
                if self.reason_codes.is_empty() {
                    self.refresh_reasons();
                }
                self.status_msg = Some((
                    false,
                    format!(
                        "Returning {doc} — adjust quantities (x removes a line), \
                     pick a reason, then Process Return. Refund is priced \
                     from the original sale by the edge."
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Return load failed: {}", edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Return load failed: {e}"))),
        }
    }

    fn process_return(&mut self) {
        let Some((base, token)) = self.edge_auth("Return") else {
            return;
        };
        let Some((tx_id, doc)) = self.return_tx.clone() else {
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "No lines to return.".into()));
            return;
        }
        let Some((reason_id, _)) = self.reason_codes.get(self.reason_pick).cloned() else {
            self.status_msg = Some((
                true,
                "No return reason codes loaded — sign in again.".into(),
            ));
            return;
        };
        let lines: Vec<serde_json::Value> = self
            .cart
            .iter()
            .map(|l| {
                serde_json::json!({
                    "product_id": self.products[l.product].id,
                    "qty": l.qty.to_string(),
                })
            })
            .collect();
        let body = serde_json::json!({
            "reason_code_id": reason_id, "lines": lines });
        match http_post(
            &base,
            &format!("/pos/transactions/{tx_id}/return"),
            &body,
            Some(&token),
        ) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let rdoc = v["doc_number"].as_str().unwrap_or("?").to_string();
                let grand = v["grand_total"]["amount"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string();
                self.last_txn = Some(LastTxn {
                    id: v["transaction_id"].as_str().unwrap_or("").to_string(),
                    doc: rdoc.clone(),
                    customer_id: self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|c| c.id.clone()),
                    customer_name: self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| "Walk-in".into()),
                    customer_email: self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|c| c.email.clone())
                        .unwrap_or_default(),
                });
                self.cart.clear();
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.selected_line = None;
                self.return_tx = None;
                self.preview = None;
                self.status_msg = Some((
                    false,
                    format!(
                        "Return {rdoc} for {doc} complete — refund ${grand}. \
                     Recorded in DB copy only."
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Return failed: {}", edge_error(status, &v))))
            }
            Err(e) => self.status_msg = Some((true, format!("Return failed: {e}"))),
        }
    }

    /// Slice 10 F11 Deposit: layaway deposit on the current
    /// ticket. Edge validates amount (positive, not over total);
    /// no inventory moves, balance stays owing on the layaway.
    fn take_deposit(&mut self) {
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            self.status_msg = Some((true, "Deposit needs sign-in (live/copy mode) first.".into()));
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty — nothing to take a deposit on.".into()));
            return;
        }
        let cents = parse_cents(&self.deposit_text);
        let (_, _, _, total) = self.totals();
        if cents <= 0 || cents > total {
            self.status_msg = Some((
                true,
                format!(
                    "Deposit must be over $0 and not over the total {}.",
                    money(total)
                ),
            ));
            return;
        }
        let mut sale = self.sale_body(false);
        sale["tenders"] = serde_json::json!([]);
        let deposit = serde_json::json!({
            "kind": if self.deposit_kind == 1 { "Card" } else { "Cash" },
            "amount": {"amount": format!("{}.{:02}", cents / 100, cents % 100), "currency": "Cad"},
            "reference": null,
        });
        match http_post(
            &base,
            "/pos/layaways",
            &serde_json::json!({"sale": sale, "deposit": deposit}),
            Some(&token),
        ) {
            Ok((status, v)) if status == 200 || status == 201 => {
                self.deposit_open = false;
                self.deposit_text.clear();
                self.cart.clear();
                self.split_on = false;
                self.split_rows.clear();
                self.override_approved = None;
                self.preview = None;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.status_msg = Some((
                    false,
                    format!(
                        "Deposit {} taken — layaway {} open, {} still owing. See Daily Work.",
                        money(cents),
                        v["transaction_id"].as_str().unwrap_or("?"),
                        money(total - cents)
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg =
                    Some((true, format!("Deposit failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Deposit failed: {e}"))),
        }
    }

    /// Slice 10 manager override: approvers are Manager/Admin
    /// users loaded read-only from the store DB (id + label only,
    /// never PIN hashes). Verification is the edge's job and is
    /// audit-logged there; the PIN is cleared either way.
    fn open_override(&mut self) {
        if self.override_users.is_empty() {
            self.override_users = load_override_users(&self.db_path);
        }
        if self.override_reason.trim().is_empty() {
            self.override_reason = self
                .guardrail_blocked
                .clone()
                .unwrap_or_else(|| "counter override".into());
        }
        self.override_pin.clear();
        self.override_open = true;
    }

    fn verify_override(&mut self) {
        let Some((user_id, label)) = self.override_users.get(self.override_pick).cloned() else {
            self.status_msg = Some((
                true,
                "No Manager/Admin user found in the store DB to approve.".into(),
            ));
            return;
        };
        if self.override_pin.trim().is_empty() || self.override_reason.trim().is_empty() {
            self.status_msg = Some((true, "Override needs the manager PIN and a reason.".into()));
            return;
        }
        let Some(base) = self.edge_base.clone() else {
            self.status_msg = Some((
                true,
                "Override needs live/copy mode (edge) to verify the PIN.".into(),
            ));
            return;
        };
        let body = serde_json::json!({
            "user_id": user_id,
            "pin": self.override_pin.trim(),
            "reason_code": self.override_reason.trim(),
        });
        let token = self.session.as_ref().map(|(t, _)| t.clone());
        let result = http_post(&base, "/pos/auth/override-verify", &body, token.as_deref());
        self.override_pin.clear();
        match result {
            Ok((status, _v)) if status == 200 || status == 201 => {
                self.override_open = false;
                self.override_approved = Some(label.clone());
                self.status_msg = Some((
                    false,
                    format!("Manager override approved by {label} — this ticket only. Complete the sale now."),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Override refused: {}", edge_error(status, &v)),
                ));
            }
            Err(e) => self.status_msg = Some((true, format!("Override failed: {e}"))),
        }
    }

    fn complete_sale(&mut self) {
        if self.return_tx.is_some() {
            self.process_return();
            return;
        }
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            self.status_msg = Some((
                true,
                "Checkout needs COPY MODE (--checkout-db) and sign-in.".into(),
            ));
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty.".into()));
            return;
        }
        let (_, _, _, total) = self.totals();
        // Slice 10 split tender: validate before anything posts.
        if self.split_on {
            let rows: Vec<(usize, i64)> = self
                .split_rows
                .iter()
                .map(|r| (r.kind, parse_cents(&r.amount_text)))
                .collect();
            if let Err(e) = split_tender_check(&rows, total) {
                self.status_msg = Some((true, e));
                return;
            }
        }
        // Slice 9 guardrails: require PO/job, credit hold (charge).
        // A charge row inside a split counts as charge. Slice 10:
        // a verified manager override bypasses the block once.
        let effective_kind = if self.split_on && self.split_rows.iter().any(|r| r.kind == 2) {
            2
        } else {
            self.tender_kind
        };
        if self.override_approved.is_none() {
            if let Some(c) = self
                .till_customer
                .and_then(|i| self.customers.get(i))
                .cloned()
            {
                if let Some(block) =
                    guardrail_blocker(&c, &self.po_number, &self.job_name, effective_kind, total)
                {
                    self.guardrail_blocked = Some(block.clone());
                    self.status_msg = Some((
                        true,
                        format!("{block} Manager override PIN can approve this ticket."),
                    ));
                    return;
                }
            }
        }
        let body = self.sale_body(true);
        match http_post(&base, "/pos/transactions", &body, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let doc = v["doc_number"].as_str().unwrap_or("?").to_string();
                let tx_id = v["transaction_id"].as_str().unwrap_or("").to_string();
                let grand = v["grand_total"]["amount"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string();
                let change = v["change_due"]["amount"]
                    .as_str()
                    .unwrap_or("0")
                    .to_string();
                let cust = self
                    .till_customer
                    .and_then(|i| self.customers.get(i))
                    .cloned();
                self.last_txn = Some(LastTxn {
                    id: tx_id,
                    doc: doc.clone(),
                    customer_id: cust.as_ref().map(|c| c.id.clone()),
                    customer_name: cust
                        .as_ref()
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| "Walk-in".into()),
                    customer_email: cust.map(|c| c.email).unwrap_or_default(),
                });
                self.cart.clear();
                self.cash_text.clear();
                self.split_on = false;
                self.split_rows.clear();
                self.override_approved = None;
                self.guardrail_blocked = None;
                self.selected_line = None;
                self.preview = None;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.status_msg = Some((
                    false,
                    format!(
                        "Sale {doc} complete — total ${grand}, change ${change}. \
                     F8 print invoice · F7 packing slip · F12 email."
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg =
                    Some((true, format!("Checkout failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Checkout failed: {e}"))),
        }
    }

    /// Daily Work (slice 5; slice 11 actions act on the row):
    /// pending queues pinned in the nav with a count badge.
    /// Every row button acts on THAT hold / quote / layaway /
    /// will-call / delivery / PO through the edge — nothing
    /// writes behind the edge's back, and a read-only click
    /// explains the sign-in requirement instead of no-oping.
    fn daily_work_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        self.header(ui, "Daily Work", "Pending queues — nothing buried");
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} open items. Row buttons act on that item; converting a quote closes it for good.",
                    self.daily.total()
                ))
                .color(theme.muted),
            );
            if ui.button("Refresh queues").clicked() {
                self.refresh_daily();
                self.status_msg = Some((false, "Daily Work queues refreshed.".into()));
            }
        });
        ui.add_space(8.0);
        // (title, rows, row button label, amount is balance-owing)
        let queues: [(&str, &Vec<QueueRow>, &str, bool); 6] = [
            ("Holds", &self.daily.holds, "Resume", false),
            ("Quotes", &self.daily.quotes, "Convert", false),
            ("Layaways", &self.daily.layaways, "Pay", true),
            (
                "Will-Call / Pickup",
                &self.daily.will_call,
                "Picked up",
                false,
            ),
            ("Deliveries", &self.daily.deliveries, "Delivered", false),
            (
                "Purchase Orders",
                &self.daily.purchase_orders,
                "Receive",
                false,
            ),
        ];
        enum DailyAction {
            Resume(String),
            Convert(String),
            Pay(QueueRow),
            Fulfilled(String, String, &'static str),
            ReceivePo(String, String),
        }
        let mut action: Option<DailyAction> = None;
        // Two columns of queue cards; lists scroll internally only.
        ui.horizontal_top(|ui| {
            let col_w = (ui.available_width() - 12.0) / 2.0;
            for col in 0..2 {
                ui.allocate_ui_with_layout(
                    egui::vec2(col_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        for (qi, (title, rows, verb, balance_amount)) in queues.iter().enumerate() {
                            if qi % 2 != col {
                                continue;
                            }
                            card(theme, ui, |ui| {
                                ui.set_width(col_w - 24.0);
                                ui.label(
                                    egui::RichText::new(format!("{title} ({})", rows.len()))
                                        .strong()
                                        .color(theme.accent),
                                );
                                if rows.is_empty() {
                                    ui.label(
                                        egui::RichText::new("Nothing pending.").color(theme.muted),
                                    );
                                }
                                egui::ScrollArea::vertical()
                                    .id_salt(format!("daily_{qi}"))
                                    .auto_shrink([false, false])
                                    .max_height(118.0)
                                    .show(ui, |ui| {
                                        for r in rows.iter() {
                                            ui.horizontal(|ui| {
                                                ui.add_sized(
                                                    [96.0, 30.0],
                                                    egui::Label::new(
                                                        egui::RichText::new(&r.doc).strong(),
                                                    )
                                                    .truncate(),
                                                );
                                                let detail = if r.when.is_empty() {
                                                    r.detail.clone()
                                                } else {
                                                    format!("{} · {}", r.detail, r.when)
                                                };
                                                ui.add_sized(
                                                    [col_w - 366.0, 30.0],
                                                    egui::Label::new(detail).truncate(),
                                                );
                                                let amount = if *balance_amount {
                                                    format!("owes {}", money(r.balance_cents))
                                                } else if r.amount_cents != 0 {
                                                    money(r.amount_cents)
                                                } else {
                                                    String::new()
                                                };
                                                ui.add_sized(
                                                    [104.0, 30.0],
                                                    egui::Label::new(
                                                        egui::RichText::new(amount).strong(),
                                                    )
                                                    .truncate(),
                                                );
                                                if ui
                                                    .add_sized(
                                                        [104.0, 30.0],
                                                        egui::Button::new(
                                                            egui::RichText::new(*verb).size(15.0),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    action = Some(match qi {
                                                        0 => DailyAction::Resume(r.id.clone()),
                                                        1 => DailyAction::Convert(r.id.clone()),
                                                        2 => DailyAction::Pay(r.clone()),
                                                        3 => DailyAction::Fulfilled(
                                                            r.id.clone(),
                                                            r.doc.clone(),
                                                            "picked up",
                                                        ),
                                                        4 => DailyAction::Fulfilled(
                                                            r.id.clone(),
                                                            r.doc.clone(),
                                                            "delivered",
                                                        ),
                                                        _ => DailyAction::ReceivePo(
                                                            r.id.clone(),
                                                            r.doc.clone(),
                                                        ),
                                                    });
                                                }
                                            });
                                        }
                                    });
                            });
                            ui.add_space(8.0);
                        }
                    },
                );
                if col == 0 {
                    ui.add_space(12.0);
                }
            }
        });
        match action {
            Some(DailyAction::Resume(id)) => self.resume_hold_id(&id),
            Some(DailyAction::Convert(id)) => self.convert_quote_id(&id),
            Some(DailyAction::Pay(row)) => self.open_layaway_pay(row),
            Some(DailyAction::Fulfilled(id, doc, label)) => {
                self.mark_fulfilled_id(&id, &doc, label)
            }
            Some(DailyAction::ReceivePo(id, doc)) => self.receive_po_from_daily(&id, &doc),
            None => {}
        }
        if let Some((is_err, msg)) = &self.status_msg {
            ui.label(egui::RichText::new(msg).size(15.0).color(if *is_err {
                theme.error
            } else {
                theme.success
            }));
        }
    }

    /// Fetch a formula from ColorX (Gennex 32) or Open Sansin Tint
    /// (48) over MCP stdio. Command from RP_COLORX_MCP_CMD /
    /// RP_SANSIN_MCP_CMD (no listener, no shell). Honest error when
    /// unconfigured/unreachable — never a fabricated formula.
    fn attach_colour(&mut self, ci: usize) {
        let c = self.colours[ci].clone();
        let Some(li) = self.selected_line.filter(|i| *i < self.cart.len()) else {
            self.status_msg = Some((
                true,
                "Add a base paint line first, select it, then pick the colour.".into(),
            ));
            return;
        };
        let shots_label = if c.shots_per_fl_oz > 0 {
            format!(" · {} shots/fl oz", c.shots_per_fl_oz)
        } else {
            String::new()
        };
        let base_prod = self.products[self.cart[li].product].clone();
        // ColorX product code = SKU family (F549-001 -> F549); can by size suffix.
        let prod_code = base_prod
            .sku
            .split('-')
            .next()
            .unwrap_or("F549")
            .to_string();
        let can = if base_prod.sku.ends_with("-004") {
            "quart"
        } else if base_prod.sku.ends_with("-005") {
            "5gallon"
        } else if base_prod.sku.ends_with("-008") {
            "8oz"
        } else {
            "gallon"
        };
        let fetched = match &c.sansin {
            Some((interior, product, family)) => {
                sansin_get_formula_identity(*interior, product, family, &c.code, &c.name, can)
            }
            None => mcp_get_formula(&c.system, &c.code, &prod_code, can),
        };
        match fetched {
            Ok(colorants) => {
                let summary = colorants
                    .iter()
                    .map(|(code, oz, shots)| format!("{code} {oz}x{shots}"))
                    .collect::<Vec<_>>()
                    .join(" + ");
                // Snapshot into tint_formulas history via edge.
                let mut saved: String;
                if let (Some(base), Some((tok, _))) = (self.edge_base.clone(), self.session.clone())
                {
                    let prod = self.products[self.cart[li].product].clone();
                    let ml = if prod.sku.ends_with("-004") {
                        946
                    } else if prod.sku.ends_with("-005") {
                        18927
                    } else {
                        3785
                    };
                    let per = if c.shots_per_fl_oz > 0 {
                        c.shots_per_fl_oz
                    } else {
                        32
                    };
                    let lines: Vec<_> = colorants
                        .iter()
                        .map(|(code, oz, shots)| {
                            // Fractional shots folded into decimal oz
                            // (integer milli-oz math, no float money):
                            // total = oz + shots/per.
                            let oz_milli = parse_milli(oz);
                            let shots_milli = parse_milli(shots);
                            let total_milli = oz_milli + shots_milli / per;
                            serde_json::json!({"code": code,
                            "oz": format!("{}.{:03}", total_milli / 1000,
                                (total_milli % 1000).abs()),
                            "shots": 0})
                        })
                        .collect();
                    let cust = self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|x| x.id.clone());
                    let body = serde_json::json!({
                        "customer_id": cust, "job_id": null,
                        "color_code": c.code, "color_name": c.name,
                        "base_product_id": prod.id,
                        "container_volume_ml": ml, "sheen": null,
                        "colorants": lines,
                        "external_formula_ref": format!("{}:{}", c.system, c.code),
                        "tint_system": c.system,
                        "shots_per_fl_oz": c.shots_per_fl_oz,
                    });
                    match http_post(&base, "/pos/tinting/formulas", &body, Some(&tok)) {
                        Ok((200 | 201, _)) => saved = " · saved to colour history".into(),
                        Ok((st, v)) => {
                            saved = format!(" · history save failed: {}", edge_error(st, &v))
                        }
                        Err(e) => saved = format!(" · history save failed: {e}"),
                    }
                } else {
                    saved = " · sign in (live/copy mode) to save history".into();
                }
                self.cart[li].note = Some(format!(
                    "Tint: {} {} · {}{} — {}",
                    c.code, c.name, c.system, shots_label, summary
                ));
                self.status_msg = Some((
                    false,
                    format!(
                        "Formula {} {} fetched via MCP: {}{}",
                        c.code, c.name, summary, saved
                    ),
                ));
                self.till_search.clear();
            }
            Err(e) => {
                self.cart[li].note = Some(format!(
                    "Tint: {} {} · {}{} — formula via MCP pending",
                    c.code, c.name, c.system, shots_label
                ));
                self.status_msg =
                    Some((true, format!("Colour attached, formula not fetched: {e}")));
            }
        }
    }

    /// Unified colour search: one Till search field
    /// answers products AND colours. Ranking: code/name prefix
    /// first, then the selected line's tint system (Sansin base ->
    /// Sansin 48 first, BM base -> Gennex 32 first), never
    /// auto-picking by name. Timed against the sub-5 ms target.
    fn refresh_colour_hits(&mut self) {
        let q = self.till_search.trim().to_lowercase();
        if q == self.colour_query_cached {
            return;
        }
        self.colour_query_cached = q.clone();
        if q.len() < 2 {
            self.colour_hits.clear();
            self.colour_ms = 0.0;
            return;
        }
        // Merge Sansin identities from tint-mcp (long-lived child,
        // one search per distinct settled query, cached). Failure
        // is silent here — Settings shows the MCP status; local
        // index still answers.
        if !self.sansin_mcp_failed && !self.sansin_queried.iter().any(|x| x == &q) {
            self.sansin_queried.push(q.clone());
            if self.sansin_mcp.is_none() {
                match SansinMcp::spawn() {
                    Ok(m) => self.sansin_mcp = Some(m),
                    Err(_) => self.sansin_mcp_failed = true,
                }
            }
            if let Some(m) = &mut self.sansin_mcp {
                match m.call(
                    "search_colours",
                    serde_json::json!({"query": q, "limit": 25}),
                ) {
                    Ok(payload) => {
                        if let Some(results) = payload["results"].as_array() {
                            for h in results {
                                let interior = h["interior"].as_bool().unwrap_or(false);
                                let product = h["product"].as_str().unwrap_or("").to_string();
                                let family = h["family"].as_str().unwrap_or("").to_string();
                                let code = h["code"].as_str().unwrap_or("").to_string();
                                let name = h["colour"].as_str().unwrap_or("").to_string();
                                if code.is_empty() || name.is_empty() {
                                    continue;
                                }
                                // Drop identity-less local Sansin rows for
                                // the same code+name (catalog placeholders).
                                self.colours.retain(|x| {
                                    !(x.sansin.is_none()
                                        && x.system.to_lowercase().contains("sansin")
                                        && x.code.eq_ignore_ascii_case(&code)
                                        && x.name.eq_ignore_ascii_case(&name))
                                });
                                let exists = self.colours.iter().any(|x| {
                                    x.sansin
                                        .as_ref()
                                        .map(|(i, pr, fa)| {
                                            *i == interior && *pr == product && *fa == family
                                        })
                                        .unwrap_or(false)
                                        && x.code.eq_ignore_ascii_case(&code)
                                        && x.name.eq_ignore_ascii_case(&name)
                                });
                                if !exists {
                                    let side = if interior { "Interior" } else { "Exterior" };
                                    let collection = format!("{side} · {product} · {family}");
                                    let search_text =
                                        format!("{code} {name} Sansin {collection}").to_lowercase();
                                    self.colours.push(Colour {
                                        system: "Sansin".into(),
                                        code,
                                        name,
                                        collection,
                                        rgb_hex: String::new(),
                                        base: h["base"].as_str().unwrap_or("").to_string(),
                                        shots_per_fl_oz: 48,
                                        search_text,
                                        sansin: Some((interior, product, family)),
                                    });
                                }
                            }
                        }
                    }
                    Err(_) => {
                        self.sansin_mcp = None;
                        self.sansin_mcp_failed = true;
                    }
                }
            }
        }
        let t = Instant::now();
        let prefer_sansin = self
            .selected_line
            .and_then(|i| self.cart.get(i))
            .map(|l| {
                self.products[l.product]
                    .vendor
                    .to_lowercase()
                    .contains("sansin")
            })
            .unwrap_or(false);
        let mut scored: Vec<(i64, usize)> = self
            .colours
            .iter()
            .enumerate()
            .filter(|(_, c)| c.search_text.contains(&q))
            .map(|(i, c)| {
                let mut score = 0i64;
                if c.code.to_lowercase().starts_with(&q) {
                    score -= 4;
                }
                if c.name.to_lowercase().starts_with(&q) {
                    score -= 3;
                }
                let is_sansin = c.system.to_lowercase().contains("sansin");
                if is_sansin == prefer_sansin {
                    score -= 2;
                }
                (score, i)
            })
            .collect();
        scored.sort();
        self.colour_hits = scored.into_iter().take(6).map(|(_, i)| i).collect();
        self.colour_ms = t.elapsed().as_secs_f64() * 1000.0;
    }

    fn till(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        // F-keys mirror the right rail.
        let fkey = ui.ctx().input(|i| {
            [
                egui::Key::F1,
                egui::Key::F2,
                egui::Key::F3,
                egui::Key::F4,
                egui::Key::F5,
                egui::Key::F6,
                egui::Key::F7,
                egui::Key::F8,
                egui::Key::F9,
                egui::Key::F10,
                egui::Key::F11,
                egui::Key::F12,
            ]
            .iter()
            .position(|k| i.key_pressed(*k))
            .map(|n| n + 1)
        });
        match fkey {
            Some(1) => {} // F1 Help toggles globally in App::ui
            Some(11) => {
                if self.cart.is_empty() {
                    self.status_msg =
                        Some((true, "Cart is empty — nothing to take a deposit on.".into()));
                } else {
                    self.deposit_open = true;
                }
            }
            Some(4) => self.complete_sale(),
            Some(5) => self.park_hold(),
            Some(6) => self.open_void(),
            Some(7) => self.fetch_doc(true),
            Some(8) => self.fetch_doc(false),
            Some(12) => self.email_last(),
            Some(2) => {
                ui.ctx()
                    .memory_mut(|m| m.request_focus(egui::Id::new("till_search")));
            }
            Some(n) => {
                self.status_msg = Some((false, format!("F{n} is not wired in this slice yet.")));
            }
            None => {}
        }

        self.refresh_preview();
        self.header(ui, "Point of Sale", "Till 1 · Order Entry");
        // Customer / job strip (legacy counter top)
        card(theme, ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Order Type")
                            .size(15.0)
                            .color(theme.muted),
                    );
                    ui.add_sized([110.0, 34.0], egui::Button::new("Sale"));
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Customer")
                            .size(15.0)
                            .color(theme.muted),
                    );
                    ui.horizontal(|ui| {
                        let who = self
                            .till_customer
                            .and_then(|i| self.customers.get(i))
                            .map(|c| format!("{} — {}", c.account, c.name))
                            .unwrap_or_else(|| "CASH — Walk-in".to_string());
                        ui.add_sized(
                            [230.0, 34.0],
                            egui::Label::new(egui::RichText::new(who).strong()),
                        );
                        if self.till_customer.is_some() && ui.button("Clear").clicked() {
                            self.till_customer = None;
                            self.price_level = 0;
                        }
                    });
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Job / Ship To")
                            .size(15.0)
                            .color(theme.muted),
                    );
                    ui.add_sized(
                        [190.0, 34.0],
                        egui::TextEdit::singleline(&mut self.job_name)
                            .hint_text("Temp - for this order only"),
                    );
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Purchase Order")
                            .size(15.0)
                            .color(theme.muted),
                    );
                    ui.add_sized(
                        [120.0, 34.0],
                        egui::TextEdit::singleline(&mut self.po_number),
                    );
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Price Level")
                            .size(15.0)
                            .color(theme.muted),
                    );
                    egui::ComboBox::from_id_salt("price_level")
                        .width(140.0)
                        .height(34.0)
                        .selected_text(
                            egui::RichText::new(PRICE_LEVELS[self.price_level].0).size(15.0),
                        )
                        .show_ui(ui, |ui| {
                            for (i, (name, _, _)) in PRICE_LEVELS.iter().enumerate() {
                                ui.selectable_value(&mut self.price_level, i, *name);
                            }
                        });
                });
            });
        });
        if let Some(c) = self
            .till_customer
            .and_then(|i| self.customers.get(i))
            .cloned()
        {
            let mut flags: Vec<String> = Vec::new();
            if c.require_po {
                flags.push(if self.po_number.trim().is_empty() {
                    "PO REQUIRED (missing)".into()
                } else {
                    "PO required ✓".into()
                });
            }
            if c.require_job {
                flags.push(if self.job_name.trim().is_empty() {
                    "JOB REQUIRED (missing)".into()
                } else {
                    "Job required ✓".into()
                });
            }
            if c.credit_hold {
                flags.push("CREDIT HOLD — charge blocked".into());
            } else if !c.charge_enabled {
                flags.push("Charge not enabled".into());
            }
            if !flags.is_empty() {
                ui.label(
                    egui::RichText::new(flags.join("  ·  "))
                        .strong()
                        .size(15.0)
                        .color(theme.error),
                );
            }
        }
        ui.add_space(8.0);
        // Scan/search + fixed results panel (never a popup)
        card(theme, ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Scan / Search  (F2)")
                        .strong()
                        .color(theme.accent),
                );
                ui.add_sized(
                    [ui.available_width() - 150.0, 36.0],
                    egui::TextEdit::singleline(&mut self.till_search)
                        .id(egui::Id::new("till_search"))
                        .hint_text("SKU, UPC, product or colour name/code…")
                        .font(egui::FontId::new(16.0, egui::FontFamily::Proportional)),
                );
            });
            ui.add_space(6.0);
            self.refresh_colour_hits();
            let q = self.till_search.trim().to_lowercase();
            let hits: Vec<usize> = if q.len() >= 2 {
                self.products
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.search_text.contains(&q))
                    .take(24)
                    .map(|(i, _)| i)
                    .collect()
            } else {
                Vec::new()
            };
            egui::Frame::new()
                .fill(theme.row_alt)
                .stroke(egui::Stroke::new(1.0, theme.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Fixed panel, sized to content: product row +
                    // colour header + up to 4 colour rows. The grid
                    // below shrinks internally (available_height).
                    let panel_h = if q.len() < 2 {
                        28.0
                    } else {
                        38.0 + 30.0 + (self.colour_hits.len().max(1) as f32) * 32.0
                    };
                    ui.set_height(panel_h);
                    if q.len() < 2 {
                        ui.label(
                            egui::RichText::new(
                                "Type at least 2 characters — matches appear here. \
                             Click a row to add it to the order grid.",
                            )
                            .color(theme.muted),
                        );
                    } else if hits.is_empty() && self.colour_hits.is_empty() {
                        ui.label(egui::RichText::new("No matches.").color(theme.muted));
                    } else {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(38.0)
                            .show(ui, |ui| {
                                for i in hits {
                                    let (sku, name, vendor, list) = {
                                        let pr = &self.products[i];
                                        (
                                            pr.sku.clone(),
                                            pr.name.clone(),
                                            pr.vendor.clone(),
                                            pr.list_cents,
                                        )
                                    };
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 28.0),
                                        egui::Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(rect, 4.0, theme.hover_bg);
                                    }
                                    let mono = egui::FontId::new(15.0, egui::FontFamily::Monospace);
                                    let body =
                                        egui::FontId::new(15.5, egui::FontFamily::Proportional);
                                    let rw = rect.width();
                                    col_text(ui, rect, 0.0, 140.0, &sku, mono, theme.ink, false);
                                    col_text(
                                        ui,
                                        rect,
                                        148.0,
                                        rw - 460.0,
                                        &name,
                                        body.clone(),
                                        theme.ink,
                                        false,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        rw - 300.0,
                                        190.0,
                                        &vendor,
                                        body.clone(),
                                        theme.muted,
                                        false,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        rw - 90.0,
                                        90.0,
                                        &money(list),
                                        body,
                                        theme.ink,
                                        true,
                                    );
                                    if resp.clicked() {
                                        if let Some(pos) =
                                            self.cart.iter().position(|l| l.product == i)
                                        {
                                            self.cart[pos].qty += 1;
                                            self.selected_line = Some(pos);
                                        } else {
                                            self.cart.push(CartLine {
                                                product: i,
                                                qty: 1,
                                                note: None,
                                            });
                                            self.selected_line = Some(self.cart.len() - 1);
                                        }
                                        self.till_search.clear();
                                    }
                                }
                            });
                    }
                    // Unified colour results (slice 5 stub): same
                    // field, (system, code) rows. Click attaches
                    // the colour to the selected cart line as a
                    // tint note; formula fetch via ColorX/Sansin
                    // MCP is the next step, labelled not faked.
                    if q.len() >= 2 {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Colours — local index {} · search {:.2} ms (target sub-5) · click fetches formula via ColorX/Sansin MCP",
                                self.colours.len(),
                                self.colour_ms
                            ))
                            .size(15.0)
                            .color(theme.muted),
                        );
                        if self.colour_hits.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "No colours in local index for that search.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        }
                        let mut attach: Option<usize> = None;
                        for ci in self.colour_hits.clone() {
                            let c = &self.colours[ci];
                            let shots = if c.shots_per_fl_oz > 0 {
                                format!(" · {} shots/fl oz", c.shots_per_fl_oz)
                            } else {
                                " · shots unknown".to_string()
                            };
                            let label = if c.collection.is_empty() {
                                format!("{} · {} · {}{}", c.code, c.name, c.system, shots)
                            } else {
                                format!(
                                    "{} · {} · {} · {}{}",
                                    c.code, c.name, c.collection, c.system, shots
                                )
                            };
                            if ui
                                .add_sized(
                                    [ui.available_width(), 28.0],
                                    egui::Button::new(
                                        egui::RichText::new(label).size(15.0),
                                    ),
                                )
                                .clicked()
                            {
                                attach = Some(ci);
                            }
                        }
                        if let Some(ci) = attach {
                            self.attach_colour(ci);
                        }
                    }
                });
        });
        ui.add_space(8.0);

        // Holds / quotes / returns bar (compact, grid shrinks internally)
        let mut bar_action: Option<&str> = None;
        let mut load_hit: Option<(String, String)> = None;
        card(theme, ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_sized([118.0, 36.0], egui::Button::new("Hold  (F5)"))
                    .clicked()
                {
                    bar_action = Some("hold");
                }
                if ui
                    .add_sized([92.0, 36.0], egui::Button::new("Quote"))
                    .clicked()
                {
                    bar_action = Some("quote");
                }
                let hold_label = if self.hold_ids.is_empty() {
                    "Holds: none".to_string()
                } else {
                    format!("Hold {} of {}", self.hold_pick + 1, self.hold_ids.len())
                };
                egui::ComboBox::from_id_salt("holds")
                    .width(150.0)
                    .height(36.0)
                    .selected_text(egui::RichText::new(hold_label).size(15.0))
                    .show_ui(ui, |ui| {
                        for (i, id) in self.hold_ids.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.hold_pick,
                                i,
                                format!("{}…", &id[..id.len().min(8)]),
                            );
                        }
                    });
                if ui
                    .add_sized([92.0, 36.0], egui::Button::new("Resume"))
                    .clicked()
                {
                    bar_action = Some("resume");
                }
                ui.separator();
                ui.label(
                    egui::RichText::new("Return doc")
                        .strong()
                        .color(theme.accent),
                );
                ui.add_sized(
                    [150.0, 36.0],
                    egui::TextEdit::singleline(&mut self.return_doc).hint_text("TX-000001"),
                );
                if ui
                    .add_sized([76.0, 36.0], egui::Button::new("Find"))
                    .clicked()
                {
                    bar_action = Some("find");
                }
                for (id, doc, total) in self.return_hits.clone() {
                    if ui
                        .add_sized([170.0, 36.0], egui::Button::new(format!("{doc}  ${total}")))
                        .clicked()
                    {
                        load_hit = Some((id, doc));
                    }
                }
                if let Some((_, doc)) = &self.return_tx {
                    ui.label(
                        egui::RichText::new(format!("RETURNING {doc}"))
                            .strong()
                            .color(theme.error)
                            .size(15.0),
                    );
                    let reason = self
                        .reason_codes
                        .get(self.reason_pick)
                        .map(|(_, n)| n.clone())
                        .unwrap_or_else(|| "Reason…".into());
                    egui::ComboBox::from_id_salt("reason")
                        .width(160.0)
                        .height(36.0)
                        .selected_text(egui::RichText::new(reason).size(15.0))
                        .show_ui(ui, |ui| {
                            for (i, (_, name)) in self.reason_codes.iter().enumerate() {
                                ui.selectable_value(&mut self.reason_pick, i, name.clone());
                            }
                        });
                    if ui
                        .add_sized([110.0, 36.0], egui::Button::new("Cancel return"))
                        .clicked()
                    {
                        bar_action = Some("cancel_return");
                    }
                }
            });
        });
        ui.add_space(8.0);
        match bar_action {
            Some("hold") => self.park_hold(),
            Some("quote") => self.record_quote(),
            Some("resume") => self.resume_hold(),
            Some("find") => self.find_return(),
            Some("cancel_return") => {
                self.return_tx = None;
                self.cart.clear();
                self.selected_line = None;
                self.status_msg = Some((false, "Return cancelled.".into()));
            }
            _ => {}
        }
        if let Some((id, doc)) = load_hit {
            self.load_return(&id, &doc);
        }

        // Grid + stock (left) | totals/tender (right) | F-key rail (far right)
        let main_h = ui.available_height();
        let mut complete_clicked = false;
        let mut void_clicked = false;
        let mut rail_msg: Option<String> = None;
        ui.horizontal_top(|ui| {
            let left_w = ui.available_width() - 240.0 - 92.0 - 56.0;
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, main_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    card(theme, ui, |ui| {
                        ui.set_min_height(main_h - 76.0);
                        let cw = ui.available_width();
                        // Item | Description | Qty | UM | List | Disc | Unit | Total | x
                        let desc_w = (cw - 566.0).max(160.0);
                        let qty_x = 132.0 + desc_w + 6.0;
                        let um_x = qty_x + 92.0;
                        let list_x = um_x + 48.0;
                        let disc_x = list_x + 70.0;
                        let unit_x = disc_x + 64.0;
                        let amt_x = unit_x + 74.0;
                        let x_x = amt_x + 82.0;
                        let (hrect, _) =
                            ui.allocate_exact_size(egui::vec2(cw, 20.0), egui::Sense::hover());
                        let hf =
                            egui::FontId::new(theme.font_small, egui::FontFamily::Proportional);
                        for (x, w, t, right) in [
                            (0.0, 124.0, "Item", false),
                            (132.0, desc_w, "Description", false),
                            (qty_x, 86.0, "Quantity", false),
                            (um_x, 42.0, "UM", false),
                            (list_x, 68.0, "List Price", true),
                            (disc_x, 60.0, "Discount", true),
                            (unit_x, 68.0, "Unit Price", true),
                            (amt_x, 76.0, "Total", true),
                        ] {
                            col_text(ui, hrect, x, w, t, hf.clone(), theme.muted, right);
                        }
                        ui.separator();
                        let mut remove: Option<usize> = None;
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(main_h - 162.0)
                            .show(ui, |ui| {
                                for idx in 0..self.cart.len() {
                                    let (sku, name, vendor, uom, list, unit, available) = {
                                        let pr = &self.products[self.cart[idx].product];
                                        (
                                            pr.sku.clone(),
                                            pr.name.clone(),
                                            pr.vendor.clone(),
                                            pr.uom.clone(),
                                            pr.list_cents,
                                            self.unit_cents(pr),
                                            pr.available.clone(),
                                        )
                                    };
                                    let qty = self.cart[idx].qty;
                                    let note = self.cart[idx].note.clone();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 42.0),
                                        egui::Sense::click(),
                                    );
                                    if resp.clicked() {
                                        self.selected_line = Some(idx);
                                    }
                                    if self.selected_line == Some(idx) {
                                        ui.painter().rect_filled(rect, 4.0, theme.row_selected);
                                    } else if idx % 2 == 1 {
                                        ui.painter().rect_filled(rect, 4.0, theme.row_alt);
                                    }
                                    let mono = egui::FontId::new(15.0, egui::FontFamily::Monospace);
                                    let body =
                                        egui::FontId::new(15.5, egui::FontFamily::Proportional);
                                    col_text(ui, rect, 0.0, 124.0, &sku, mono, theme.ink, false);
                                    let dclip = egui::Rect::from_min_size(
                                        egui::pos2(rect.min.x + 132.0, rect.min.y),
                                        egui::vec2(desc_w, 42.0),
                                    );
                                    let painter = ui.painter().with_clip_rect(dclip);
                                    painter.text(
                                        egui::pos2(dclip.min.x, rect.min.y + 12.0),
                                        egui::Align2::LEFT_CENTER,
                                        &name,
                                        body.clone(),
                                        theme.ink,
                                    );
                                    // Backorder warning (slice 11): qty
                                    // past available stock, from the
                                    // real stock states already loaded.
                                    let avail_qty: i64 = available
                                        .parse::<rust_decimal::Decimal>()
                                        .ok()
                                        .map(|q| {
                                            use rust_decimal::prelude::ToPrimitive;
                                            q.to_i64().unwrap_or(0)
                                        })
                                        .unwrap_or(0);
                                    let (sub_line, sub_color) = if qty > avail_qty {
                                        (
                                            format!(
                                                "{} · BACKORDER — only {available} available",
                                                note.as_deref().unwrap_or(&vendor)
                                            ),
                                            theme.error,
                                        )
                                    } else {
                                        (
                                            note.clone().unwrap_or_else(|| vendor.clone()),
                                            theme.muted,
                                        )
                                    };
                                    painter.text(
                                        egui::pos2(dclip.min.x, rect.min.y + 31.0),
                                        egui::Align2::LEFT_CENTER,
                                        sub_line,
                                        egui::FontId::new(14.0, egui::FontFamily::Proportional),
                                        sub_color,
                                    );
                                    let qy = rect.center().y - 13.0;
                                    if ui
                                        .put(
                                            egui::Rect::from_min_size(
                                                egui::pos2(rect.min.x + qty_x, qy),
                                                egui::vec2(26.0, 26.0),
                                            ),
                                            egui::Button::new("-"),
                                        )
                                        .clicked()
                                        && self.cart[idx].qty > 1
                                    {
                                        self.cart[idx].qty -= 1;
                                    }
                                    col_text_center(
                                        ui,
                                        rect,
                                        qty_x + 26.0,
                                        30.0,
                                        &format!("{qty}.00"),
                                        body.clone(),
                                        theme.ink,
                                    );
                                    if ui
                                        .put(
                                            egui::Rect::from_min_size(
                                                egui::pos2(rect.min.x + qty_x + 56.0, qy),
                                                egui::vec2(26.0, 26.0),
                                            ),
                                            egui::Button::new("+"),
                                        )
                                        .clicked()
                                    {
                                        self.cart[idx].qty += 1;
                                    }
                                    col_text(
                                        ui,
                                        rect,
                                        um_x,
                                        42.0,
                                        if uom.is_empty() { "Each" } else { &uom },
                                        body.clone(),
                                        theme.muted,
                                        false,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        list_x,
                                        68.0,
                                        &money(list),
                                        body.clone(),
                                        theme.muted,
                                        true,
                                    );
                                    let disc = list - unit;
                                    col_text(
                                        ui,
                                        rect,
                                        disc_x,
                                        60.0,
                                        &if disc > 0 { money(disc) } else { "—".into() },
                                        body.clone(),
                                        theme.muted,
                                        true,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        unit_x,
                                        68.0,
                                        &money(unit),
                                        body.clone(),
                                        theme.ink,
                                        true,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        amt_x,
                                        76.0,
                                        &money(unit * qty),
                                        body,
                                        theme.ink,
                                        true,
                                    );
                                    if ui
                                        .put(
                                            egui::Rect::from_min_size(
                                                egui::pos2(rect.min.x + x_x, qy),
                                                egui::vec2(26.0, 26.0),
                                            ),
                                            egui::Button::new("x"),
                                        )
                                        .clicked()
                                    {
                                        remove = Some(idx);
                                    }
                                    ui.separator();
                                }
                                if self.cart.is_empty() {
                                    ui.add_space(24.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            egui::RichText::new(
                                                "No lines — scan or search to start the order.",
                                            )
                                            .color(theme.muted)
                                            .size(15.0),
                                        );
                                    });
                                }
                            });
                        if let Some(i) = remove {
                            self.cart.remove(i);
                            self.selected_line = None;
                        }
                        // Entry row (legacy grid foot)
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("*").strong().color(theme.accent_dark));
                            ui.label(
                                egui::RichText::new("Next item: scan barcode or search above (F2)")
                                    .color(theme.muted)
                                    .size(15.0),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    // Stock panel for selected line
                    card(theme, ui, |ui| {
                        ui.set_min_height(36.0);
                        let sel = self
                            .selected_line
                            .and_then(|i| self.cart.get(i))
                            .map(|l| &self.products[l.product]);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(match sel {
                                    Some(pr) => format!("Stock — {}", pr.sku),
                                    None => "Stock".to_string(),
                                })
                                .strong()
                                .color(theme.accent),
                            );
                            ui.add_space(24.0);
                            for (label, val) in [
                                (
                                    "On Hand",
                                    sel.map(|p| p.on_hand.clone()).unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "Available",
                                    sel.map(|p| p.available.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "Allocated",
                                    sel.map(|p| p.allocated.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "On Order",
                                    sel.map(|p| p.on_order.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                            ] {
                                ui.label(egui::RichText::new(label).size(15.0).color(theme.muted));
                                ui.label(egui::RichText::new(val).strong().size(16.0));
                                ui.add_space(28.0);
                            }
                        });
                    });
                },
            );

            // Totals + tender (bottom-right placement)
            ui.allocate_ui_with_layout(
                egui::vec2(240.0, main_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    card(theme, ui, |ui| {
                        // Tender below-fold fix (slice 6): totals/
                        // sign-in/payment scroll internally; Complete
                        // is pinned below, always visible at 768p.
                        ui.set_min_height(main_h - 24.0);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height((main_h - 78.0).max(120.0))
                            .show(ui, |ui| {
                        let (est_sub, est_gst, est_pst, est_total) = self.totals();
                        // Edge price-preview is authoritative when present;
                        // tax split GST 5/12, PST remainder (BC).
                        let (subtotal, gst, pst, fees, total) = match self.preview {
                            Some((sub, tax, fees, grand)) => {
                                let gst = tax * 5 / 12;
                                (sub, gst, tax - gst, fees, grand)
                            }
                            None => (est_sub, est_gst, est_pst, 0, est_total),
                        };
                        let items: i64 = self.cart.iter().map(|l| l.qty).sum();
                        let mut rows = vec![
                            (format!("SubTotal ({items} items)"), subtotal),
                            ("GST 5%".to_string(), gst),
                            ("PST 7% (BC)".to_string(), pst),
                        ];
                        if fees != 0 {
                            rows.push(("Eco / fees".to_string(), fees));
                        }
                        for (label, val) in rows {
                            ui.horizontal(|ui| {
                                ui.label(&label);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(money(val));
                                    },
                                );
                            });
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Total").strong().size(17.0));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(money(total))
                                            .strong()
                                            .size(24.0)
                                            .color(theme.accent),
                                    );
                                },
                            );
                        });
                        ui.label(
                            egui::RichText::new(if self.return_tx.is_some() {
                                "Refund priced from original sale by edge."
                            } else if self.preview.is_some() {
                                "Totals from edge price-preview."
                            } else {
                                "Estimate only."
                            })
                            .size(15.0)
                            .color(theme.muted),
                        );
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Payment").strong().color(theme.accent));
                        if !self.split_on {
                        ui.horizontal(|ui| {
                            for (i, label) in ["Cash", "Card", "Charge"].iter().enumerate() {
                                let btn =
                                    egui::Button::new(*label).fill(if self.tender_kind == i {
                                        theme.accent
                                    } else {
                                        theme.panel
                                    });
                                if ui.add_sized([72.0, 32.0], btn).clicked() {
                                    self.tender_kind = i;
                                }
                            }
                        });
                        if self.tender_kind == 0 && !self.split_on {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label("Tendered $");
                                ui.add_sized(
                                    [100.0, 34.0],
                                    egui::TextEdit::singleline(&mut self.cash_text)
                                        .hint_text("0.00"),
                                );
                            });
                            ui.horizontal(|ui| {
                                for (label, cents) in
                                    [("$20", 2000), ("$50", 5000), ("$100", 10000)]
                                {
                                    if ui
                                        .add_sized([52.0, 30.0], egui::Button::new(label))
                                        .clicked()
                                    {
                                        self.cash_text = format!("{}.00", cents / 100);
                                    }
                                }
                                if ui
                                    .add_sized([58.0, 30.0], egui::Button::new("Exact"))
                                    .clicked()
                                {
                                    self.cash_text = format!("{}.{:02}", total / 100, total % 100);
                                }
                            });
                            let tendered = parse_cents(&self.cash_text);
                            if tendered > total {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Change due {}",
                                        money(tendered - total)
                                    ))
                                    .strong()
                                    .color(theme.success)
                                    .size(16.0),
                                );
                            }
                        }
                        if self.tender_kind == 1 && !self.split_on {
                            ui.label(egui::RichText::new(
                                "Card: standalone terminal — key amount there. Integrated Stripe/Moneris not configured; no card data in POS.")
                                .size(15.0).color(theme.muted));
                        }
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let split_btn = egui::Button::new("Split tender").fill(
                                if self.split_on { theme.accent } else { theme.panel },
                            );
                            if ui.add_sized([110.0, 30.0], split_btn).clicked() {
                                self.split_on = !self.split_on;
                                if self.split_on && self.split_rows.is_empty() {
                                    self.split_rows = vec![
                                        SplitTender { kind: 0, amount_text: String::new() },
                                        SplitTender { kind: 1, amount_text: String::new() },
                                    ];
                                }
                            }
                            if ui.add_sized([110.0, 30.0], egui::Button::new("Override PIN")).clicked() {
                                self.open_override();
                            }
                        });
                        if let Some(by) = &self.override_approved {
                            ui.label(egui::RichText::new(format!("Override approved by {by} (this ticket)"))
                                .size(15.0).color(theme.success).strong());
                        }
                        if self.split_on {
                            let mut remove: Option<usize> = None;
                            let mut paid = 0i64;
                            for i in 0..self.split_rows.len() {
                                paid += parse_cents(&self.split_rows[i].amount_text);
                                ui.horizontal(|ui| {
                                    for (k, label) in ["Cash", "Card", "Charge"].iter().enumerate() {
                                        let b = egui::Button::new(*label).fill(
                                            if self.split_rows[i].kind == k { theme.accent } else { theme.panel },
                                        );
                                        if ui.add_sized([50.0, 28.0], b).clicked() {
                                            self.split_rows[i].kind = k;
                                        }
                                    }
                                    ui.add_sized([60.0, 28.0],
                                        egui::TextEdit::singleline(&mut self.split_rows[i].amount_text).hint_text("$"));
                                    if ui.small_button("✕").clicked() { remove = Some(i); }
                                });
                            }
                            if let Some(i) = remove { self.split_rows.remove(i); }
                            ui.horizontal(|ui| {
                                if ui.small_button("+ Add tender").clicked() {
                                    self.split_rows.push(SplitTender { kind: 0, amount_text: String::new() });
                                }
                                if ui.small_button("Fill remaining").clicked() {
                                    let others: i64 = self.split_rows.iter().skip(1)
                                        .map(|r| parse_cents(&r.amount_text)).sum();
                                    if let Some(first) = self.split_rows.first_mut() {
                                        let rem = (total - others).max(0);
                                        first.amount_text = format!("{}.{:02}", rem / 100, rem % 100);
                                    }
                                }
                            });
                            let rows: Vec<(usize, i64)> = self.split_rows.iter()
                                .map(|r| (r.kind, parse_cents(&r.amount_text))).collect();
                            match split_tender_check(&rows, total) {
                                Ok((_, change)) if change > 0 => {
                                    ui.label(egui::RichText::new(format!("Paid {} · Change due {}", money(paid), money(change)))
                                        .size(15.0).color(theme.success).strong());
                                }
                                Ok(_) => {
                                    ui.label(egui::RichText::new(format!("Paid {} · exact", money(paid)))
                                        .size(15.0).color(theme.success).strong());
                                }
                                Err(e) => {
                                    ui.label(egui::RichText::new(e).size(15.0).color(theme.error));
                                }
                            }
                            if self.split_rows.iter().any(|r| r.kind == 1) {
                                ui.label(egui::RichText::new("Card portion may carry the card surcharge — edge total is final.").size(15.0).color(theme.muted));
                            }
                        }
                        // Sign-in / session / read-only state
                        if self.edge_base.is_none() {
                            egui::Frame::new()
                                .fill(theme.amber_bg)
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(
                                            "Read-only. Enable live mode (close Tauri first).",
                                        )
                                        .color(theme.amber_text),
                                    );
                                    if ui.button("Enable live mode").clicked() {
                                        self.enable_live_mode();
                                    }
                                });
                        } else if let Some(name) = self.session.as_ref().map(|(_, n)| n.clone()) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("Signed in: {name}"))
                                        .size(15.0)
                                        .color(theme.success)
                                        .strong(),
                                );
                                if ui.small_button("Sign out").clicked() {
                                    self.session = None;
                                }
                            });
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}",
                                    self.checkout_db_label.as_deref().unwrap_or("")
                                ))
                                .size(15.0)
                                .color(theme.muted),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("Sign in to complete sales")
                                    .strong()
                                    .color(theme.accent),
                            );
                            ui.add_sized(
                                [ui.available_width(), 28.0],
                                egui::TextEdit::singleline(&mut self.login_email)
                                    .hint_text("Email"),
                            );
                            ui.add_sized(
                                [ui.available_width(), 28.0],
                                egui::TextEdit::singleline(&mut self.login_password)
                                    .password(true)
                                    .hint_text("Password"),
                            );
                            if ui
                                .add_sized(
                                    [ui.available_width(), 32.0],
                                    egui::Button::new("Sign In"),
                                )
                                .clicked()
                            {
                                self.do_login();
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}",
                                    self.checkout_db_label.as_deref().unwrap_or("")
                                ))
                                .size(15.0)
                                .color(theme.muted),
                            );
                        }
                        ui.add_space(10.0);
                            });
                        ui.add_space(8.0);
                        let can_complete = self.edge_base.is_some()
                            && self.session.is_some()
                            && !self.cart.is_empty();
                        let complete = egui::Button::new(
                            egui::RichText::new(if self.return_tx.is_some() {
                                "Process Return  (F4)"
                            } else {
                                "Complete  (F4)"
                            })
                            .size(17.0)
                            .strong()
                            .color(theme.on_accent),
                        )
                        .fill(if can_complete {
                            theme.success
                        } else {
                            theme.muted
                        })
                        .min_size(egui::vec2(ui.available_width(), 42.0));
                        if ui.add_enabled(can_complete, complete).clicked() {
                            complete_clicked = true;
                        }
                        if let Some((is_err, msg)) = &self.status_msg {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new(msg).size(15.0).color(if *is_err {
                                theme.error
                            } else {
                                theme.success
                            }));
                        }
                    });
                },
            );

            // F-key rail (right, legacy counter)
            ui.allocate_ui_with_layout(
                egui::vec2(92.0, main_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    for (label, fkey_n) in [
                        ("F1 Help", 1),
                        ("F2 Search", 2),
                        ("F3 Misc", 3),
                        ("F4 Complete", 4),
                        ("F5 Save", 5),
                        ("F6 Void", 6),
                        ("F7 Packing", 7),
                        ("F8 Print", 8),
                        ("F10 Map", 10),
                        ("F11 Deposit", 11),
                        ("F12 Email", 12),
                    ] {
                        let fill = if fkey_n == 4 {
                            theme.success
                        } else {
                            theme.panel
                        };
                        let color = if fkey_n == 4 {
                            theme.on_accent
                        } else {
                            theme.ink
                        };
                        let btn =
                            egui::Button::new(egui::RichText::new(label).size(14.5).color(color))
                                .fill(fill)
                                .min_size(egui::vec2(92.0, 25.0));
                        if ui.add_sized([92.0, 25.0], btn).clicked() {
                            match fkey_n {
                                4 => complete_clicked = true,
                                5 => rail_msg = Some("hold".into()),
                                6 => void_clicked = true,
                                7 => rail_msg = Some("packing".into()),
                                8 => rail_msg = Some("invoice".into()),
                                11 => rail_msg = Some("deposit".into()),
                                12 => rail_msg = Some("email".into()),
                                1 => rail_msg = Some("help".into()),
                                2 => rail_msg = Some("search".into()),
                                n => {
                                    rail_msg = Some(format!("F{n} is not wired in this slice yet."))
                                }
                            }
                        }
                        ui.add_space(3.0);
                    }
                },
            );
        });
        if complete_clicked {
            self.complete_sale();
        }
        if void_clicked {
            self.open_void();
        }
        if let Some(msg) = rail_msg {
            if msg == "hold" {
                self.park_hold();
            } else if msg == "packing" {
                self.fetch_doc(true);
            } else if msg == "invoice" {
                self.fetch_doc(false);
            } else if msg == "deposit" {
                if self.cart.is_empty() {
                    self.status_msg =
                        Some((true, "Cart is empty — nothing to take a deposit on.".into()));
                } else {
                    self.deposit_open = true;
                }
            } else if msg == "help" {
                self.help_open = true;
            } else if msg == "email" {
                self.email_last();
            } else if msg == "search" {
                ui.ctx()
                    .memory_mut(|m| m.request_focus(egui::Id::new("till_search")));
            } else {
                self.status_msg = Some((false, msg));
            }
        }
    }

    fn save_product_edit(&mut self, di: usize) {
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            return;
        };
        let pr = self.products[di].clone();
        let body = serde_json::json!({
            "name": self.inv_edit_name.trim(),
            "list_price": self.inv_edit_list.trim(),
            "standard_cost": self.inv_edit_cost.trim(),
            "msrp": if pr.msrp_cents > 0 {
                serde_json::json!(format!("{}.{:02}",
                    pr.msrp_cents / 100, pr.msrp_cents % 100))
            } else { serde_json::Value::Null },
            "map": null,
            "upc": if self.inv_edit_upc.trim().is_empty() {
                serde_json::Value::Null
            } else { serde_json::json!(self.inv_edit_upc.trim()) },
            "category": if self.inv_edit_category.trim().is_empty() {
                serde_json::Value::Null
            } else { serde_json::json!(self.inv_edit_category.trim()) },
            "base_uom": self.inv_edit_uom.trim(),
            "is_active": true,
        });
        let path = format!("/pos/inventory/products/{}", pr.id);
        match http_post(&base, &path, &body, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let p = &mut self.products[di];
                p.name = self.inv_edit_name.trim().to_string();
                p.list_cents = parse_cents(&self.inv_edit_list);
                p.cost_cents = parse_cents(&self.inv_edit_cost);
                p.upc = self.inv_edit_upc.trim().to_string();
                p.category = self.inv_edit_category.trim().to_string();
                p.uom = self.inv_edit_uom.trim().to_string();
                self.inv_dirty = true;
                self.status_msg = Some((
                    false,
                    format!("Saved {} — recorded in DB copy only.", pr.sku),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Save failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Save failed: {e}"))),
        }
    }

    fn customer_form(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let editing = matches!(self.cust_form, Some(Some(_)));
        card(theme, ui, |ui| {
            ui.label(
                egui::RichText::new(if editing {
                    "Edit Customer"
                } else {
                    "New Customer"
                })
                .strong()
                .size(17.0),
            );
            let row = |ui: &mut egui::Ui, a: &str, av: &mut String, b: &str, bv: &mut String| {
                ui.horizontal(|ui| {
                    ui.add_sized([90.0, 32.0], egui::Label::new(a));
                    ui.add_sized([260.0, 34.0], egui::TextEdit::singleline(av));
                    ui.add_sized([90.0, 32.0], egui::Label::new(b));
                    ui.add_sized([260.0, 34.0], egui::TextEdit::singleline(bv));
                });
            };
            row(
                ui,
                "Company",
                &mut self.cf_name,
                "Contact",
                &mut self.cf_contact,
            );
            row(ui, "Phone", &mut self.cf_phone, "Email", &mut self.cf_email);
            row(
                ui,
                "Address",
                &mut self.cf_address,
                "City",
                &mut self.cf_city,
            );
            row(
                ui,
                "Province",
                &mut self.cf_province,
                "Postal",
                &mut self.cf_postal,
            );
            row(ui, "Type", &mut self.cf_type, "Terms", &mut self.cf_terms);
            ui.horizontal(|ui| {
                ui.add_sized([90.0, 32.0], egui::Label::new("Notes"));
                ui.add_sized(
                    [610.0, 34.0],
                    egui::TextEdit::singleline(&mut self.cf_notes),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Save Customer").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.cust_save();
                }
                if ui.button("Cancel").clicked() {
                    self.cust_form = None;
                }
                ui.label(
                    egui::RichText::new("retail / contractor / commercial · account auto-assigned")
                        .color(theme.muted),
                );
            });
        });
    }

    fn cust_save(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving a customer") else {
            return;
        };
        let (first, last) = match self.cf_contact.trim().split_once(' ') {
            Some((f, l)) => (f.to_string(), l.to_string()),
            None => (self.cf_contact.clone(), String::new()),
        };
        let body = serde_json::json!({
            "customer_type": self.cf_type, "company_name": self.cf_name,
            "first_name": first, "last_name": last, "email": self.cf_email,
            "phone": self.cf_phone, "address_line1": self.cf_address,
            "city": self.cf_city, "province": self.cf_province,
            "postal_code": self.cf_postal, "notes": self.cf_notes,
            "payment_terms": self.cf_terms,
        });
        let path = match self.cust_form {
            Some(Some(i)) => format!("/pos/customers/{}", self.customers[i].id),
            _ => "/pos/customers".to_string(),
        };
        match http_post(&base, &path, &body, Some(&tok)) {
            Ok((200 | 201, v)) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Customer saved: {}",
                        v["account_number"].as_str().unwrap_or("ok")
                    ),
                ));
                self.cust_form = None;
                self.reload_catalog();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn cust_fetch_tab(&mut self, c: &Customer) {
        // Slice 5: Contacts / Special Pricing / Email History read
        // the real tables directly (crm_activities, pricing_rules,
        // email_sent_log all carry customer_id) — no edge route
        // needed, works read-only. Multi-contact *records* are
        // still a backend gap; contact activity is real.
        if matches!(self.cust_tab, 1 | 6 | 9) {
            self.cust_tab_lines = self.cust_tab_local(c);
            return;
        }
        let Some((base, tok)) = self.edge_auth("Loading customer tab") else {
            return;
        };
        let path = match self.cust_tab {
            2 => format!("/pos/customers/{}/jobs", c.id),
            4 | 5 => format!("/ar/customers/{}/summary", c.id),
            _ => format!("/pos/customers/{}/transactions", c.id),
        };
        match http_get(&base, &path, Some(&tok)) {
            Ok((200, v)) => {
                let rows = v
                    .as_array()
                    .cloned()
                    .or_else(|| v["rows"].as_array().cloned())
                    .or_else(|| v["jobs"].as_array().cloned())
                    .unwrap_or_else(|| vec![v.clone()]);
                if self.cust_tab == 7 {
                    let total: i64 = rows.iter().map(|r| money_cents(&r["grand_total"])).sum();
                    self.cust_tab_lines = vec![format!(
                        "{} transactions · total {}",
                        rows.len(),
                        money(total)
                    )];
                } else {
                    self.cust_tab_lines = rows
                        .iter()
                        .take(20)
                        .map(|r| {
                            let a = r["job_code"]
                                .as_str()
                                .or(r["doc_number"].as_str())
                                .unwrap_or("");
                            let b = r["job_name"]
                                .as_str()
                                .or(r["doc_type"].as_str())
                                .unwrap_or("");
                            let t = money_cents(&r["grand_total"]);
                            if t != 0 {
                                format!("{a} {b} {}", money(t))
                            } else if !a.is_empty() {
                                format!("{a} {b}")
                            } else {
                                r.to_string().chars().take(140).collect()
                            }
                        })
                        .collect();
                }
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn statement_action(&mut self, run: bool) {
        let Some((base, tok)) = self.edge_auth("Statements") else {
            return;
        };
        let cust = self
            .cust_detail
            .and_then(|i| self.customers.get(i))
            .map(|c| c.id.clone())
            .unwrap_or_default();
        // Period YYYY-MM from Reports From field, else current month (UTC).
        let period = if self.report_from.trim().len() >= 7 {
            self.report_from.trim()[..7].to_string()
        } else {
            let days = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| (d.as_secs() / 86400) as i64)
                .unwrap_or(0);
            // civil-from-days (Howard Hinnant algorithm)
            let z = days + 719468;
            let era = if z >= 0 { z } else { z - 146096 } / 146097;
            let doe = z - era * 146097;
            let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
            let y = yoe + era * 400;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            format!("{:04}-{:02}", if m <= 2 { y + 1 } else { y }, m)
        };
        let res = if run {
            http_post(
                &base,
                "/ar/statements/run",
                &serde_json::json!({"period": period}),
                Some(&tok),
            )
        } else {
            http_get(
                &base,
                &format!("/ar/statements/preview?customer_id={cust}&period={period}"),
                Some(&tok),
            )
        };
        match res {
            Ok((200 | 201, v)) => {
                self.cust_tab_lines = flatten_json(&v, 60);
                self.status_msg = Some((
                    false,
                    if run {
                        "Statement run complete (edge).".into()
                    } else {
                        "Statement preview loaded.".into()
                    },
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn cust_tab_local(&self, c: &Customer) -> Vec<String> {
        let path = if self.live_mode || self.edge_base.is_none() {
            self.db_path.clone()
        } else {
            self.checkout_db_label
                .clone()
                .unwrap_or_else(|| self.db_path.clone())
        };
        let Some(conn) = open_ro(&path) else {
            return vec!["Could not open store DB read-only.".into()];
        };
        let query = |sql: &str| -> Vec<Vec<String>> {
            let mut out = Vec::new();
            if let Ok(mut stmt) = conn.prepare(sql) {
                let cols = stmt.column_count();
                if let Ok(rows) = stmt.query_map([&c.id], |r| {
                    let mut row = Vec::new();
                    for i in 0..cols {
                        row.push(r.get::<_, Option<String>>(i)?.unwrap_or_default());
                    }
                    Ok(row)
                }) {
                    out = rows.flatten().collect();
                }
            }
            out
        };
        match self.cust_tab {
            1 => query(
                "SELECT substr(created_at,1,10), activity_type, subject,                  COALESCE(notes,'') FROM crm_activities                  WHERE customer_id = ?1 ORDER BY created_at DESC LIMIT 20",
            )
            .iter()
            .map(|r| {
                if r[3].is_empty() {
                    format!("{} · {} · {}", r[0], r[1], r[2])
                } else {
                    format!("{} · {} · {} — {}", r[0], r[1], r[2], r[3])
                }
            })
            .collect(),
            6 => query(
                "SELECT COALESCE(p.sku,'all products'), COALESCE(p.name,''),                  COALESCE(j.job_code,''), pr.calc_method, pr.calc_value,                  pr.min_qty, COALESCE(pr.effective_from,''),                  COALESCE(pr.effective_to,'') FROM pricing_rules pr                  LEFT JOIN products p ON p.id = pr.product_id                  LEFT JOIN customer_jobs j ON j.id = pr.job_id                  WHERE pr.customer_id = ?1 ORDER BY pr.priority LIMIT 20",
            )
            .iter()
            .map(|r| {
                let job = if r[2].is_empty() {
                    String::new()
                } else {
                    format!(" · job {}", r[2])
                };
                let eff = if r[6].is_empty() && r[7].is_empty() {
                    String::new()
                } else {
                    format!(" · {}..{}", r[6], r[7])
                };
                format!(
                    "{} {} — {} {}{} · min qty {}{}",
                    r[0], r[1], r[3], r[4], job, r[5], eff
                )
            })
            .collect(),
            _ => query(
                "SELECT substr(created_at,1,16), recipient, subject, status,                  attachment_type, COALESCE(attachment_ref,'')                  FROM email_sent_log WHERE customer_id = ?1                  ORDER BY created_at DESC LIMIT 20",
            )
            .iter()
            .map(|r| {
                let att = if r[4] == "none" {
                    String::new()
                } else {
                    format!(" · {} {}", r[4], r[5])
                };
                format!("{} · {} · {} [{}]{}", r[0], r[1], r[2], r[3], att)
            })
            .collect(),
        }
    }

    fn cust_add_job(&mut self, c: &Customer) {
        let Some((base, tok)) = self.edge_auth("Adding a job") else {
            return;
        };
        let body = serde_json::json!({"job_code": self.job_code, "job_name": self.job_name_new, "is_active": true});
        match http_post(
            &base,
            &format!("/pos/customers/{}/jobs", c.id),
            &body,
            Some(&tok),
        ) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((false, "Job added.".into()));
                self.job_code.clear();
                self.job_name_new.clear();
                self.cust_fetch_tab(c);
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn purchasing_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.po_vendor.is_empty() {
            self.po_vendor = self.vendors.first().cloned().unwrap_or_default();
        }
        self.header(
            ui,
            "Purchasing",
            "Purchase orders — create/receive in COPY MODE",
        );
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Vendor").strong());
                egui::ComboBox::from_id_salt("po_vendor")
                    .width(240.0)
                    .selected_text(&self.po_vendor)
                    .show_ui(ui, |ui| {
                        for v in self.vendors.clone() {
                            ui.selectable_value(&mut self.po_vendor, v.clone(), v);
                        }
                    });
                ui.label("Search item");
                ui.add_sized(
                    [320.0, 38.0],
                    egui::TextEdit::singleline(&mut self.po_search)
                        .hint_text("SKU or name — click result to add line"),
                );
                if ui.button("Refresh POs").clicked() {
                    self.po_refresh();
                }
            });
            let q = self.po_search.trim().to_lowercase();
            if !q.is_empty() {
                let hits: Vec<usize> = self
                    .products
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        p.search_text.contains(&q)
                            && (self.po_vendor.is_empty()
                                || p.vendor == self.po_vendor
                                || p.vendor.is_empty())
                    })
                    .take(6)
                    .map(|(i, _)| i)
                    .collect();
                for i in hits {
                    let p = &self.products[i];
                    if ui
                        .button(format!(
                            "{}  {}  cost {}  on hand {}",
                            p.sku,
                            p.name,
                            money(p.cost_cents),
                            p.on_hand
                        ))
                        .clicked()
                    {
                        self.po_lines.push((i, 1));
                        self.po_search.clear();
                    }
                }
            }
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(
                    "Order lines  ·  Item | Description | Qty | UM | Unit Cost | Extension",
                )
                .strong()
                .color(theme.accent),
            );
            let mut total: i64 = 0;
            let mut remove: Option<usize> = None;
            for (li, (pi, qty)) in self.po_lines.clone().iter().enumerate() {
                let p = &self.products[*pi];
                let ext = p.cost_cents * qty;
                total += ext;
                ui.horizontal(|ui| {
                    ui.add_sized([150.0, 30.0], egui::Label::new(&p.sku));
                    ui.add_sized([420.0, 30.0], egui::Label::new(&p.name));
                    if ui.button("−").clicked() && self.po_lines[li].1 > 1 {
                        self.po_lines[li].1 -= 1;
                    }
                    ui.add_sized(
                        [44.0, 30.0],
                        egui::Label::new(egui::RichText::new(qty.to_string()).strong())
                            .selectable(false),
                    );
                    if ui.button("+").clicked() {
                        self.po_lines[li].1 += 1;
                    }
                    ui.add_sized([70.0, 30.0], egui::Label::new(&p.uom));
                    ui.add_sized([90.0, 30.0], egui::Label::new(money(p.cost_cents)));
                    ui.add_sized([100.0, 30.0], egui::Label::new(money(ext)));
                    if ui.button("Remove").clicked() {
                        remove = Some(li);
                    }
                });
            }
            if let Some(li) = remove {
                self.po_lines.remove(li);
            }
            if self.po_lines.is_empty() {
                ui.label(
                    egui::RichText::new("No lines yet — search above to add.").color(theme.muted),
                );
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("PO total {}", money(total)))
                        .strong()
                        .size(17.0),
                );
                if ui
                    .add_enabled(
                        !self.po_lines.is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Create Purchase Order").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.po_create();
                }
            });
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new("Existing purchase orders")
                    .strong()
                    .color(theme.accent),
            );
            if self.po_list.is_empty() {
                ui.label(egui::RichText::new("Refresh POs in COPY MODE to list; Receive posts full remaining quantities.").color(theme.muted));
            }
            for (i, (_, num, vs, tot)) in self.po_list.clone().iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.po_pick, i, format!("{num}  {vs}  {tot}"));
                });
            }
            if ui
                .add_enabled(
                    !self.po_list.is_empty(),
                    egui::Button::new("Receive Selected (F4)"),
                )
                .clicked()
            {
                self.po_receive();
            }
        });
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                egui::Color32::from_rgb(0xb0, 0x23, 0x2a)
            } else {
                theme.accent_dark
            }));
        }
    }

    fn po_refresh(&mut self) {
        let Some((base, tok)) = self.edge_auth("Listing POs") else {
            return;
        };
        match http_get(&base, "/purchasing/orders", Some(&tok)) {
            Ok((200, v)) => {
                let rows = v["purchase_orders"]
                    .as_array()
                    .cloned()
                    .or_else(|| v.as_array().cloned())
                    .unwrap_or_default();
                self.po_list = rows
                    .iter()
                    .map(|r| {
                        (
                            r["id"].as_str().unwrap_or("").into(),
                            r["po_number"].as_str().unwrap_or("?").into(),
                            format!(
                                "{} · {}",
                                r["vendor_id"].as_str().unwrap_or(""),
                                r["status"].as_str().unwrap_or("")
                            ),
                            money(money_cents(&r["total"])),
                        )
                    })
                    .collect();
                self.status_msg = Some((false, format!("{} purchase orders", self.po_list.len())));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn po_create(&mut self) {
        let Some((base, tok)) = self.edge_auth("Creating a PO") else {
            return;
        };
        let lines: Vec<_> = self.po_lines.iter().map(|(pi, qty)| {
            let p = &self.products[*pi];
            serde_json::json!({"product_id": p.id, "qty": qty.to_string(),
                "uom": p.uom, "unit_cost": format!("{}.{:02}", p.cost_cents / 100, (p.cost_cents % 100).abs())})
        }).collect();
        let body = serde_json::json!({"vendor_id": self.po_vendor, "lines": lines});
        match http_post(&base, "/purchasing/orders", &body, Some(&tok)) {
            Ok((200 | 201, v)) => {
                self.status_msg = Some((
                    false,
                    format!("PO created: {}", v["po_number"].as_str().unwrap_or("ok")),
                ));
                self.po_lines.clear();
                self.po_refresh();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn po_receive(&mut self) {
        let Some((base, tok)) = self.edge_auth("Receiving a PO") else {
            return;
        };
        let Some((id, num, _, _)) = self.po_list.get(self.po_pick).cloned() else {
            return;
        };
        // Fetch lines, receive full remaining qty per line.
        let Ok((200, v)) = http_get(&base, "/purchasing/orders", Some(&tok)) else {
            self.status_msg = Some((true, "Could not reload PO lines.".into()));
            return;
        };
        let rows = v["purchase_orders"].as_array().cloned().unwrap_or_default();
        let Some(po) = rows.iter().find(|r| r["id"].as_str() == Some(&id)) else {
            return;
        };
        let lines: Vec<_> = po["lines"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|l| {
                let ordered = l["qty"]
                    .as_str()
                    .and_then(|x| x.parse::<i64>().ok())
                    .unwrap_or(0);
                let received = l["received_qty"]
                    .as_str()
                    .and_then(|x| x.parse::<i64>().ok())
                    .unwrap_or(0);
                let rem = ordered - received;
                (rem > 0).then(|| {
                    serde_json::json!({"line_id": l["id"],
                    "product_id": l["product_id"], "qty": rem.to_string()})
                })
            })
            .collect();
        if lines.is_empty() {
            self.status_msg = Some((true, format!("{num}: nothing left to receive.")));
            return;
        }
        match http_post(
            &base,
            &format!("/purchasing/orders/{id}/receive"),
            &serde_json::json!({"lines": lines}),
            Some(&tok),
        ) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((false, format!("{num} received.")));
                self.po_refresh();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn reports_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        self.header(
            ui,
            "Reports",
            "Standard reports from the edge — run in COPY MODE",
        );
        // (label, path template; {from}/{to} filled when set)
        const REPORTS: [(&str, &str); 18] = [
            ("Daily usage", "/pos/reports/daily-usage"),
            ("Low stock", "/pos/reports/low-stock"),
            (
                "Sales reports (rep / hour / top customers)",
                "/bi/sales-reports",
            ),
            (
                "Sales by department",
                "/bi/sales-breakdown?dimension=department",
            ),
            ("Sales by vendor", "/bi/sales-breakdown?dimension=vendor"),
            ("Sales by clerk", "/bi/sales-breakdown?dimension=clerk"),
            (
                "Gross margin by vendor",
                "/bi/gross-margin?dimension=vendor",
            ),
            ("Tax remittance", "/bi/tax-remittance"),
            ("Eco-fee remittance", "/bi/eco"),
            ("Inventory valuation", "/bi/inventory-valuation"),
            ("Slow / dead stock", "/bi/slow-stock"),
            ("Credit hold", "/bi/credit-hold"),
            ("Price exceptions", "/bi/price-exceptions"),
            ("Returns by reason", "/bi/returns-by-reason"),
            ("Open documents aging", "/bi/open-documents"),
            ("Shrinkage", "/bi/shrinkage"),
            ("AR statements (frozen list)", "/ar/statements"),
            ("AR aging", "/ar/aging"),
        ];
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(400.0);
                card(theme, ui, |ui| {
                    ui.label(egui::RichText::new("Report").strong().color(theme.accent));
                    for (i, (label, _)) in REPORTS.iter().enumerate() {
                        if ui.selectable_label(self.report_pick == i, *label).clicked() {
                            self.report_pick = i;
                        }
                    }
                    ui.separator();
                    // Kiel will supply screenshots for these two; layout
                    // is NOT invented in the meantime.
                    ui.label(
                        egui::RichText::new("Day-end cash summary — pending Kiel's screenshot")
                            .color(theme.muted),
                    );
                    ui.label(
                        egui::RichText::new("GL ledger — pending Kiel's screenshot")
                            .color(theme.muted),
                    );
                    ui.separator();
                    ui.label(egui::RichText::new("Statements / CCP").strong()
                        .color(theme.accent));
                    ui.label(egui::RichText::new(
                        "Statement preview/run: Customers → Aging (edge /ar/statements). CCP: local export preview only — not submitted to BM, no credentials stored.")
                        .size(15.0).color(theme.muted));
                    if ui.button("CCP export preview (charge accounts)").clicked() {
                        let mut lines = vec![
                            "account,name,terms,credit_limit".to_string()];
                        for c in self.customers.iter().filter(|c| c.charge_enabled) {
                            lines.push(format!("{},{},{},{}",
                                c.account, c.name.replace(',', " "), c.terms,
                                money(c.credit_limit_cents)));
                        }
                        if lines.len() == 1 {
                            lines.push("(no charge accounts in local DB)".into());
                        }
                        self.report_title =
                            "CCP export preview — NOT submitted".into();
                        self.report_lines = lines;
                    }
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 420.0).max(320.0));
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("From");
                        ui.add_sized(
                            [120.0, 34.0],
                            egui::TextEdit::singleline(&mut self.report_from)
                                .hint_text("YYYY-MM-DD"),
                        );
                        ui.label("To");
                        ui.add_sized(
                            [120.0, 34.0],
                            egui::TextEdit::singleline(&mut self.report_to).hint_text("YYYY-MM-DD"),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Run report").color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.run_report(
                                REPORTS[self.report_pick].0,
                                REPORTS[self.report_pick].1,
                            );
                        }
                        ui.label(
                            egui::RichText::new("blank dates = backend default range")
                                .size(15.0)
                                .color(theme.muted),
                        );
                    });
                });
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    if self.report_lines.is_empty() {
                        // Read-only default: honest local catalog summary,
                        // no fabricated sales numbers.
                        ui.label(
                            egui::RichText::new("Catalog summary (read-only local DB)")
                                .strong()
                                .color(theme.accent),
                        );
                        for v in &self.vendors {
                            let rows: Vec<&Product> =
                                self.products.iter().filter(|p| &p.vendor == v).collect();
                            let list: i64 = rows.iter().map(|p| p.list_cents).sum();
                            let cost: i64 = rows.iter().map(|p| p.cost_cents).sum();
                            ui.label(format!(
                                "{v}: {} items · list {} · cost {}",
                                rows.len(),
                                money(list),
                                money(cost)
                            ));
                        }
                        ui.label(format!(
                            "{} products · {} customers",
                            self.products.len(),
                            self.customers.len()
                        ));
                        ui.separator();
                        ui.label(
                            egui::RichText::new(
                                "Live reports need COPY MODE + sign-in (same rule as checkout): \
                             launch with --checkout-db <copy>, sign in on Till, then Run report.",
                            )
                            .color(theme.muted),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(&self.report_title)
                                .strong()
                                .color(theme.accent),
                        );
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(ui.available_height() - 30.0)
                            .show(ui, |ui| {
                                for line in &self.report_lines {
                                    ui.label(egui::RichText::new(line).font(egui::FontId::new(
                                        14.5,
                                        egui::FontFamily::Monospace,
                                    )));
                                }
                            });
                    }
                });
            });
        });
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                theme.error
            } else {
                theme.accent_dark
            }));
        }
    }

    fn run_report(&mut self, label: &str, path: &str) {
        let Some((base, tok)) = self.edge_auth("Running a report") else {
            return;
        };
        let mut full = path.to_string();
        let mut sep = if full.contains('?') { '&' } else { '?' };
        // Date params differ per family: /bi tax+eco use start/end,
        // the rest from/to. Daily-usage/low-stock take a single date.
        let (from_key, to_key) = if path.starts_with("/bi/tax") || path.starts_with("/bi/eco") {
            ("start", "end")
        } else {
            ("from", "to")
        };
        if !self.report_from.trim().is_empty() {
            if path.starts_with("/pos/reports/") {
                full.push_str(&format!("{sep}date={}", self.report_from.trim()));
            } else {
                full.push_str(&format!("{sep}{from_key}={}", self.report_from.trim()));
                sep = '&';
                if !self.report_to.trim().is_empty() {
                    full.push_str(&format!("{sep}{to_key}={}", self.report_to.trim()));
                }
            }
        }
        match http_get(&base, &full, Some(&tok)) {
            Ok((200, v)) => {
                self.report_title = format!("{label}  ·  {full}");
                self.report_lines = flatten_json(&v, 400);
                self.status_msg =
                    Some((false, format!("{label}: {} lines", self.report_lines.len())));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn settings_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        self.header(
            ui,
            "Settings",
            "Store setup, appearance, about — dead easy, all GUI",
        );
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(520.0);
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Store")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                        ui.horizontal(|ui| {
                            ui.add_sized([130.0, 34.0], egui::Label::new(label));
                            ui.add_sized([300.0, 34.0], egui::TextEdit::singleline(buf));
                        });
                    };
                    field(ui, "Store name", &mut self.sf_name);
                    field(ui, "Store code", &mut self.sf_code);
                    field(ui, "Country (CA/US)", &mut self.sf_country);
                    field(ui, "Province/Region", &mut self.sf_region);
                    field(ui, "Postal code", &mut self.sf_postal);
                    field(ui, "Currency", &mut self.sf_currency);
                    field(ui, "Timezone", &mut self.sf_timezone);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Load from edge").clicked() {
                            self.fetch_store_settings();
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Save store setup").color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.save_store_settings();
                        }
                    });
                    if !self.settings_tax_line.is_empty() {
                        ui.label(
                            egui::RichText::new(&self.settings_tax_line)
                                .size(15.0)
                                .color(theme.muted),
                        );
                    }
                    ui.label(
                        egui::RichText::new(
                            "Save goes through the edge (POST /admin/store, Admin) and needs \
                         COPY MODE + sign-in in this build; the real DB is never written here.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Tax & eco fees")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.label(format!(
                        "Jurisdiction {} / {} · currency {} · timezone {}",
                        self.sf_country, self.sf_region, self.sf_currency, self.sf_timezone
                    ));
                    ui.label(
                        egui::RichText::new(
                            "Active tax preset + eco-fee rules come from the edge with \
                         Load from edge. Preset rates are labelled unverified in the backend.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.label(egui::RichText::new("Payments & tint MCP")
                        .strong().color(theme.accent).size(17.0));
                    ui.label(egui::RichText::new(
                        "Integrated payments: NOT configured (stub). Card = standalone terminal, amount keyed there; Stripe/Moneris need Kiel's credentials + terminal test. No card data ever in POS (P2PE).")
                        .size(15.0).color(theme.muted));
                    ui.label(egui::RichText::new(format!(
                        "ColorX MCP: {}",
                        mcp_cmd("Gennex").unwrap_or_else(|e| e)))
                        .size(15.0).color(theme.muted));
                    ui.label(egui::RichText::new(format!(
                        "Sansin MCP: {}",
                        mcp_cmd("Sansin").unwrap_or_else(|e| e)))
                        .size(15.0).color(theme.muted));
                    if ui.button("Test Sansin: 2003 CLOUD WHITE gallon").clicked() {
                        self.status_msg = Some(match mcp_call("Sansin", "search_colours",
                            serde_json::json!({"query": "Cloud Wh", "limit": 5})) {
                            Ok(p) => {
                                let n = p["results"].as_array().map(|a| a.len()).unwrap_or(0);
                                (false, format!("Sansin tint-mcp OK: {n} Cloud White identities (48 shots/fl oz)"))
                            }
                            Err(e) => (true, format!("Sansin test failed: {e}")),
                        });
                    }
                    if ui.button("Test ColorX: OC-130 / F549 gallon").clicked() {
                        self.status_msg = Some(match mcp_get_formula("Gennex", "OC-130", "F549", "gallon") {
                            Ok(c) => (false, format!("ColorX OC-130 OK: {}", c.iter().map(|(a,b,d)| format!("{a} {b}x{d}")).collect::<Vec<_>>().join(" + "))),
                            Err(e) => (true, format!("ColorX test failed: {e}")),
                        });
                    }
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 540.0).max(320.0));
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Appearance")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.horizontal(|ui| {
                        ui.label("Navigation");
                        if ui.selectable_label(!self.nav_top, "Left").clicked() {
                            self.nav_top = false;
                            save_nav_top(false);
                        }
                        if ui.selectable_label(self.nav_top, "Top").clicked() {
                            self.nav_top = true;
                            save_nav_top(true);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Theme");
                        for t in [CLEAN_THEME, EXPANSE_THEME, LCARS_THEME] {
                            if ui.selectable_label(theme.name == t.name, t.name).clicked() {
                                self.theme = t;
                                save_theme(t.name);
                                style(ui.ctx(), t);
                            }
                        }
                    });
                    ui.label(format!(
                        "Fonts: body {} · small {} · heading {}",
                        theme.font_body, theme.font_small, theme.font_heading
                    ));
                });
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("About")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.label(format!("Rust POS egui v{}", env!("CARGO_PKG_VERSION")));
                    ui.label(format!(
                        "Store: {} · {} products · {} customers",
                        self.store_name,
                        self.products.len(),
                        self.customers.len()
                    ));
                    ui.label(format!("Database: {}", self.db_path));
                    ui.label(if self.live_mode {
                        format!("Mode: LIVE ({})", self.db_path)
                    } else if self.edge_base.is_some() {
                        format!(
                            "Mode: COPY MODE ({})",
                            self.checkout_db_label.clone().unwrap_or_default()
                        )
                    } else {
                        "Mode: read-only (Enable live mode on Customers/Till to write)".to_string()
                    });
                    ui.label(match &self.session {
                        Some((_, who)) => format!("Signed in: {who}"),
                        None => "Signed in: no (sign in on Till in COPY MODE)".to_string(),
                    });
                    ui.label(format!("DB load {:.1} ms", self.db_load_ms));
                });
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("More sections")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Payments, Hardware, Users & roles, Pricing rules, Sync & HQ, \
                         Email, Data — backend endpoints exist (/admin/hardware, \
                         /admin/users, /pricing/*, /pos/sync/*); screens land in later slices.",
                        )
                        .color(theme.muted),
                    );
                });
            });
        });
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                theme.error
            } else {
                theme.accent_dark
            }));
        }
    }

    fn fetch_store_settings(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading store settings") else {
            return;
        };
        match http_get(&base, "/admin/store", Some(&tok)) {
            Ok((200, v)) => {
                let st = &v["store"];
                let get = |k: &str| st[k].as_str().unwrap_or("").to_string();
                self.sf_name = get("name");
                self.sf_code = get("code");
                self.sf_country = get("country_code");
                self.sf_region = get("region_code");
                self.sf_postal = get("postal_code");
                self.sf_currency = get("currency");
                self.sf_timezone = get("timezone");
                self.settings_tax_line = match v["active_tax_preset"].as_object() {
                    Some(t) => format!(
                        "Active tax preset {} / {}: total {} · eco-fee rules {}",
                        t["country_code"].as_str().unwrap_or(""),
                        t["region_code"].as_str().unwrap_or(""),
                        t["total_rate"].as_str().unwrap_or(""),
                        v["active_eco_fee_rule_count"]
                    ),
                    None => "No built-in tax preset for this jurisdiction (tax = 0).".into(),
                };
                self.status_msg = Some((false, "Store settings loaded from edge.".into()));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn save_store_settings(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving store setup") else {
            return;
        };
        let body = serde_json::json!({
            "name": self.sf_name, "code": self.sf_code,
            "country_code": self.sf_country, "region_code": self.sf_region,
            "postal_code": self.sf_postal, "currency": self.sf_currency,
            "timezone": self.sf_timezone,
        });
        match http_post(&base, "/admin/store", &body, Some(&tok)) {
            Ok((200, v)) => {
                self.store_name = v["store"]["name"]
                    .as_str()
                    .unwrap_or(&self.sf_name)
                    .to_string();
                self.status_msg = Some((false, "Store setup saved.".into()));
                self.fetch_store_settings();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn customers_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.cust_dirty {
            self.refilter_customers();
        }
        self.header(
            ui,
            "Customers",
            "Customer records — New Customer adds a record",
        );
        card(theme, ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Search").strong().color(theme.accent));
                let resp = ui.add_sized(
                    [420.0, 38.0],
                    egui::TextEdit::singleline(&mut self.cust_search)
                        .hint_text("Account, name, phone, email, city…")
                        .font(egui::FontId::new(16.0, egui::FontFamily::Proportional)),
                );
                if resp.changed() {
                    self.cust_dirty = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized(
                            [190.0, 44.0],
                            egui::Button::new(
                                egui::RichText::new("+ New Customer")
                                    .size(17.0)
                                    .strong()
                                    .color(theme.on_accent),
                            )
                            .fill(theme.accent),
                        )
                        .clicked()
                    {
                        self.cust_form = Some(None);
                        self.cf_name.clear();
                        self.cf_contact.clear();
                        self.cf_phone.clear();
                        self.cf_email.clear();
                        self.cf_address.clear();
                        self.cf_city.clear();
                        self.cf_province.clear();
                        self.cf_postal.clear();
                        self.cf_notes.clear();
                        self.cf_type = "retail".into();
                        self.cf_terms = "NET30".into();
                    }
                    ui.label(
                        egui::RichText::new(format!("{} customers", self.cust_filtered.len()))
                            .color(theme.muted),
                    );
                });
            });
        });
        if self.edge_base.is_none() {
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(theme.amber_bg)
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [ui.available_width() - 190.0, 44.0],
                            egui::Label::new(
                                egui::RichText::new(
                                    "Read-only right now, so Save is off. Enable live mode to add customers to the real store database (close the Tauri app first), then sign in on Till.",
                                )
                                .color(theme.amber_text),
                            )
                            .wrap(),
                        );
                        if ui
                            .add_sized(
                                [170.0, 40.0],
                                egui::Button::new(
                                    egui::RichText::new("Enable live mode")
                                        .strong()
                                        .color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.enable_live_mode();
                        }
                    });
                });
        } else if self.session.is_none() {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(if self.live_mode {
                    "Live mode on — sign in on Till, then + New Customer → Save Customer writes to the real database."
                } else {
                    "COPY MODE — sign in on Till, then + New Customer → Save Customer writes to the DB copy."
                })
                .color(theme.muted),
            );
        }
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(msg).strong().color(if *err {
                theme.error
            } else {
                theme.accent_dark
            }));
        }
        if self.cust_form.is_some() {
            self.customer_form(ui);
            ui.add_space(10.0);
        }
        ui.add_space(10.0);
        let detail_h = if self.cust_detail.is_some() {
            238.0
        } else {
            0.0
        };
        card(theme, ui, |ui| {
            let iw = ui.available_width();
            let name_w = (iw - 870.0).max(180.0);
            let type_x = 108.0 + name_w + 8.0;
            let phone_x = type_x + 118.0;
            let email_x = phone_x + 140.0;
            let city_x = email_x + 198.0;
            let level_x = city_x + 118.0;
            let (hrect, _) = ui.allocate_exact_size(egui::vec2(iw, 20.0), egui::Sense::hover());
            let hf = egui::FontId::new(theme.font_small, egui::FontFamily::Proportional);
            for (x, w, t) in [
                (0.0, 100.0, "ACCOUNT"),
                (108.0, name_w, "NAME"),
                (type_x, 110.0, "TYPE"),
                (phone_x, 140.0, "PHONE"),
                (email_x, 190.0, "EMAIL"),
                (city_x, 110.0, "CITY"),
                (level_x, 130.0, "PRICE LEVEL"),
            ] {
                col_text(ui, hrect, x, w, t, hf.clone(), theme.muted, false);
            }
            ui.separator();
            if self.customers.is_empty() {
                ui.add_space(36.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("No customers in this database yet.")
                            .size(17.0)
                            .color(theme.muted),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Click + New Customer (top right) to add the first one. \
                             Walk-in sales work without a customer record.",
                        )
                        .color(theme.muted),
                    );
                });
                ui.set_min_height(ui.available_height() - detail_h - 40.0);
            } else {
                let filtered = self.cust_filtered.clone();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(ui.available_height() - detail_h - 40.0)
                    .show_rows(ui, 30.0, filtered.len(), |ui, range| {
                        for row in range {
                            let c = &self.customers[filtered[row]];
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 30.0),
                                egui::Sense::click(),
                            );
                            if resp.clicked() || resp.double_clicked() {
                                self.cust_detail = Some(filtered[row]);
                            }
                            if self.cust_detail == Some(filtered[row]) {
                                ui.painter().rect_filled(rect, 0.0, theme.row_selected);
                            } else if row % 2 == 1 {
                                ui.painter().rect_filled(rect, 0.0, theme.row_alt);
                            }
                            let mono = egui::FontId::new(15.0, egui::FontFamily::Monospace);
                            let body =
                                egui::FontId::new(theme.font_body, egui::FontFamily::Proportional);
                            col_text(ui, rect, 0.0, 100.0, &c.account, mono, theme.ink, false);
                            col_text(
                                ui,
                                rect,
                                108.0,
                                name_w,
                                &c.name,
                                body.clone(),
                                theme.ink,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                type_x,
                                110.0,
                                &c.cust_type,
                                body.clone(),
                                theme.muted,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                phone_x,
                                140.0,
                                &c.phone,
                                body.clone(),
                                theme.ink,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                email_x,
                                190.0,
                                &c.email,
                                body.clone(),
                                theme.muted,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                city_x,
                                110.0,
                                &c.city,
                                body.clone(),
                                theme.ink,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                level_x,
                                130.0,
                                if c.price_level.is_empty() {
                                    "Retail"
                                } else {
                                    &c.price_level
                                },
                                body,
                                theme.ink,
                                false,
                            );
                        }
                    });
            }
        });
        if let Some(di) = self.cust_detail {
            if let Some(c) = self.customers.get(di).cloned() {
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Customer {} — {}", c.account, c.name))
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                self.cust_detail = None;
                            }
                            if ui.button("Edit").clicked() {
                                self.cust_form = Some(Some(di));
                                self.cf_name = c.name.clone();
                                self.cf_contact = c.contact.clone();
                                self.cf_type = if c.cust_type.is_empty() {
                                    "retail".into()
                                } else {
                                    c.cust_type.clone()
                                };
                                self.cf_phone = c.phone.clone();
                                self.cf_email = c.email.clone();
                                self.cf_address = c.address.clone();
                                self.cf_city = c.city.clone();
                                self.cf_province = c.province.clone();
                                self.cf_postal = c.postal.clone();
                                self.cf_terms = c.terms.clone();
                                self.cf_notes = c.notes.clone();
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Use on Till").color(theme.on_accent),
                                    )
                                    .fill(theme.accent),
                                )
                                .clicked()
                            {
                                self.till_customer = Some(di);
                                self.price_level = level_index_for_customer(&c);
                                let mut notes = vec![format!(
                                    "Price level {} applied from customer record.",
                                    PRICE_LEVELS[self.price_level].0
                                )];
                                if c.require_po {
                                    notes.push("PO required.".into());
                                }
                                if c.require_job {
                                    notes.push("Job required.".into());
                                }
                                if c.credit_hold {
                                    notes.push("CREDIT HOLD — charge blocked.".into());
                                }
                                self.status_msg = Some((c.credit_hold, notes.join(" ")));
                                self.screen = Screen::Till;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    // Customer-record structure: identity | contact | credit
                    ui.horizontal_top(|ui| {
                        let field = |ui: &mut egui::Ui, label: &str, val: &str| {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [118.0, 20.0],
                                    egui::Label::new(
                                        egui::RichText::new(label).size(15.0).color(theme.muted),
                                    ),
                                );
                                ui.label(if val.is_empty() { "—" } else { val });
                            });
                        };
                        ui.vertical(|ui| {
                            field(ui, "Number", &c.account);
                            field(ui, "Type", &c.cust_type);
                            field(ui, "Company", &c.name);
                            field(ui, "Contact", &c.contact);
                            field(ui, "Address", &c.address);
                            field(
                                ui,
                                "City / Prov / Postal",
                                &format!("{} {} {}", c.city, c.province, c.postal),
                            );
                        });
                        ui.add_space(36.0);
                        ui.vertical(|ui| {
                            field(ui, "Phone", &c.phone);
                            field(ui, "Email", &c.email);
                            field(
                                ui,
                                "Price Level",
                                if c.price_level.is_empty() {
                                    "Retail"
                                } else {
                                    &c.price_level
                                },
                            );
                            field(ui, "Terms", &c.terms);
                        });
                        ui.add_space(36.0);
                        ui.vertical(|ui| {
                            field(
                                ui,
                                "Charge Account",
                                if c.charge_enabled { "Yes" } else { "No" },
                            );
                            field(ui, "Credit Limit", &money(c.credit_limit_cents));
                            field(ui, "Credit Hold", if c.credit_hold { "YES" } else { "No" });
                            field(ui, "PO Required", if c.require_po { "Yes" } else { "No" });
                            field(ui, "Job Required", if c.require_job { "Yes" } else { "No" });
                        });
                    });
                    if !c.notes.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!("Notes: {}", c.notes)).color(theme.muted),
                        );
                    }
                    ui.add_space(6.0);
                    // Kiel-approved tab structure. Properties is live
                    // (above); the rest are pending their data slice —
                    // labelled, never faked. Backend support is mapped
                    // in PLAN.md.
                    let tabs = [
                        "Properties",
                        "Contacts",
                        "Jobs",
                        "History",
                        "Aging",
                        "Credit",
                        "Special Pricing",
                        "Sales Summary",
                        "Sales Detail",
                        "Email History",
                    ];
                    ui.horizontal_wrapped(|ui| {
                        for (ti, tab) in tabs.iter().enumerate() {
                            let sel = self.cust_tab == ti;
                            let btn = egui::Button::new(egui::RichText::new(*tab).color(if sel {
                                theme.on_accent
                            } else {
                                theme.ink
                            }))
                            .fill(if sel {
                                theme.accent
                            } else {
                                theme.panel
                            });
                            if ui.add(btn).clicked() && !sel {
                                self.cust_tab = ti;
                                self.cust_tab_lines.clear();
                                if ti > 0 {
                                    self.cust_fetch_tab(&c);
                                }
                            }
                        }
                    });
                    if self.cust_tab == 1 {
                        ui.label(format!(
                            "Primary contact: {} · {} · {}",
                            c.contact, c.phone, c.email
                        ));
                        ui.label(egui::RichText::new("Contact activity (crm_activities). Multi-contact records are still a backend gap — not faked.").color(theme.muted));
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new("No contact activity recorded.")
                                    .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line);
                        }
                    } else if self.cust_tab == 6 {
                        ui.label(format!(
                            "Price level: {}",
                            if c.price_level.is_empty() {
                                "Retail"
                            } else {
                                &c.price_level
                            }
                        ));
                        ui.label(
                            egui::RichText::new(
                                "Contract pricing rules for this customer (pricing_rules):",
                            )
                            .color(theme.muted),
                        );
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "No contract rules — price level + discount cards apply.",
                                )
                                .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line);
                        }
                    } else if self.cust_tab == 9 {
                        ui.label(egui::RichText::new("Email history (email_sent_log — queued/sent/failed as recorded, never fake-sent):").color(theme.muted));
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new("No emails recorded for this customer.")
                                    .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line);
                        }
                    } else if self.cust_tab == 4 {
                        ui.horizontal(|ui| {
                            if ui.button("Statement preview").clicked() {
                                self.statement_action(false);
                            }
                            if ui.button("Run statements (month-end)").clicked() {
                                self.statement_action(true);
                            }
                        });
                        ui.label(egui::RichText::new(
                            "Preview = frozen statement (run batch first) · Run = POST /ar/statements/run (Manager/Admin). Needs live/copy mode + sign-in.")
                            .size(15.0).color(theme.muted));
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line.clone());
                        }
                    } else if self.cust_tab > 0 {
                        if self.cust_tab == 2 {
                            ui.horizontal(|ui| {
                                ui.label("Job code");
                                ui.add_sized(
                                    [110.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.job_code),
                                );
                                ui.label("Job name");
                                ui.add_sized(
                                    [220.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.job_name_new),
                                );
                                if ui.button("Add Job").clicked() {
                                    self.cust_add_job(&c);
                                }
                            });
                        }
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new("No rows (or sign in in COPY MODE to load).")
                                    .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line);
                        }
                    }
                });
            }
        }
    }

    fn inventory(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.inv_dirty {
            self.refilter_inventory();
        }
        self.header(
            ui,
            "Inventory Maintenance",
            "Live catalog from the store database",
        );
        card(theme, ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Search").strong().color(theme.accent));
                let resp = ui.add_sized(
                    [330.0, 38.0],
                    egui::TextEdit::singleline(&mut self.inv_search)
                        .hint_text("SKU, UPC, name, category…")
                        .font(egui::FontId::new(16.0, egui::FontFamily::Proportional)),
                );
                if resp.changed() {
                    self.inv_dirty = true;
                }
                ui.label("Vendor");
                let before = self.inv_vendor.clone();
                egui::ComboBox::from_id_salt("vendor_filter")
                    .width(195.0)
                    .height(38.0)
                    .selected_text(
                        egui::RichText::new(format!(
                            "{} ({})",
                            self.inv_vendor,
                            if self.inv_vendor == "All vendors" {
                                self.products.len()
                            } else {
                                self.products
                                    .iter()
                                    .filter(|p| p.vendor == self.inv_vendor)
                                    .count()
                            }
                        ))
                        .size(15.0),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.inv_vendor,
                            "All vendors".to_string(),
                            format!("All vendors ({})", self.products.len()),
                        );
                        for v in self.vendors.clone() {
                            let n = self.products.iter().filter(|p| p.vendor == v).count();
                            ui.selectable_value(
                                &mut self.inv_vendor,
                                v.clone(),
                                format!("{v} ({n})"),
                            );
                        }
                    });
                if self.inv_vendor != before {
                    self.inv_dirty = true;
                }
                ui.label("Stock");
                const STOCK_FILTERS: [&str; 6] = [
                    "All stock",
                    "On hand > 0",
                    "Zero on hand",
                    "Negative",
                    "Missing UPC",
                    "No cost",
                ];
                let stock_before = self.inv_stock_filter;
                egui::ComboBox::from_id_salt("stock_filter")
                    .width(150.0)
                    .height(38.0)
                    .selected_text(STOCK_FILTERS[self.inv_stock_filter])
                    .show_ui(ui, |ui| {
                        for (i, label) in STOCK_FILTERS.iter().enumerate() {
                            ui.selectable_value(&mut self.inv_stock_filter, i, *label);
                        }
                    });
                if self.inv_stock_filter != stock_before {
                    self.inv_dirty = true;
                }
                if ui.button("Clear").clicked() {
                    self.inv_search.clear();
                    self.inv_vendor = "All vendors".into();
                    self.inv_stock_filter = 0;
                    self.inv_dirty = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} products · filter {:.2} ms",
                            self.inv_filtered.len(),
                            self.inv_filter_ms
                        ))
                        .color(theme.muted),
                    );
                });
            });
            // Vendor summary + data-quality counts, from the live catalog.
            let no_upc = self
                .products
                .iter()
                .filter(|p| p.upc.trim().is_empty())
                .count();
            let no_cost = self.products.iter().filter(|p| p.cost_cents == 0).count();
            let summary: Vec<String> = self
                .vendors
                .iter()
                .map(|v| {
                    format!(
                        "{v} {}",
                        self.products.iter().filter(|p| &p.vendor == v).count()
                    )
                })
                .collect();
            ui.label(
                egui::RichText::new(format!(
                    "{} · missing UPC {no_upc} · no cost {no_cost} · double-click a row for item detail",
                    summary.join(" · ")
                ))
                .size(15.0)
                .color(theme.muted),
            );
        });
        ui.add_space(10.0);

        // columns at fixed positions — dropdowns/tables never clip or squeeze
        card(theme, ui, |ui| {
            let iw = ui.available_width();
            let extra = (iw - 1118.0).max(0.0);
            let desc_w = 300.0 + extra * 0.55;
            let cat_w = 150.0 + extra * 0.2;
            let vend_x = 148.0 + desc_w + 8.0;
            let cat_x = vend_x + 138.0;
            let list_x = cat_x + cat_w + 8.0;
            let cost_x = list_x + 83.0;
            let oh_x = cost_x + 83.0;
            let upc_x = oh_x + 83.0;
            let (hrect, _) = ui.allocate_exact_size(egui::vec2(iw, 20.0), egui::Sense::hover());
            let hf = egui::FontId::new(theme.font_small, egui::FontFamily::Proportional);
            for (x, w, t, right) in [
                (0.0, 140.0, "SKU", false),
                (148.0, desc_w, "DESCRIPTION", false),
                (vend_x, 130.0, "VENDOR", false),
                (cat_x, cat_w, "CATEGORY", false),
                (list_x, 75.0, "LIST", true),
                (cost_x, 75.0, "COST", true),
                (oh_x, 75.0, "ON HAND", true),
                (upc_x, 120.0, "UPC", false),
            ] {
                col_text(ui, hrect, x, w, t, hf.clone(), theme.muted, right);
            }
            ui.separator();
            let row_h = 30.0;
            let filtered = self.inv_filtered.clone();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(if self.inv_detail.is_some() {
                    150.0
                } else {
                    ui.available_height()
                })
                .show_rows(ui, row_h, filtered.len(), |ui, range| {
                    for row in range {
                        let pr = &self.products[filtered[row]];
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), row_h),
                            egui::Sense::click(),
                        );
                        if resp.double_clicked() {
                            self.inv_detail = Some(filtered[row]);
                        }
                        if self.inv_detail == Some(filtered[row]) {
                            ui.painter().rect_filled(rect, 0.0, theme.row_selected);
                        } else if row % 2 == 1 {
                            ui.painter().rect_filled(rect, 0.0, theme.row_alt);
                        }
                        let mono = egui::FontId::new(15.0, egui::FontFamily::Monospace);
                        let body =
                            egui::FontId::new(theme.font_body, egui::FontFamily::Proportional);
                        col_text(
                            ui,
                            rect,
                            0.0,
                            140.0,
                            &pr.sku,
                            mono.clone(),
                            theme.ink,
                            false,
                        );
                        col_text(
                            ui,
                            rect,
                            148.0,
                            desc_w,
                            &pr.name,
                            body.clone(),
                            theme.ink,
                            false,
                        );
                        col_text(
                            ui,
                            rect,
                            vend_x,
                            130.0,
                            &pr.vendor,
                            body.clone(),
                            theme.ink,
                            false,
                        );
                        col_text(
                            ui,
                            rect,
                            cat_x,
                            cat_w,
                            &pr.category,
                            body.clone(),
                            theme.muted,
                            false,
                        );
                        col_text(
                            ui,
                            rect,
                            list_x,
                            75.0,
                            &money(pr.list_cents),
                            body.clone(),
                            theme.ink,
                            true,
                        );
                        col_text(
                            ui,
                            rect,
                            cost_x,
                            75.0,
                            &money(pr.cost_cents),
                            body.clone(),
                            theme.muted,
                            true,
                        );
                        col_text(
                            ui,
                            rect,
                            oh_x,
                            75.0,
                            &pr.on_hand,
                            body.clone(),
                            theme.ink,
                            true,
                        );
                        col_text(ui, rect, upc_x, 120.0, &pr.upc, mono, theme.muted, false);
                    }
                });
        });
        if let Some(di) = self.inv_detail {
            // Item-record layout (Decor reference structure, our styling):
            // identity | stocking | big price block; tab strip; price
            // levels + costs tables; OK/Cancel footer. Read-only slice.
            let pr = self.products[di].clone();
            ui.add_space(10.0);
            card(theme, ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Item {} — {}", pr.sku, pr.name))
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.inv_detail = None;
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal_top(|ui| {
                    let field = |ui: &mut egui::Ui, label: &str, val: &str| {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [104.0, 20.0],
                                egui::Label::new(
                                    egui::RichText::new(label).size(15.0).color(theme.muted),
                                ),
                            );
                            ui.label(if val.is_empty() { "—" } else { val });
                        });
                    };
                    ui.vertical(|ui| {
                        field(ui, "Number", &pr.sku);
                        field(ui, "Description", &pr.name);
                        field(ui, "Department", &pr.category);
                        field(ui, "Vendor", &pr.vendor);
                        field(
                            ui,
                            "Colour / Size",
                            &format!("{} {}", pr.color_name, pr.size_code),
                        );
                    });
                    ui.add_space(30.0);
                    ui.vertical(|ui| {
                        field(ui, "UPC", &pr.upc);
                        field(
                            ui,
                            "Unit of Measure",
                            if pr.uom.is_empty() { "Each" } else { &pr.uom },
                        );
                        field(ui, "Stocked", "Yes");
                        field(ui, "Type", &pr.product_type);
                        field(
                            ui,
                            "Sheen / Base",
                            &format!("{} {}", pr.sheen, pr.paint_base),
                        );
                        field(ui, "On Hand", &pr.on_hand);
                        field(ui, "Available", &pr.available);
                        field(ui, "Allocated", &pr.allocated);
                        field(ui, "On Order", &pr.on_order);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(money(pr.list_cents))
                                    .size(26.0)
                                    .strong()
                                    .color(theme.accent_dark),
                            );
                            ui.label(
                                egui::RichText::new("List Price")
                                    .size(15.0)
                                    .color(theme.muted),
                            );
                            ui.label(
                                egui::RichText::new(money(pr.cost_cents))
                                    .size(20.0)
                                    .strong()
                                    .color(theme.accent),
                            );
                            ui.label(
                                egui::RichText::new("Standard Cost")
                                    .size(15.0)
                                    .color(theme.muted),
                            );
                        });
                    });
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let _ = ui.add(
                        egui::Button::new(
                            egui::RichText::new("Pricing and Costs").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    );
                    for tab in [
                        "Properties",
                        "Purchasing And Stocking",
                        "Store Availability",
                        "Sales - Summary",
                        "Sales - Detail",
                        "History",
                    ] {
                        let _ =
                            ui.add_enabled(false, egui::Button::new(format!("{tab} (pending)")));
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Price Levels")
                                .strong()
                                .color(theme.accent),
                        );
                        for (name, off, _) in PRICE_LEVELS {
                            ui.horizontal(|ui| {
                                ui.add_sized([150.0, 20.0], egui::Label::new(name));
                                ui.label(money(pr.list_cents * (100 - off) / 100));
                            });
                        }
                        if pr.msrp_cents > 0 {
                            ui.horizontal(|ui| {
                                ui.add_sized([150.0, 20.0], egui::Label::new("MSRP"));
                                ui.label(money(pr.msrp_cents));
                            });
                        }
                    });
                    ui.add_space(48.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Costs").strong().color(theme.accent));
                        for (label, val) in [
                            ("Standard", money(pr.cost_cents)),
                            ("PO Cost", "—".to_string()),
                            ("Average", money(pr.avg_cost_cents)),
                            ("Last", "—".to_string()),
                        ] {
                            ui.horizontal(|ui| {
                                ui.add_sized([110.0, 20.0], egui::Label::new(label));
                                ui.label(val);
                            });
                        }
                    });
                    ui.add_space(48.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Alternate Units Of Measure")
                                .strong()
                                .color(theme.accent),
                        );
                        ui.label(
                            egui::RichText::new("None loaded (pending inventory slice).")
                                .color(theme.muted),
                        );
                    });
                });
                ui.add_space(8.0);
                // Edit (name/list/cost/UPC/category/UOM) — save goes
                // through the edge API, COPY MODE + sign-in only.
                if self.inv_edit_for != Some(di) {
                    self.inv_edit_for = Some(di);
                    self.inv_edit_name = pr.name.clone();
                    self.inv_edit_list =
                        format!("{}.{:02}", pr.list_cents / 100, pr.list_cents % 100);
                    self.inv_edit_cost =
                        format!("{}.{:02}", pr.cost_cents / 100, pr.cost_cents % 100);
                    self.inv_edit_upc = pr.upc.clone();
                    self.inv_edit_category = pr.category.clone();
                    self.inv_edit_uom = pr.uom.clone();
                }
                let can_edit = self.edge_base.is_some() && self.session.is_some();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Edit:").strong().color(theme.accent));
                    ui.label("Name");
                    ui.add_enabled(
                        can_edit,
                        egui::TextEdit::singleline(&mut self.inv_edit_name).desired_width(260.0),
                    );
                    ui.label("List $");
                    ui.add_enabled(
                        can_edit,
                        egui::TextEdit::singleline(&mut self.inv_edit_list).desired_width(70.0),
                    );
                    ui.label("Cost $");
                    ui.add_enabled(
                        can_edit,
                        egui::TextEdit::singleline(&mut self.inv_edit_cost).desired_width(70.0),
                    );
                    ui.label("UPC");
                    ui.add_enabled(
                        can_edit,
                        egui::TextEdit::singleline(&mut self.inv_edit_upc).desired_width(120.0),
                    );
                    ui.label("Category");
                    ui.add_enabled(
                        can_edit,
                        egui::TextEdit::singleline(&mut self.inv_edit_category)
                            .desired_width(150.0),
                    );
                    ui.label("UOM");
                    ui.add_enabled(
                        can_edit,
                        egui::TextEdit::singleline(&mut self.inv_edit_uom).desired_width(56.0),
                    );
                    if ui
                        .add_enabled(
                            can_edit,
                            egui::Button::new(egui::RichText::new("Save").color(theme.on_accent))
                                .fill(theme.success),
                        )
                        .clicked()
                    {
                        self.save_product_edit(di);
                    }
                });
                if !can_edit {
                    ui.label(
                        egui::RichText::new(
                            "Editing needs COPY MODE (--checkout-db) and sign-in on the Till.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                }
                if let Some((is_err, msg)) = &self.status_msg {
                    ui.label(egui::RichText::new(msg).size(15.0).color(if *is_err {
                        theme.error
                    } else {
                        theme.success
                    }));
                }
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(
                            "Detail layout: item-record structure, read-only tabs pending.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Cancel").clicked() {
                            self.inv_detail = None;
                        }
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("OK").color(theme.on_accent))
                                    .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.inv_detail = None;
                        }
                    });
                });
            });
        }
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
            "--demo-void" | "--demo-split" | "--demo-deposit" | "--demo-override"
            | "--demo-help" | "--demo-layaway-pay" => {}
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
