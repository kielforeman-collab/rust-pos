//! inventory screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    pub(crate) fn save_product_edit(&mut self, di: usize) {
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
            Ok((status, _v)) if status == 200 || status == 201 => {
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

    /// Slice 14: load one item-record tab's real data. Edge tabs
    /// need sign-in (plain label otherwise); sales tabs read the
    /// local DB read-only.
    pub(crate) fn load_inv_tab(&mut self, di: usize) {
        let pr = self.products[di].clone();
        let mut lines: Vec<String> = Vec::new();
        match self.inv_tab {
            1 => {
                lines.push(format!("SKU {} · {}", pr.sku, pr.name));
                lines.push(format!(
                    "Vendor {} · Department {} · Type {}",
                    pr.vendor, pr.category, pr.product_type
                ));
                lines.push(format!(
                    "UPC {} · UOM {} · Colour {} · Size {} · Sheen {} · Base {}",
                    pr.upc, pr.uom, pr.color_name, pr.size_code, pr.sheen, pr.paint_base
                ));
                lines.push(format!(
                    "List {} · Cost {} · Average {} · MSRP {}",
                    money(pr.list_cents),
                    money(pr.cost_cents),
                    money(pr.avg_cost_cents),
                    money(pr.msrp_cents)
                ));
                match self.edge_auth("Loading product properties") {
                    Some((base, tok)) => {
                        match http_get(
                            &base,
                            &format!("/pos/inventory/products/{}", pr.id),
                            Some(&tok),
                        ) {
                            Ok((200, v)) => {
                                lines.push("Edge product record:".into());
                                lines.extend(flatten_json(&v, 40));
                            }
                            Ok((st, v)) => lines.push(edge_error(st, &v)),
                            Err(e) => lines.push(e),
                        }
                    }
                    None => lines
                        .push("Sign in (COPY/live) to load the full edge product record.".into()),
                }
            }
            2 | 3 => {
                lines.push(format!(
                    "On hand {} · Available {} · Allocated {} · On order {}",
                    pr.on_hand, pr.available, pr.allocated, pr.on_order
                ));
                match self.edge_auth("Loading stock balances") {
                    Some((base, tok)) => {
                        match http_get(&base, "/inventory/balances", Some(&tok)) {
                            Ok((200, v)) => {
                                let rows = v.as_array().cloned().unwrap_or_default();
                                let mut found = false;
                                for r in &rows {
                                    if r["product_id"].as_str() == Some(&pr.id) {
                                        found = true;
                                        lines.push(format!(
                                            "Balance: on hand {} · committed {} · on order {} · in transit {}",
                                            cell_text(&r["on_hand"]),
                                            cell_text(&r["committed"]),
                                            cell_text(&r["on_order"]),
                                            cell_text(&r["in_transit"])
                                        ));
                                    }
                                }
                                if !found {
                                    lines.push("No balance row for this store yet.".into());
                                }
                            }
                            Ok((st, v)) => lines.push(edge_error(st, &v)),
                            Err(e) => lines.push(e),
                        }
                        if self.inv_tab == 2 {
                            match http_get(&base, "/inventory/reorder-points", Some(&tok)) {
                                Ok((200, v)) => {
                                    let rows = v.as_array().cloned().unwrap_or_default();
                                    let mut found = false;
                                    for r in &rows {
                                        if r["product_id"].as_str() == Some(&pr.id) {
                                            found = true;
                                            self.reorder_min = cell_text(&r["min_qty"]);
                                            self.reorder_max = cell_text(&r["max_qty"]);
                                            self.reorder_qty = cell_text(&r["reorder_qty"]);
                                            lines.push(format!(
                                                "Reorder point: min {} · max {} · reorder qty {}",
                                                self.reorder_min,
                                                self.reorder_max,
                                                self.reorder_qty
                                            ));
                                        }
                                    }
                                    if !found {
                                        lines.push(
                                            "No reorder point set — enter min/max below and Save."
                                                .into(),
                                        );
                                    }
                                }
                                Ok((st, v)) => lines.push(edge_error(st, &v)),
                                Err(e) => lines.push(e),
                            }
                        }
                    }
                    None => lines.push("Sign in (COPY/live) for balances / reorder points.".into()),
                }
            }
            4 | 5 => {
                let path = self.view_db_path();
                match open_ro(&path) {
                    Some(conn) => {
                        if self.inv_tab == 4 {
                            let row = conn.query_row(
                                "SELECT COUNT(DISTINCT t.id), COALESCE(SUM(CAST(l.qty AS REAL)),0), \
                                 COALESCE(SUM(CAST(l.line_total AS REAL)),0), MAX(t.created_at) \
                                 FROM transaction_lines l JOIN transactions t ON t.id=l.transaction_id \
                                 WHERE l.product_id=?1",
                                [&pr.id],
                                |r| {
                                    Ok((
                                        r.get::<_, i64>(0)?,
                                        r.get::<_, f64>(1)?,
                                        r.get::<_, f64>(2)?,
                                        r.get::<_, Option<String>>(3)?,
                                    ))
                                },
                            );
                            match row {
                                Ok((n, qty, total, last)) => {
                                    lines.push(format!("Transactions containing this item: {n}"));
                                    lines.push(format!("Units sold (net of returns): {qty:.2}"));
                                    lines.push(format!("Line revenue total: ${total:.2}"));
                                    lines.push(format!(
                                        "Last sold: {}",
                                        last.unwrap_or_else(|| "never".into())
                                    ));
                                }
                                Err(e) => lines.push(format!("Sales summary unavailable: {e}")),
                            }
                        } else {
                            let mut stmt = match conn.prepare(
                                "SELECT t.doc_number, t.doc_type, t.created_at, l.qty, l.unit_price, l.line_total \
                                 FROM transaction_lines l JOIN transactions t ON t.id=l.transaction_id \
                                 WHERE l.product_id=?1 ORDER BY t.created_at DESC LIMIT 50",
                            ) {
                                Ok(st) => st,
                                Err(e) => {
                                    lines.push(format!("Sales detail unavailable: {e}"));
                                    self.inv_tab_lines = lines;
                                    return;
                                }
                            };
                            let rows = stmt.query_map([&pr.id], |r| {
                                Ok(format!(
                                    "{} · {} · {} · qty {} @ {} = {}",
                                    r.get::<_, String>(0)?,
                                    r.get::<_, String>(1)?,
                                    r.get::<_, String>(2)?,
                                    r.get::<_, String>(3)?,
                                    r.get::<_, String>(4)?,
                                    r.get::<_, String>(5)?
                                ))
                            });
                            match rows {
                                Ok(it) => {
                                    for r in it.flatten() {
                                        lines.push(r);
                                    }
                                    if lines.is_empty() {
                                        lines.push("No sales lines for this item yet.".into());
                                    }
                                }
                                Err(e) => lines.push(format!("Sales detail unavailable: {e}")),
                            }
                        }
                    }
                    None => lines.push("Local database not readable for sales history.".into()),
                }
            }
            6 => match self.edge_auth("Loading inventory history") {
                Some((base, tok)) => {
                    let path = format!("/inventory/history?product_id={}", pr.id);
                    match http_get(&base, &path, Some(&tok)) {
                        Ok((200, v)) => {
                            let moves = v["movements"].as_array().cloned().unwrap_or_default();
                            if moves.is_empty() {
                                lines.push("No ledger movements for this item yet.".into());
                            }
                            for m in moves.iter().rev().take(60) {
                                lines.push(format!(
                                    "{} · {} · qty {} · balance {} · {}",
                                    cell_text(&m["created_at"]),
                                    cell_text(&m["reason_type"]),
                                    cell_text(&m["qty_delta"]),
                                    cell_text(&m["running_balance"]),
                                    cell_text(&m["store_code"])
                                ));
                            }
                        }
                        Ok((st, v)) => lines.push(edge_error(st, &v)),
                        Err(e) => lines.push(e),
                    }
                }
                None => lines.push("Sign in (COPY/live) for ledger history.".into()),
            },
            _ => {}
        }
        self.inv_tab_lines = lines;
    }

    pub(crate) fn save_reorder_point(&mut self, di: usize) {
        let Some((base, tok)) = self.edge_auth("Saving reorder point") else {
            return;
        };
        let pr = self.products[di].clone();
        let body = serde_json::json!({
            "product_id": pr.id,
            "min_qty": self.reorder_min.trim(),
            "max_qty": self.reorder_max.trim(),
            "reorder_qty": self.reorder_qty.trim(),
        });
        match http_post(&base, "/inventory/reorder-points", &body, Some(&tok)) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((false, format!("Reorder point saved for {}.", pr.sku)));
                self.load_inv_tab(di);
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    /// Slice 27: save (create/update) one alternate UOM via
    /// the edge API. Exact decimal strings on the wire;
    /// validation mirrors the edge (validate_alt_uom).
    pub(crate) fn save_alt_uom(&mut self, di: usize) {
        let pr = self.products[di].clone();
        let (code, factor, list_price) = match validate_alt_uom(
            &self.alt_uom_code,
            &self.alt_uom_factor,
            &self.alt_uom_price,
            &pr.uom,
        ) {
            Ok(v) => v,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        let Some((base, tok)) = self.edge_auth("Saving alternate UOM") else {
            return;
        };
        let body = serde_json::json!({
            "uom_code": code,
            "to_base_factor": factor,
            "list_price": list_price,
            "is_sellable": self.alt_uom_sellable,
            "is_purchasable": self.alt_uom_purchasable,
        });
        match http_post(
            &base,
            &format!("/pos/inventory/products/{}/uoms", pr.id),
            &body,
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                // Refresh this product's rows from the response
                // list when present, else reload the catalog.
                if let Some(rows) = v["uoms"].as_array() {
                    self.products[di].alt_uoms = rows
                        .iter()
                        .filter_map(|r| {
                            Some(AltUom {
                                id: r["id"].as_str()?.to_string(),
                                code: r["uom_code"].as_str()?.to_string(),
                                factor: parse_decimal(r["to_base_factor"].as_str()?)?,
                                list_price: r["list_price"].as_str().and_then(parse_decimal),
                                sellable: r["is_sellable"].as_bool().unwrap_or(true),
                                purchasable: r["is_purchasable"].as_bool().unwrap_or(false),
                            })
                        })
                        .collect();
                } else {
                    self.reload_catalog();
                }
                self.alt_uom_code.clear();
                self.alt_uom_factor.clear();
                self.alt_uom_price.clear();
                self.status_msg = Some((
                    false,
                    format!("Alternate UOM saved for {} (audited).", pr.sku),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn delete_alt_uom(&mut self, di: usize, uom_id: &str, code: &str) {
        let pr = self.products[di].clone();
        let Some((base, tok)) = self.edge_auth("Deleting alternate UOM") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/inventory/products/{}/uoms/{uom_id}/delete", pr.id),
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((200 | 201, _)) => {
                self.products[di].alt_uoms.retain(|a| a.id != uom_id);
                // Cart lines in the deleted UOM fall back to base.
                for line in self.cart.iter_mut() {
                    if line.product == di
                        && line
                            .uom
                            .as_deref()
                            .is_some_and(|c| c.eq_ignore_ascii_case(code))
                    {
                        line.uom = None;
                        line.disc = None;
                    }
                }
                self.status_msg = Some((
                    false,
                    format!("Alternate UOM '{code}' deleted for {} (audited).", pr.sku),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn demo_inventory_rows(&mut self) {
        // Labelled DEMO tab rows for layout preview (seed DB).
        self.screen = Screen::Inventory;
        if !self.products.is_empty() {
            self.inv_detail = Some(0);
        }
        self.inv_tab = 6;
        self.inv_tab_lines = vec![
            "2026-12-20 · po_receive · qty 6 · balance 14 · MAIN (DEMO)".into(),
            "2026-12-21 · sale · qty -2 · balance 12 · MAIN (DEMO)".into(),
            "2026-12-22 · sale · qty -1 · balance 11 · MAIN (DEMO)".into(),
            "2026-12-23 · count_adj · qty -1 · balance 10 · MAIN (DEMO)".into(),
        ];
        self.status_msg = Some((
            false,
            "DEMO rows (seed data) for layout preview — Refresh tab pulls real history.".into(),
        ));
    }

    pub(crate) fn inventory(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.inv_dirty {
            self.refilter_inventory();
        }
        self.header(
            ui,
            "Inventory Maintenance",
            "Live catalog from the store database",
        );
        ui.horizontal(|ui| {
            for (i, label) in ["Catalog", "Cycle count"].iter().enumerate() {
                if ui
                    .selectable_label(self.inv_mode == i, egui::RichText::new(*label).size(16.0))
                    .clicked()
                {
                    self.inv_mode = i;
                }
            }
        });
        ui.add_space(8.0);
        if self.inv_mode == 1 {
            self.count_screen(ui);
            return;
        }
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
                    55.0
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
                ui.spacing_mut().item_spacing.y = 3.0;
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
                        field(
                            ui,
                            "Dept / Vendor",
                            &format!("{} · {}", pr.category, pr.vendor),
                        );
                        field(
                            ui,
                            "Colour / Size",
                            &format!("{} {}", pr.color_name, pr.size_code),
                        );
                        field(
                            ui,
                            "On Hand / Avail",
                            &format!("{} / {}", pr.on_hand, pr.available),
                        );
                        field(
                            ui,
                            "Alloc / On Order",
                            &format!("{} / {}", pr.allocated, pr.on_order),
                        );
                    });
                    ui.add_space(30.0);
                    ui.vertical(|ui| {
                        field(
                            ui,
                            "UPC / UOM",
                            &format!(
                                "{} · {}",
                                pr.upc,
                                if pr.uom.is_empty() { "Each" } else { &pr.uom }
                            ),
                        );
                        field(ui, "Stocked / Type", &format!("Yes · {}", pr.product_type));
                        field(
                            ui,
                            "Sheen / Base",
                            &format!("{} {}", pr.sheen, pr.paint_base),
                        );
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
                    for (i, tab) in [
                        "Pricing and Costs",
                        "Properties",
                        "Purchasing And Stocking",
                        "Store Availability",
                        "Sales - Summary",
                        "Sales - Detail",
                        "History",
                    ]
                    .iter()
                    .enumerate()
                    {
                        let selected = self.inv_tab == i;
                        let btn = egui::Button::new(
                            egui::RichText::new(*tab).size(15.0).color(if selected {
                                theme.on_accent
                            } else {
                                theme.ink
                            }),
                        )
                        .fill(if selected {
                            theme.accent
                        } else {
                            theme.panel
                        });
                        if ui.add(btn).clicked() {
                            self.inv_tab = i;
                            if i > 0 {
                                self.load_inv_tab(di);
                            }
                        }
                    }
                });
                ui.add_space(8.0);
                if self.inv_tab == 0 {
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
                            // Slice 27: real product_uoms rows.
                            // Stock is kept in base units; an
                            // alternate price is the override
                            // or base list x factor (exact).
                            let base_label = if pr.uom.is_empty() {
                                "Each".to_string()
                            } else {
                                pr.uom.clone()
                            };
                            ui.label(
                                egui::RichText::new(format!(
                                    "Base {base_label} · list {} · on hand {} {base_label}",
                                    money(pr.list_cents),
                                    pr.on_hand
                                ))
                                .size(14.0)
                                .color(theme.muted),
                            );
                            let mut delete_uom: Option<(String, String)> = None;
                            let mut edit_uom: Option<AltUom> = None;
                            if pr.alt_uoms.is_empty() {
                                ui.label(
                                    egui::RichText::new(
                                        "No alternate UOMs yet — add one below (e.g. case = 12).",
                                    )
                                    .size(14.0)
                                    .color(theme.muted),
                                );
                            }
                            for alt in &pr.alt_uoms {
                                let price = alt_list_decimal(
                                    pr.list_cents,
                                    alt.factor,
                                    alt.list_price,
                                );
                                let equiv = parse_decimal(&pr.on_hand)
                                    .map(|oh| qty_str((oh / alt.factor).round_dp(4)))
                                    .unwrap_or_else(|| "—".into());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} = {} {} · {} · on hand {} {}{}",
                                            alt.code,
                                            qty_str(alt.factor),
                                            base_label,
                                            money(decimal_cents(price)),
                                            equiv,
                                            alt.code,
                                            if alt.list_price.is_some() {
                                                " (set price)"
                                            } else {
                                                ""
                                            }
                                        ))
                                        .size(14.5),
                                    );
                                    if ui.small_button("Edit").clicked() {
                                        edit_uom = Some(alt.clone());
                                    }
                                    if ui.small_button("Delete").clicked() {
                                        delete_uom =
                                            Some((alt.id.clone(), alt.code.clone()));
                                    }
                                });
                            }
                            if let Some(alt) = edit_uom {
                                self.alt_uom_code = alt.code.clone();
                                self.alt_uom_factor = qty_str(alt.factor);
                                self.alt_uom_price = alt
                                    .list_price
                                    .map(qty_str)
                                    .unwrap_or_default();
                                self.alt_uom_sellable = alt.sellable;
                                self.alt_uom_purchasable = alt.purchasable;
                            }
                            if let Some((id, code)) = delete_uom {
                                self.delete_alt_uom(di, &id, &code);
                            }
                            let can_edit = self.edge_base.is_some() && self.session.is_some();
                            ui.horizontal(|ui| {
                                ui.label("Code");
                                ui.add_enabled(
                                    can_edit,
                                    egui::TextEdit::singleline(&mut self.alt_uom_code)
                                        .desired_width(64.0)
                                        .hint_text("case"),
                                );
                                ui.label("= ");
                                ui.add_enabled(
                                    can_edit,
                                    egui::TextEdit::singleline(&mut self.alt_uom_factor)
                                        .desired_width(56.0)
                                        .hint_text("12"),
                                );
                                ui.label(format!("{base_label} · Price $"));
                                ui.add_enabled(
                                    can_edit,
                                    egui::TextEdit::singleline(&mut self.alt_uom_price)
                                        .desired_width(72.0)
                                        .hint_text("derived"),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.add_enabled(
                                    can_edit,
                                    egui::Checkbox::new(&mut self.alt_uom_sellable, "Sellable"),
                                );
                                ui.add_enabled(
                                    can_edit,
                                    egui::Checkbox::new(
                                        &mut self.alt_uom_purchasable,
                                        "Purchasable",
                                    ),
                                );
                                let save = egui::Button::new(
                                    egui::RichText::new("Save UOM").color(theme.on_accent),
                                )
                                .fill(theme.success);
                                if ui.add_enabled(can_edit, save).clicked() {
                                    self.save_alt_uom(di);
                                }
                            });
                            if !can_edit {
                                ui.label(
                                    egui::RichText::new(
                                        "Editing needs COPY MODE/live + sign-in; rows above are read-only.",
                                    )
                                    .size(13.0)
                                    .color(theme.muted),
                                );
                            }
                        });
                    });
                    ui.add_space(8.0);
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(92.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.inv_tab_lines.is_empty() {
                                ui.label(
                                    egui::RichText::new(
                                        "No rows loaded — Refresh pulls this tab's data.",
                                    )
                                    .color(theme.muted),
                                );
                            }
                            for line in &self.inv_tab_lines {
                                ui.label(egui::RichText::new(line).size(15.0));
                            }
                        });
                    ui.horizontal(|ui| {
                        if ui.button("Refresh tab").clicked() {
                            self.load_inv_tab(di);
                        }
                        if self.inv_tab == 2 {
                            ui.label("Min");
                            ui.add_sized(
                                [56.0, 32.0],
                                egui::TextEdit::singleline(&mut self.reorder_min),
                            );
                            ui.label("Max");
                            ui.add_sized(
                                [56.0, 32.0],
                                egui::TextEdit::singleline(&mut self.reorder_max),
                            );
                            ui.label("Reorder qty");
                            ui.add_sized(
                                [56.0, 32.0],
                                egui::TextEdit::singleline(&mut self.reorder_qty),
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Save reorder point")
                                            .color(theme.on_accent),
                                    )
                                    .fill(theme.success),
                                )
                                .clicked()
                            {
                                self.save_reorder_point(di);
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
                if self.inv_tab == 0 {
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
                            egui::TextEdit::singleline(&mut self.inv_edit_name)
                                .desired_width(260.0),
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
                                egui::Button::new(
                                    egui::RichText::new("Save").color(theme.on_accent),
                                )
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
                            "Item record: tabs read real edge/local data; writes need COPY/live + sign-in.",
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
