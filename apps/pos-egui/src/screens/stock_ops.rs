//! Slice 18: suggested orders (min/max + velocity replenishment),
//! vendor records, and cycle/physical counts — GUI over the
//! existing edge endpoints (POST /purchasing/replenishment/suggest,
//! GET /inventory/min-max-levels, /vendors CRUD,
//! /inventory/counts start/scan/variance/reconcile). Nothing here
//! invents data: suggestions come from reorder points + sales
//! velocity on the edge; UNKNOWN vendor groups must be assigned
//! the selected vendor before a PO is created.

use crate::*;

impl App {
    pub(crate) fn purchasing_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (i, label) in [
                "Orders",
                "Suggested orders",
                "Vendors",
                "Price import",
                "Labels",
                "EDI",
            ]
            .iter()
            .enumerate()
            {
                if ui
                    .selectable_label(self.po_tab == i, egui::RichText::new(*label).size(16.0))
                    .clicked()
                {
                    self.po_tab = i;
                }
            }
        });
        ui.add_space(8.0);
    }

    fn stock_status(&mut self, ui: &mut egui::Ui) {
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                egui::Color32::from_rgb(0xb0, 0x23, 0x2a)
            } else {
                self.theme.accent_dark
            }));
        }
    }

    pub(crate) fn suggested_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Sales window (days)").strong());
                ui.add_sized(
                    [64.0, 36.0],
                    egui::TextEdit::singleline(&mut self.sugg_days),
                );
                ui.label(egui::RichText::new("Lead time (days)").strong());
                ui.add_sized(
                    [64.0, 36.0],
                    egui::TextEdit::singleline(&mut self.sugg_lead),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Run suggested orders").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.sugg_run();
                }
                if ui.button("Min/max levels").clicked() {
                    self.minmax_run();
                }
            });
            ui.label(
                egui::RichText::new(
                    "Supply (on hand + on order) at/below min suggests max(reorder qty, max − supply, velocity × lead). Edit qty, then add to order lines or create the PO. UNKNOWN = no primary vendor on the item; the selected Orders vendor is used.",
                )
                .size(15.0)
                .color(theme.muted),
            );
        });
        ui.add_space(10.0);
        if self.sugg_groups.is_empty() && self.minmax_lines.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No suggestions loaded — Run in COPY/live mode (needs reorder points set on item records).",
                )
                .color(theme.muted),
            );
        }
        let mut add_group: Option<usize> = None;
        let mut create_group: Option<usize> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 40.0)
            .show(ui, |ui| {
                for (gi, (preview, vendor, lines)) in self.sugg_groups.iter_mut().enumerate() {
                    card(theme, ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{preview} · vendor {vendor} · {} lines",
                                    lines.len()
                                ))
                                .strong()
                                .color(theme.accent),
                            );
                            if ui.button("Add to order lines").clicked() {
                                add_group = Some(gi);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Create PO").color(theme.on_accent),
                                    )
                                    .fill(theme.accent),
                                )
                                .clicked()
                            {
                                create_group = Some(gi);
                            }
                        });
                        for l in lines.iter_mut() {
                            ui.horizontal(|ui| {
                                ui.add_sized([150.0, 30.0], egui::Label::new(&l.1));
                                ui.add_sized([330.0, 30.0], egui::Label::new(&l.2));
                                ui.label("Qty");
                                ui.add_sized(
                                    [70.0, 32.0],
                                    egui::TextEdit::singleline(&mut l.3),
                                );
                                ui.add_sized([60.0, 30.0], egui::Label::new(&l.4));
                                ui.add_sized(
                                    [300.0, 30.0],
                                    egui::Label::new(format!(
                                        "cost {} · on hand {} · on order {} · min {} max {} · {}/day",
                                        money(l.5), l.6, l.7, l.8, l.9, l.10
                                    )),
                                );
                            });
                        }
                    });
                    ui.add_space(8.0);
                }
                if !self.minmax_lines.is_empty() {
                    card(theme, ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            egui::RichText::new("Min/max levels (below-min first)")
                                .strong()
                                .color(theme.accent),
                        );
                        for line in &self.minmax_lines {
                            ui.label(egui::RichText::new(line).size(15.0));
                        }
                    });
                }
            });
        if let Some(gi) = add_group {
            self.sugg_add_to_lines(gi);
        }
        if let Some(gi) = create_group {
            self.sugg_create_po(gi);
        }
        self.stock_status(ui);
    }

    pub(crate) fn sugg_run(&mut self) {
        let Some((base, tok)) = self.edge_auth("Running suggested orders") else {
            return;
        };
        let days: i64 = self.sugg_days.trim().parse().unwrap_or(30);
        let lead: i64 = self.sugg_lead.trim().parse().unwrap_or(7);
        let body = serde_json::json!({"days": days, "lead_time_days": lead});
        match http_post(
            &base,
            "/purchasing/replenishment/suggest",
            &body,
            Some(&tok),
        ) {
            Ok((200, v)) => {
                let groups = v.as_array().cloned().unwrap_or_default();
                self.sugg_groups = groups
                    .iter()
                    .map(|g| {
                        let lines = g["lines"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .iter()
                            .map(|l| {
                                (
                                    l["product_id"].as_str().unwrap_or("").into(),
                                    l["sku"].as_str().unwrap_or("").into(),
                                    l["description"].as_str().unwrap_or("").into(),
                                    cell_text(&l["qty"]),
                                    l["uom"].as_str().unwrap_or("").into(),
                                    money_cents(&l["unit_cost"]),
                                    cell_text(&l["on_hand"]),
                                    cell_text(&l["on_order"]),
                                    cell_text(&l["min_qty"]),
                                    cell_text(&l["max_qty"]),
                                    cell_text(&l["velocity_per_day"]),
                                )
                            })
                            .collect();
                        (
                            g["po_number"].as_str().unwrap_or("preview").into(),
                            g["vendor_id"].as_str().unwrap_or("UNKNOWN").into(),
                            lines,
                        )
                    })
                    .collect();
                let n: usize = self.sugg_groups.iter().map(|g| g.2.len()).sum();
                self.status_msg = Some((
                    false,
                    format!(
                        "{} suggested PO group(s), {n} line(s) — nothing created yet.",
                        self.sugg_groups.len()
                    ),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn minmax_run(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading min/max levels") else {
            return;
        };
        match http_get(&base, "/inventory/min-max-levels", Some(&tok)) {
            Ok((200, v)) => {
                let rows = v.as_array().cloned().unwrap_or_default();
                let need = rows
                    .iter()
                    .filter(|r| r["needs_reorder"].as_bool() == Some(true))
                    .count();
                self.minmax_lines = rows
                    .iter()
                    .take(60)
                    .map(|r| {
                        format!(
                            "{} {} · supply {} (on hand {} + on order {}) · min {} max {} reorder {} · {}{}",
                            r["sku"].as_str().unwrap_or(""),
                            r["name"].as_str().unwrap_or(""),
                            cell_text(&r["supply"]),
                            cell_text(&r["on_hand"]),
                            cell_text(&r["on_order"]),
                            cell_text(&r["min_qty"]),
                            cell_text(&r["max_qty"]),
                            cell_text(&r["reorder_qty"]),
                            r["status"].as_str().unwrap_or(""),
                            if r["needs_reorder"].as_bool() == Some(true) {
                                " · NEEDS REORDER"
                            } else {
                                ""
                            }
                        )
                    })
                    .collect();
                self.status_msg = Some((
                    false,
                    format!("{} reorder point(s), {need} need reorder.", rows.len()),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn sugg_qty(text: &str) -> Option<i64> {
        let q: f64 = text.trim().parse().ok()?;
        if q <= 0.0 {
            return None;
        }
        Some(q.ceil() as i64)
    }

    pub(crate) fn sugg_add_to_lines(&mut self, gi: usize) {
        let Some((_, vendor, lines)) = self.sugg_groups.get(gi).cloned() else {
            return;
        };
        let mut added = 0;
        for l in &lines {
            let Some(qty) = Self::sugg_qty(&l.3) else {
                self.status_msg = Some((true, format!("{}: qty must be positive.", l.1)));
                return;
            };
            if let Some(pi) = self.products.iter().position(|p| p.id == l.0) {
                if let Some(existing) = self.po_lines.iter_mut().find(|(i, _)| *i == pi) {
                    existing.1 += qty;
                } else {
                    self.po_lines.push((pi, qty));
                }
                added += 1;
            }
        }
        if vendor != "UNKNOWN" && self.vendors.contains(&vendor) {
            self.po_vendor = vendor;
        }
        self.po_tab = 0;
        self.status_msg = Some((
            false,
            format!("{added} suggested line(s) added to order lines — review, then Create Purchase Order."),
        ));
    }

    pub(crate) fn sugg_create_po(&mut self, gi: usize) {
        let Some((_, vendor, lines)) = self.sugg_groups.get(gi).cloned() else {
            return;
        };
        let vendor_id = if vendor == "UNKNOWN" {
            if self.po_vendor.is_empty() {
                self.status_msg = Some((
                    true,
                    "UNKNOWN vendor group: pick a vendor on the Orders tab first.".into(),
                ));
                return;
            }
            self.po_vendor.clone()
        } else {
            vendor
        };
        let mut body_lines = Vec::new();
        for l in &lines {
            let Some(qty) = Self::sugg_qty(&l.3) else {
                self.status_msg = Some((true, format!("{}: qty must be positive.", l.1)));
                return;
            };
            body_lines.push(serde_json::json!({
                "product_id": l.0, "qty": qty.to_string(), "uom": l.4,
                "unit_cost": format!("{}.{:02}", l.5 / 100, (l.5 % 100).abs())
            }));
        }
        let Some((base, tok)) = self.edge_auth("Creating suggested PO") else {
            return;
        };
        let body = serde_json::json!({"vendor_id": vendor_id, "lines": body_lines});
        match http_post(&base, "/purchasing/orders", &body, Some(&tok)) {
            Ok((200 | 201, v)) => {
                self.sugg_groups.remove(gi);
                self.status_msg = Some((
                    false,
                    format!(
                        "PO created: {} (vendor {vendor_id})",
                        v["po_number"].as_str().unwrap_or("ok")
                    ),
                ));
                self.po_refresh();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn vendors_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                if ui.button("Refresh vendors").clicked() {
                    self.vendors_refresh();
                }
                ui.label(
                    egui::RichText::new("Name is the PO key and cannot be renamed.")
                        .size(15.0)
                        .color(theme.muted),
                );
            });
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(220.0)
                .show(ui, |ui| {
                    for row in self.vendor_rows.clone() {
                        let label = format!(
                            "{} · {} · {} · {} · POs {} (open {}){}",
                            row.1,
                            if row.3.is_empty() { "—" } else { &row.3 },
                            if row.4.is_empty() { "—" } else { &row.4 },
                            if row.5.is_empty() { "—" } else { &row.5 },
                            row.7,
                            row.8,
                            if row.6 { " · EDI" } else { "" }
                        );
                        if ui
                            .selectable_label(self.vendor_edit_id == row.0, label)
                            .clicked()
                        {
                            self.vendor_edit_id = row.0.clone();
                            self.vf_name = row.1.clone();
                            self.vf_contact = row.3.clone();
                            self.vf_email = row.4.clone();
                            self.vf_phone = row.5.clone();
                        }
                    }
                    if self.vendor_rows.is_empty() {
                        ui.label(
                            egui::RichText::new("Refresh in COPY/live mode to list vendors.")
                                .color(theme.muted),
                        );
                    }
                });
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(if self.vendor_edit_id.is_empty() {
                    "New vendor"
                } else {
                    "Edit vendor contact"
                })
                .strong()
                .color(theme.accent),
            );
            for (label, field) in [
                ("Name (PO key)", &mut self.vf_name),
                ("Contact", &mut self.vf_contact),
                ("Email", &mut self.vf_email),
                ("Phone", &mut self.vf_phone),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized([140.0, 34.0], egui::Label::new(label));
                    ui.add_sized([360.0, 36.0], egui::TextEdit::singleline(field));
                });
            }
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Save vendor").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.vendor_save();
                }
                if ui.button("Clear / new").clicked() {
                    self.vendor_edit_id.clear();
                    self.vf_name.clear();
                    self.vf_contact.clear();
                    self.vf_email.clear();
                    self.vf_phone.clear();
                }
            });
        });
        self.stock_status(ui);
    }

    pub(crate) fn vendors_refresh(&mut self) {
        let Some((base, tok)) = self.edge_auth("Listing vendors") else {
            return;
        };
        match http_get(&base, "/vendors", Some(&tok)) {
            Ok((200, v)) => {
                let rows = v.as_array().cloned().unwrap_or_default();
                self.vendor_rows = rows
                    .iter()
                    .map(|r| {
                        (
                            r["id"].as_str().unwrap_or("").into(),
                            r["name"].as_str().unwrap_or("").into(),
                            r["display_name"].as_str().unwrap_or("").into(),
                            r["contact_name"].as_str().unwrap_or("").into(),
                            r["email"].as_str().unwrap_or("").into(),
                            r["phone"].as_str().unwrap_or("").into(),
                            r["edi_enabled"].as_bool().unwrap_or(false),
                            r["po_count"].as_i64().unwrap_or(0),
                            r["open_po_count"].as_i64().unwrap_or(0),
                        )
                    })
                    .collect();
                self.status_msg = Some((
                    false,
                    format!("{} vendor record(s)", self.vendor_rows.len()),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn vendor_save(&mut self) {
        if self.vf_name.trim().is_empty() {
            self.status_msg = Some((true, "Vendor name is required.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Saving vendor") else {
            return;
        };
        let opt = |s: &str| {
            if s.trim().is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::json!(s.trim())
            }
        };
        let (path, body) = if self.vendor_edit_id.is_empty() {
            (
                "/vendors".to_string(),
                serde_json::json!({"name": self.vf_name.trim(),
                    "display_name": null, "contact_name": opt(&self.vf_contact),
                    "email": opt(&self.vf_email), "phone": opt(&self.vf_phone),
                    "edi_enabled": null}),
            )
        } else {
            (
                format!("/vendors/{}", self.vendor_edit_id),
                serde_json::json!({"display_name": null,
                    "contact_name": opt(&self.vf_contact),
                    "email": opt(&self.vf_email), "phone": opt(&self.vf_phone),
                    "edi_enabled": null}),
            )
        };
        match http_post(&base, &path, &body, Some(&tok)) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((false, format!("Vendor saved: {}", self.vf_name.trim())));
                self.vendors_refresh();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn count_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Count name").strong());
                ui.add_sized(
                    [260.0, 36.0],
                    egui::TextEdit::singleline(&mut self.count_name)
                        .hint_text("e.g. Paint wall cycle count"),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Start count").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.count_start();
                }
                if ui.button("List counts").clicked() {
                    self.count_list();
                }
                if !self.count_id.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "Open count {} · {}",
                            &self.count_id[..8.min(self.count_id.len())],
                            self.count_status
                        ))
                        .strong(),
                    );
                }
            });
            ui.label(
                egui::RichText::new(
                    "Only scanned lines reconcile; unscanned products are untouched. Reconcile posts the variance adjustments — review first.",
                )
                .size(15.0)
                .color(theme.muted),
            );
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Find item").strong());
                ui.add_sized(
                    [320.0, 36.0],
                    egui::TextEdit::singleline(&mut self.count_search)
                        .hint_text("SKU or name — click to pick"),
                );
                ui.label("Counted qty");
                ui.add_sized(
                    [80.0, 36.0],
                    egui::TextEdit::singleline(&mut self.count_qty),
                );
                if ui
                    .add_enabled(
                        !self.count_id.is_empty() && self.count_pick.is_some(),
                        egui::Button::new("Record count"),
                    )
                    .clicked()
                {
                    self.count_scan();
                }
            });
            if let Some(pi) = self.count_pick {
                if let Some(p) = self.products.get(pi) {
                    ui.label(format!(
                        "Picked: {} {} · system on hand {}",
                        p.sku, p.name, p.on_hand
                    ));
                }
            }
            let q = self.count_search.trim().to_lowercase();
            if !q.is_empty() {
                let hits: Vec<usize> = self
                    .products
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.search_text.contains(&q))
                    .take(6)
                    .map(|(i, _)| i)
                    .collect();
                for i in hits {
                    let p = &self.products[i];
                    if ui
                        .button(format!("{}  {}  on hand {}", p.sku, p.name, p.on_hand))
                        .clicked()
                    {
                        self.count_pick = Some(i);
                        self.count_search.clear();
                    }
                }
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.count_id.is_empty(), egui::Button::new("Variance"))
                    .clicked()
                {
                    self.count_variance();
                }
                if !self.count_confirm {
                    if ui
                        .add_enabled(!self.count_id.is_empty(), egui::Button::new("Reconcile…"))
                        .clicked()
                    {
                        self.count_confirm = true;
                    }
                } else {
                    ui.label(
                        egui::RichText::new("Post adjustments for counted lines?")
                            .strong()
                            .color(egui::Color32::from_rgb(0xb0, 0x23, 0x2a)),
                    );
                    if ui.button("Yes, reconcile").clicked() {
                        self.count_reconcile();
                    }
                    if ui.button("Cancel").clicked() {
                        self.count_confirm = false;
                    }
                }
            });
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(ui.available_height() - 40.0)
                .show(ui, |ui| {
                    for line in self.count_lines.iter().take(80) {
                        ui.label(egui::RichText::new(line).size(15.0));
                    }
                    if self.count_lines.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                "Start or list a count in COPY/live mode; variance lines show here.",
                            )
                            .color(theme.muted),
                        );
                    }
                });
        });
        self.stock_status(ui);
    }

    fn count_show(&mut self, v: &serde_json::Value) {
        self.count_id = v["id"].as_str().unwrap_or("").into();
        self.count_status = v["status"].as_str().unwrap_or("").into();
        let snap = v["snapshot_lines"].as_array().cloned().unwrap_or_default();
        let lines = v["lines"].as_array().cloned().unwrap_or_default();
        let var = &v["variance"];
        let mut out = vec![format!(
            "Count {} · {} · counted {} · uncounted {} · variance lines {} · net value {}",
            v["name"].as_str().unwrap_or("(unnamed)"),
            self.count_status,
            cell_text(&var["counted_lines"]),
            cell_text(&var["uncounted_lines"]),
            cell_text(&var["lines_with_variance"]),
            cell_text(&var["net_value"])
        )];
        if !snap.is_empty() {
            out.extend(snap.iter().map(|l| {
                format!(
                    "{} {} · snapshot {} · counted {} · variance {}",
                    l["sku"].as_str().unwrap_or(""),
                    l["name"].as_str().unwrap_or(""),
                    cell_text(&l["snapshot_qty"]),
                    if l["counted_qty"].is_null() {
                        "—".into()
                    } else {
                        cell_text(&l["counted_qty"])
                    },
                    if l["variance_qty"].is_null() {
                        "—".into()
                    } else {
                        cell_text(&l["variance_qty"])
                    }
                )
            }));
        } else {
            out.extend(lines.iter().map(|l| {
                format!(
                    "{} · counted {}",
                    l["sku"]
                        .as_str()
                        .unwrap_or(l["product_id"].as_str().unwrap_or("")),
                    cell_text(&l["counted_qty"])
                )
            }));
        }
        self.count_lines = out;
    }

    pub(crate) fn count_start(&mut self) {
        let Some((base, tok)) = self.edge_auth("Starting a count") else {
            return;
        };
        let name = self.count_name.trim();
        let body = serde_json::json!({
            "name": if name.is_empty() { serde_json::Value::Null } else { serde_json::json!(name) }
        });
        match http_post(&base, "/inventory/counts", &body, Some(&tok)) {
            Ok((200 | 201, v)) => {
                self.count_confirm = false;
                self.count_show(&v);
                self.status_msg = Some((false, "Count started — scan/count items.".into()));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn count_list(&mut self) {
        let Some((base, tok)) = self.edge_auth("Listing counts") else {
            return;
        };
        match http_get(&base, "/inventory/counts", Some(&tok)) {
            Ok((200, v)) => {
                let rows = v.as_array().cloned().unwrap_or_default();
                if let Some(open) = rows.iter().find(|r| r["status"].as_str() == Some("open")) {
                    self.count_show(open);
                }
                self.status_msg = Some((
                    false,
                    format!(
                        "{} count(s); {}",
                        rows.len(),
                        if self.count_id.is_empty() {
                            "none open"
                        } else {
                            "open count loaded"
                        }
                    ),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn count_scan(&mut self) {
        let Some(pi) = self.count_pick else { return };
        let Some(p) = self.products.get(pi).cloned() else {
            return;
        };
        if self.count_qty.trim().parse::<f64>().is_err() {
            self.status_msg = Some((true, "Counted qty must be a number (0 allowed).".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Recording a count") else {
            return;
        };
        let body = serde_json::json!({
            "product_id": p.id, "counted_qty": self.count_qty.trim()
        });
        match http_post(
            &base,
            &format!("/inventory/counts/{}/scan", self.count_id),
            &body,
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                self.count_show(&v);
                self.status_msg = Some((
                    false,
                    format!("Counted {} = {}", p.sku, self.count_qty.trim()),
                ));
                self.count_qty.clear();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn count_variance(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading count variance") else {
            return;
        };
        match http_get(
            &base,
            &format!("/inventory/counts/{}/variance", self.count_id),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                // Variance report shape: lines + summary.
                let mut view = v.clone();
                view["id"] = serde_json::json!(self.count_id);
                view["variance"] = v["summary"].clone();
                view["snapshot_lines"] = v["lines"].clone();
                self.count_show(&view);
                self.status_msg =
                    Some((false, "Variance loaded — review before reconcile.".into()));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn count_reconcile(&mut self) {
        let Some((base, tok)) = self.edge_auth("Reconciling count") else {
            return;
        };
        match http_post(
            &base,
            &format!("/inventory/counts/{}/reconcile", self.count_id),
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                self.count_confirm = false;
                self.count_status = v["status"].as_str().unwrap_or("reconciled").into();
                let n = v["adjustments"].as_array().map(|a| a.len()).unwrap_or(0);
                self.count_lines = vec![format!(
                    "Reconciled: {n} adjustment(s) posted. Reload catalog to see new on-hand."
                )];
                self.status_msg = Some((false, format!("Count reconciled ({n} adjustments).")));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn demo_suggested_rows(&mut self) {
        self.screen = Screen::Purchasing;
        self.po_tab = 1;
        self.sugg_groups = vec![(
            "PO-DEMO-PREVIEW".into(),
            "Benjamin Moore".into(),
            vec![
                (
                    "demo-p1".into(),
                    "F4031X-001".into(),
                    "Regal Select Eggshell Gallon (DEMO)".into(),
                    "18".into(),
                    "gal".into(),
                    5000,
                    "2".into(),
                    "0".into(),
                    "10".into(),
                    "20".into(),
                    "1.00".into(),
                ),
                (
                    "demo-p2".into(),
                    "8110-001".into(),
                    "Sansin SDF Gallon (DEMO)".into(),
                    "6".into(),
                    "gal".into(),
                    4200,
                    "1".into(),
                    "2".into(),
                    "4".into(),
                    "8".into(),
                    "0.20".into(),
                ),
            ],
        )];
        self.status_msg = Some((
            false,
            "DEMO suggested rows (seed data) — Run pulls real min/max + velocity.".into(),
        ));
    }

    pub(crate) fn demo_count_rows(&mut self) {
        self.screen = Screen::Inventory;
        self.inv_mode = 1;
        self.count_id = "demo-count".into();
        self.count_status = "open".into();
        self.count_name = "Paint wall cycle count (DEMO)".into();
        self.count_lines = vec![
            "Count Paint wall (DEMO) · open · counted 2 · uncounted 1 · variance lines 1 · net value -50.00".into(),
            "F4031X-001 Regal Select (DEMO) · snapshot 5 · counted 4 · variance -1".into(),
            "8110-001 Sansin SDF (DEMO) · snapshot 3 · counted 3 · variance 0".into(),
            "0640-008 Sansin 8oz (DEMO) · snapshot 12 · counted — · variance —".into(),
        ];
        self.status_msg = Some((
            false,
            "DEMO count rows (seed data) — Start/List pulls real counts.".into(),
        ));
    }
}
