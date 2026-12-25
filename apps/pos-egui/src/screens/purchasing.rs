//! purchasing screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    pub(crate) fn purchasing_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.po_vendor.is_empty() {
            self.po_vendor = self.vendors.first().cloned().unwrap_or_default();
        }
        self.header(
            ui,
            "Purchasing",
            "Purchase orders — create/receive in COPY MODE",
        );
        self.purchasing_tabs(ui);
        if self.po_tab == 1 {
            self.suggested_screen(ui);
            return;
        }
        if self.po_tab == 2 {
            self.vendors_screen(ui);
            return;
        }
        if self.po_tab == 3 {
            self.price_import_screen(ui);
            return;
        }
        if self.po_tab == 4 {
            self.labels_screen(ui);
            return;
        }
        if self.po_tab == 5 {
            self.edi_screen(ui);
            return;
        }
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
                ui.label(
                    egui::RichText::new(
                        "Refresh POs in COPY MODE to list; load a PO's lines and enter                          what actually arrived — the rest stays on backorder.",
                    )
                    .color(theme.muted),
                );
            }
            for (i, (_, num, vs, tot)) in self.po_list.clone().iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.po_pick, i, format!("{num}  {vs}  {tot}"));
                });
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.po_list.is_empty(),
                        egui::Button::new("Load lines for receiving"),
                    )
                    .clicked()
                {
                    self.po_load_receive_lines();
                }
                if ui
                    .add_enabled(
                        !self.po_recv_lines.is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Receive entered quantities")
                                .color(theme.on_accent),
                        )
                        .fill(theme.success),
                    )
                    .clicked()
                {
                    self.po_receive_partial();
                }
            });
            for row in self.po_recv_lines.iter_mut() {
                let remaining = row.3 - row.4;
                ui.horizontal(|ui| {
                    ui.add_sized([430.0, 30.0], egui::Label::new(&row.2));
                    ui.add_sized(
                        [230.0, 30.0],
                        egui::Label::new(format!(
                            "ordered {} · received {} · backorder {}",
                            row.3, row.4, remaining
                        )),
                    );
                    ui.label("Receive");
                    ui.add_sized(
                        [64.0, 32.0],
                        egui::TextEdit::singleline(&mut row.5)
                            .font(egui::FontId::new(16.0, egui::FontFamily::Proportional)),
                    );
                });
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

    pub(crate) fn po_refresh(&mut self) {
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

    pub(crate) fn po_create(&mut self) {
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

    /// Load the selected PO's lines with ordered/received/
    /// remaining so receiving can be partial (slice 14).
    pub(crate) fn po_load_receive_lines(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading PO lines") else {
            return;
        };
        let Some((id, num, _, _)) = self.po_list.get(self.po_pick).cloned() else {
            return;
        };
        let Ok((200, v)) = http_get(&base, "/purchasing/orders", Some(&tok)) else {
            self.status_msg = Some((true, "Could not reload PO lines.".into()));
            return;
        };
        let rows = v["purchase_orders"]
            .as_array()
            .cloned()
            .or_else(|| v.as_array().cloned())
            .unwrap_or_default();
        let Some(po) = rows.iter().find(|r| r["id"].as_str() == Some(&id)) else {
            self.status_msg = Some((true, format!("{num}: not found on reload.")));
            return;
        };
        self.po_recv_lines = po["lines"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|l| {
                let ordered = l["qty"]
                    .as_str()
                    .and_then(|x| x.parse::<i64>().ok())
                    .unwrap_or(0);
                let received = l["received_qty"]
                    .as_str()
                    .and_then(|x| x.parse::<i64>().ok())
                    .unwrap_or(0);
                let label = format!(
                    "{} {}",
                    l["sku"].as_str().unwrap_or(""),
                    l["description"].as_str().unwrap_or("")
                );
                (
                    l["id"].as_str().unwrap_or("").into(),
                    l["product_id"].as_str().unwrap_or("").into(),
                    label,
                    ordered,
                    received,
                    (ordered - received).max(0).to_string(),
                )
            })
            .collect();
        self.po_recv_for = id;
        self.status_msg = Some((
            false,
            format!(
                "{num}: {} lines loaded — enter what arrived, backorder stays open.",
                self.po_recv_lines.len()
            ),
        ));
    }

    /// Post entered quantities only; unreceived remainder stays
    /// on backorder on the same PO.
    pub(crate) fn po_receive_partial(&mut self) {
        let Some((base, tok)) = self.edge_auth("Receiving a PO") else {
            return;
        };
        if self.po_recv_for.is_empty() {
            self.status_msg = Some((true, "Load a PO's lines first.".into()));
            return;
        }
        let mut lines = Vec::new();
        let mut backorder: i64 = 0;
        for (line_id, product_id, label, ordered, received, text) in &self.po_recv_lines {
            let remaining = ordered - received;
            let qty: i64 = match text.trim().parse() {
                Ok(q) if (0..=remaining).contains(&q) => q,
                _ => {
                    self.status_msg = Some((
                        true,
                        format!("{label}: enter 0–{remaining} (backorder is {remaining})."),
                    ));
                    return;
                }
            };
            backorder += remaining - qty;
            if qty > 0 {
                lines.push(serde_json::json!({"line_id": line_id,
                    "product_id": product_id, "qty": qty.to_string()}));
            }
        }
        if lines.is_empty() {
            self.status_msg = Some((true, "Nothing entered to receive.".into()));
            return;
        }
        let id = self.po_recv_for.clone();
        match http_post(
            &base,
            &format!("/purchasing/orders/{id}/receive"),
            &serde_json::json!({"lines": lines}),
            Some(&tok),
        ) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((
                    false,
                    if backorder > 0 {
                        format!("Received. {backorder} still on backorder on this PO.")
                    } else {
                        "Received in full.".into()
                    },
                ));
                self.po_recv_lines.clear();
                self.po_recv_for.clear();
                self.po_refresh();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn demo_receive_rows(&mut self) {
        // Labelled DEMO rows for layout preview (seed DB).
        self.screen = Screen::Purchasing;
        self.po_list = vec![(
            "demo-po".into(),
            "PO-DEMO-0001".into(),
            "Benjamin Moore · partially_received (DEMO)".into(),
            money(15000),
        )];
        self.po_recv_for = "demo-po".into();
        self.po_recv_lines = vec![
            (
                "demo-l1".into(),
                "demo-p1".into(),
                "F4031X-001 Regal Select Eggshell Gallon (DEMO)".into(),
                6,
                2,
                "3".into(),
            ),
            (
                "demo-l2".into(),
                "demo-p2".into(),
                "8110-001 Sansin SDF Gallon (DEMO)".into(),
                4,
                0,
                "4".into(),
            ),
        ];
        self.status_msg = Some((
            false,
            "DEMO rows (seed data) for layout preview — Refresh POs pulls real orders.".into(),
        ));
    }
}
