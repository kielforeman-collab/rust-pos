//! Settings tab 4: Price levels and pricing rules.

use super::need_signin;
use crate::*;

impl App {
    pub(super) fn settings_tab_pricing(
        &mut self,
        ui: &mut egui::Ui,
        theme: Theme,
        signed_in: bool,
    ) {
        ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(560.0);
                        card(theme, ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Price levels (from backend)")
                                        .strong()
                                        .color(theme.accent)
                                        .size(17.0),
                                );
                                if ui.button("Load pricing").clicked() {
                                    self.fetch_pricing();
                                }
                            });
                            need_signin(theme, signed_in, ui, "Pricing");
                            if self.price_level_edits.is_empty() {
                                ui.label(
                                    egui::RichText::new("No levels loaded yet.")
                                        .size(15.0)
                                        .color(theme.muted),
                                );
                            }
                            let mut save_level = None;
                            for (i, row) in self.price_level_edits.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [250.0, 30.0],
                                        egui::Label::new(
                                            egui::RichText::new(&row.1).size(15.0),
                                        ),
                                    );
                                    ui.add_sized(
                                        [90.0, 30.0],
                                        egui::TextEdit::singleline(&mut row.2)
                                            .hint_text("20 or 20.5"),
                                    );
                                    ui.label(egui::RichText::new("% off list").size(15.0));
                                    if ui.button("Save").clicked() {
                                        save_level = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = save_level {
                                self.save_price_level(i);
                            }
                            ui.label(
                                egui::RichText::new(
                                    "Enter percent off list (0 to 90), e.g. 20 or 20.5. \
                                     Save posts the decimal fraction (20% = 0.20) to \
                                     POST /pricing/levels/{id} (PricingManage); \
                                     levels reload after save.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("Pricing rules")
                                    .strong()
                                    .color(theme.accent),
                            );
                            egui::ScrollArea::vertical()
                                .max_height(300.0)
                                .show(ui, |ui| {
                                    let mut pick = None;
                                    for (i, r) in self.pricing_rules.iter().enumerate() {
                                        if ui
                                            .selectable_label(self.rule_sel == Some(i), &r.label)
                                            .clicked()
                                        {
                                            pick = Some(i);
                                        }
                                    }
                                    if let Some(i) = pick {
                                        self.rule_sel = Some(i);
                                        let r = self.pricing_rules[i].clone();
                                        self.rule_method = r.calc_method;
                                        self.rule_value = r.calc_value;
                                        self.rule_margin = r.min_margin;
                                    }
                                });
                        });
                    });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 580.0).max(340.0));
                        card(theme, ui, |ui| {
                            ui.label(
                                egui::RichText::new("Edit selected rule")
                                    .strong()
                                    .color(theme.accent)
                                    .size(17.0),
                            );
                            let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                                ui.horizontal(|ui| {
                                    ui.add_sized([170.0, 34.0], egui::Label::new(label));
                                    ui.add_sized([240.0, 34.0], egui::TextEdit::singleline(buf));
                                });
                            };
                            field(ui, "Calc method", &mut self.rule_method);
                            field(ui, "Calc value", &mut self.rule_value);
                            field(ui, "Min margin floor", &mut self.rule_margin);
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Save rule").color(theme.on_accent),
                                    )
                                    .fill(theme.accent),
                                )
                                .clicked()
                            {
                                self.save_pricing_rule();
                            }
                            ui.label(
                                egui::RichText::new(
                                    "Save is POST /pricing/rules (PricingManage); the edge \
                                     min-margin guardrail can refuse a rule that prices below floor.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        });
                    });
                });
    }

    pub(crate) fn fetch_pricing(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading pricing") else {
            return;
        };
        match http_get(&base, "/pricing/levels", Some(&tok)) {
            Ok((200, v)) => {
                self.price_level_edits = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|l| {
                                let frac = match &l["discount_pct"] {
                                    serde_json::Value::String(t) => t.clone(),
                                    other => other.to_string(),
                                };
                                let pct = frac
                                    .parse::<rust_decimal::Decimal>()
                                    .map(|d| {
                                        (d * rust_decimal::Decimal::from(100))
                                            .normalize()
                                            .to_string()
                                    })
                                    .unwrap_or_else(|_| "?".into());
                                (
                                    l["id"].as_str().unwrap_or("").to_string(),
                                    format!(
                                        "{} ({})",
                                        l["name"].as_str().unwrap_or("?"),
                                        l["code"].as_str().unwrap_or("?")
                                    ),
                                    pct,
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.price_level_lines = self
                    .price_level_edits
                    .iter()
                    .map(|(_, label, pct)| format!("{label} — {pct}% off list"))
                    .collect();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Pricing: {}", plain_edge_error(st, &v))));
                return;
            }
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        }
        match http_get(&base, "/pricing/rules", Some(&tok)) {
            Ok((200, v)) => {
                self.pricing_rules = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|r| {
                                let scope = [
                                    ("level", "price_level_id"),
                                    ("customer", "customer_id"),
                                    ("product", "product_id"),
                                    ("vendor", "vendor_id"),
                                    ("dept", "department_id"),
                                    ("class", "class_id"),
                                    ("line", "product_line_id"),
                                    ("job", "job_id"),
                                ]
                                .iter()
                                .filter_map(|(label, k)| {
                                    r[k].as_str()
                                        .map(|id| format!("{label} {}…", &id[..id.len().min(8)]))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                                let dec = |k: &str| match &r[k] {
                                    serde_json::Value::String(t) => t.clone(),
                                    serde_json::Value::Null => String::new(),
                                    other => other.to_string(),
                                };
                                PricingRuleLite {
                                    id: r["id"].as_str().unwrap_or("").to_string(),
                                    label: format!(
                                        "#{} {} = {} · min qty {} · {}",
                                        r["priority"],
                                        r["calc_method"].as_str().unwrap_or("?"),
                                        dec("calc_value"),
                                        dec("min_qty"),
                                        if scope.is_empty() {
                                            "all".to_string()
                                        } else {
                                            scope
                                        }
                                    ),
                                    calc_method: r["calc_method"]
                                        .as_str()
                                        .unwrap_or("")
                                        .to_string(),
                                    calc_value: dec("calc_value"),
                                    min_margin: dec("min_margin_floor"),
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.status_msg = Some((
                    false,
                    format!(
                        "{} price levels, {} pricing rules loaded.",
                        self.price_level_lines.len(),
                        self.pricing_rules.len()
                    ),
                ));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Rules: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn save_pricing_rule(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving a pricing rule") else {
            return;
        };
        let Some(rule) = self
            .rule_sel
            .and_then(|i| self.pricing_rules.get(i))
            .cloned()
        else {
            self.status_msg = Some((true, "Pick a pricing rule first.".into()));
            return;
        };
        if self
            .rule_value
            .trim()
            .parse::<rust_decimal::Decimal>()
            .is_err()
        {
            self.status_msg = Some((true, "Calc value must be a number.".into()));
            return;
        }
        let margin = if self.rule_margin.trim().is_empty() {
            serde_json::Value::Null
        } else if self
            .rule_margin
            .trim()
            .parse::<rust_decimal::Decimal>()
            .is_ok()
        {
            serde_json::json!(self.rule_margin.trim())
        } else {
            self.status_msg = Some((true, "Min margin floor must be a number or blank.".into()));
            return;
        };
        let body = serde_json::json!({"rules": [{
            "id": rule.id,
            "calc_method": self.rule_method.trim(),
            "calc_value": self.rule_value.trim(),
            "min_margin_floor": margin,
        }]});
        match http_post(&base, "/pricing/rules", &body, Some(&tok)) {
            Ok((200, _)) => {
                self.status_msg = Some((false, "Pricing rule saved.".into()));
                self.fetch_pricing();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Rule: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn save_price_level(&mut self, idx: usize) {
        let Some((base, tok)) = self.edge_auth("Saving a price level") else {
            return;
        };
        let Some((id, label, pct_text)) = self.price_level_edits.get(idx).cloned() else {
            self.status_msg = Some((true, "Pick a price level first.".into()));
            return;
        };
        if id.is_empty() {
            self.status_msg = Some((true, "That price level has no id — reload pricing.".into()));
            return;
        }
        let pct = match pct_text.trim().parse::<rust_decimal::Decimal>() {
            Ok(d) => d,
            Err(_) => {
                self.status_msg = Some((
                    true,
                    format!("{label}: enter a percent number, e.g. 20 or 20.5."),
                ));
                return;
            }
        };
        if pct < rust_decimal::Decimal::ZERO || pct > rust_decimal::Decimal::from(90) {
            self.status_msg = Some((true, format!("{label}: percent must be between 0 and 90.")));
            return;
        }
        let fraction = pct / rust_decimal::Decimal::from(100);
        let body = serde_json::json!({"discount_pct": fraction.to_string()});
        match http_post(&base, &format!("/pricing/levels/{id}"), &body, Some(&tok)) {
            Ok((200, v)) => {
                let saved_pct = match &v["discount_pct"] {
                    serde_json::Value::String(t) => t
                        .parse::<rust_decimal::Decimal>()
                        .map(|d| {
                            (d * rust_decimal::Decimal::from(100))
                                .normalize()
                                .to_string()
                        })
                        .unwrap_or_else(|_| pct.normalize().to_string()),
                    _ => pct.normalize().to_string(),
                };
                let msg = format!("{label} saved: {saved_pct}% off list.");
                self.fetch_pricing();
                if matches!(self.status_msg, Some((false, _))) {
                    self.status_msg = Some((false, msg));
                }
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Level: {}", plain_edge_error(st, &v))));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }
}
