//! Till scan/search bar, inline results, and colour-first pending banner.

use crate::*;

impl App {
    pub(super) fn till_search_and_colour(&mut self, ui: &mut egui::Ui, theme: Theme) {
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
    }
}
