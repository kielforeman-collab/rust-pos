//! Settings screen split by tab (Phase 3B, moved verbatim from settings.rs).

use crate::*;

mod about;
mod hardware;
mod ops_admin;
mod pricing;
mod setup;
mod store;
mod tax_eco;
mod tint_mcp;
mod users;

#[cfg(feature = "selftest")]
pub(crate) use ops_admin::smtp_post_body;
#[cfg(feature = "selftest")]
pub(crate) use tax_eco::{
    parse_tax_eco_response, rate_percent_label, tax_eco_changes, valid_decimal_text,
};

pub(super) fn need_signin(theme: Theme, signed_in: bool, ui: &mut egui::Ui, what: &str) {
    if !signed_in {
        ui.label(
            egui::RichText::new(format!(
                "{what} needs COPY MODE or live mode plus an Admin sign-in (Till). \
                 Default launch is read-only and never writes the real database."
            ))
            .size(15.0)
            .color(theme.muted),
        );
    }
}

impl App {
    pub(crate) fn settings_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        self.header(
            ui,
            "Settings",
            "Store, users, hardware, pricing, tint, data — dead easy, all GUI",
        );
        // Sub-nav tabs (slice 12): one row, fits 1366 wide.
        ui.horizontal(|ui| {
            for (i, label) in SETTINGS_TABS.iter().enumerate() {
                let selected = self.settings_tab == i;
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
                    self.settings_tab = i;
                }
            }
        });
        ui.add_space(8.0);
        // First visit to a data tab while signed in loads it once;
        // signed-out tabs explain themselves instead of erroring.
        if self.session.is_some() && !self.settings_fetched[self.settings_tab] {
            self.settings_fetched[self.settings_tab] = true;
            match self.settings_tab {
                0 => self.fetch_store_settings(),
                1 => {
                    self.fetch_store_settings();
                    self.fetch_tax_eco_rates();
                }
                2 => self.fetch_users(),
                3 => self.fetch_hardware(),
                4 => self.fetch_pricing(),
                6 => {
                    self.fetch_backups();
                    self.fetch_audit();
                    self.fetch_sync_email();
                    self.fetch_smtp_settings();
                }
                _ => {}
            }
        }
        let signed_in = self.session.is_some();
        match self.settings_tab {
            0 => self.settings_tab_store(ui, theme, signed_in),
            1 => self.settings_tab_tax_eco(ui, theme, signed_in),
            2 => self.settings_tab_users(ui, theme, signed_in),
            3 => self.settings_tab_hardware(ui, theme, signed_in),
            4 => self.settings_tab_pricing(ui, theme, signed_in),
            5 => self.settings_tab_tint_mcp(ui, theme),
            6 => self.settings_tab_ops_admin(ui, theme, signed_in),
            7 => self.settings_tab_appearance(ui, theme),
            _ => self.settings_tab_about(ui, theme),
        }
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                theme.error
            } else {
                theme.accent_dark
            }));
        }
    }
}
