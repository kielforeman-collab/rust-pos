//! Shared App shell helpers (header, live mode, reload,
//! sign-in). Slice 16 modular screens split: moved verbatim
//! from main.rs, pub(crate) visibility only.

use crate::*;

impl App {
    /// True when any dialog/window owns the keyboard; F-keys and
    /// screen-level shortcuts must not fire behind it.
    pub(crate) fn any_modal_open(&self) -> bool {
        self.draft_prompt.is_some()
            || self.void_open
            || self.doc_view.is_some()
            || self.deposit_open
            || self.override_open
            || self.layaway_pay.is_some()
            || self.crm_note_open
            || self.help_open
            || self.misc_open
            || self.map_open
            || self.disc_open
            || self.tender_open
            || self.close_confirm
            || self.restore_confirm.is_some()
            || self.colour_history_open
    }

    pub(crate) fn header(&self, ui: &mut egui::Ui, title: &str, subtitle: &str) {
        let theme = self.theme;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).heading().strong());
            ui.add_space(10.0);
            ui.label(egui::RichText::new(subtitle).color(theme.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let who = self
                    .till_customer
                    .and_then(|i| self.customers.get(i))
                    .map(|c| format!("{} — {}", c.account, c.name))
                    .unwrap_or_else(|| "Walk-in customer".to_string());
                ui.label(egui::RichText::new(who).color(theme.accent).strong());
            });
        });
        ui.add_space(8.0);
    }

    /// Slice 24: Till header with the invoice number in the header
    /// row. If a sale was completed this session show its real
    /// doc number; otherwise a plain placeholder — never invent one.
    pub(crate) fn till_header(&self, ui: &mut egui::Ui, title: &str) {
        let theme = self.theme;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).heading().strong());
            ui.add_space(10.0);
            ui.label(egui::RichText::new("Till 1 · Order Entry").color(theme.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let who = self
                    .till_customer
                    .and_then(|i| self.customers.get(i))
                    .map(|c| format!("{} — {}", c.account, c.name))
                    .unwrap_or_else(|| "Walk-in customer".to_string());
                ui.label(egui::RichText::new(who).color(theme.accent).strong());
                ui.add_space(10.0);
                if let Some(txn) = &self.last_txn {
                    ui.label(
                        egui::RichText::new(format!("Invoice {}", txn.doc))
                            .strong()
                            .color(theme.ink),
                    );
                } else {
                    ui.label(
                        egui::RichText::new("Invoice # assigned on Complete").color(theme.muted),
                    );
                }
            });
        });
        ui.add_space(8.0);
    }

    /// Start the embedded edge on the REAL store DB after an explicit
    /// click — same embedded-edge shape the Tauri app uses. Until this
    /// is clicked the GUI is read-only and never writes the real DB.
    pub(crate) fn enable_live_mode(&mut self) {
        if self.edge_base.is_some() {
            return;
        }
        match start_edge(
            &self.db_path,
            &self.store_id,
            &self.org_id,
            &self.store_name,
        ) {
            Ok(base) => {
                self.edge_base = Some(base);
                self.live_mode = true;
                self.checkout_db_label = Some(format!("LIVE: {}", self.db_path));
                self.status_msg = Some((
                    false,
                    "Live mode on. Sign in on Till, then saving writes to the real store database."
                        .into(),
                ));
                self.setup_banner = false;
                self.check_setup_status();
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Could not enable live mode: {e}")));
            }
        }
    }

    /// Which DB file the read-only views should read: the real
    /// DB in live/read-only mode, the copy in COPY MODE.
    pub(crate) fn view_db_path(&self) -> String {
        if self.live_mode || self.edge_base.is_none() {
            self.db_path.clone()
        } else {
            self.checkout_db_label
                .clone()
                .unwrap_or_else(|| self.db_path.clone())
        }
    }

    /// Re-read the Daily Work queues after a row action.
    pub(crate) fn refresh_daily(&mut self) {
        let path = self.view_db_path();
        self.daily = load_daily_work(&path);
    }

    /// Re-read catalog/customers after a save so lists show new rows.
    pub(crate) fn reload_catalog(&mut self) {
        let path = self.view_db_path();
        let (products, customers, vendors, _, _, _, _, _) = load_db(&path);
        self.products = products;
        self.customers = customers;
        self.vendors = vendors;
        self.daily = load_daily_work(&path);
        self.colours = load_colours(&path);
        // Slice 20: reps + AR callout follow the reloaded DB.
        self.salespeople = load_salespeople(&path);
        if self
            .salesperson_pick
            .map(|i| i >= self.salespeople.len())
            .unwrap_or(false)
        {
            self.salesperson_pick = None;
        }
        self.ar_cache = None;
        self.colour_query_cached.clear();
        self.inv_dirty = true;
        self.cust_dirty = true;
    }

    pub(crate) fn do_login(&mut self) {
        let Some(base) = self.edge_base.clone() else {
            return;
        };
        match http_post(
            &base,
            "/pos/auth/login",
            &serde_json::json!({
                "email": self.login_email.trim(),
                "password": self.login_password,
                "remember_me": false,
            }),
            None,
        ) {
            Ok((200, v)) => {
                let token = v["token"].as_str().unwrap_or_default().to_string();
                let name = v["display_name"]
                    .as_str()
                    .unwrap_or(&self.login_email)
                    .to_string();
                self.session_user_id = v["user_id"].as_str().unwrap_or("").to_string();
                self.session = Some((token, name.clone()));
                self.settings_fetched = [false; 9];
                self.login_password.clear();
                self.status_msg = Some((false, format!("Signed in as {name}.")));
                self.refresh_holds();
                self.refresh_reasons();
            }
            Ok((status, v)) => {
                self.status_msg =
                    Some((true, format!("Sign-in failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Sign-in failed: {e}"))),
        }
    }
}
