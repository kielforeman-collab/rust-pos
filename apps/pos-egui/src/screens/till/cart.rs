//! Till holds/quotes/returns bar and cart grid pane.

use super::till_grid_layout;
use crate::*;

impl App {
    pub(super) fn till_holds_bar(&mut self, ui: &mut egui::Ui, theme: Theme) {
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
    }

    pub(super) fn till_cart_pane(&mut self, ui: &mut egui::Ui, theme: Theme, main_h: f32) {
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
            let (desc_w, qty_x, um_x, list_x, disc_x, unit_x, amt_x, x_x) = till_grid_layout(cw);
            let item_w = qty_x - desc_w - 6.0;
            let (hrect, _) = ui.allocate_exact_size(egui::vec2(cw, 20.0), egui::Sense::hover());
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
                            Some(&(edge_unit, rule_won, manual)) if self.preview.is_some() => {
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
                        col_text(ui, rect, 0.0, item_w - 6.0, &sku, mono, theme.ink, false);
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
                        let avail_qty = parse_decimal(&available).unwrap_or_default();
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
                        let (sub_line, sub_color) =
                            if let Some(label) = disc_label.clone().or(price_label.clone()) {
                                if !is_misc && over_stock {
                                    (
                                        format!("{label} · BACKORDER — only {available} available"),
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
                        let sellable_alts: Vec<String> = self.products[self.cart[idx].product]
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
                                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                                    egui::pos2(rect.min.x + um_x, qy),
                                    egui::vec2(72.0, 26.0),
                                )),
                                |ui| {
                                    egui::ComboBox::from_id_salt(("line_uom_pick", idx))
                                        .width(72.0)
                                        .selected_text(
                                            egui::RichText::new(picked.clone().unwrap_or_else(
                                                || {
                                                    if uom.is_empty() {
                                                        "Each".to_string()
                                                    } else {
                                                        uom.clone()
                                                    }
                                                },
                                            ))
                                            .size(14.0),
                                        )
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut picked,
                                                None,
                                                if uom.is_empty() { "Each" } else { &uom },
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
    }
}
