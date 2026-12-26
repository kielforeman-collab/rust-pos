//! First-run setup screen and demo settings rows.

use crate::*;

impl App {
    /// Edge setup-status is truth: needs_setup exactly when the
    /// users table is empty. A DB with users never triggers setup.
    pub(crate) fn check_setup_status(&mut self) {
        let Some(base) = self.edge_base.clone() else {
            return;
        };
        if let Ok((200, v)) = http_get(&base, "/pos/auth/setup-status", None) {
            self.needs_setup = v["needs_setup"].as_bool().unwrap_or(false);
            if self.needs_setup {
                self.setup_dismissed = false;
            }
        }
    }

    pub(crate) fn setup_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        self.header(
            ui,
            "First-run setup",
            if self.setup_demo {
                "DEMO preview of the setup screen (seed data)"
            } else {
                "New store — create the first admin, all in the GUI"
            },
        );
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(520.0);
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Store")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                        ui.horizontal(|ui| {
                            ui.add_sized([150.0, 36.0], egui::Label::new(label));
                            ui.add_sized([320.0, 36.0], egui::TextEdit::singleline(buf));
                        });
                    };
                    field(ui, "Store name", &mut self.su_store_name);
                    field(ui, "Store code", &mut self.su_store_code);
                    field(ui, "Country (CA/US)", &mut self.su_country);
                    field(ui, "Province/Region", &mut self.su_region);
                    field(ui, "Currency", &mut self.su_currency);
                    field(ui, "Timezone", &mut self.su_timezone);
                    ui.label(
                        egui::RichText::new(format!("Database: {}", self.db_path))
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
                        egui::RichText::new("First admin (you)")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                        ui.horizontal(|ui| {
                            ui.add_sized([150.0, 36.0], egui::Label::new(label));
                            ui.add_sized([320.0, 36.0], egui::TextEdit::singleline(buf));
                        });
                    };
                    field(ui, "Your name", &mut self.su_admin_name);
                    field(ui, "Email", &mut self.su_admin_email);
                    ui.horizontal(|ui| {
                        ui.add_sized([150.0, 36.0], egui::Label::new("Password"));
                        ui.add_sized(
                            [320.0, 36.0],
                            egui::TextEdit::singleline(&mut self.su_password)
                                .password(true)
                                .hint_text("at least 8 characters"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized([150.0, 36.0], egui::Label::new("Confirm password"));
                        ui.add_sized(
                            [320.0, 36.0],
                            egui::TextEdit::singleline(&mut self.su_password2).password(true),
                        );
                    });
                    ui.label(
                        egui::RichText::new(
                            "Your password is hashed by the edge (Argon2id) and never \
                             logged or stored in plaintext. No CLI or env steps.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [220.0, 44.0],
                                egui::Button::new(
                                    egui::RichText::new("Create store + admin")
                                        .size(16.0)
                                        .strong()
                                        .color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.do_setup();
                        }
                        if ui.button("Browse read-only first").clicked() {
                            self.setup_dismissed = true;
                            self.setup_banner = self.edge_base.is_none();
                        }
                    });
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

    pub(crate) fn do_setup(&mut self) {
        if self.setup_demo {
            self.status_msg = Some((
                true,
                "DEMO preview only — setup runs for real on a fresh database.".into(),
            ));
            return;
        }
        let Some(base) = self.edge_base.clone() else {
            self.status_msg = Some((
                true,
                "Setup needs the embedded edge: enable live mode (or COPY MODE) first.".into(),
            ));
            return;
        };
        if self.su_store_name.trim().is_empty() {
            self.status_msg = Some((true, "Store name is required.".into()));
            return;
        }
        if self.su_admin_email.trim().is_empty() || !self.su_admin_email.contains('@') {
            self.status_msg = Some((true, "Admin email looks wrong.".into()));
            return;
        }
        if self.su_password.chars().count() < 8 {
            self.status_msg = Some((true, "Password must be at least 8 characters.".into()));
            return;
        }
        if self.su_password != self.su_password2 {
            self.status_msg = Some((true, "Passwords do not match.".into()));
            return;
        }
        let body = serde_json::json!({
            "email": self.su_admin_email.trim(),
            "display_name": self.su_admin_name.trim(),
            "password": self.su_password,
        });
        match http_post(&base, "/pos/auth/setup", &body, None) {
            Ok((201, v)) | Ok((200, v)) => {
                let token = v["token"].as_str().unwrap_or_default().to_string();
                let name = v["display_name"]
                    .as_str()
                    .unwrap_or(&self.su_admin_name)
                    .to_string();
                self.su_password.clear();
                self.su_password2.clear();
                self.session_user_id = v["user_id"].as_str().unwrap_or("").to_string();
                self.session_role = v["role"].as_str().unwrap_or("Admin").to_string();
                self.session = Some((token.clone(), name.clone()));
                self.settings_fetched = [false; 9];
                self.needs_setup = false;
                self.setup_banner = false;
                // Store identity through the real admin endpoint,
                // now that the new admin is signed in.
                let store_body = serde_json::json!({
                    "name": self.su_store_name.trim(),
                    "code": self.su_store_code.trim(),
                    "country_code": self.su_country.trim(),
                    "region_code": self.su_region.trim(),
                    "currency": self.su_currency.trim(),
                    "timezone": self.su_timezone.trim(),
                });
                match http_post(&base, "/admin/store", &store_body, Some(&token)) {
                    Ok((200, sv)) => {
                        self.store_name = sv["store"]["name"]
                            .as_str()
                            .unwrap_or(&self.su_store_name)
                            .to_string();
                        self.sf_name = self.store_name.clone();
                        self.status_msg = Some((
                            false,
                            format!(
                                "Welcome, {name}. Store + admin created and you are signed in. \
                                 Add products/customers next, or set printers in Settings -> Hardware."
                            ),
                        ));
                    }
                    Ok((st, sv)) => {
                        self.status_msg = Some((
                            true,
                            format!(
                                "Admin created and signed in, but store save failed: {} — fix it in Settings -> Store.",
                                plain_edge_error(st, &sv)
                            ),
                        ));
                    }
                    Err(e) => {
                        self.status_msg = Some((
                            true,
                            format!("Admin created; store save failed: {e} — fix it in Settings -> Store."),
                        ));
                    }
                }
                self.screen = Screen::Settings;
                self.settings_tab = 0;
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Setup: {}", plain_edge_error(st, &v))));
                if st == 409 {
                    self.needs_setup = false;
                }
            }
            Err(e) => self.status_msg = Some((true, format!("Setup failed: {e}"))),
        }
    }

    /// Labelled demo rows for Settings screenshots only
    /// (--demo-settings, seed DB); never presented as real data.
    pub(crate) fn demo_settings_rows(&mut self) {
        self.status_msg = Some((
            false,
            "DEMO rows (seed data) for layout preview — Load pulls the real edge data.".into(),
        ));
        self.admin_users = vec![
            AdminUserRow {
                id: "demo-1".into(),
                email: "admin@example.invalid".into(),
                name: "Demo Admin".into(),
                role: "Admin".into(),
                active: true,
                has_password: true,
                has_pin: true,
            },
            AdminUserRow {
                id: "demo-2".into(),
                email: "counter@example.invalid".into(),
                name: "Demo Counter".into(),
                role: "Cashier".into(),
                active: true,
                has_password: false,
                has_pin: true,
            },
            AdminUserRow {
                id: "demo-3".into(),
                email: "old@example.invalid".into(),
                name: "Demo Former Staff".into(),
                role: "SalesAssociate".into(),
                active: false,
                has_password: true,
                has_pin: false,
            },
        ];
        self.select_user(0);
        self.hw_lines = vec![
            "DEMO: Effective terminal: standalone (from default)".into(),
            "DEMO: Reader: — · Location: —".into(),
            "DEMO diagnostics: printer FAIL (no printer on seed), terminal PASS".into(),
        ];
        self.price_level_lines = vec![
            "Retail (retail) — 0% off list".into(),
            "Gold (gold) — 20% off list".into(),
            "WS (ws) — 25% off list".into(),
            "Platinum (platinum) — 30% off list".into(),
        ];
        self.price_level_edits = vec![
            (
                "01a21a4d-4000-7000-8000-000000000001".into(),
                "Retail (retail)".into(),
                "0".into(),
            ),
            (
                "01a21a4d-4000-7000-8000-000000000002".into(),
                "Gold (gold)".into(),
                "20".into(),
            ),
            (
                "01a21a4d-4000-7000-8000-000000000003".into(),
                "WS (ws)".into(),
                "25".into(),
            ),
            (
                "01a21a4d-4000-7000-8000-000000000004".into(),
                "Platinum (platinum)".into(),
                "30".into(),
            ),
        ];
        self.pricing_rules = vec![PricingRuleLite {
            id: "demo-rule".into(),
            label: "#10 pct_off_list = 20 · min qty 1 · level demo… (DEMO)".into(),
            calc_method: "pct_off_list".into(),
            calc_value: "20".into(),
            min_margin: String::new(),
        }];
        self.rule_sel = Some(0);
        self.rule_method = "pct_off_list".into();
        self.rule_value = "20".into();
        self.backups = vec![BackupRow {
            name: "rust-pos-backup-DEMO.db".into(),
            created: "2026-12-25T00:00:00Z".into(),
            size_bytes: 12_345_678,
        }];
        self.backups_dir = "(demo) backups folder".into();
        self.audit_lines = vec![
            "2026-12-25T00:00 · sale.complete · transaction DEMO · by Demo Admin".into(),
            "2026-12-25T00:01 · price.edit · pricing_rules DEMO · by Demo Admin".into(),
        ];
        self.sync_line = "Sync & HQ: 0 pending, 0 dead-letter, last synced never. (DEMO)".into();
        self.email_line = "Email: sent log empty. (DEMO)".into();
        self.tax_lines = vec![
            "Active preset CA / BC: total 0.12".into(),
            "  GST 0.05".into(),
            "  PST 0.07".into(),
            "Eco-fee rules for CA / BC: (demo count)".into(),
        ];
        // Slice 26 demo editor rows (labelled DEMO, seed values).
        self.tax_rate_edits = vec![
            TaxRateEdit {
                id: "demo-gst".into(),
                kind: "GST".into(),
                rate_text: "0.05".into(),
                orig_text: "0.05".into(),
            },
            TaxRateEdit {
                id: "demo-pst".into(),
                kind: "PST".into(),
                rate_text: "0.07".into(),
                orig_text: "0.07".into(),
            },
        ];
        self.eco_rate_edits = vec![EcoRateEdit {
            id: "demo-eco".into(),
            category: "architectural_paint".into(),
            min_volume_ml: 101,
            max_volume_ml: 1000,
            fee_text: "0.75".into(),
            orig_text: "0.75".into(),
        }];
        self.tax_eco_unverified = "UNVERIFIED: BC EHF rates unverified (DEMO rows).".into();
        self.smtp_host = "mail.example.invalid".into();
        self.smtp_port = "587".into();
        self.smtp_tls = "starttls".into();
        self.smtp_username = "store@example.invalid".into();
        self.smtp_password.clear();
        self.smtp_from = "store@example.invalid".into();
        self.smtp_password_set = true;
        self.smtp_configured = true;
        self.smtp_status = "Configured (DEMO).".into();
    }
}
