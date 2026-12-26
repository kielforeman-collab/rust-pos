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
//! Slice 21 v0.23.0 counter/audit: per-line discount/price
//! override at Till (percent off list or set unit price, reason
//! required; the manual price IS the final price — level/
//! contract/promo do not stack; below cost needs a manager
//! override PIN, enforced in the GUI and by the edge, which
//! validates the approver against the recent override audit
//! and stamps reason + approver on the price exception,
//! migration 0046), contract/special pricing visible at Till
//! (customer job picker sends job_id; edge preview line prices +
//! contract/manual labels on cart lines; tender/split run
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
mod app_init;
mod config;
mod db_load;
mod draft;
mod edge_client;
mod format;
mod mcp;
mod model;
mod screens;
#[cfg(feature = "selftest")]
mod selftest;
mod state;
mod theme;
mod till_math;

use config::*;
use db_load::*;
use draft::*;
use edge_client::*;
use format::*;
use mcp::*;
use model::*;
#[cfg(feature = "selftest")]
use selftest::*;
use theme::*;

use state::*;
use till_math::*;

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
                #[cfg(feature = "selftest")]
                std::process::exit(selftest_checkout());
                #[cfg(not(feature = "selftest"))]
                {
                    eprintln!(
                        "selftest is disabled in this build; rebuild with --features selftest"
                    );
                    std::process::exit(2);
                }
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
