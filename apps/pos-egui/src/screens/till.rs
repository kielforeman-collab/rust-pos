//! till screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    pub(crate) fn till(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.colour_history_open {
            let mut open = true;
            let mut pick: Option<(String, String)> = None;
            egui::Window::new("Colour history")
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
            if !open {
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
            Some(3) => self.misc_open = true,
            Some(10) => self.open_map(),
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
                    // Slice 20: Sale / Quote / Hold routes the
                    // primary action (Complete button + F4).
                    egui::ComboBox::from_id_salt("order_type")
                        .width(110.0)
                        .height(34.0)
                        .selected_text(egui::RichText::new(ORDER_TYPES[self.order_type]).size(15.0))
                        .show_ui(ui, |ui| {
                            for (i, name) in ORDER_TYPES.iter().enumerate() {
                                ui.selectable_value(&mut self.order_type, i, *name);
                            }
                        });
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
                            [205.0, 34.0],
                            egui::Label::new(egui::RichText::new(who).strong()),
                        );
                        if self.till_customer.is_some() && ui.button("Clear").clicked() {
                            self.till_customer = None;
                            self.price_level = 0;
                            self.job_pick = None;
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
                    // Slice 21: when the attached customer has
                    // jobs on file, pick the real job (job_id
                    // rides the sale, so job contract pricing
                    // applies); otherwise free-text temp job.
                    let cust_id = self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|c| c.id.clone());
                    if let Some(cid) = &cust_id {
                        let stale = self
                            .job_cache
                            .as_ref()
                            .map(|(id, _)| id != cid)
                            .unwrap_or(true);
                        if stale {
                            let jobs = load_customer_jobs(&self.view_db_path(), cid);
                            self.job_cache = Some((cid.clone(), jobs));
                        }
                    }
                    let jobs: Vec<(String, String)> = match (&cust_id, &self.job_cache) {
                        (Some(cid), Some((id, jobs))) if id == cid => jobs.clone(),
                        _ => Vec::new(),
                    };
                    if jobs.is_empty() {
                        ui.add_sized(
                            [155.0, 34.0],
                            egui::TextEdit::singleline(&mut self.job_name)
                                .hint_text("Temp - for this order only"),
                        );
                    } else {
                        let current = self
                            .job_pick
                            .as_ref()
                            .and_then(|pick| {
                                jobs.iter()
                                    .find(|(id, _)| id == pick)
                                    .map(|(_, l)| l.clone())
                            })
                            .unwrap_or_else(|| "No job / temp".to_string());
                        egui::ComboBox::from_id_salt("till_job")
                            .width(155.0)
                            .height(34.0)
                            .selected_text(egui::RichText::new(current).size(15.0))
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(self.job_pick.is_none(), "No job / temp")
                                    .clicked()
                                {
                                    self.job_pick = None;
                                    self.job_name.clear();
                                }
                                for (id, label) in &jobs {
                                    if ui
                                        .selectable_label(
                                            self.job_pick.as_deref() == Some(id.as_str()),
                                            label,
                                        )
                                        .clicked()
                                    {
                                        self.job_pick = Some(id.clone());
                                        self.job_name = label.clone();
                                    }
                                }
                            });
                    }
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Purchase Order")
                            .size(15.0)
                            .color(theme.muted),
                    );
                    ui.add_sized(
                        [100.0, 30.0],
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
                        .width(128.0)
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
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Salesperson")
                            .size(15.0)
                            .color(theme.muted),
                    );
                    // Slice 20: real reps from salespeople; the
                    // default sends no salesperson_id and the edge
                    // falls back to the cashier's linked rep.
                    let current = self
                        .salesperson_pick
                        .and_then(|i| self.salespeople.get(i))
                        .map(|(_, label)| label.clone())
                        .unwrap_or_else(|| "Cashier (default)".to_string());
                    egui::ComboBox::from_id_salt("salesperson")
                        .width(160.0)
                        .height(34.0)
                        .selected_text(egui::RichText::new(current).size(15.0))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    self.salesperson_pick.is_none(),
                                    "Cashier (default)",
                                )
                                .clicked()
                            {
                                self.salesperson_pick = None;
                            }
                            for (i, (_, label)) in self.salespeople.iter().enumerate() {
                                if ui
                                    .selectable_label(self.salesperson_pick == Some(i), label)
                                    .clicked()
                                {
                                    self.salesperson_pick = Some(i);
                                }
                            }
                            if self.salespeople.is_empty() {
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
                                "Balance owing {} · OVERDUE (31+ days) {} · {open} open charge(s) — AR ledger",
                                money(balance),
                                money(overdue)
                            ),
                            theme.error,
                        )
                    } else if balance > 0 {
                        (
                            format!(
                                "Balance owing {} · nothing overdue · {open} open charge(s) — AR ledger",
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
                ui.add_sized(
                    [ui.available_width() - 300.0, 36.0],
                    egui::TextEdit::singleline(&mut self.till_search)
                        .id(egui::Id::new("till_search"))
                        .hint_text("SKU, UPC, product, colour or customer…")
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
                    let cust_n = if q.len() >= 2 {
                        self.customers
                            .iter()
                            .filter(|c| c.search_text.contains(&q))
                            .take(3)
                            .count()
                    } else {
                        0
                    };
                    let panel_h = if q.len() < 2 {
                        28.0
                    } else {
                        38.0
                            + 30.0
                            + (self.colour_hits.len().max(1) as f32) * 36.0
                            + cust_n as f32 * 32.0
                            + if self.pending_colour.is_some() {
                                118.0
                            } else {
                                0.0
                            }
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
                                                misc: None,
                                                disc: None,
                                            });
                                            self.selected_line = Some(self.cart.len() - 1);
                                        }
                                        self.till_search.clear();
                                        if let Some(pc) = self.pending_colour.take() {
                                            self.attach_pending_colour(pc);
                                        }
                                    }
                                }
                            });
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
            // Slice 22: exact width budget. The old
            // `- 252 - 92 - 68` left_w was fiction: the grid/stock
            // content's minimum width expanded the left allocation
            // past it and pushed the F-key rail off the right edge
            // at 1366 (only a sliver of each F button visible).
            // Now: tender 252 + rail 104 + two 8px gaps are
            // reserved first, and the grid columns + stock row
            // below are sized to fit inside what remains.
            ui.spacing_mut().item_spacing.x = 8.0;
            let left_w = ui.available_width() - 252.0 - 104.0 - 16.0;
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, main_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    // Hard cap: content minimum width must never
                    // expand this allocation past the budget
                    // (that is what pushed the rail off-screen).
                    ui.set_max_width(left_w);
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
                        let desc_w = (cw - 560.0).max(140.0);
                        let qty_x = 112.0 + desc_w + 6.0;
                        let um_x = qty_x + 86.0;
                        let list_x = um_x + 42.0;
                        let disc_x = list_x + 70.0;
                        let unit_x = disc_x + 66.0;
                        let amt_x = unit_x + 74.0;
                        let x_x = amt_x + 78.0;
                        let (hrect, _) =
                            ui.allocate_exact_size(egui::vec2(cw, 20.0), egui::Sense::hover());
                        let hf =
                            egui::FontId::new(theme.font_small, egui::FontFamily::Proportional);
                        for (x, w, t, right) in [
                            (0.0, 106.0, "Item", false),
                            (112.0, desc_w, "Description", false),
                            (qty_x, 80.0, "Quantity", false),
                            (um_x, 36.0, "UM", false),
                            (list_x, 64.0, "List Price", true),
                            (disc_x, 60.0, "Discount", true),
                            (unit_x, 68.0, "Unit Price", true),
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
                                    let (unit, price_label) =
                                        match self.preview_lines.get(idx) {
                                            Some(&(edge_unit, rule_won, manual))
                                                if self.preview.is_some() =>
                                            {
                                                let label = if manual {
                                                    Some("Manual price".to_string())
                                                } else if rule_won && edge_unit != unit {
                                                    Some(
                                                        "Contract/special price".to_string(),
                                                    )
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
                                    let mono = egui::FontId::new(15.0, egui::FontFamily::Monospace);
                                    let body =
                                        egui::FontId::new(15.5, egui::FontFamily::Proportional);
                                    col_text(ui, rect, 0.0, 106.0, &sku, mono, theme.ink, false);
                                    let dclip = egui::Rect::from_min_size(
                                        egui::pos2(rect.min.x + 112.0, rect.min.y),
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
                                    let is_misc = self.cart[idx].misc.is_some();
                                    let (sub_line, sub_color) = if let Some(label) =
                                        disc_label.clone().or(price_label.clone())
                                    {
                                        if !is_misc && qty > avail_qty {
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
                                        (
                                            "Miscellaneous (F3)".to_string(),
                                            theme.muted,
                                        )
                                    } else if qty > avail_qty {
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
                                    col_text(
                                        ui,
                                        rect,
                                        um_x,
                                        36.0,
                                        if uom.is_empty() { "Each" } else { &uom },
                                        body.clone(),
                                        theme.muted,
                                        false,
                                    );
                                    col_text(
                                        ui,
                                        rect,
                                        list_x,
                                        64.0,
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
                                        72.0,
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
                        let sel = self
                            .selected_line
                            .and_then(|i| self.cart.get(i))
                            .map(|l| {
                                let pr = &self.products[l.product];
                                (
                                    pr.sku.clone(),
                                    pr.on_hand.clone(),
                                    pr.available.clone(),
                                    pr.allocated.clone(),
                                    pr.on_order.clone(),
                                )
                            });
                        ui.horizontal(|ui| {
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
                                    sel.as_ref().map(|p| p.1.clone()).unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "Available",
                                    sel.as_ref().map(|p| p.2.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "Allocated",
                                    sel.as_ref().map(|p| p.3.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "On Order",
                                    sel.as_ref().map(|p| p.4.clone())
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

            // Totals + tender (bottom-right placement)
            ui.allocate_ui_with_layout(
                egui::vec2(252.0, main_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_max_width(252.0);
                    ui.set_min_width(252.0);
                    card(theme, ui, |ui| {
                        // Slice 21 tender layout: totals, payment
                        // and cash denominations are PINNED (never
                        // in a scroll area — slice 20 left the
                        // denominations below the fold of the
                        // tender card's internal scroll at
                        // 1366x768). Only split-tender rows and
                        // sign-in scroll, in the space left above
                        // the pinned Complete button.
                        ui.set_min_height(main_h - 24.0);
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
                        // Slice 21 compact totals: GST+PST share
                        // a row so denominations fit pinned.
                        // One compact row (card widened to 252):
                        // subtotal + GST in the label, PST value.
                        let rows = vec![(
                            format!(
                                "Sub {} · GST {} · PST{}",
                                money(subtotal),
                                money(gst),
                                if fees != 0 {
                                    format!(" · eco {}", money(fees))
                                } else {
                                    String::new()
                                }
                            ),
                            pst,
                        )];
                        for (label, val) in rows {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&label).size(14.0));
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
                                            .size(24.0)
                                            .color(theme.accent),
                                    );
                                },
                            );
                        });
                        if !self.split_on {
                        ui.horizontal(|ui| {
                            for (i, label) in ["Cash", "Card", "Charge"].iter().enumerate() {
                                let btn =
                                    egui::Button::new(*label).fill(if self.tender_kind == i {
                                        theme.accent
                                    } else {
                                        theme.panel
                                    });
                                if ui.add_sized([72.0, 30.0], btn).clicked() {
                                    self.tender_kind = i;
                                }
                            }
                        });
                        if self.tender_kind == 0 && !self.split_on {
                            ui.horizontal(|ui| {
                                ui.label("Tendered $");
                                ui.add_sized(
                                    [100.0, 30.0],
                                    egui::TextEdit::singleline(&mut self.cash_text)
                                        .hint_text("0.00"),
                                );
                            });
                            // Slice 20 denominations grid (2x3,
                            // fits the tender card at 1366):
                            // $5/$10/$20, then $50/$100/Exact.
                            for row in [0usize, 3] {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for (label, cents) in
                                        CASH_DENOMS.iter().skip(row).take(3)
                                    {
                                        if ui
                                            .add_sized(
                                                [68.0, 28.0],
                                                egui::Button::new(*label),
                                            )
                                            .clicked()
                                        {
                                            self.cash_text =
                                                format!("{}.00", cents / 100);
                                        }
                                    }
                                    if row == 3
                                        && ui
                                            .add_sized(
                                                [68.0, 28.0],
                                                egui::Button::new("Exact"),
                                            )
                                            .clicked()
                                    {
                                        self.cash_text = format!(
                                            "{}.{:02}",
                                            total / 100,
                                            (total % 100).abs()
                                        );
                                    }
                                });
                            }
                            let tendered = parse_cents(&self.cash_text);
                            if tendered > 0 && tendered < total {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} still due",
                                        money(total - tendered)
                                    ))
                                    .size(15.0)
                                    .color(theme.error),
                                );
                            } else if tendered > total {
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
                        // Extras scroll: split rows, override,
                        // sign-in. Height = what is left above
                        // Complete (42) + status line reserve.
                        let extras_h = (ui.available_height() - 56.0).max(24.0);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(extras_h)
                            .show(ui, |ui| {
                        if let Some((is_err, msg)) = &self.status_msg {
                            ui.label(egui::RichText::new(msg).size(15.0).color(if *is_err {
                                theme.error
                            } else {
                                theme.success
                            }));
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
                                    let base = self.tender_base_cents();
                                    if let Some(first) = self.split_rows.first_mut() {
                                        let rem = (base - others).max(0);
                                        first.amount_text = format!("{}.{:02}", rem / 100, rem % 100);
                                    }
                                }
                            });
                            let rows: Vec<(usize, i64)> = self.split_rows.iter()
                                .map(|r| (r.kind, parse_cents(&r.amount_text))).collect();
                            match split_tender_check(&rows, self.tender_base_cents()) {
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
                        ui.add_space(4.0);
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
                            complete_clicked = true;
                        }
                    });
                },
            );

            // F-key rail (right, legacy counter). Slice 22:
            // 104 wide with 6px button padding — at 92 with the
            // theme's 12px padding, "F11 Deposit" / "F4 Complete"
            // clipped even when the rail was on-screen.
            ui.allocate_ui_with_layout(
                egui::vec2(104.0, main_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_max_width(104.0);
                    ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
                    // 11 buttons: pitch must stay <=33 or
                    // F11/F12 fall below the fold at 768.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.spacing_mut().interact_size.y = 22.0;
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
                                .min_size(egui::vec2(104.0, 22.0));
                        if ui.add_sized([104.0, 22.0], btn).clicked() {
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
                                3 => rail_msg = Some("misc".into()),
                                10 => rail_msg = Some("map".into()),
                                n => {
                                    rail_msg = Some(format!("F{n} is not wired in this slice yet."))
                                }
                            }
                        }
                        ui.add_space(2.0);
                    }
                },
            );
        });
        if complete_clicked {
            self.primary_action();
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
            } else if msg == "misc" {
                self.misc_open = true;
            } else if msg == "map" {
                self.open_map();
            } else if msg == "search" {
                ui.ctx()
                    .memory_mut(|m| m.request_focus(egui::Id::new("till_search")));
            } else {
                self.status_msg = Some((false, msg));
            }
        }
    }
}
