//! customers screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    pub(crate) fn customer_form(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let editing = matches!(self.cust_form, Some(Some(_)));
        card(theme, ui, |ui| {
            ui.label(
                egui::RichText::new(if editing {
                    "Edit Customer"
                } else {
                    "New Customer"
                })
                .strong()
                .size(17.0),
            );
            let row = |ui: &mut egui::Ui, a: &str, av: &mut String, b: &str, bv: &mut String| {
                ui.horizontal(|ui| {
                    ui.add_sized([90.0, 32.0], egui::Label::new(a));
                    ui.add_sized([260.0, 34.0], egui::TextEdit::singleline(av));
                    ui.add_sized([90.0, 32.0], egui::Label::new(b));
                    ui.add_sized([260.0, 34.0], egui::TextEdit::singleline(bv));
                });
            };
            row(
                ui,
                "Company",
                &mut self.cf_name,
                "Contact",
                &mut self.cf_contact,
            );
            row(ui, "Phone", &mut self.cf_phone, "Email", &mut self.cf_email);
            row(
                ui,
                "Address",
                &mut self.cf_address,
                "City",
                &mut self.cf_city,
            );
            row(
                ui,
                "Province",
                &mut self.cf_province,
                "Postal",
                &mut self.cf_postal,
            );
            row(ui, "Type", &mut self.cf_type, "Terms", &mut self.cf_terms);
            ui.horizontal(|ui| {
                ui.add_sized([90.0, 32.0], egui::Label::new("Notes"));
                ui.add_sized(
                    [610.0, 34.0],
                    egui::TextEdit::singleline(&mut self.cf_notes),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Save Customer").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.cust_save();
                }
                if ui.button("Cancel").clicked() {
                    self.cust_form = None;
                }
                ui.label(
                    egui::RichText::new("retail / contractor / commercial · account auto-assigned")
                        .color(theme.muted),
                );
            });
        });
    }

    pub(crate) fn cust_save(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving a customer") else {
            return;
        };
        let (first, last) = match self.cf_contact.trim().split_once(' ') {
            Some((f, l)) => (f.to_string(), l.to_string()),
            None => (self.cf_contact.clone(), String::new()),
        };
        let body = serde_json::json!({
            "customer_type": self.cf_type, "company_name": self.cf_name,
            "first_name": first, "last_name": last, "email": self.cf_email,
            "phone": self.cf_phone, "address_line1": self.cf_address,
            "city": self.cf_city, "province": self.cf_province,
            "postal_code": self.cf_postal, "notes": self.cf_notes,
            "payment_terms": self.cf_terms,
        });
        let path = match self.cust_form {
            Some(Some(i)) => format!("/pos/customers/{}", self.customers[i].id),
            _ => "/pos/customers".to_string(),
        };
        match http_post(&base, &path, &body, Some(&tok)) {
            Ok((200 | 201, v)) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Customer saved: {}",
                        v["account_number"].as_str().unwrap_or("ok")
                    ),
                ));
                self.cust_form = None;
                self.reload_catalog();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn cust_fetch_tab(&mut self, c: &Customer) {
        // Slice 5: Contacts / Special Pricing / Email History read
        // the real tables directly (crm_activities, pricing_rules,
        // email_sent_log all carry customer_id) — no edge route
        // needed, works read-only. Multi-contact *records* are
        // still a backend gap; contact activity is real.
        if matches!(self.cust_tab, 1 | 6 | 9) {
            self.cust_tab_lines = self.cust_tab_local(c);
            if self.cust_tab == 1 {
                self.load_contact_rows(c);
            }
            return;
        }
        let Some((base, tok)) = self.edge_auth("Loading customer tab") else {
            return;
        };
        let path = match self.cust_tab {
            2 => format!("/pos/customers/{}/jobs", c.id),
            4 | 5 => format!("/ar/customers/{}/summary", c.id),
            _ => format!("/pos/customers/{}/transactions", c.id),
        };
        match http_get(&base, &path, Some(&tok)) {
            Ok((200, v)) => {
                let rows = v
                    .as_array()
                    .cloned()
                    .or_else(|| v["rows"].as_array().cloned())
                    .or_else(|| v["jobs"].as_array().cloned())
                    .unwrap_or_else(|| vec![v.clone()]);
                if self.cust_tab == 7 {
                    let total: i64 = rows.iter().map(|r| money_cents(&r["grand_total"])).sum();
                    self.cust_tab_lines = vec![format!(
                        "{} transactions · total {}",
                        rows.len(),
                        money(total)
                    )];
                } else {
                    self.cust_tab_lines = rows
                        .iter()
                        .take(20)
                        .map(|r| {
                            let a = r["job_code"]
                                .as_str()
                                .or(r["doc_number"].as_str())
                                .unwrap_or("");
                            let b = r["job_name"]
                                .as_str()
                                .or(r["doc_type"].as_str())
                                .unwrap_or("");
                            let t = money_cents(&r["grand_total"]);
                            if t != 0 {
                                format!("{a} {b} {}", money(t))
                            } else if !a.is_empty() {
                                format!("{a} {b}")
                            } else {
                                r.to_string().chars().take(140).collect()
                            }
                        })
                        .collect();
                }
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn load_contact_rows(&mut self, c: &Customer) {
        let path = if self.live_mode || self.edge_base.is_none() {
            self.db_path.clone()
        } else {
            self.checkout_db_label
                .clone()
                .unwrap_or_else(|| self.db_path.clone())
        };
        self.contact_rows.clear();
        let Some(conn) = open_ro(&path) else { return };
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id,name,role,COALESCE(email,''),COALESCE(phone,''),is_primary FROM customer_contacts WHERE customer_id=?1 ORDER BY is_primary DESC,name") {
            if let Ok(rows) = stmt.query_map([&c.id], |r| Ok((
                r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?,
                r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)? != 0))) {
                self.contact_rows = rows.flatten().collect();
            }
        };
    }

    pub(crate) fn contact_save(&mut self, c: &Customer) {
        let Some((base, tok)) = self.edge_auth("Saving a contact") else {
            return;
        };
        let body = serde_json::json!({"name": self.ct_name, "role": self.ct_role,
            "email": self.ct_email, "phone": self.ct_phone, "is_primary": self.ct_primary, "notes": null});
        let path = if self.contact_edit_id.is_empty() {
            format!("/pos/customers/{}/contacts", c.id)
        } else {
            format!("/pos/customers/contacts/{}/update", self.contact_edit_id)
        };
        match http_post(&base, &path, &body, Some(&tok)) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((false, "Contact saved.".into()));
                self.contact_edit_id.clear();
                self.ct_name.clear();
                self.ct_role.clear();
                self.ct_email.clear();
                self.ct_phone.clear();
                self.ct_primary = false;
                self.load_contact_rows(c);
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn contact_delete(&mut self, c: &Customer, id: &str) {
        let Some((base, tok)) = self.edge_auth("Deleting a contact") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/customers/contacts/{id}/delete"),
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((false, "Contact deleted.".into()));
                self.load_contact_rows(c);
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    fn statement_period(&self) -> String {
        if self.report_from.trim().len() >= 7 {
            return self.report_from.trim()[..7].to_string();
        }
        // current month UTC via civil-from-days
        let days = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_secs() / 86400) as i64)
            .unwrap_or(0);
        let z = days + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        format!("{:04}-{:02}", if m <= 2 { y + 1 } else { y }, m)
    }

    /// Slice 17: save the frozen statement PDF (edge Typst render)
    /// to Downloads. Fails honestly when batch not run / no Typst.
    pub(crate) fn statement_save_pdf(&mut self, c: &Customer) {
        let Some((base, tok)) = self.edge_auth("Statement PDF") else {
            return;
        };
        let period = self.statement_period();
        match http_get_bytes(
            &base,
            &format!("/ar/statements/pdf?customer_id={}&period={period}", c.id),
            Some(&tok),
        ) {
            Ok((200, bytes)) if bytes.starts_with(b"%PDF") => {
                let home = std::env::var("HOME").unwrap_or_default();
                let dir = std::path::PathBuf::from(&home).join("Downloads");
                let dir = if dir.is_dir() {
                    dir
                } else {
                    std::path::PathBuf::from(&home)
                };
                let path = dir.join(format!("statement-{}-{period}.pdf", c.account));
                match std::fs::write(&path, &bytes) {
                    Ok(()) => {
                        self.status_msg =
                            Some((false, format!("Statement PDF saved: {}", path.display())))
                    }
                    Err(e) => {
                        self.status_msg = Some((true, format!("Statement PDF save failed: {e}")))
                    }
                }
            }
            Ok((st, bytes)) => {
                self.status_msg = Some((
                    true,
                    format!(
                        "Statement PDF failed (HTTP {st}): {}",
                        String::from_utf8_lossy(&bytes)
                            .chars()
                            .take(200)
                            .collect::<String>()
                    ),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Statement PDF failed: {e}"))),
        }
    }

    /// Slice 17: queue statement email (PDF attached at send time
    /// by edge; queued is never dressed as sent).
    pub(crate) fn statement_email(&mut self, c: &Customer) {
        let email = if !c.email.trim().is_empty() {
            c.email.trim().to_string()
        } else {
            self.contact_rows
                .iter()
                .find(|r| r.5 && !r.3.is_empty())
                .or_else(|| self.contact_rows.iter().find(|r| !r.3.is_empty()))
                .map(|r| r.3.clone())
                .unwrap_or_default()
        };
        if email.is_empty() || !email.contains('@') {
            self.status_msg = Some((
                true,
                "Statement email: no email on customer or contacts — add one first.".into(),
            ));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Statement email") else {
            return;
        };
        let period = self.statement_period();
        let payload = serde_json::json!({"recipient": email,
            "subject": format!("Statement {period} — {}", self.store_name),
            "body": format!("Your {period} statement is attached."),
            "customer_id": c.id, "transaction_id": null,
            "attachment_type": "statement", "attachment_ref": period});
        match http_post(&base, "/pos/email/queue", &payload, Some(&tok)) {
            Ok((200 | 201, v)) => {
                let st = v["status"].as_str().unwrap_or("queued");
                let err = v["error"].as_str().unwrap_or("");
                self.status_msg = Some((
                    st == "failed",
                    match st {
                        "sent" => format!("Statement {period} emailed to {email}."),
                        "failed" => {
                            format!("Statement email to {email} failed: {err} (kept for retry).")
                        }
                        _ => format!(
                            "Statement {period} queued for {email} — not sent yet{}.",
                            if err.is_empty() {
                                String::new()
                            } else {
                                format!(" ({err})")
                            }
                        ),
                    },
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn statement_action(&mut self, run: bool) {
        let Some((base, tok)) = self.edge_auth("Statements") else {
            return;
        };
        let cust = self
            .cust_detail
            .and_then(|i| self.customers.get(i))
            .map(|c| c.id.clone())
            .unwrap_or_default();
        // Period YYYY-MM from Reports From field, else current month (UTC).
        let period = if self.report_from.trim().len() >= 7 {
            self.report_from.trim()[..7].to_string()
        } else {
            let days = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| (d.as_secs() / 86400) as i64)
                .unwrap_or(0);
            // civil-from-days (Howard Hinnant algorithm)
            let z = days + 719468;
            let era = if z >= 0 { z } else { z - 146096 } / 146097;
            let doe = z - era * 146097;
            let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
            let y = yoe + era * 400;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            format!("{:04}-{:02}", if m <= 2 { y + 1 } else { y }, m)
        };
        let res = if run {
            http_post(
                &base,
                "/ar/statements/run",
                &serde_json::json!({"period": period}),
                Some(&tok),
            )
        } else {
            http_get(
                &base,
                &format!("/ar/statements/preview?customer_id={cust}&period={period}"),
                Some(&tok),
            )
        };
        match res {
            Ok((200 | 201, v)) => {
                self.cust_tab_lines = flatten_json(&v, 60);
                self.status_msg = Some((
                    false,
                    if run {
                        "Statement run complete (edge).".into()
                    } else {
                        "Statement preview loaded.".into()
                    },
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn cust_tab_local(&self, c: &Customer) -> Vec<String> {
        let path = if self.live_mode || self.edge_base.is_none() {
            self.db_path.clone()
        } else {
            self.checkout_db_label
                .clone()
                .unwrap_or_else(|| self.db_path.clone())
        };
        let Some(conn) = open_ro(&path) else {
            return vec!["Could not open store DB read-only.".into()];
        };
        let query = |sql: &str| -> Vec<Vec<String>> {
            let mut out = Vec::new();
            if let Ok(mut stmt) = conn.prepare(sql) {
                let cols = stmt.column_count();
                if let Ok(rows) = stmt.query_map([&c.id], |r| {
                    let mut row = Vec::new();
                    for i in 0..cols {
                        row.push(r.get::<_, Option<String>>(i)?.unwrap_or_default());
                    }
                    Ok(row)
                }) {
                    out = rows.flatten().collect();
                }
            }
            out
        };
        match self.cust_tab {
            1 => query(
                "SELECT substr(created_at,1,10), activity_type, subject,                  COALESCE(notes,'') FROM crm_activities                  WHERE customer_id = ?1 ORDER BY created_at DESC LIMIT 20",
            )
            .iter()
            .map(|r| {
                if r[3].is_empty() {
                    format!("{} · {} · {}", r[0], r[1], r[2])
                } else {
                    format!("{} · {} · {} — {}", r[0], r[1], r[2], r[3])
                }
            })
            .collect(),
            6 => query(
                "SELECT COALESCE(p.sku,'all products'), COALESCE(p.name,''),                  COALESCE(j.job_code,''), pr.calc_method, pr.calc_value,                  pr.min_qty, COALESCE(pr.effective_from,''),                  COALESCE(pr.effective_to,'') FROM pricing_rules pr                  LEFT JOIN products p ON p.id = pr.product_id                  LEFT JOIN customer_jobs j ON j.id = pr.job_id                  WHERE pr.customer_id = ?1 ORDER BY pr.priority LIMIT 20",
            )
            .iter()
            .map(|r| {
                let job = if r[2].is_empty() {
                    String::new()
                } else {
                    format!(" · job {}", r[2])
                };
                let eff = if r[6].is_empty() && r[7].is_empty() {
                    String::new()
                } else {
                    format!(" · {}..{}", r[6], r[7])
                };
                format!(
                    "{} {} — {} {}{} · min qty {}{}",
                    r[0], r[1], r[3], r[4], job, r[5], eff
                )
            })
            .collect(),
            _ => query(
                "SELECT substr(created_at,1,16), recipient, subject, status,                  attachment_type, COALESCE(attachment_ref,'')                  FROM email_sent_log WHERE customer_id = ?1                  ORDER BY created_at DESC LIMIT 20",
            )
            .iter()
            .map(|r| {
                let att = if r[4] == "none" {
                    String::new()
                } else {
                    format!(" · {} {}", r[4], r[5])
                };
                format!("{} · {} · {} [{}]{}", r[0], r[1], r[2], r[3], att)
            })
            .collect(),
        }
    }

    pub(crate) fn cust_add_job(&mut self, c: &Customer) {
        let Some((base, tok)) = self.edge_auth("Adding a job") else {
            return;
        };
        let body = serde_json::json!({"job_code": self.job_code, "job_name": self.job_name_new, "is_active": true});
        match http_post(
            &base,
            &format!("/pos/customers/{}/jobs", c.id),
            &body,
            Some(&tok),
        ) {
            Ok((200 | 201, _)) => {
                self.status_msg = Some((false, "Job added.".into()));
                self.job_code.clear();
                self.job_name_new.clear();
                self.cust_fetch_tab(c);
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn customers_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.cust_dirty {
            self.refilter_customers();
        }
        self.header(
            ui,
            "Customers",
            "Customer records — New Customer adds a record",
        );
        card(theme, ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Search").strong().color(theme.accent));
                let resp = ui.add_sized(
                    [420.0, 38.0],
                    egui::TextEdit::singleline(&mut self.cust_search)
                        .hint_text("Account, name, phone, email, city…")
                        .font(egui::FontId::new(16.0, egui::FontFamily::Proportional)),
                );
                if resp.changed() {
                    self.cust_dirty = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized(
                            [190.0, 44.0],
                            egui::Button::new(
                                egui::RichText::new("+ New Customer")
                                    .size(17.0)
                                    .strong()
                                    .color(theme.on_accent),
                            )
                            .fill(theme.accent),
                        )
                        .clicked()
                    {
                        self.cust_form = Some(None);
                        self.cf_name.clear();
                        self.cf_contact.clear();
                        self.cf_phone.clear();
                        self.cf_email.clear();
                        self.cf_address.clear();
                        self.cf_city.clear();
                        self.cf_province.clear();
                        self.cf_postal.clear();
                        self.cf_notes.clear();
                        self.cf_type = "retail".into();
                        self.cf_terms = "NET30".into();
                    }
                    ui.label(
                        egui::RichText::new(format!("{} customers", self.cust_filtered.len()))
                            .color(theme.muted),
                    );
                });
            });
        });
        if self.edge_base.is_none() {
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(theme.amber_bg)
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [ui.available_width() - 190.0, 44.0],
                            egui::Label::new(
                                egui::RichText::new(
                                    "Read-only right now, so Save is off. Enable live mode to add customers to the real store database (close the Tauri app first), then sign in on Till.",
                                )
                                .color(theme.amber_text),
                            )
                            .wrap(),
                        );
                        if ui
                            .add_sized(
                                [170.0, 40.0],
                                egui::Button::new(
                                    egui::RichText::new("Enable live mode")
                                        .strong()
                                        .color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.enable_live_mode();
                        }
                    });
                });
        } else if self.session.is_none() {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(if self.live_mode {
                    "Live mode on — sign in on Till, then + New Customer → Save Customer writes to the real database."
                } else {
                    "COPY MODE — sign in on Till, then + New Customer → Save Customer writes to the DB copy."
                })
                .color(theme.muted),
            );
        }
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(msg).strong().color(if *err {
                theme.error
            } else {
                theme.accent_dark
            }));
        }
        if self.cust_form.is_some() {
            self.customer_form(ui);
            ui.add_space(10.0);
        }
        ui.add_space(10.0);
        let detail_h = if self.cust_detail.is_some() {
            478.0 // slice17: tabs + contacts form fit at 1366x768
        } else {
            0.0
        };
        card(theme, ui, |ui| {
            let iw = ui.available_width();
            let name_w = (iw - 870.0).max(180.0);
            let type_x = 108.0 + name_w + 8.0;
            let phone_x = type_x + 118.0;
            let email_x = phone_x + 140.0;
            let city_x = email_x + 198.0;
            let level_x = city_x + 118.0;
            let (hrect, _) = ui.allocate_exact_size(egui::vec2(iw, 20.0), egui::Sense::hover());
            let hf = egui::FontId::new(theme.font_small, egui::FontFamily::Proportional);
            for (x, w, t) in [
                (0.0, 100.0, "ACCOUNT"),
                (108.0, name_w, "NAME"),
                (type_x, 110.0, "TYPE"),
                (phone_x, 140.0, "PHONE"),
                (email_x, 190.0, "EMAIL"),
                (city_x, 110.0, "CITY"),
                (level_x, 130.0, "PRICE LEVEL"),
            ] {
                col_text(ui, hrect, x, w, t, hf.clone(), theme.muted, false);
            }
            ui.separator();
            if self.customers.is_empty() {
                ui.add_space(36.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("No customers in this database yet.")
                            .size(17.0)
                            .color(theme.muted),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Click + New Customer (top right) to add the first one. \
                             Walk-in sales work without a customer record.",
                        )
                        .color(theme.muted),
                    );
                });
                ui.set_min_height(ui.available_height() - detail_h - 40.0);
            } else {
                let filtered = self.cust_filtered.clone();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(ui.available_height() - detail_h - 40.0)
                    .show_rows(ui, 30.0, filtered.len(), |ui, range| {
                        for row in range {
                            let c = &self.customers[filtered[row]];
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 30.0),
                                egui::Sense::click(),
                            );
                            if resp.clicked() || resp.double_clicked() {
                                self.cust_detail = Some(filtered[row]);
                            }
                            if self.cust_detail == Some(filtered[row]) {
                                ui.painter().rect_filled(rect, 0.0, theme.row_selected);
                            } else if row % 2 == 1 {
                                ui.painter().rect_filled(rect, 0.0, theme.row_alt);
                            }
                            let mono = egui::FontId::new(15.0, egui::FontFamily::Monospace);
                            let body =
                                egui::FontId::new(theme.font_body, egui::FontFamily::Proportional);
                            col_text(ui, rect, 0.0, 100.0, &c.account, mono, theme.ink, false);
                            col_text(
                                ui,
                                rect,
                                108.0,
                                name_w,
                                &c.name,
                                body.clone(),
                                theme.ink,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                type_x,
                                110.0,
                                &c.cust_type,
                                body.clone(),
                                theme.muted,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                phone_x,
                                140.0,
                                &c.phone,
                                body.clone(),
                                theme.ink,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                email_x,
                                190.0,
                                &c.email,
                                body.clone(),
                                theme.muted,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                city_x,
                                110.0,
                                &c.city,
                                body.clone(),
                                theme.ink,
                                false,
                            );
                            col_text(
                                ui,
                                rect,
                                level_x,
                                130.0,
                                if c.price_level.is_empty() {
                                    "Retail"
                                } else {
                                    &c.price_level
                                },
                                body,
                                theme.ink,
                                false,
                            );
                        }
                    });
            }
        });
        if let Some(di) = self.cust_detail {
            if let Some(c) = self.customers.get(di).cloned() {
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Customer {} — {}", c.account, c.name))
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                self.cust_detail = None;
                            }
                            if ui.button("Edit").clicked() {
                                self.cust_form = Some(Some(di));
                                self.cf_name = c.name.clone();
                                self.cf_contact = c.contact.clone();
                                self.cf_type = if c.cust_type.is_empty() {
                                    "retail".into()
                                } else {
                                    c.cust_type.clone()
                                };
                                self.cf_phone = c.phone.clone();
                                self.cf_email = c.email.clone();
                                self.cf_address = c.address.clone();
                                self.cf_city = c.city.clone();
                                self.cf_province = c.province.clone();
                                self.cf_postal = c.postal.clone();
                                self.cf_terms = c.terms.clone();
                                self.cf_notes = c.notes.clone();
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Use on Till").color(theme.on_accent),
                                    )
                                    .fill(theme.accent),
                                )
                                .clicked()
                            {
                                self.till_customer = Some(di);
                                self.price_level = level_index_for_customer(&c);
                                let mut notes = vec![format!(
                                    "Price level {} applied from customer record.",
                                    PRICE_LEVELS[self.price_level].0
                                )];
                                if c.require_po {
                                    notes.push("PO required.".into());
                                }
                                if c.require_job {
                                    notes.push("Job required.".into());
                                }
                                if c.credit_hold {
                                    notes.push("CREDIT HOLD — charge blocked.".into());
                                }
                                self.status_msg = Some((c.credit_hold, notes.join(" ")));
                                self.screen = Screen::Till;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    // Customer-record structure: identity | contact | credit
                    // Slice17: grid only on Properties tab so tab content
                    // (contacts form etc.) fits at 1366x768 no-scroll.
                    if self.cust_tab == 0 {
                        ui.horizontal_top(|ui| {
                            let field = |ui: &mut egui::Ui, label: &str, val: &str| {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [118.0, 20.0],
                                        egui::Label::new(
                                            egui::RichText::new(label)
                                                .size(15.0)
                                                .color(theme.muted),
                                        ),
                                    );
                                    ui.label(if val.is_empty() { "—" } else { val });
                                });
                            };
                            ui.vertical(|ui| {
                                field(ui, "Number", &c.account);
                                field(ui, "Type", &c.cust_type);
                                field(ui, "Company", &c.name);
                                field(ui, "Contact", &c.contact);
                                field(ui, "Address", &c.address);
                                field(
                                    ui,
                                    "City / Prov / Postal",
                                    &format!("{} {} {}", c.city, c.province, c.postal),
                                );
                            });
                            ui.add_space(36.0);
                            ui.vertical(|ui| {
                                field(ui, "Phone", &c.phone);
                                field(ui, "Email", &c.email);
                                field(
                                    ui,
                                    "Price Level",
                                    if c.price_level.is_empty() {
                                        "Retail"
                                    } else {
                                        &c.price_level
                                    },
                                );
                                field(ui, "Terms", &c.terms);
                            });
                            ui.add_space(36.0);
                            ui.vertical(|ui| {
                                field(
                                    ui,
                                    "Charge Account",
                                    if c.charge_enabled { "Yes" } else { "No" },
                                );
                                field(ui, "Credit Limit", &money(c.credit_limit_cents));
                                field(ui, "Credit Hold", if c.credit_hold { "YES" } else { "No" });
                                field(ui, "PO Required", if c.require_po { "Yes" } else { "No" });
                                field(ui, "Job Required", if c.require_job { "Yes" } else { "No" });
                            });
                        });
                        if !c.notes.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format!("Notes: {}", c.notes))
                                    .color(theme.muted),
                            );
                        }
                    }
                    ui.add_space(6.0);
                    // Kiel-approved tab structure. Properties is live
                    // (above); the rest are pending their data slice —
                    // labelled, never faked. Backend support is mapped
                    // in PLAN.md.
                    let tabs = [
                        "Properties",
                        "Contacts",
                        "Jobs",
                        "History",
                        "Aging",
                        "Credit",
                        "Special Pricing",
                        "Sales Summary",
                        "Sales Detail",
                        "Email History",
                    ];
                    ui.horizontal_wrapped(|ui| {
                        for (ti, tab) in tabs.iter().enumerate() {
                            let sel = self.cust_tab == ti;
                            let btn = egui::Button::new(egui::RichText::new(*tab).color(if sel {
                                theme.on_accent
                            } else {
                                theme.ink
                            }))
                            .fill(if sel {
                                theme.accent
                            } else {
                                theme.panel
                            });
                            if ui.add(btn).clicked() && !sel {
                                self.cust_tab = ti;
                                self.cust_tab_lines.clear();
                                if ti > 0 {
                                    self.cust_fetch_tab(&c);
                                }
                            }
                        }
                    });
                    if self.cust_tab == 1 {
                        ui.label(format!(
                            "Account contact: {} · {} · {}",
                            c.contact, c.phone, c.email
                        ));
                        ui.label(egui::RichText::new("Additional contacts (estimator / AP / site lead). Writes need live/copy mode + sign-in.").color(theme.muted));
                        let mut act: Option<(bool, usize)> = None; // (delete, row)
                        for (i, r) in self.contact_rows.clone().iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "{}{} · {} · {} · {}",
                                    if r.5 { "★ " } else { "" },
                                    r.1,
                                    r.2,
                                    r.4,
                                    r.3
                                ));
                                if ui.button("Edit").clicked() {
                                    self.contact_edit_id = r.0.clone();
                                    self.ct_name = r.1.clone();
                                    self.ct_role = r.2.clone();
                                    self.ct_email = r.3.clone();
                                    self.ct_phone = r.4.clone();
                                    self.ct_primary = r.5;
                                }
                                if ui.button("Delete").clicked() {
                                    act = Some((true, i));
                                }
                            });
                        }
                        if let Some((_, i)) = act {
                            let id = self.contact_rows[i].0.clone();
                            self.contact_delete(&c, &id);
                        }
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [170.0, 32.0],
                                egui::TextEdit::singleline(&mut self.ct_name).hint_text("Name"),
                            );
                            ui.add_sized(
                                [130.0, 32.0],
                                egui::TextEdit::singleline(&mut self.ct_role).hint_text("Role"),
                            );
                            ui.add_sized(
                                [190.0, 32.0],
                                egui::TextEdit::singleline(&mut self.ct_email).hint_text("Email"),
                            );
                            ui.add_sized(
                                [130.0, 32.0],
                                egui::TextEdit::singleline(&mut self.ct_phone).hint_text("Phone"),
                            );
                            ui.checkbox(&mut self.ct_primary, "Primary");
                            if ui
                                .button(if self.contact_edit_id.is_empty() {
                                    "Add contact"
                                } else {
                                    "Save contact"
                                })
                                .clicked()
                            {
                                self.contact_save(&c);
                            }
                        });
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Contact activity (crm_activities):")
                                .color(theme.muted),
                        );
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new("No contact activity recorded.")
                                    .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(4) {
                            ui.label(line);
                        }
                    } else if self.cust_tab == 6 {
                        ui.label(format!(
                            "Price level: {}",
                            if c.price_level.is_empty() {
                                "Retail"
                            } else {
                                &c.price_level
                            }
                        ));
                        ui.label(
                            egui::RichText::new(
                                "Contract pricing rules for this customer (pricing_rules):",
                            )
                            .color(theme.muted),
                        );
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "No contract rules — price level + discount cards apply.",
                                )
                                .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line);
                        }
                    } else if self.cust_tab == 9 {
                        ui.label(egui::RichText::new("Email history (email_sent_log — queued/sent/failed as recorded, never fake-sent):").color(theme.muted));
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new("No emails recorded for this customer.")
                                    .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line);
                        }
                    } else if self.cust_tab == 4 {
                        ui.horizontal(|ui| {
                            if ui.button("Statement preview").clicked() {
                                self.statement_action(false);
                            }
                            if ui.button("Run statements (month-end)").clicked() {
                                self.statement_action(true);
                            }
                            if ui.button("Save statement PDF").clicked() {
                                self.statement_save_pdf(&c);
                            }
                            if ui.button("Email statement").clicked() {
                                self.statement_email(&c);
                            }
                        });
                        ui.label(egui::RichText::new(
                            "Preview = frozen statement (run batch first) · Run = POST /ar/statements/run (Manager/Admin). Needs live/copy mode + sign-in.")
                            .size(15.0).color(theme.muted));
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line.clone());
                        }
                    } else if self.cust_tab > 0 {
                        if self.cust_tab == 2 {
                            ui.horizontal(|ui| {
                                ui.label("Job code");
                                ui.add_sized(
                                    [110.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.job_code),
                                );
                                ui.label("Job name");
                                ui.add_sized(
                                    [220.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.job_name_new),
                                );
                                if ui.button("Add Job").clicked() {
                                    self.cust_add_job(&c);
                                }
                            });
                        }
                        if self.cust_tab_lines.is_empty() {
                            ui.label(
                                egui::RichText::new("No rows (or sign in in COPY MODE to load).")
                                    .color(theme.muted),
                            );
                        }
                        for line in self.cust_tab_lines.iter().take(6) {
                            ui.label(line);
                        }
                    }
                });
            }
        }
    }
}
