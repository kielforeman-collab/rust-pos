//! reports screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    pub(crate) fn reports_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        self.header(
            ui,
            "Reports",
            "Standard reports + till closeout X/Z from the edge",
        );
        ui.horizontal(|ui| {
            for (i, label) in ["Reports", "Till closeout (X/Z)"].iter().enumerate() {
                let selected = self.report_tab == i;
                let btn =
                    egui::Button::new(egui::RichText::new(*label).size(15.0).color(if selected {
                        theme.on_accent
                    } else {
                        theme.ink
                    }))
                    .fill(if selected { theme.accent } else { theme.panel })
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .min_size(egui::vec2(0.0, 38.0));
                if ui.add(btn).clicked() {
                    self.report_tab = i;
                }
            }
        });
        ui.add_space(8.0);
        if self.report_tab == 1 {
            self.closeout_screen(ui);
            if let Some((err, msg)) = &self.status_msg {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(msg).color(if *err {
                    theme.error
                } else {
                    theme.accent_dark
                }));
            }
            return;
        }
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
                    egui::ScrollArea::vertical()
                        .max_height(365.0)
                        .show(ui, |ui| {
                            for (i, (label, _)) in REPORTS.iter().enumerate() {
                                if ui.selectable_label(self.report_pick == i, *label).clicked() {
                                    self.report_pick = i;
                                }
                            }
                        });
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
                        "Statement preview/run/PDF/email: Customers → Aging. CCP capture = charge-account sales in From..To as CSV (Save CSV writes the file) — NOT submitted to BM, no credentials stored, BM file format not claimed.")
                        .size(15.0).color(theme.muted));
                    if ui.button("CCP charge-sales capture (CSV)").clicked() {
                        self.ccp_capture();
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
                        if self.report_table.is_some() && ui.button("Save CSV").clicked() {
                            if let Some((headers, rows)) = self.report_table.clone() {
                                let slug = self
                                    .report_title
                                    .to_lowercase()
                                    .chars()
                                    .map(|c| if c.is_alphanumeric() { c } else { '-' })
                                    .collect::<String>();
                                self.save_csv_file(
                                    &format!("rust-pos-{}.csv", slug.trim_matches('-')),
                                    &table_to_csv(&headers, &rows),
                                );
                            }
                        }
                        ui.label(
                            egui::RichText::new("blank = default")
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
                            .max_height((ui.available_height() - 30.0).max(120.0))
                            .show(ui, |ui| {
                                if let Some((headers, rows)) = &self.report_table {
                                    egui::Grid::new("report_table")
                                        .striped(true)
                                        .spacing([14.0, 6.0])
                                        .show(ui, |ui| {
                                            for h in headers {
                                                ui.label(
                                                    egui::RichText::new(h)
                                                        .strong()
                                                        .color(theme.accent)
                                                        .size(15.0),
                                                );
                                            }
                                            ui.end_row();
                                            for row in rows.iter().take(200) {
                                                for cell in row {
                                                    ui.label(
                                                        egui::RichText::new(cell).size(15.0),
                                                    );
                                                }
                                                ui.end_row();
                                            }
                                        });
                                    if rows.len() > 200 {
                                        ui.label(format!(
                                            "… {} more rows (Save CSV for all)",
                                            rows.len() - 200
                                        ));
                                    }
                                } else {
                                    for line in &self.report_lines {
                                        ui.label(
                                            egui::RichText::new(line).font(egui::FontId::new(
                                                15.0,
                                                egui::FontFamily::Monospace,
                                            )),
                                        );
                                    }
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

    pub(crate) fn run_report(&mut self, label: &str, path: &str) {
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
                self.report_table = report_table(&v);
                self.report_lines = flatten_json(&v, 400);
                self.status_msg =
                    Some((false, format!("{label}: {} lines", self.report_lines.len())));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    /// Slice 17 CCP capture: real charge-account sales (payments
    /// tender=charge_account) in the From..To range from the local
    /// DB, as a table the existing Save CSV button writes to a
    /// file. Local capture only — never submitted, no BM format
    /// claimed (that needs BM's spec + Kiel credentials).
    pub(crate) fn ccp_capture(&mut self) {
        let path = if self.live_mode || self.edge_base.is_none() {
            self.db_path.clone()
        } else {
            self.checkout_db_label
                .clone()
                .unwrap_or_else(|| self.db_path.clone())
        };
        let Some(conn) = open_ro(&path) else {
            self.status_msg = Some((
                true,
                "CCP capture: could not open store DB read-only.".into(),
            ));
            return;
        };
        let from = if self.report_from.trim().len() == 10 {
            self.report_from.trim().to_string()
        } else {
            "0000-01-01".into()
        };
        let to = if self.report_to.trim().len() == 10 {
            self.report_to.trim().to_string()
        } else {
            "9999-12-31".into()
        };
        let headers: Vec<String> = [
            "date",
            "account",
            "customer",
            "doc_number",
            "job",
            "po_number",
            "grand_total",
            "charge_amount",
        ]
        .iter()
        .map(|h| h.to_string())
        .collect();
        let mut rows: Vec<Vec<String>> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT substr(t.created_at,1,10), COALESCE(c.account_number,''),              COALESCE(NULLIF(c.company_name,''), TRIM(COALESCE(c.first_name,'')||' '||COALESCE(c.last_name,''))),              t.doc_number, COALESCE(j.job_code,''), COALESCE(t.po_number,''), t.grand_total, p.amount              FROM payments p JOIN transactions t ON t.id=p.transaction_id              LEFT JOIN customers c ON c.id=t.customer_id              LEFT JOIN customer_jobs j ON j.id=t.job_id              WHERE p.tender='charge_account' AND substr(t.created_at,1,10) BETWEEN ?1 AND ?2              ORDER BY t.created_at") {
            if let Ok(q) = stmt.query_map([&from, &to], |r| {
                let mut row = Vec::new();
                for i in 0..8 { row.push(r.get::<_, Option<String>>(i)?.unwrap_or_default()); }
                Ok(row)
            }) { rows = q.flatten().collect(); }
        }
        let total: i64 = rows.iter().map(|r| parse_cents(&r[7])).sum();
        self.report_title = format!("CCP charge-sales capture {from}..{to} — NOT submitted");
        self.report_lines = vec![
            format!(
                "{} charge sales · charge total {}",
                rows.len(),
                money(total)
            ),
            "Use Save CSV to write the capture file. Not submitted to BM; no credentials stored."
                .into(),
        ];
        self.report_table = Some((headers, rows));
    }

    pub(crate) fn save_csv_file(&mut self, name: &str, content: &str) {
        let home = std::env::var("HOME").unwrap_or_default();
        let downloads = std::path::PathBuf::from(&home).join("Downloads");
        let dir = if downloads.is_dir() {
            downloads
        } else {
            std::path::PathBuf::from(&home)
        };
        let path = dir.join(name);
        match std::fs::write(&path, content) {
            Ok(()) => {
                self.status_msg = Some((false, format!("CSV saved: {}", path.display())));
            }
            Err(e) => {
                self.status_msg =
                    Some((true, format!("CSV save failed ({}): {e}", path.display())));
            }
        }
    }

    pub(crate) fn closeout_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(520.0);
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Till session")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.label(
                        egui::RichText::new(if self.till_line.is_empty() {
                            "Current till not loaded yet."
                        } else {
                            &self.till_line
                        })
                        .size(15.0),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Load current till").clicked() {
                            self.load_current_till();
                        }
                        if ui.button("Recent closeouts (Z)").clicked() {
                            self.list_closeouts();
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add_sized([150.0, 36.0], egui::Label::new("Opening float $"));
                        ui.add_sized(
                            [160.0, 36.0],
                            egui::TextEdit::singleline(&mut self.opening_float_text),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Open till").color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.open_till();
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("X report (mid-shift, non-resetting)").clicked() {
                            self.x_report();
                        }
                        if ui.button("Bank deposit report").clicked() {
                            self.deposit_report();
                        }
                    });
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Close till (Z) — final for this session")
                            .strong()
                            .color(theme.accent),
                    );
                    let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                        ui.horizontal(|ui| {
                            ui.add_sized([190.0, 36.0], egui::Label::new(label));
                            ui.add_sized([220.0, 36.0], egui::TextEdit::singleline(buf));
                        });
                    };
                    field(ui, "Counted cash $", &mut self.counted_text);
                    field(
                        ui,
                        "Retained float $ (blank = opening)",
                        &mut self.retained_text,
                    );
                    field(ui, "Notes", &mut self.close_notes);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Close till (Z)…").color(theme.on_accent),
                                )
                                .fill(theme.error),
                            )
                            .clicked()
                        {
                            if self.till_id.is_empty() {
                                self.status_msg = Some((
                                    true,
                                    "No open till loaded — Load current till first.".into(),
                                ));
                            } else if parse_cents(&self.counted_text) < 0
                                || self.counted_text.trim().is_empty()
                            {
                                self.status_msg =
                                    Some((true, "Enter the counted cash first.".into()));
                            } else {
                                self.close_confirm = true;
                            }
                        }
                        if let Some((name, content)) = self.closeout_csv.clone() {
                            if ui.button(format!("Save CSV ({name})")).clicked() {
                                self.save_csv_file(&name, &content);
                            }
                        }
                    });
                    ui.label(
                        egui::RichText::new(
                            "X/Z/deposit/closeouts are the edge's real reports \
                             (ReportView); day-end cash summary + GL ledger layouts \
                             still await Kiel's screenshots — not invented here. \
                             Period close/lock has no endpoint yet.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 540.0).max(360.0));
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Closeout output")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    egui::ScrollArea::vertical()
                        .max_height(520.0)
                        .show(ui, |ui| {
                            if self.closeout_lines.is_empty() {
                                ui.label(
                                    egui::RichText::new(
                                        "Load the current till, run X, or list recent \
                                         closeouts. Needs COPY/live mode + sign-in.",
                                    )
                                    .size(15.0)
                                    .color(theme.muted),
                                );
                            }
                            for line in &self.closeout_lines {
                                ui.label(egui::RichText::new(line).size(15.0));
                            }
                        });
                });
            });
        });
        if self.close_confirm {
            if modal_escape_pressed(ui.ctx()) {
                self.close_confirm = false;
            } else {
                let mut open = true;
                let resp = egui::Window::new("Close till (Z)?")
                    .open(&mut open)
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.label(format!(
                            "Close this till with counted cash {}? The Z close-out is final \
                             for the session; expected cash and over/short come from the edge.",
                            money(parse_cents(&self.counted_text))
                        ));
                        ui.horizontal(|ui| {
                            // Destructive: Enter is not bound to confirm;
                            // Tab to the button and press Enter/Space.
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Close till (Z)")
                                            .color(theme.on_accent),
                                    )
                                    .fill(theme.error),
                                )
                                .clicked()
                            {
                                self.close_confirm = false;
                                self.close_till();
                            }
                            if ui.button("Cancel").clicked() {
                                self.close_confirm = false;
                            }
                        });
                    });
                lock_modal_layer(ui.ctx(), resp);
                if !open {
                    self.close_confirm = false;
                }
            }
        }
    }

    pub(crate) fn till_summary_line(v: &serde_json::Value) -> String {
        format!(
            "Till {}… · {} · opened {} · float {}",
            &v["id"].as_str().unwrap_or("?")[..v["id"].as_str().unwrap_or("?").len().min(8)],
            v["status"].as_str().unwrap_or("?"),
            v["opened_at"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(16)
                .collect::<String>(),
            cell_text(&v["opening_float"])
        )
    }

    pub(crate) fn load_current_till(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading the current till") else {
            return;
        };
        match http_get(&base, "/pos/tills/current", Some(&tok)) {
            Ok((200, v)) => {
                if v["till"].is_null() {
                    self.till_id.clear();
                    self.till_line = "No till is open for this store.".into();
                } else {
                    self.till_id = v["till"]["id"].as_str().unwrap_or("").to_string();
                    self.till_line = Self::till_summary_line(&v["till"]);
                }
                self.status_msg = Some((false, self.till_line.clone()));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Till: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn open_till(&mut self) {
        let Some((base, tok)) = self.edge_auth("Opening the till") else {
            return;
        };
        let float_cents = parse_cents(&self.opening_float_text);
        if float_cents < 0 {
            self.status_msg = Some((true, "Opening float cannot be negative.".into()));
            return;
        }
        let cashier = if self.session_user_id.is_empty() {
            "00000000-0000-0000-0000-000000000000".to_string()
        } else {
            self.session_user_id.clone()
        };
        let body = serde_json::json!({
            "cashier_id": cashier,
            "opening_float": {"amount": format!("{}.{:02}", float_cents / 100, (float_cents % 100).abs()), "currency": "Cad"},
        });
        match http_post(&base, "/pos/tills/open", &body, Some(&tok)) {
            Ok((200, v)) | Ok((201, v)) => {
                self.till_id = v["id"].as_str().unwrap_or("").to_string();
                self.till_line = Self::till_summary_line(&v);
                self.status_msg = Some((false, format!("Till open. {}", self.till_line)));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Open till: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    /// Fetch a closeout-family report as JSON for display plus
    /// the backend CSV for Save CSV.
    pub(crate) fn fetch_closeout_report(&mut self, label: &str, path: &str, csv_name: &str) {
        let Some((base, tok)) = self.edge_auth(label) else {
            return;
        };
        match http_get(&base, path, Some(&tok)) {
            Ok((200, v)) => {
                self.closeout_lines = flatten_json(&v, 200);
                self.status_msg = Some((false, format!("{label} loaded.")));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("{label}: {}", plain_edge_error(st, &v))));
                return;
            }
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        }
        let sep = if path.contains('?') { '&' } else { '?' };
        if let Ok((200, v)) = http_get(&base, &format!("{path}{sep}format=csv"), Some(&tok)) {
            if let Some(raw) = v["raw"].as_str() {
                self.closeout_csv = Some((csv_name.to_string(), raw.to_string()));
            }
        }
    }

    pub(crate) fn x_report(&mut self) {
        if self.till_id.is_empty() {
            self.status_msg = Some((true, "Load the current till first (X needs its id).".into()));
            return;
        }
        let id = self.till_id.clone();
        self.fetch_closeout_report(
            "X report",
            &format!("/pos/tills/{id}/x-report"),
            &format!("x-report-{id}.csv"),
        );
    }

    pub(crate) fn deposit_report(&mut self) {
        if self.till_id.is_empty() {
            self.status_msg = Some((true, "Load the current till first.".into()));
            return;
        }
        let id = self.till_id.clone();
        self.fetch_closeout_report(
            "Bank deposit report",
            &format!("/pos/tills/{id}/deposit-report"),
            &format!("bank-deposit-{id}.csv"),
        );
    }

    pub(crate) fn list_closeouts(&mut self) {
        let Some((base, tok)) = self.edge_auth("Listing closeouts") else {
            return;
        };
        match http_get(&base, "/pos/tills/closeouts?limit=10", Some(&tok)) {
            Ok((200, v)) => {
                let rows = v.as_array().cloned().unwrap_or_default();
                if rows.is_empty() {
                    self.closeout_lines = vec!["No closeouts yet.".into()];
                } else {
                    self.closeout_lines = rows
                        .iter()
                        .flat_map(|r| {
                            // TillCloseoutView flattens the Z fields.
                            let z = r;
                            vec![format!(
                                "Z till {}… · sales {} ({}) · expected {} · counted {} · over/short {} · deposit {}",
                                &r["till_id"].as_str().unwrap_or("?")[..r["till_id"].as_str().unwrap_or("?").len().min(8)],
                                z["sale_count"],
                                cell_text(&z["gross_sales"]),
                                cell_text(&z["expected_cash"]),
                                cell_text(&z["counted_cash"]),
                                cell_text(&z["over_short"]),
                                cell_text(&z["bank_deposit"])
                            )]
                        })
                        .collect();
                }
                self.status_msg = Some((false, format!("{} recent closeouts.", rows.len())));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Closeouts: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn close_till(&mut self) {
        let Some((base, tok)) = self.edge_auth("Closing the till") else {
            return;
        };
        let counted = parse_cents(&self.counted_text);
        let money_json = |cents: i64| serde_json::json!({"amount": format!("{}.{:02}", cents / 100, (cents % 100).abs()), "currency": "Cad"});
        let mut body = serde_json::json!({"counted_cash": money_json(counted)});
        if !self.retained_text.trim().is_empty() {
            body["retained_float"] = money_json(parse_cents(&self.retained_text));
        }
        if !self.close_notes.trim().is_empty() {
            body["notes"] = serde_json::json!(self.close_notes.trim());
        }
        let id = self.till_id.clone();
        match http_post(&base, &format!("/pos/tills/{id}/close"), &body, Some(&tok)) {
            Ok((200, v)) | Ok((201, v)) => {
                self.closeout_lines = flatten_json(&v, 200);
                self.till_line = "Till closed (Z). Open a new till for the next shift.".into();
                self.status_msg = Some((
                    false,
                    format!(
                        "Till closed. Expected {}, counted {}, over/short {}.",
                        cell_text(&v["expected_cash"]),
                        cell_text(&v["counted_cash"]),
                        cell_text(&v["over_short"])
                    ),
                ));
                // Backend Z CSV for Save CSV.
                if let Ok((200, cv)) = http_get(
                    &base,
                    &format!("/pos/tills/{id}/closeout?format=csv"),
                    Some(&tok),
                ) {
                    if let Some(raw) = cv["raw"].as_str() {
                        self.closeout_csv = Some((format!("z-closeout-{id}.csv"), raw.to_string()));
                    }
                }
                self.till_id.clear();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Close till: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    /// Labelled demo rows for Reports screenshots only.
    pub(crate) fn demo_reports_rows(&mut self, closeout: bool) {
        self.screen = Screen::Reports;
        self.status_msg = Some((
            false,
            "DEMO rows (seed data) for layout preview — Run/Load pulls real edge data.".into(),
        ));
        if closeout {
            self.report_tab = 1;
            self.till_id = "demo-till".into();
            self.till_line = "Till demo… · open · float 150.00 (DEMO)".into();
            self.counted_text = "262.00".into();
            self.closeout_lines = vec![
                "X report (DEMO): sales 12 · gross 1,240.00 · tax 132.86".into(),
                "cash 640.00 · card 480.00 · charge 120.00".into(),
                "expected cash 790.00 · payouts 0.00".into(),
            ];
            self.closeout_csv = Some((
                "x-report-demo.csv".into(),
                "section,key,count,amount\nmetric,sales,12,1240.00\n".into(),
            ));
        } else {
            self.report_tab = 0;
            self.report_title = "Sales by vendor (DEMO rows)".into();
            self.report_table = Some((
                vec![
                    "vendor".into(),
                    "sales".into(),
                    "gross".into(),
                    "tax".into(),
                ],
                vec![
                    vec![
                        "Benjamin Moore".into(),
                        "42".into(),
                        "8120.50".into(),
                        "974.46".into(),
                    ],
                    vec![
                        "Sansin".into(),
                        "17".into(),
                        "2210.00".into(),
                        "265.20".into(),
                    ],
                    vec![
                        "Bennett".into(),
                        "9".into(),
                        "640.25".into(),
                        "76.83".into(),
                    ],
                ],
            ));
            self.report_lines = vec!["(table above; DEMO)".into()];
        }
    }
}
