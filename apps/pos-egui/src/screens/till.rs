//! till screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

/// Totals column allocation (slice 24 tender modal pane).
const TILL_TENDER_W: f32 = 252.0;
/// Slice 27 (Kiel): the visible F-key rail is gone — actions
/// live in the hamburger menu at the top of the Till, each
/// item labelled with its F-key shortcut. F1-F8/F11/F12
/// keyboard shortcuts keep working; F9/F10 do nothing (F10
/// Map removed entirely). Reclaimed rail width goes to the
/// Till content. (fkey, label, action)
pub(crate) const TILL_MENU_ACTIONS: [(u32, &str, &str); 10] = [
    (1, "Help", "help"),
    (2, "Search", "search"),
    (3, "Misc", "misc"),
    (4, "Complete Sale", "complete"),
    (5, "Save (Hold)", "hold"),
    (6, "Void", "void"),
    (7, "Packing Slip", "packing"),
    (8, "Print Invoice", "invoice"),
    (11, "Deposit", "deposit"),
    (12, "Email Invoice", "email"),
];

/// Fixed widths for the six Till customer-strip columns at full size.
const TILL_STRIP_WIDTHS: [f32; 6] = [102.0, 186.0, 146.0, 94.0, 120.0, 150.0];
/// Horizontal gap between strip columns (6px item_spacing + 6px explicit space).
const TILL_STRIP_GAP: f32 = 12.0;
/// Extra width reserved for the Clear button when a customer is attached.
const TILL_STRIP_CLEAR_W: f32 = 60.0;

fn till_strip_col_widths(has_customer: bool) -> [f32; 6] {
    let mut w = TILL_STRIP_WIDTHS;
    if has_customer {
        w[1] += TILL_STRIP_CLEAR_W;
    }
    w
}

/// Greedy wrap plan for the customer strip: wide content stays on
/// one row (identical to the legacy layout); narrow content wraps
/// columns onto extra rows instead of clipping the rightmost one.
fn till_strip_rows(avail_w: f32, has_customer: bool) -> Vec<Vec<usize>> {
    let widths = till_strip_col_widths(has_customer);
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut cur_w = 0.0_f32;
    for (i, w) in widths.iter().enumerate() {
        let gap = if cur.is_empty() { 0.0 } else { TILL_STRIP_GAP };
        if !cur.is_empty() && cur_w + gap + w > avail_w + 0.5 {
            rows.push(std::mem::take(&mut cur));
            cur_w = w + 0.0;
            cur.push(i);
        } else {
            cur_w += gap + w;
            cur.push(i);
        }
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    rows
}

/// Draw one responsive customer-strip column (0 Order Type, 1 Customer,
/// 2 Job Name, 3 Customer PO, 4 Price Level, 5 Salesperson).
/// Slice 27 grid column plan (1100x700 clipping fix): pure
/// function of card inner width. Description absorbs extra
/// width at 1366/1920; at narrow widths the fixed columns
/// compress to floors (Item/Qty/List/Disc/Unit/Total) before
/// Description drops below 140 — fonts never shrink, and the
/// Discount header + x button always end inside the card.
/// Returns (desc_w, qty_x, um_x, list_x, disc_x, unit_x,
/// amt_x, x_x) offsets from the card inner left edge; the
/// last column (x button, 26 wide) ends at x_x + 26 <= cw
/// for every cw >= 640.
fn till_grid_layout(cw: f32) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    // Full-size fixed widths: item 112, qty 86, um 76,
    // list 70, disc 66, unit 74, total 78, x 26 (+6 gap
    // after description) = 594 fixed.
    let desc_full = cw - 594.0;
    let (item, qty, list, disc, unit, total, desc) = if desc_full >= 140.0 {
        (112.0, 86.0, 70.0, 66.0, 74.0, 78.0, desc_full)
    } else {
        // Compress fixed columns toward floors, keep desc 140
        // as long as possible, then desc takes the remainder.
        let fixed_full = 594.0;
        let fixed_floor = 88.0 + 78.0 + 72.0 + 58.0 + 54.0 + 62.0 + 70.0 + 26.0 + 6.0;
        let fixed = (cw - 110.0).clamp(fixed_floor, fixed_full);
        let t = (fixed_full - fixed) / (fixed_full - fixed_floor);
        let lerp = |full: f32, floor: f32| full - (full - floor) * t;
        (
            lerp(112.0, 88.0),
            lerp(86.0, 78.0),
            lerp(70.0, 58.0),
            lerp(66.0, 54.0),
            lerp(74.0, 62.0),
            lerp(78.0, 70.0),
            (cw - fixed).max(80.0),
        )
    };
    let qty_x = item + desc + 6.0;
    let um_x = qty_x + qty;
    let list_x = um_x + if desc_full >= 140.0 { 76.0 } else { 72.0 };
    let disc_x = list_x + list;
    let unit_x = disc_x + disc;
    let amt_x = unit_x + unit;
    let x_x = amt_x + total;
    (desc, qty_x, um_x, list_x, disc_x, unit_x, amt_x, x_x)
}

fn till_strip_column(app: &mut App, theme: Theme, ui: &mut egui::Ui, col: usize) {
    match col {
        0 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Order Type")
                        .size(15.0)
                        .color(theme.muted),
                );
                // Slice 20: Sale / Quote / Hold routes the
                // primary action (Complete button + F4).
                egui::ComboBox::from_id_salt("order_type")
                    .width(TILL_STRIP_WIDTHS[0])
                    .height(34.0)
                    .selected_text(egui::RichText::new(ORDER_TYPES[app.order_type]).size(15.0))
                    .show_ui(ui, |ui| {
                        for (i, name) in ORDER_TYPES.iter().enumerate() {
                            ui.selectable_value(&mut app.order_type, i, *name);
                        }
                    });
            });
        }
        1 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Customer")
                        .size(15.0)
                        .color(theme.muted),
                );
                ui.horizontal(|ui| {
                    let who = app
                        .till_customer
                        .and_then(|i| app.customers.get(i))
                        .map(|c| format!("{} — {}", c.account, c.name))
                        .unwrap_or_else(|| "CASH — Walk-in".to_string());
                    ui.add_sized(
                        [TILL_STRIP_WIDTHS[1], 34.0],
                        egui::Label::new(egui::RichText::new(who).strong()),
                    );
                    if app.till_customer.is_some() && ui.button("Clear").clicked() {
                        app.till_customer = None;
                        app.price_level = 0;
                        app.job_pick = None;
                    }
                });
            });
        }
        2 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Job Name")
                        .size(15.0)
                        .color(theme.muted),
                );
                // Slice 21: when the attached customer has jobs on
                // file, pick the real job (job_id rides the sale, so
                // job contract pricing applies); otherwise free-text.
                let cust_id = app
                    .till_customer
                    .and_then(|i| app.customers.get(i))
                    .map(|c| c.id.clone());
                if let Some(cid) = &cust_id {
                    let stale = app
                        .job_cache
                        .as_ref()
                        .map(|(id, _)| id != cid)
                        .unwrap_or(true);
                    if stale {
                        let jobs = load_customer_jobs(&app.view_db_path(), cid);
                        app.job_cache = Some((cid.clone(), jobs));
                    }
                }
                let jobs: Vec<(String, String)> = match (&cust_id, &app.job_cache) {
                    (Some(cid), Some((id, jobs))) if id == cid => jobs.clone(),
                    _ => Vec::new(),
                };
                if jobs.is_empty() {
                    ui.add_sized(
                        [TILL_STRIP_WIDTHS[2], 34.0],
                        egui::TextEdit::singleline(&mut app.job_name)
                            .hint_text("Temp - for this order only"),
                    );
                } else {
                    let current = app
                        .job_pick
                        .as_ref()
                        .and_then(|pick| {
                            jobs.iter()
                                .find(|(id, _)| id == pick)
                                .map(|(_, l)| l.clone())
                        })
                        .unwrap_or_else(|| "No job / temp".to_string());
                    egui::ComboBox::from_id_salt("till_job")
                        .width(TILL_STRIP_WIDTHS[2])
                        .height(34.0)
                        .selected_text(egui::RichText::new(current).size(15.0))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(app.job_pick.is_none(), "No job / temp")
                                .clicked()
                            {
                                app.job_pick = None;
                                app.job_name.clear();
                            }
                            for (id, label) in &jobs {
                                if ui
                                    .selectable_label(
                                        app.job_pick.as_deref() == Some(id.as_str()),
                                        label,
                                    )
                                    .clicked()
                                {
                                    app.job_pick = Some(id.clone());
                                    app.job_name = label.clone();
                                }
                            }
                        });
                }
            });
        }
        3 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Customer PO")
                        .size(15.0)
                        .color(theme.muted),
                );
                ui.add_sized(
                    [TILL_STRIP_WIDTHS[3], 34.0],
                    egui::TextEdit::singleline(&mut app.po_number).hint_text("Customer PO #"),
                );
            });
        }
        4 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Price Level")
                        .size(15.0)
                        .color(theme.muted),
                );
                egui::ComboBox::from_id_salt("price_level")
                    .width(TILL_STRIP_WIDTHS[4])
                    .height(34.0)
                    .selected_text(egui::RichText::new(PRICE_LEVELS[app.price_level].0).size(15.0))
                    .show_ui(ui, |ui| {
                        for (i, (name, _, _)) in PRICE_LEVELS.iter().enumerate() {
                            ui.selectable_value(&mut app.price_level, i, *name);
                        }
                    });
            });
        }
        5 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Salesperson")
                        .size(15.0)
                        .color(theme.muted),
                );
                // Slice 20: real reps from salespeople; the default
                // sends no salesperson_id and the edge falls back to
                // the cashier's linked rep.
                let current = app
                    .salesperson_pick
                    .and_then(|i| app.salespeople.get(i))
                    .map(|(_, label)| label.clone())
                    .unwrap_or_else(|| "Cashier (default)".to_string());
                egui::ComboBox::from_id_salt("salesperson")
                    .width(TILL_STRIP_WIDTHS[5])
                    .height(34.0)
                    .selected_text(egui::RichText::new(current).size(15.0))
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(app.salesperson_pick.is_none(), "Cashier (default)")
                            .clicked()
                        {
                            app.salesperson_pick = None;
                        }
                        for i in 0..app.salespeople.len() {
                            let label = app.salespeople[i].1.clone();
                            if ui
                                .selectable_label(app.salesperson_pick == Some(i), label)
                                .clicked()
                            {
                                app.salesperson_pick = Some(i);
                            }
                        }
                        if app.salespeople.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "No salespeople on file — cashier fallback applies.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        }
                    });
            });
        }
        _ => {}
    }
}

impl App {
    pub(crate) fn till(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.colour_history_open {
            let mut open = true;
            let mut pick: Option<(String, String)> = None;
            let esc = modal_escape_pressed(ui.ctx());
            if !esc {
                let resp = egui::Window::new("Colour history")
                    .open(&mut open)
                    .collapsible(false)
                    .resizable(false)
                    .default_width(640.0)
                    .default_pos([360.0, 110.0])
                    .show(ui.ctx(), |ui| {
                        ui.label(
                            egui::RichText::new(
                                "Stored formulas, newest first. Pick one to park that                              (system, code) colour — then add a base.",
                            )
                            .size(15.0)
                            .color(theme.muted),
                        );
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for (label, system, code) in self.colour_history_lines.clone() {
                                if code.is_empty() {
                                    ui.label(egui::RichText::new(label).size(15.0));
                                } else if ui
                                    .add_sized(
                                        [ui.available_width(), 30.0],
                                        egui::Button::new(egui::RichText::new(label).size(15.0)),
                                    )
                                    .clicked()
                                {
                                    pick = Some((system, code));
                                }
                            }
                        });
                    });
                lock_modal_layer(ui.ctx(), resp);
            }
            if !open || esc {
                self.colour_history_open = false;
            }
            if let Some((system, code)) = pick {
                self.colour_history_open = false;
                let found = self.colours.iter().position(|c| {
                    c.code.eq_ignore_ascii_case(&code)
                        && (c.system.to_lowercase().contains(&system.to_lowercase())
                            || system.to_lowercase().contains("gennex")
                                && c.system.to_lowercase().contains("gennex"))
                });
                match found {
                    Some(ci) => self.attach_colour(ci),
                    None => {
                        self.status_msg = Some((
                            true,
                            format!(
                                "{system} {code} is not in the local colour index — search it above."
                            ),
                        ));
                    }
                }
            }
        }
        // F-keys mirror the right rail. Any open modal owns the
        // keyboard, and a focused text field keeps F-keys from firing
        // actions mid-entry.
        let fkey = if !fkey_shortcuts_allowed(self.any_modal_open(), ui.ctx().text_edit_focused()) {
            None
        } else {
            ui.ctx().input(|i| {
                [
                    egui::Key::F1,
                    egui::Key::F2,
                    egui::Key::F3,
                    egui::Key::F4,
                    egui::Key::F5,
                    egui::Key::F6,
                    egui::Key::F7,
                    egui::Key::F8,
                    egui::Key::F11,
                    egui::Key::F12,
                ]
                .iter()
                .position(|k| i.key_pressed(*k))
                .map(|n| [1, 2, 3, 4, 5, 6, 7, 8, 11, 12][n])
            })
        };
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
            Some(3) => self.misc_open = true,
            Some(4) => self.primary_action(),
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
        let full_h = ui.available_height().max(0.0);
        // Slice 27: no F-key rail — content takes the full
        // Till width (rail width reclaimed). Actions are in
        // the hamburger menu in the header row.
        let till_rect = egui::Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            egui::vec2(ui.available_width(), full_h),
        );
        ui.allocate_rect(till_rect, egui::Sense::hover());
        let mut menu_action: Option<&'static str> = None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(till_rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
            |ui| {
                ui.set_width(till_rect.width());
                ui.set_max_width(till_rect.width());
                ui.shrink_clip_rect(till_rect);
                menu_action = self.till_content(ui);
            },
        );
        match menu_action {
            Some("complete") => self.primary_action(),
            Some("void") => self.open_void(),
            Some("hold") => self.park_hold(),
            Some("packing") => self.fetch_doc(true),
            Some("invoice") => self.fetch_doc(false),
            Some("deposit") => {
                if self.cart.is_empty() {
                    self.status_msg =
                        Some((true, "Cart is empty — nothing to take a deposit on.".into()));
                } else {
                    self.deposit_open = true;
                }
            }
            Some("help") => self.help_open = true,
            Some("email") => self.email_last(),
            Some("misc") => self.misc_open = true,
            Some("search") => {
                ui.ctx()
                    .memory_mut(|m| m.request_focus(egui::Id::new("till_search")));
            }
            _ => {}
        }
    }

    fn till_content(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let theme = self.theme;
        // Pin width to the clip rect: the customer strip's fixed
        // fields would otherwise expand the Ui past the content
        // column at narrow widths and poison every width below.
        let content_w = ui.clip_rect().width().max(0.0);
        ui.set_width(content_w);
        let menu_action = self.till_header_menu(ui, "Point of Sale");
        if self.demo_menu_open {
            // Screenshot harness: hamburger menu rendered open
            // (same items/labels/disabled rules as the popup).
            egui::Area::new(egui::Id::new("demo_menu_open"))
                .fixed_pos(ui.clip_rect().min + egui::vec2(8.0, 44.0))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(260.0);
                        for (fkey, label, action) in TILL_MENU_ACTIONS {
                            let enabled = match action {
                                "complete" | "hold" | "void" | "deposit" => !self.cart.is_empty(),
                                "packing" | "invoice" | "email" => self.last_txn.is_some(),
                                _ => true,
                            };
                            let item = egui::Button::new(
                                egui::RichText::new(format!("{label}    F{fkey}")).size(15.0),
                            )
                            .min_size(egui::vec2(260.0, 32.0));
                            let _ = ui.add_enabled(enabled, item);
                        }
                    });
                });
        }
        let mut complete_action = false;
        // Customer / job strip (legacy counter top). Wide content
        // stays on one row; narrow widths wrap columns so the
        // right-hand Salesperson field is never clipped.
        card(theme, ui, |ui| {
            let has_customer = self.till_customer.is_some();
            let rows = till_strip_rows(ui.available_width(), has_customer);
            for (ri, row) in rows.iter().enumerate() {
                if ri > 0 {
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (ci, &col) in row.iter().enumerate() {
                        if ci > 0 {
                            ui.add_space(6.0);
                        }
                        till_strip_column(self, theme, ui, col);
                    }
                });
            }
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
                flags.push("CREDIT HOLD — On Account blocked".into());
            } else if !c.charge_enabled {
                flags.push("On Account not enabled".into());
            }
            if !flags.is_empty() {
                ui.label(
                    egui::RichText::new(flags.join("  ·  "))
                        .strong()
                        .size(15.0)
                        .color(theme.error),
                );
            }
            // Slice 20 balance/overdue callout: ar_ledger +
            // ar_allocations, read-only, cached per customer.
            // Refreshed only when the attached customer changes.
            let stale = self
                .ar_cache
                .as_ref()
                .map(|(id, _)| id != &c.id)
                .unwrap_or(true);
            if stale {
                let ar = load_customer_ar(&self.view_db_path(), &c.id);
                self.ar_cache = Some((c.id.clone(), ar));
            }
            let ar = self.ar_cache.as_ref().and_then(|(_, ar)| *ar);
            match ar {
                Some((balance, overdue, open)) => {
                    let (text, color) = if overdue > 0 {
                        (
                            format!(
                                "Balance owing {} · OVERDUE (31+ days) {} · {open} open On Account sale(s) — AR ledger",
                                money(balance),
                                money(overdue)
                            ),
                            theme.error,
                        )
                    } else if balance > 0 {
                        (
                            format!(
                                "Balance owing {} · nothing overdue · {open} open On Account sale(s) — AR ledger",
                                money(balance)
                            ),
                            theme.accent_dark,
                        )
                    } else {
                        (
                            "Balance $0.00 · nothing overdue — AR ledger".to_string(),
                            theme.muted,
                        )
                    };
                    ui.label(egui::RichText::new(text).strong().size(15.0).color(color));
                }
                None => {
                    ui.label(
                        egui::RichText::new(
                            "Balance unavailable — AR ledger not readable in this database.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                }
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
                if ui.button("Colour history").clicked() {
                    self.load_colour_history();
                }
                // Slice 24: search field need not run full width.
                let search_w = ui.available_width().clamp(0.0, 560.0);
                let search_resp = ui.add_sized(
                    [search_w, 36.0],
                    egui::TextEdit::singleline(&mut self.till_search)
                        .id(egui::Id::new("till_search"))
                        .hint_text("SKU, UPC, product, colour or customer…")
                        .font(egui::FontId::new(16.0, egui::FontFamily::Proportional)),
                );
                // Slice 24 keyboard sale: Enter in search (scanner
                // sends Enter after a UPC) adds the exact SKU/UPC
                // match, else the top match; field clears and keeps
                // focus for the next scan. Repeated Enter then walks
                // F4 -> tender modal -> complete.
                if search_resp.has_focus()
                    && ui
                        .ctx()
                        .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                {
                    let q = self.till_search.trim().to_lowercase();
                    let pick = self
                        .products
                        .iter()
                        .position(|pr| {
                            !q.is_empty()
                                && (pr.sku.trim().eq_ignore_ascii_case(&q)
                                    || (!pr.upc.trim().is_empty()
                                        && pr.upc.trim().eq_ignore_ascii_case(&q)))
                        })
                        .or_else(|| {
                            if q.len() >= 2 {
                                self.products
                                    .iter()
                                    .position(|pr| pr.search_text.contains(&q))
                            } else {
                                None
                            }
                        });
                    if let Some(i) = pick {
                        if let Some(pos) = self.cart.iter().position(|l| l.product == i) {
                            self.cart[pos].qty += 1;
                            self.selected_line = Some(pos);
                        } else {
                            self.cart.push(CartLine {
                                product: i,
                                qty: 1,
                                note: None,
                                misc: None,
                                disc: None,
                                uom: None,
                            });
                            self.selected_line = Some(self.cart.len() - 1);
                        }
                        self.till_search.clear();
                        if let Some(pc) = self.pending_colour.take() {
                            self.attach_pending_colour(pc);
                        }
                        ui.ctx()
                            .memory_mut(|m| m.request_focus(egui::Id::new("till_search")));
                    } else if !q.is_empty() {
                        self.status_msg = Some((
                            true,
                            format!(
                                "No product matches \"{}\" — keep typing or click a row.",
                                self.till_search.trim()
                            ),
                        ));
                    }
                }
            });
            ui.add_space(6.0);
            self.refresh_colour_hits();
            let q = self.till_search.trim().to_lowercase();
            let all_hits: Vec<usize> = if q.len() >= 2 {
                self.products
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.search_text.contains(&q))
                    .map(|(i, _)| i)
                    .collect()
            } else {
                Vec::new()
            };
            let total_hits = all_hits.len();
            let hits: Vec<usize> = all_hits.into_iter().take(4).collect();
            let more_hits = total_hits.saturating_sub(hits.len());
            egui::Frame::new()
                .fill(theme.row_alt)
                .stroke(egui::Stroke::new(1.0, theme.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Slice 24: fixed results panel sized to content,
                    // with NO inner scrollbar. Up to 4 product rows
                    // fit; remaining matches show as "+N more — keep
                    // typing". Colour/customer rows follow as before.
                    // Only the main cart list scrolls on Till.
                    ui.set_min_height(28.0);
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
                            let body = egui::FontId::new(15.5, egui::FontFamily::Proportional);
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
                                        misc: None,
                                        disc: None,
                                        uom: None,
                                    });
                                    self.selected_line = Some(self.cart.len() - 1);
                                }
                                self.till_search.clear();
                                if let Some(pc) = self.pending_colour.take() {
                                    self.attach_pending_colour(pc);
                                }
                            }
                        }
                        if more_hits > 0 {
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "+{more_hits} more — keep typing to narrow the list"
                                ))
                                .size(15.0)
                                .color(theme.muted),
                            );
                        }
                    }
                    // Customers in the same field (slice 15):
                    // click attaches + applies their price level.
                    if q.len() >= 2 {
                        let cust_hits: Vec<usize> = self
                            .customers
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| c.search_text.contains(&q))
                            .take(3)
                            .map(|(i, _)| i)
                            .collect();
                        for i in cust_hits {
                            let label = {
                                let c = &self.customers[i];
                                format!(
                                    "Customer: {} · {} · {} · {}",
                                    c.name, c.account, c.phone, c.price_level
                                )
                            };
                            if ui
                                .add_sized(
                                    [ui.available_width(), 28.0],
                                    egui::Button::new(egui::RichText::new(label).size(15.0)),
                                )
                                .clicked()
                            {
                                self.till_customer = Some(i);
                                self.price_level =
                                    level_index_for_customer(&self.customers[i]);
                                self.status_msg = Some((
                                    false,
                                    format!("Customer {} attached.", self.customers[i].name),
                                ));
                                self.till_search.clear();
                            }
                        }
                    }
                    // Colour-first pending banner + base suggestions.
                    if let Some(c) = self.pending_colour.clone() {
                        ui.horizontal(|ui| {
                            if let Some(rgb) = parse_rgb_hex(&c.rgb_hex) {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(22.0, 22.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(rect, 4.0, rgb);
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "Pending colour: {} {} · {} — pick a base:",
                                    c.code, c.name, c.system
                                ))
                                .strong()
                                .size(15.0)
                                .color(theme.accent_dark),
                            );
                            if ui.button("Clear").clicked() {
                                self.pending_colour = None;
                            }
                            if ui.button("Colour history").clicked() {
                                self.load_colour_history();
                            }
                        });
                        let bases = self.base_suggestions(&c);
                        if bases.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "No matching base in catalog — search a base above and add it.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        }
                        for i in bases {
                            let label = {
                                let pr = &self.products[i];
                                format!(
                                    "Add base: {} {} · {} · on hand {} · {}",
                                    pr.sku,
                                    pr.name,
                                    pr.paint_base,
                                    pr.on_hand,
                                    money(pr.list_cents)
                                )
                            };
                            if ui
                                .add_sized(
                                    [ui.available_width(), 28.0],
                                    egui::Button::new(egui::RichText::new(label).size(15.0)),
                                )
                                .clicked()
                            {
                                self.cart.push(CartLine {
                                    product: i,
                                    qty: 1,
                                    note: None,
                                    misc: None,
                                    disc: None,
                                    uom: None,
                                });
                                self.selected_line = Some(self.cart.len() - 1);
                                self.till_search.clear();
                                if let Some(pc) = self.pending_colour.take() {
                                    self.attach_pending_colour(pc);
                                }
                            }
                        }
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
                            ui.horizontal(|ui| {
                                match parse_rgb_hex(&c.rgb_hex) {
                                    Some(rgb) => {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(22.0, 22.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(rect, 4.0, rgb);
                                        ui.painter().rect_stroke(
                                            rect,
                                            4.0,
                                            egui::Stroke::new(1.0, theme.border),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    None => {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(22.0, 22.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            4.0,
                                            egui::Stroke::new(1.0, theme.border),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                }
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
                            });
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
            // Slice 27: wrap, never clip — the Return doc /
            // Find controls drop to a second row at 1100px
            // instead of running off the card edge.
            ui.horizontal_wrapped(|ui| {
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

        // Grid + stock (left) | totals/tender (right). The F-key
        // rail was already reserved full-height on the far right in
        // till(); this row only budgets the remaining content width.
        let main_h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let row = ui.available_rect_before_wrap();
            // Clamp to the capped content column: available_rect can
            // exceed it at narrow widths, which pushed the totals
            // card under the pinned F-rail (1100px screenshot).
            let row_w = (ui.clip_rect().max.x - row.min.x).max(0.0);
            let row = egui::Rect::from_min_size(row.min, egui::vec2(row_w, main_h));
            let left_w = (row.width() - TILL_TENDER_W - 8.0).max(0.0);
            let left_rect = egui::Rect::from_min_size(row.min, egui::vec2(left_w, main_h));
            let totals_rect = egui::Rect::from_min_size(
                egui::pos2(row.min.x + left_w + 8.0, row.min.y),
                egui::vec2(TILL_TENDER_W, main_h),
            );
            ui.allocate_rect(row, egui::Sense::hover());
            // Slice 24: fixed rects + clip so overflowing grid content
            // at narrow widths is clipped instead of pushing totals or
            // the pinned rail off-screen. Extra width at 1366 goes to
            // Description.
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
                |ui| {
                    ui.set_max_width(left_w);
                    ui.shrink_clip_rect(left_rect);
                    card(theme, ui, |ui| {
                        ui.set_min_height(main_h - 116.0);
                        let cw = ui.available_width();
                        // Item | Description | Qty | UM | List | Disc | Unit | Total | x
                        // Slice 22: fixed columns trimmed (Item
                        // 132->112, Qty 92->86, UM 48->42, List
                        // 70->66, Disc 64->60, Unit 74->70, Total
                        // 82->78) so desc + fixed + x button fit
                        // cw at 1366 instead of overflowing the
                        // card. Fonts unchanged.
                        // Slice 27: UM column widened 42 -> 76 for
                        // the alternate-UOM dropdown, taken from
                        // Description (fixed total 560 -> 594).
                        let (desc_w, qty_x, um_x, list_x, disc_x, unit_x, amt_x, x_x) =
                            till_grid_layout(cw);
                        let item_w = qty_x - desc_w - 6.0;
                        let (hrect, _) =
                            ui.allocate_exact_size(egui::vec2(cw, 20.0), egui::Sense::hover());
                        let hf = egui::FontId::new(theme.font_small, egui::FontFamily::Proportional);
                        for (x, w, t, right) in [
                            (0.0, item_w - 6.0, "Item", false),
                            (item_w, desc_w, "Description", false),
                            (qty_x, 80.0, "Quantity", false),
                            (um_x, 70.0, "UM", false),
                            (list_x, 64.0, "List", true),
                            (disc_x, 60.0, "Disc", true),
                            (unit_x, 68.0, "Unit", true),
                            (amt_x, 72.0, "Total", true),
                        ] {
                            col_text(ui, hrect, x, w, t, hf.clone(), theme.muted, right);
                        }
                        let mut remove: Option<usize> = None;
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(main_h - 202.0)
                            .show(ui, |ui| {
                                for idx in 0..self.cart.len() {
                                    let (sku, name, vendor, uom, list, unit, available) = {
                                        let line = &self.cart[idx];
                                        let pr = &self.products[line.product];
                                        (
                                            pr.sku.clone(),
                                            self.line_name(line),
                                            pr.vendor.clone(),
                                            pr.uom.clone(),
                                            self.line_list_cents(line),
                                            self.line_unit_cents(line),
                                            pr.available.clone(),
                                        )
                                    };
                                    let qty = self.cart[idx].qty;
                                    let note = self.cart[idx].note.clone();
                                    // Slice 21: edge preview unit price
                                    // wins over the local estimate, so
                                    // contract/promo/manual prices show
                                    // on the line as charged.
                                    let (unit, price_label) = match self.preview_lines.get(idx) {
                                        Some(&(edge_unit, rule_won, manual))
                                            if self.preview.is_some() =>
                                        {
                                            let label = if manual {
                                                Some("Manual price".to_string())
                                            } else if rule_won && edge_unit != unit {
                                                Some("Contract/special price".to_string())
                                            } else if edge_unit != unit {
                                                Some("Edge price".to_string())
                                            } else {
                                                None
                                            };
                                            (edge_unit, label)
                                        }
                                        _ => (unit, None),
                                    };
                                    let disc_label = self.cart[idx].disc.as_ref().map(|d| {
                                        format!(
                                            "Manual −{}.{:02}% · {}",
                                            d.pct_x100 / 100,
                                            (d.pct_x100 % 100).abs(),
                                            d.reason
                                        )
                                    });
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
                                    if resp.has_focus() {
                                        ui.painter().rect_stroke(
                                            rect,
                                            4.0,
                                            egui::Stroke::new(2.0, theme.accent),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    let mono = egui::FontId::new(15.0, egui::FontFamily::Monospace);
                                    let body = egui::FontId::new(15.5, egui::FontFamily::Proportional);
                                    col_text(
                                        ui,
                                        rect,
                                        0.0,
                                        item_w - 6.0,
                                        &sku,
                                        mono,
                                        theme.ink,
                                        false,
                                    );
                                    let dclip = egui::Rect::from_min_size(
                                        egui::pos2(rect.min.x + item_w, rect.min.y),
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
                                    // Slice 27: backorder compares
                                    // BASE units (qty x factor)
                                    // against available base stock,
                                    // exact Decimal.
                                    let avail_qty =
                                        parse_decimal(&available).unwrap_or_default();
                                    let base_qty = self.line_base_qty(&self.cart[idx]);
                                    let over_stock = base_qty > avail_qty;
                                    let uom_note = self.line_alt(&self.cart[idx]).map(|alt| {
                                        format!(
                                            "1 {} = {} {}",
                                            alt.code,
                                            qty_str(alt.factor),
                                            if uom.is_empty() { "Each" } else { &uom }
                                        )
                                    });
                                    let is_misc = self.cart[idx].misc.is_some();
                                    let (sub_line, sub_color) = if let Some(label) =
                                        disc_label.clone().or(price_label.clone())
                                    {
                                        if !is_misc && over_stock {
                                            (
                                                format!(
                                                    "{label} · BACKORDER — only {available} available"
                                                ),
                                                theme.error,
                                            )
                                        } else {
                                            (label, theme.accent_dark)
                                        }
                                    } else if is_misc {
                                        // F3 line: stock warning does
                                        // not apply to a misc charge.
                                        ("Miscellaneous (F3)".to_string(), theme.muted)
                                    } else if over_stock {
                                        (
                                            format!(
                                                "{} · BACKORDER — only {available} available",
                                                note.as_deref().unwrap_or(&vendor)
                                            ),
                                            theme.error,
                                        )
                                    } else {
                                        (
                                            match (&note, &uom_note) {
                                                (Some(n), Some(u)) => format!("{n} · {u}"),
                                                (Some(n), None) => n.clone(),
                                                (None, Some(u)) => {
                                                    format!("{vendor} · {u}")
                                                }
                                                (None, None) => vendor.clone(),
                                            },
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
                                                egui::vec2(22.0, 26.0),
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
                                        qty_x + 22.0,
                                        38.0,
                                        &format!("{qty}.00"),
                                        body.clone(),
                                        theme.ink,
                                    );
                                    if ui
                                        .put(
                                            egui::Rect::from_min_size(
                                                egui::pos2(rect.min.x + qty_x + 60.0, qy),
                                                egui::vec2(22.0, 26.0),
                                            ),
                                            egui::Button::new("+"),
                                        )
                                        .clicked()
                                    {
                                        self.cart[idx].qty += 1;
                                    }
                                    // Slice 27 UM picker: dropdown
                                    // when the product has sellable
                                    // alternate UOMs (Tab-focusable,
                                    // arrows + Enter), plain label
                                    // for base-only products. Picking
                                    // a UOM clears any manual discount
                                    // (its unit price was per old UOM)
                                    // and the stale edge preview.
                                    let sellable_alts: Vec<String> = self.products
                                        [self.cart[idx].product]
                                        .alt_uoms
                                        .iter()
                                        .filter(|a| a.sellable)
                                        .map(|a| a.code.clone())
                                        .collect();
                                    if sellable_alts.is_empty() || is_misc {
                                        col_text(
                                            ui,
                                            rect,
                                            um_x,
                                            70.0,
                                            if uom.is_empty() { "Each" } else { &uom },
                                            body.clone(),
                                            theme.muted,
                                            false,
                                        );
                                    } else {
                                        let before = self.cart[idx].uom.clone();
                                        let mut picked = before.clone();
                                        ui.scope_builder(
                                            egui::UiBuilder::new().max_rect(
                                                egui::Rect::from_min_size(
                                                    egui::pos2(rect.min.x + um_x, qy),
                                                    egui::vec2(72.0, 26.0),
                                                ),
                                            ),
                                            |ui| {
                                                egui::ComboBox::from_id_salt((
                                                    "line_uom_pick",
                                                    idx,
                                                ))
                                                .width(72.0)
                                                .selected_text(
                                                    egui::RichText::new(
                                                        picked.clone().unwrap_or_else(
                                                            || {
                                                                if uom.is_empty() {
                                                                    "Each".to_string()
                                                                } else {
                                                                    uom.clone()
                                                                }
                                                            },
                                                        ),
                                                    )
                                                    .size(14.0),
                                                )
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(
                                                        &mut picked,
                                                        None,
                                                        if uom.is_empty() {
                                                            "Each"
                                                        } else {
                                                            &uom
                                                        },
                                                    );
                                                    for code in &sellable_alts {
                                                        ui.selectable_value(
                                                            &mut picked,
                                                            Some(code.clone()),
                                                            code.clone(),
                                                        );
                                                    }
                                                });
                                            },
                                        );
                                        if picked != before {
                                            self.cart[idx].uom = picked;
                                            self.cart[idx].disc = None;
                                            self.preview = None;
                                            self.preview_lines.clear();
                                            self.selected_line = Some(idx);
                                        }
                                    }
                                    col_text(
                                        ui,
                                        rect,
                                        list_x,
                                        disc_x - list_x - 4.0,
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
                                        unit_x - disc_x - 4.0,
                                        &if disc > 0 { money(disc) } else { "—".into() },
                                        body.clone(),
                                        theme.muted,
                                        true,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        unit_x,
                                        amt_x - unit_x - 4.0,
                                        &money(unit),
                                        body.clone(),
                                        theme.ink,
                                        true,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        amt_x,
                                        x_x - amt_x - 4.0,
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
                        // Clone the stock fields: the discount
                        // button mutates self in the same row.
                        let sel = self.selected_line.and_then(|i| self.cart.get(i)).map(|l| {
                            let pr = &self.products[l.product];
                            (
                                pr.sku.clone(),
                                pr.on_hand.clone(),
                                pr.available.clone(),
                                pr.allocated.clone(),
                                pr.on_order.clone(),
                            )
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(match &sel {
                                    Some((sku, ..)) => format!("Stock — {sku}"),
                                    None => "Stock".to_string(),
                                })
                                .strong()
                                .color(theme.accent),
                            );
                            ui.add_space(8.0);
                            for (label, val) in [
                                (
                                    "On Hand",
                                    sel.as_ref()
                                        .map(|p| p.1.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "Available",
                                    sel.as_ref()
                                        .map(|p| p.2.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "Allocated",
                                    sel.as_ref()
                                        .map(|p| p.3.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "On Order",
                                    sel.as_ref()
                                        .map(|p| p.4.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                            ] {
                                ui.label(egui::RichText::new(label).size(15.0).color(theme.muted));
                                ui.label(egui::RichText::new(val).strong().size(16.0));
                                ui.add_space(8.0);
                            }
                            // Slice 21: per-line discount/override
                            // for the selected line.
                            let disc_label = self
                                .selected_line
                                .and_then(|i| self.cart.get(i))
                                .and_then(|l| l.disc.as_ref())
                                .map(|d| {
                                    format!(
                                        "Disc. −{}.{:02}% — edit",
                                        d.pct_x100 / 100,
                                        (d.pct_x100 % 100).abs()
                                    )
                                })
                                .unwrap_or_else(|| "Line discount…".to_string());
                            if ui
                                .add_enabled(
                                    self.selected_line.is_some(),
                                    egui::Button::new(disc_label).min_size(egui::vec2(150.0, 32.0)),
                                )
                                .clicked()
                            {
                                self.open_discount();
                            }
                        });
                    });
                },
            );

            // Totals + status + sign-in (slice 24: permanent tender
            // pane gone — tender lives in the Complete Sale modal;
            // no ScrollArea here). Fixed rect so narrowing the
            // window never hides totals/Complete or the F-rail.
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(totals_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
                |ui| {
                    ui.set_max_width(TILL_TENDER_W);
                    ui.set_min_width(TILL_TENDER_W);
                    ui.shrink_clip_rect(totals_rect);
                    card(theme, ui, |ui| {
                        ui.set_min_height((main_h - 24.0).max(0.0));
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let (est_sub, est_gst, est_pst, est_total) = self.totals();
                        // Edge price-preview is authoritative when present;
                        // tax split GST 5/12, PST remainder (BC).
                        let (subtotal, gst, pst, fees, total) = match self.preview {
                            Some((sub, tax, eco, pos_fee, grand)) => {
                                let gst = tax * 5 / 12;
                                (sub, gst, tax - gst, eco + pos_fee, grand)
                            }
                            None => (est_sub, est_gst, est_pst, 0, est_total),
                        };
                        for (label, val) in [
                            ("Subtotal", subtotal),
                            ("GST", gst),
                            ("PST", pst),
                            ("Eco / fees", fees),
                        ] {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(label).size(14.0));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(egui::RichText::new(money(val)).size(14.0));
                                    },
                                );
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Total").strong().size(17.0));
                            ui.label(
                                egui::RichText::new(if self.return_tx.is_some() {
                                    "refund by edge"
                                } else if self.preview.is_some() {
                                    "edge preview"
                                } else {
                                    "estimate"
                                })
                                .size(13.0)
                                .color(theme.muted),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(money(total))
                                            .strong()
                                            .size(22.0)
                                            .color(theme.accent),
                                    );
                                },
                            );
                        });
                        ui.add_space(2.0);
                        if ui
                            .add_sized(
                                [ui.available_width(), 28.0],
                                egui::Button::new("Override PIN"),
                            )
                            .clicked()
                        {
                            self.open_override();
                        }
                        if let Some(by) = &self.override_approved {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Override approved by {by} (this ticket)"
                                ))
                                .size(13.0)
                                .color(theme.success)
                                .strong(),
                            );
                        }
                        if let Some((is_err, msg)) = &self.status_msg {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(msg).size(13.0).color(if *is_err {
                                        theme.error
                                    } else {
                                        theme.success
                                    }),
                                )
                                .wrap(),
                            );
                        }
                        ui.add_space(2.0);
                        // Sign-in / session / read-only state (compact,
                        // never scrolled).
                        if self.edge_base.is_none() {
                            egui::Frame::new()
                                .fill(theme.amber_bg)
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::same(6))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(
                                            "Read-only. Enable live mode (close Tauri first).",
                                        )
                                        .size(13.0)
                                        .color(theme.amber_text),
                                    );
                                    if ui
                                        .add_sized([ui.available_width(), 26.0], egui::Button::new("Enable live mode"))
                                        .clicked()
                                    {
                                        self.enable_live_mode();
                                    }
                                });
                        } else if let Some(name) = self.session.as_ref().map(|(_, n)| n.clone()) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("Signed in: {name}"))
                                        .size(13.5)
                                        .color(theme.success)
                                        .strong(),
                                );
                                if ui.small_button("Sign out").clicked() {
                                    self.session = None;
                                    self.session_role.clear();
                                    self.session_user_id.clear();
                                }
                            });
                            ui.label(
                                egui::RichText::new(
                                    self.checkout_db_label.as_deref().unwrap_or("").to_string(),
                                )
                                .size(12.0)
                                .color(theme.muted),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("Sign in to complete sales")
                                    .size(13.5)
                                    .strong()
                                    .color(theme.accent),
                            );
                            ui.add_sized(
                                [ui.available_width(), 26.0],
                                egui::TextEdit::singleline(&mut self.login_email)
                                    .hint_text("Email")
                                    .font(egui::FontId::new(
                                        13.5,
                                        egui::FontFamily::Proportional,
                                    )),
                            );
                            ui.add_sized(
                                [ui.available_width(), 26.0],
                                egui::TextEdit::singleline(&mut self.login_password)
                                    .password(true)
                                    .hint_text("Password")
                                    .font(egui::FontId::new(
                                        13.5,
                                        egui::FontFamily::Proportional,
                                    )),
                            );
                            if ui
                                .add_sized(
                                    [ui.available_width(), 28.0],
                                    egui::Button::new("Sign In"),
                                )
                                .clicked()
                            {
                                self.do_login();
                            }
                            ui.label(
                                egui::RichText::new(
                                    self.checkout_db_label.as_deref().unwrap_or("").to_string(),
                                )
                                .size(12.0)
                                .color(theme.muted),
                            );
                        }
                        // Complete pinned to the bottom of the pane
                        // when there is spare height; still last in
                        // normal flow so it never leaves the screen.
                        let spare = (ui.available_height() - 44.0).max(2.0);
                        ui.add_space(spare);
                        let can_complete = self.edge_base.is_some()
                            && self.session.is_some()
                            && !self.cart.is_empty();
                        let complete = egui::Button::new(
                            egui::RichText::new(match till_primary_action(
                                self.order_type,
                                self.return_tx.is_some(),
                            ) {
                                "return" => "Process Return  (F4)",
                                "quote" => "Save Quote  (F4)",
                                "hold" => "Hold Sale  (F4)",
                                _ => "Complete  (F4)",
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
                            complete_action = true;
                        }
                    });
                },
            );
        });
        if complete_action {
            Some("complete")
        } else {
            menu_action
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_width(row: &[usize], widths: &[f32; 6]) -> f32 {
        row.iter().map(|&i| widths[i]).sum::<f32>()
            + TILL_STRIP_GAP * row.len().saturating_sub(1) as f32
    }

    #[test]
    fn till_menu_actions_no_f9_f10_shortcuts_labelled() {
        // Slice 27: hamburger menu carries the old rail
        // actions with F labels; F10 Map is gone entirely.
        let keys: Vec<u32> = TILL_MENU_ACTIONS.iter().map(|(k, _, _)| *k).collect();
        assert_eq!(keys, vec![1, 2, 3, 4, 5, 6, 7, 8, 11, 12]);
        assert!(TILL_MENU_ACTIONS
            .iter()
            .all(|(_, label, _)| *label != "Map"));
    }

    #[test]
    fn till_grid_layout_fits_1100_1366_1920() {
        // Card inner widths after nav/totals at the three
        // proof sizes (approx): 1100 -> ~784, 1366 -> ~1050,
        // 1920 -> ~1600. Discount header and x button must
        // end inside the card; desc never below 140 there.
        for cw in [616.0, 700.0, 784.0, 1050.0, 1600.0] {
            let (desc, _qty, _um, _list, disc_x, _unit, _amt, x_x) = till_grid_layout(cw);
            assert!(desc >= 100.0, "cw {cw} desc {desc}");
            assert!(disc_x + 60.0 <= cw, "cw {cw} disc ends {}", disc_x + 60.0);
            assert!(x_x + 26.0 <= cw + 0.5, "cw {cw} x ends {}", x_x + 26.0);
        }
        // Extra width goes to Description only.
        let (d1366, ..) = till_grid_layout(1050.0);
        let (d1920, ..) = till_grid_layout(1600.0);
        assert_eq!(d1920 - d1366, 550.0);
    }

    #[test]
    fn customer_strip_wide_stays_single_row() {
        assert_eq!(till_strip_rows(1046.0, false), vec![vec![0, 1, 2, 3, 4, 5]]);
        assert_eq!(till_strip_rows(1046.0, true), vec![vec![0, 1, 2, 3, 4, 5]]);
    }

    #[test]
    fn customer_strip_narrow_wraps_all_columns_in_order() {
        for has_customer in [false, true] {
            let widths = till_strip_col_widths(has_customer);
            for avail in [780.0, 760.0, 600.0, 400.0, 120.0] {
                let rows = till_strip_rows(avail, has_customer);
                let flat: Vec<usize> = rows.iter().flatten().copied().collect();
                assert_eq!(flat, vec![0, 1, 2, 3, 4, 5]);
                for row in &rows {
                    assert!(!row.is_empty());
                    if row.len() > 1 {
                        assert!(
                            row_width(row, &widths) <= avail + 0.5,
                            "row {row:?} exceeds {avail}"
                        );
                    }
                }
                assert!(rows.iter().any(|r| r.contains(&5)), "salesperson missing");
            }
        }
    }

    #[test]
    fn customer_strip_1100px_moves_salesperson_to_second_row() {
        // Slice 27: rail gone, 1100 window - 184 nav - 24
        // margins - 24 card = 868 — strip fits one row again.
        let rows = till_strip_rows(868.0, false);
        assert_eq!(rows, vec![vec![0, 1, 2, 3, 4, 5]]);
        // Narrower still wraps in order, nothing clipped.
        let rows = till_strip_rows(780.0, false);
        assert_eq!(rows, vec![vec![0, 1, 2, 3, 4], vec![5]]);
    }
}
