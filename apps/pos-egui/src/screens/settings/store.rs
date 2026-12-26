//! Settings tab 0: Store profile & currency.

use super::need_signin;
use crate::*;

impl App {
    pub(super) fn settings_tab_store(&mut self, ui: &mut egui::Ui, theme: Theme, signed_in: bool) {
        card(theme, ui, |ui| {
            ui.label(
                egui::RichText::new("Store")
                    .strong()
                    .color(theme.accent)
                    .size(17.0),
            );
            let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                ui.horizontal(|ui| {
                    ui.add_sized([170.0, 34.0], egui::Label::new(label));
                    ui.add_sized([360.0, 34.0], egui::TextEdit::singleline(buf));
                });
            };
            field(ui, "Store name", &mut self.sf_name);
            field(ui, "Store code", &mut self.sf_code);
            field(ui, "Country (CA/US)", &mut self.sf_country);
            field(ui, "Province/Region", &mut self.sf_region);
            field(ui, "Postal code", &mut self.sf_postal);
            field(ui, "Currency (CAD/USD)", &mut self.sf_currency);
            field(ui, "Timezone", &mut self.sf_timezone);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Load from edge").clicked() {
                    self.fetch_store_settings();
                }
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Save store setup").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.save_store_settings();
                }
            });
            need_signin(theme, signed_in, ui, "Saving store setup");
            ui.label(
                egui::RichText::new(
                    "Country/region pick the backend tax + eco-fee preset (Tax & eco tab). \
                             Save is POST /admin/store (Admin) through the embedded edge.",
                )
                .size(15.0)
                .color(theme.muted),
            );
        });
    }

    pub(crate) fn fetch_store_settings(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading store settings") else {
            return;
        };
        match http_get(&base, "/admin/store", Some(&tok)) {
            Ok((200, v)) => {
                let st = &v["store"];
                let get = |k: &str| st[k].as_str().unwrap_or("").to_string();
                self.sf_name = get("name");
                self.sf_code = get("code");
                self.sf_country = get("country_code");
                self.sf_region = get("region_code");
                self.sf_postal = get("postal_code");
                self.sf_currency = get("currency");
                self.sf_timezone = get("timezone");
                self.settings_tax_line = match v["active_tax_preset"].as_object() {
                    Some(t) => format!(
                        "Active tax preset {} / {}: total {} · eco-fee rules {}",
                        t["country_code"].as_str().unwrap_or(""),
                        t["region_code"].as_str().unwrap_or(""),
                        t["total_rate"].as_str().unwrap_or(""),
                        v["active_eco_fee_rule_count"]
                    ),
                    None => "No built-in tax preset for this jurisdiction (tax = 0).".into(),
                };
                // Tax & eco tab detail (slice 12): active preset
                // components + eco count + available presets, all
                // from the same /admin/store response.
                let mut lines = vec![self.settings_tax_line.clone()];
                if let Some(t) = v["active_tax_preset"].as_object() {
                    if let Some(comps) = t["components"].as_array() {
                        for c in comps {
                            lines.push(format!(
                                "  {} rate {}",
                                c["kind"].as_str().unwrap_or("?"),
                                c["rate"].as_str().unwrap_or("?")
                            ));
                        }
                    }
                }
                lines.push(format!(
                    "Eco-fee rules matching {} / {}: {}",
                    self.sf_country, self.sf_region, v["active_eco_fee_rule_count"]
                ));
                if let Some(presets) = v["available_presets"].as_array() {
                    lines.push(format!("Available presets ({}):", presets.len()));
                    for pr in presets {
                        lines.push(format!(
                            "  {} / {} total {} · eco rules {}",
                            pr["country_code"].as_str().unwrap_or("?"),
                            pr["region_code"].as_str().unwrap_or("?"),
                            pr["total_rate"].as_str().unwrap_or("?"),
                            pr["eco_fee_rule_count"]
                        ));
                    }
                }
                self.tax_lines = lines;
                self.status_msg = Some((false, "Store settings loaded from edge.".into()));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn save_store_settings(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving store setup") else {
            return;
        };
        let body = serde_json::json!({
            "name": self.sf_name, "code": self.sf_code,
            "country_code": self.sf_country, "region_code": self.sf_region,
            "postal_code": self.sf_postal, "currency": self.sf_currency,
            "timezone": self.sf_timezone,
        });
        match http_post(&base, "/admin/store", &body, Some(&tok)) {
            Ok((200, v)) => {
                self.store_name = v["store"]["name"]
                    .as_str()
                    .unwrap_or(&self.sf_name)
                    .to_string();
                self.status_msg = Some((false, "Store setup saved.".into()));
                self.fetch_store_settings();
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }
}
