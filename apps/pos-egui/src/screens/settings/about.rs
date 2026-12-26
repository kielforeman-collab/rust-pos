//! Settings tabs 7 & 8: Appearance and About.

use crate::*;

impl App {
    pub(super) fn settings_tab_appearance(&mut self, ui: &mut egui::Ui, theme: Theme) {
        card(theme, ui, |ui| {
            ui.label(
                egui::RichText::new("Appearance")
                    .strong()
                    .color(theme.accent)
                    .size(17.0),
            );
            ui.horizontal(|ui| {
                ui.label("Navigation");
                if ui.selectable_label(!self.nav_top, "Left").clicked() {
                    self.nav_top = false;
                    save_nav_top(false);
                }
                if ui.selectable_label(self.nav_top, "Top").clicked() {
                    self.nav_top = true;
                    save_nav_top(true);
                }
            });
            ui.horizontal(|ui| {
                ui.label("Theme");
                for t in [CLEAN_THEME, EXPANSE_THEME, LCARS_THEME] {
                    if ui.selectable_label(theme.name == t.name, t.name).clicked() {
                        self.theme = t;
                        save_theme(t.name);
                        style(ui.ctx(), t);
                    }
                }
            });
            ui.label(format!(
                "Fonts: body {} · small {} · heading {}",
                theme.font_body, theme.font_small, theme.font_heading
            ));
            ui.label(
                egui::RichText::new(
                    "Nav, theme and tint MCP commands persist in the GUI config file.",
                )
                .size(15.0)
                .color(theme.muted),
            );
        });
    }

    pub(super) fn settings_tab_about(&mut self, ui: &mut egui::Ui, theme: Theme) {
        card(theme, ui, |ui| {
            ui.label(
                egui::RichText::new("About")
                    .strong()
                    .color(theme.accent)
                    .size(17.0),
            );
            ui.label(format!("Rust POS egui v{}", env!("CARGO_PKG_VERSION")));
            ui.label(format!(
                "Store: {} · {} products · {} customers",
                self.store_name,
                self.products.len(),
                self.customers.len()
            ));
            ui.label(format!("Database: {}", self.db_path));
            ui.label(if self.live_mode {
                format!("Mode: LIVE ({})", self.db_path)
            } else if self.edge_base.is_some() {
                format!(
                    "Mode: COPY MODE ({})",
                    self.checkout_db_label.clone().unwrap_or_default()
                )
            } else {
                "Mode: read-only (Enable live mode on Customers/Till to write)".to_string()
            });
            ui.label(match &self.session {
                Some((_, who)) => format!("Signed in: {who}"),
                None => "Signed in: no (sign in on Till in COPY MODE)".to_string(),
            });
            ui.label(if self.needs_setup {
                "First-run setup: still needed (no users yet)"
            } else {
                "First-run setup: complete (users exist)"
            });
            ui.label(format!("DB load {:.1} ms", self.db_load_ms));
        });
    }
}
