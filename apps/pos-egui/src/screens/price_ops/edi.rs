//! Honest EDI workflow screen (LocalSftpStandIn file drop only).

use super::import::{expand_home_path, home_dir, url_encode};
use crate::*;

/// Intake doc types: (label, wire value).
pub(crate) const EDI_DOC_TYPES: [(&str, &str); 5] = [
    ("856 ASN (shipment)", "856"),
    ("810 invoice", "810"),
    ("855 PO acknowledgment", "855"),
    ("832 price catalog", "832"),
    ("CSV (ASN/invoice rows)", "csv"),
];

impl App {
    pub(crate) fn edi_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.edi_vendor.trim().is_empty() && !self.po_vendor.trim().is_empty() {
            self.edi_vendor = self.po_vendor.clone();
        }
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(
                    "Honest limits: transport is a LOCAL file drop only (LocalSftpStandIn) — staging an 850 here does NOT deliver anything to a vendor, there is no SSH/confirmation, and nothing is ever \"submitted\". Benjamin Moore Retailer Gateway is portal-only (no EDI feed in this app). EDI shape: 850 out, 810 back — no 846 inventory feed. 832 mark-applied records a review only and reprices NOTHING (use Price import to actually reprice).",
                )
                .size(15.0)
                .color(theme.amber_text),
            );
            ui.horizontal(|ui| {
                if ui.button("Refresh POs").clicked() {
                    self.po_refresh();
                }
                ui.label(egui::RichText::new("Vendor").strong());
                ui.add_sized(
                    [220.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_vendor),
                );
                ui.label("850 drop folder (blank = store only)");
                ui.add_sized(
                    [300.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_out_dir).hint_text("~/edi-drop"),
                );
            });
            if self.po_list.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "Refresh POs in COPY/live mode + sign-in to pick a purchase order.",
                    )
                    .color(theme.muted),
                );
            }
            for (i, (_, num, vs, tot)) in self.po_list.clone().iter().enumerate() {
                ui.radio_value(&mut self.po_pick, i, format!("{num}  {vs}  {tot}"));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.po_list.is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Stage 850 (local only)").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.edi_send_850();
                }
                if ui
                    .add_enabled(!self.po_list.is_empty(), egui::Button::new("Documents"))
                    .clicked()
                {
                    self.edi_documents();
                }
                if ui
                    .add_enabled(
                        !self.po_list.is_empty(),
                        egui::Button::new("Three-way match"),
                    )
                    .clicked()
                {
                    self.edi_three_way();
                }
                if ui.button("Transport records").clicked() {
                    self.edi_transport();
                }
            });
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Intake").strong().color(theme.accent));
                egui::ComboBox::from_id_salt("edi_doc_type")
                    .width(220.0)
                    .selected_text(EDI_DOC_TYPES[self.edi_doc_type.min(4)].0)
                    .show_ui(ui, |ui| {
                        for (i, (label, _)) in EDI_DOC_TYPES.iter().enumerate() {
                            ui.selectable_value(&mut self.edi_doc_type, i, *label);
                        }
                    });
                ui.label("or file");
                ui.add_sized(
                    [300.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_intake_path)
                        .hint_text("~/Downloads/vendor-doc.x12 (blank = paste below)"),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Intake document").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.edi_intake();
                }
            });
            ui.add_sized(
                [ui.available_width(), 74.0],
                egui::TextEdit::multiline(&mut self.edi_intake_text)
                    .hint_text("Paste X12 (856/810/855/832) or CSV intake rows here…")
                    .font(egui::FontId::new(14.0, egui::FontFamily::Monospace)),
            );
            ui.horizontal(|ui| {
                ui.label("832 price-application id");
                ui.add_sized(
                    [320.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_price_app_id),
                );
                if ui.button("View report").clicked() {
                    self.edi_price_app_view();
                }
                ui.label("Reviewed by");
                ui.add_sized(
                    [160.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_reviewed_by),
                );
                if ui.button("Mark reviewed/applied*").clicked() {
                    self.edi_price_app_mark();
                }
            });
            ui.label(
                egui::RichText::new(
                    "* Records the review decision only — reprices nothing. Apply real prices via Price import.",
                )
                .size(14.0)
                .color(theme.muted),
            );
            ui.horizontal(|ui| {
                ui.label("Vendor catalog CSV");
                ui.add_sized(
                    [360.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_catalog_path)
                        .hint_text("~/Downloads/vendor-catalog.csv"),
                );
                if ui.button("Import catalog CSV").clicked() {
                    self.edi_catalog_import();
                }
                ui.label(
                    egui::RichText::new(
                        "vendor_sku,description,cost,list_price,uom,barcode (parse only)",
                    )
                    .size(14.0)
                    .color(theme.muted),
                );
            });
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 60.0).max(90.0))
                .show(ui, |ui| {
                    if self.edi_lines.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                "EDI results show here as readable lines. Errors are shown plainly — nothing is faked as sent.",
                            )
                            .color(theme.muted),
                        );
                    }
                    for line in &self.edi_lines {
                        ui.label(egui::RichText::new(line).size(15.0));
                    }
                });
        });
        self.price_ops_status(ui);
    }

    fn edi_picked_po(&mut self) -> Option<(String, String)> {
        match self.po_list.get(self.po_pick) {
            Some((id, num, _, _)) if uuid::Uuid::parse_str(id).is_ok() => {
                Some((id.clone(), num.clone()))
            }
            Some((_, num, _, _)) => {
                self.status_msg = Some((
                    true,
                    format!("{num} has no real PO id (demo row?) — Refresh POs first."),
                ));
                None
            }
            None => {
                self.status_msg = Some((true, "Pick a purchase order first.".into()));
                None
            }
        }
    }

    fn edi_show(&mut self, title: &str, v: &serde_json::Value) {
        let mut lines = vec![title.to_string()];
        lines.extend(flatten_json(v, 90));
        self.edi_lines = lines;
    }

    pub(crate) fn edi_send_850(&mut self) {
        let Some((po_id, num)) = self.edi_picked_po() else {
            return;
        };
        let Some((base, tok)) = self.edge_auth("Staging an 850") else {
            return;
        };
        let out_dir = expand_home_path(&self.edi_out_dir, &home_dir());
        let body = serde_json::json!({
            "out_dir": if out_dir.is_empty() { serde_json::Value::Null } else { serde_json::json!(out_dir) }
        });
        match http_post(
            &base,
            &format!("/edi/purchase-orders/{po_id}/send"),
            &body,
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                let written = v["written_to"].as_str().map(str::to_string);
                let mut lines = vec![
                    format!(
                        "{num}: 850 built and stored locally (doc {}). NOT delivered to any vendor — local file drop only.",
                        v["doc_id"].as_str().unwrap_or("?")
                    ),
                    match &written {
                        Some(path) => format!("Staged at {path} (outbox/ under your drop folder)."),
                        None => "No drop folder given — stored only, no file staged.".into(),
                    },
                    "X12 preview (first segments):".into(),
                ];
                let x12 = v["x12_850"].as_str().unwrap_or("");
                lines.extend(
                    x12.split('~')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .take(14),
                );
                self.edi_lines = lines;
                self.status_msg = Some((
                    false,
                    format!("{num}: 850 staged locally — not sent to the vendor."),
                ));
                self.po_refresh();
            }
            Ok((st, v)) => {
                self.edi_lines = vec![format!("{num}: 850 refused — {}", plain_edge_error(st, &v))];
                self.status_msg = Some((true, edge_error(st, &v)));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_intake(&mut self) {
        let vendor = self.edi_vendor.trim().to_string();
        if vendor.is_empty() {
            self.status_msg = Some((true, "Vendor is required for intake.".into()));
            return;
        }
        let path = expand_home_path(&self.edi_intake_path, &home_dir());
        let raw = if path.is_empty() {
            self.edi_intake_text.clone()
        } else {
            match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    self.status_msg = Some((true, format!("Could not read {path}: {e}")));
                    return;
                }
            }
        };
        if raw.trim().is_empty() {
            self.status_msg = Some((true, "Paste the document or give a file path.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("EDI intake") else {
            return;
        };
        let related = self
            .po_list
            .get(self.po_pick)
            .and_then(|(id, ..)| uuid::Uuid::parse_str(id).ok())
            .map(|u| serde_json::json!(u.to_string()))
            .unwrap_or(serde_json::Value::Null);
        let body = serde_json::json!({
            "doc_type": EDI_DOC_TYPES[self.edi_doc_type.min(4)].1,
            "raw_text": raw,
            "vendor_id": vendor,
            "related_po_id": related,
        });
        match http_post(&base, "/edi/intake", &body, Some(&tok)) {
            Ok((200 | 201, v)) => {
                if let Some(id) = v["price_application_id"].as_str() {
                    self.edi_price_app_id = id.to_string();
                }
                let mut lines = vec![
                    format!(
                        "Intake stored: {} doc {} · parsed {} · linked PO {}",
                        v["doc_type"].as_str().unwrap_or("?"),
                        v["doc_id"].as_str().unwrap_or("?"),
                        v["parsed"].as_bool().unwrap_or(false),
                        v["related_po_id"].as_str().unwrap_or("(none)")
                    ),
                    v["note"].as_str().unwrap_or("").to_string(),
                ];
                if let Some(id) = v["price_application_id"].as_str() {
                    lines.push(format!(
                        "832 price-apply report {id} is pending review — marking it applied reprices nothing."
                    ));
                }
                if !v["ack_application"].is_null() {
                    lines.push("855 ack application (report only, PO not mutated):".into());
                    lines.extend(flatten_json(&v["ack_application"], 40));
                }
                lines.push("Parsed document:".into());
                lines.extend(flatten_json(&v["parsed_json"], 60));
                self.edi_lines = lines;
                self.status_msg = Some((false, "EDI document intaken and stored.".into()));
            }
            Ok((st, v)) => {
                self.edi_lines = vec![format!("Intake refused — {}", plain_edge_error(st, &v))];
                self.status_msg = Some((true, edge_error(st, &v)));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_documents(&mut self) {
        let Some((po_id, num)) = self.edi_picked_po() else {
            return;
        };
        let Some((base, tok)) = self.edge_auth("Listing EDI documents") else {
            return;
        };
        match http_get(&base, &format!("/edi/documents?po_id={po_id}"), Some(&tok)) {
            Ok((200, v)) => {
                let n = v.as_array().map(|a| a.len()).unwrap_or(0);
                self.edi_show(&format!("{num}: {n} EDI document(s)"), &v);
                self.status_msg = Some((false, format!("{n} EDI document(s) for {num}.")));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_three_way(&mut self) {
        let Some((po_id, num)) = self.edi_picked_po() else {
            return;
        };
        let Some((base, tok)) = self.edge_auth("Three-way match") else {
            return;
        };
        match http_get(
            &base,
            &format!("/edi/three-way-match?po_id={po_id}"),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                self.edi_show(
                    &format!("{num}: three-way match (ordered vs shipped vs billed)"),
                    &v,
                );
                self.status_msg = Some((false, format!("Three-way match loaded for {num}.")));
            }
            Ok((st, v)) => {
                self.edi_lines = vec![format!(
                    "{num}: three-way match unavailable — {}",
                    plain_edge_error(st, &v)
                )];
                self.status_msg = Some((true, edge_error(st, &v)));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_price_app_view(&mut self) {
        let id = self.edi_price_app_id.trim().to_string();
        if uuid::Uuid::parse_str(&id).is_err() {
            self.status_msg = Some((
                true,
                "Enter a valid 832 price-application id (filled in automatically after an 832 intake)."
                    .into(),
            ));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Viewing price-application report") else {
            return;
        };
        match http_get(&base, &format!("/edi/price-applications/{id}"), Some(&tok)) {
            Ok((200, v)) => {
                self.edi_show(
                    "832 price-apply report (review record — reprices nothing)",
                    &v,
                );
                self.status_msg = Some((false, "Price-application report loaded.".into()));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_price_app_mark(&mut self) {
        let id = self.edi_price_app_id.trim().to_string();
        if uuid::Uuid::parse_str(&id).is_err() {
            self.status_msg = Some((true, "Enter a valid 832 price-application id first.".into()));
            return;
        }
        let reviewed_by = if self.edi_reviewed_by.trim().is_empty() {
            self.session
                .as_ref()
                .map(|(_, name)| name.clone())
                .unwrap_or_default()
        } else {
            self.edi_reviewed_by.trim().to_string()
        };
        if reviewed_by.is_empty() {
            self.status_msg = Some((true, "Reviewed by is required.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Marking price application reviewed") else {
            return;
        };
        match http_post(
            &base,
            &format!("/edi/price-applications/{id}/mark-applied"),
            &serde_json::json!({"reviewed_by": reviewed_by}),
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                self.edi_show(
                    "Marked reviewed/applied — review record only, NO prices were changed. Use Price import to reprice.",
                    &v,
                );
                self.status_msg = Some((
                    false,
                    "Review recorded. Nothing was repriced by this step.".into(),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_catalog_import(&mut self) {
        let vendor = self.edi_vendor.trim().to_string();
        if vendor.is_empty() {
            self.status_msg = Some((true, "Vendor is required for catalog import.".into()));
            return;
        }
        let path = expand_home_path(&self.edi_catalog_path, &home_dir());
        if path.is_empty() {
            self.status_msg = Some((true, "Enter the vendor catalog CSV path.".into()));
            return;
        }
        let csv_text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.status_msg = Some((true, format!("Could not read {path}: {e}")));
                return;
            }
        };
        let Some((base, tok)) = self.edge_auth("Importing vendor catalog") else {
            return;
        };
        match http_post(
            &base,
            "/edi/catalog/import",
            &serde_json::json!({"csv_text": csv_text, "vendor_id": vendor}),
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                let imported = v["imported"].as_u64().unwrap_or(0);
                let mut lines = vec![format!(
                    "Catalog CSV parsed for {vendor}: {imported} valid item(s). Parse/report only — no products created or repriced."
                )];
                if let Some(items) = v["items"].as_array() {
                    lines.extend(items.iter().take(30).map(|it| {
                        format!(
                            "{} {} · cost {} · list {} · {}",
                            it["vendor_sku"].as_str().unwrap_or(""),
                            it["description"].as_str().unwrap_or(""),
                            cell_text(&it["cost"]),
                            cell_text(&it["list_price"]),
                            it["uom"].as_str().unwrap_or("")
                        )
                    }));
                }
                if let Some(errors) = v["errors"].as_array() {
                    lines.extend(errors.iter().map(|e| {
                        format!(
                            "ERROR row {}: {}",
                            cell_text(&e["row"]),
                            e["message"].as_str().unwrap_or("")
                        )
                    }));
                }
                self.edi_lines = lines;
                self.status_msg = Some((false, format!("Catalog parsed: {imported} item(s).")));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_transport(&mut self) {
        let vendor = self.edi_vendor.trim().to_string();
        if vendor.is_empty() {
            self.status_msg = Some((true, "Vendor is required for transport records.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Listing transport records") else {
            return;
        };
        match http_get(
            &base,
            &format!("/edi/transport?vendor_id={}", url_encode(&vendor)),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                let n = v.as_array().map(|a| a.len()).unwrap_or(0);
                self.edi_show(
                    &format!(
                        "Transport records for {vendor}: {n} (local file-drop audit only — \"sent\" here means staged locally, never delivered)"
                    ),
                    &v,
                );
                self.status_msg = Some((false, format!("{n} transport record(s).")));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    // ---------- Demo rows (labelled, layout preview) ----------

    pub(crate) fn demo_edi_rows(&mut self) {
        self.screen = Screen::Purchasing;
        self.po_tab = 5;
        self.edi_vendor = "Benjamin Moore".into();
        self.po_list = vec![(
            "demo-po".into(),
            "PO-DEMO-0001".into(),
            "Benjamin Moore · draft (DEMO)".into(),
            money(15000),
        )];
        self.po_pick = 0;
        self.edi_lines = vec![
            "DEMO rows (seed data) — Refresh POs pulls real orders.".into(),
            "PO-DEMO-0001: 850 would stage locally only — NOT delivered to any vendor.".into(),
            "832 mark-applied records a review and reprices nothing.".into(),
        ];
        self.status_msg = Some((
            false,
            "DEMO EDI rows (seed data) — local file drop only, never vendor delivery.".into(),
        ));
    }
}
