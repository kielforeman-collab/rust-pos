//! Settings tab 1: Tax & eco-fee rate editor and exact Decimal helpers.

use super::need_signin;
use crate::*;

// --- Slice 26 pure helpers (tax/eco + SMTP editors) -------------
// Strict client-side validation per the desktop Hy audit
// (opencode-slice26/desktop-hy.patch), adapted from its integer
// basis-points/cents to exact Decimal strings so finer rates
// (QST 9.975% = 0.09975) and sub-cent eco fees are not rejected
// or silently rounded. No float anywhere.

/// Validate an exact Decimal string: digits with at most one
/// dot, no sign/exponent/separators, value in `0..=max`.
/// Returns the normalized Decimal string to send to the edge.
pub(crate) fn valid_decimal_text(text: &str, max: i64) -> Option<String> {
    let t = text.trim();
    if t.is_empty()
        || !t.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || t.matches('.').count() > 1
        || !t.bytes().any(|b| b.is_ascii_digit())
        || t.starts_with('.')
        || t.ends_with('.')
    {
        return None;
    }
    let d = t.parse::<rust_decimal::Decimal>().ok()?;
    if d < rust_decimal::Decimal::ZERO || d > rust_decimal::Decimal::from(max) {
        return None;
    }
    Some(d.normalize().to_string())
}

/// Decimal fraction text -> percent label ("0.09975" -> "9.975%"),
/// for display only; the fraction string is what is saved.
pub(crate) fn rate_percent_label(text: &str) -> Option<String> {
    let d = text.trim().parse::<rust_decimal::Decimal>().ok()?;
    Some(format!(
        "{}%",
        (d * rust_decimal::Decimal::from(100)).normalize()
    ))
}

/// JSON value that may be a Decimal string, number, or null ->
/// editable text ("" for null/missing).
pub(crate) fn decimal_value_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(t) => t.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Parse `GET /admin/tax-rates` tolerantly (key aliases, so a
/// backend naming tweak does not blank the editor): returns
/// (tax rows, eco rows, unverified label if the backend sent one).
pub(crate) fn parse_tax_eco_response(
    v: &serde_json::Value,
) -> (Vec<TaxRateEdit>, Vec<EcoRateEdit>, String) {
    let arr = |keys: &[&str]| -> Vec<serde_json::Value> {
        for k in keys {
            if let Some(a) = v[*k].as_array() {
                return a.clone();
            }
        }
        Vec::new()
    };
    let tax = arr(&["tax_rates", "tax", "taxes"])
        .iter()
        .map(|r| {
            let rate_text = decimal_value_text(&r["rate"]);
            TaxRateEdit {
                id: r["id"].as_str().unwrap_or("").to_string(),
                kind: r["kind"].as_str().unwrap_or("?").to_string(),
                orig_text: rate_text.clone(),
                rate_text,
            }
        })
        .collect();
    let eco = arr(&["eco_rates", "eco_fee_rates", "eco", "eco_fees"])
        .iter()
        .map(|r| {
            let fee_text = decimal_value_text(&r["fee"]);
            EcoRateEdit {
                id: r["id"].as_str().unwrap_or("").to_string(),
                category: r["category"].as_str().unwrap_or("?").to_string(),
                min_volume_ml: r["min_volume_ml"].as_i64().unwrap_or(0),
                max_volume_ml: r["max_volume_ml"].as_i64().unwrap_or(0),
                orig_text: fee_text.clone(),
                fee_text,
            }
        })
        .collect();
    let label = [
        "unverified_note",
        "unverified_label",
        "preset_rates_unverified",
        "unverified",
        "label",
        "warning",
        "note",
    ]
    .iter()
    .find_map(|k| match &v[*k] {
        serde_json::Value::String(t) if !t.trim().is_empty() => Some(t.clone()),
        serde_json::Value::Bool(true) => Some(
            "UNVERIFIED: BC EHF (eco handling fee) rates are unverified \
                 against the official BC schedule."
                .to_string(),
        ),
        _ => None,
    })
    .unwrap_or_default();
    (tax, eco, label)
}

/// Changed rows as per-row posts (actual backend contract):
/// `POST /admin/tax-rates/{id}` `{rate}` and
/// `POST /admin/eco-fee-rates/{id}` `{fee}`. Every changed value
/// is validated as an exact Decimal string first (eco fee at
/// most 4 decimal places, matching the edge); unchanged rows
/// are not re-posted. `Err` names the offending row and nothing
/// is sent. Returns (path, body, label) per changed row.
pub(crate) fn tax_eco_changes(
    tax: &[TaxRateEdit],
    eco: &[EcoRateEdit],
) -> Result<Vec<(String, serde_json::Value, String)>, String> {
    let mut out = Vec::new();
    for r in tax {
        if r.rate_text.trim() == r.orig_text.trim() {
            continue;
        }
        if r.id.is_empty() {
            return Err(format!("{} tax rate has no id — reload rates.", r.kind));
        }
        let rate = valid_decimal_text(&r.rate_text, 1).ok_or_else(|| {
            format!(
                "{} rate must be a decimal fraction from 0 to 1 (0.05 = 5%).",
                r.kind
            )
        })?;
        out.push((
            format!("/admin/tax-rates/{}", r.id),
            serde_json::json!({"rate": rate}),
            format!("{} tax rate", r.kind),
        ));
    }
    for r in eco {
        if r.fee_text.trim() == r.orig_text.trim() {
            continue;
        }
        if r.id.is_empty() {
            return Err(format!("{} eco fee has no id — reload rates.", r.category));
        }
        let frac_len = r
            .fee_text
            .trim()
            .split_once('.')
            .map(|(_, f)| f.len())
            .unwrap_or(0);
        let fee = valid_decimal_text(&r.fee_text, 1000)
            .filter(|_| frac_len <= 4)
            .ok_or_else(|| {
                format!(
                    "{} {}-{} mL fee must be a decimal amount, 0 or more,                      at most 4 decimal places (e.g. 1.00).",
                    r.category, r.min_volume_ml, r.max_volume_ml
                )
            })?;
        out.push((
            format!("/admin/eco-fee-rates/{}", r.id),
            serde_json::json!({"fee": fee}),
            format!(
                "{} {}-{} mL eco fee",
                r.category, r.min_volume_ml, r.max_volume_ml
            ),
        ));
    }
    Ok(out)
}

impl App {
    pub(super) fn settings_tab_tax_eco(
        &mut self,
        ui: &mut egui::Ui,
        theme: Theme,
        signed_in: bool,
    ) {
        card(theme, ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Tax & eco fees")
                        .strong()
                        .color(theme.accent)
                        .size(17.0),
                );
                if ui.button("Load rates").clicked() {
                    self.fetch_store_settings();
                    self.fetch_tax_eco_rates();
                }
                ui.label(format!(
                    "Jurisdiction {} / {} · currency {}",
                    self.sf_country, self.sf_region, self.sf_currency
                ));
            });
            need_signin(
                theme,
                signed_in,
                ui,
                "Editing tax/eco rates (Manager/Admin)",
            );
            // Prominent, always shown: editing a rate does
            // not verify it against an official schedule.
            ui.label(
                egui::RichText::new(if self.tax_eco_unverified.is_empty() {
                    "UNVERIFIED: BC EHF (eco handling fee) rates are unverified \
                             against the official BC schedule — check before relying on them."
                        .to_string()
                } else if self
                    .tax_eco_unverified
                    .to_ascii_uppercase()
                    .contains("UNVERIFIED")
                {
                    self.tax_eco_unverified.clone()
                } else {
                    format!("UNVERIFIED: {}", self.tax_eco_unverified)
                })
                .strong()
                .size(15.0)
                .color(theme.amber_text),
            );
            if self.tax_rate_edits.is_empty() && self.eco_rate_edits.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "No rates loaded yet — sign in (Manager/Admin) and Load rates. \
                                 Preset rates from the Store tab are sample values.",
                    )
                    .size(15.0)
                    .color(theme.muted),
                );
                if !self.settings_tax_line.is_empty() {
                    ui.label(
                        egui::RichText::new(&self.settings_tax_line)
                            .size(15.0)
                            .color(theme.muted),
                    );
                }
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(430.0);
                    ui.label(
                        egui::RichText::new("Tax rates (fraction: 0.05 = 5%)")
                            .strong()
                            .color(theme.accent),
                    );
                    // Tab order: tax fields top-to-bottom,
                    // then eco fields, then Save below.
                    for row in self.tax_rate_edits.iter_mut() {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [110.0, 32.0],
                                egui::Label::new(egui::RichText::new(&row.kind).size(15.0)),
                            );
                            ui.add_sized(
                                [130.0, 32.0],
                                egui::TextEdit::singleline(&mut row.rate_text).hint_text("0.05"),
                            );
                            if let Some(pct) = rate_percent_label(&row.rate_text) {
                                ui.label(
                                    egui::RichText::new(format!("= {pct}"))
                                        .size(15.0)
                                        .color(theme.muted),
                                );
                            }
                        });
                    }
                });
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.set_width(640.0);
                    ui.label(
                        egui::RichText::new("Eco fees (amount per container)")
                            .strong()
                            .color(theme.accent),
                    );
                    egui::ScrollArea::vertical()
                        .max_height(330.0)
                        .show(ui, |ui| {
                            for row in self.eco_rate_edits.iter_mut() {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [230.0, 32.0],
                                        egui::Label::new(
                                            egui::RichText::new(row.category.replace('_', " "))
                                                .size(15.0),
                                        ),
                                    );
                                    ui.add_sized(
                                        [170.0, 32.0],
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "{}-{} mL",
                                                row.min_volume_ml, row.max_volume_ml
                                            ))
                                            .size(15.0)
                                            .color(theme.muted),
                                        ),
                                    );
                                    ui.add_sized(
                                        [120.0, 32.0],
                                        egui::TextEdit::singleline(&mut row.fee_text)
                                            .hint_text("1.00"),
                                    );
                                });
                            }
                        });
                });
            });
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("Save rates").color(theme.on_accent))
                            .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.save_tax_eco_rates();
                }
                ui.label(
                    egui::RichText::new(
                        "Save posts each changed row (Manager/Admin). Rates are exact \
                                 decimals, never float; jurisdiction is changed on the Store tab.",
                    )
                    .size(15.0)
                    .color(theme.muted),
                );
            });
        });
    }

    /// Slice 26: load editable tax/eco rates. The UNVERIFIED
    /// label is kept even if the backend omits it (UI defaults).
    pub(crate) fn fetch_tax_eco_rates(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading tax/eco rates") else {
            return;
        };
        match http_get(&base, "/admin/tax-rates", Some(&tok)) {
            Ok((200, v)) => {
                let (tax, eco, label) = parse_tax_eco_response(&v);
                self.tax_rate_edits = tax;
                self.eco_rate_edits = eco;
                if !label.is_empty() {
                    self.tax_eco_unverified = label;
                }
                self.status_msg = Some((
                    false,
                    format!(
                        "{} tax rates, {} eco-fee bands loaded (BC EHF UNVERIFIED).",
                        self.tax_rate_edits.len(),
                        self.eco_rate_edits.len()
                    ),
                ));
            }
            Ok((st, v)) => {
                self.status_msg =
                    Some((true, format!("Tax/eco rates: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn save_tax_eco_rates(&mut self) {
        if self.tax_rate_edits.is_empty() && self.eco_rate_edits.is_empty() {
            self.status_msg = Some((true, "Load rates first — nothing to save.".into()));
            return;
        }
        let changes = match tax_eco_changes(&self.tax_rate_edits, &self.eco_rate_edits) {
            Ok(c) => c,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        if changes.is_empty() {
            self.status_msg = Some((false, "No rate changes to save.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Saving tax/eco rates") else {
            return;
        };
        let total = changes.len();
        let mut saved = 0usize;
        for (path, body, label) in &changes {
            match http_post(&base, path, body, Some(&tok)) {
                Ok((200, _)) | Ok((201, _)) => saved += 1,
                Ok((st, v)) => {
                    self.status_msg = Some((
                        true,
                        format!(
                            "Saved {saved} of {total} rate changes; {label} failed: {}                              Reload rates to see what is stored.",
                            plain_edge_error(st, &v)
                        ),
                    ));
                    return;
                }
                Err(e) => {
                    self.status_msg = Some((
                        true,
                        format!(
                            "Saved {saved} of {total} rate changes; {label} failed: {e}                              Reload rates to see what is stored."
                        ),
                    ));
                    return;
                }
            }
        }
        self.fetch_tax_eco_rates();
        if matches!(self.status_msg, Some((false, _))) {
            self.status_msg = Some((
                false,
                format!("{saved} rate change(s) saved (BC EHF still UNVERIFIED)."),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_text_is_exact_and_strict() {
        assert_eq!(valid_decimal_text("0.05", 1).as_deref(), Some("0.05"));
        // QST 9.975% must survive (Hy audit precision warning).
        assert_eq!(valid_decimal_text("0.09975", 1).as_deref(), Some("0.09975"));
        assert_eq!(valid_decimal_text(" 1.00 ", 1000).as_deref(), Some("1"));
        for bad in [
            "", "-0.05", "5%", "0.05.1", ".5", "5.", "1e-2", "1,000", "abc",
        ] {
            assert!(valid_decimal_text(bad, 1000).is_none(), "{bad}");
        }
        assert!(valid_decimal_text("1.5", 1).is_none());
        assert_eq!(rate_percent_label("0.09975").as_deref(), Some("9.975%"));
    }

    #[test]
    fn tax_eco_parse_and_changes() {
        let v = serde_json::json!({
            "tax_rates": [{"id": "t1", "kind": "GST", "rate": "0.05"}],
            "eco_fee_rates": [{"id": "e1", "category": "stain",
                           "min_volume_ml": 101, "max_volume_ml": 1000, "fee": 0.75}],
            "preset_rates_unverified": true,
            "unverified_note": "UNVERIFIED: BC EHF sample table"
        });
        let (tax, eco, label) = parse_tax_eco_response(&v);
        assert_eq!(tax.len(), 1);
        assert_eq!(eco[0].fee_text, "0.75");
        assert!(label.contains("UNVERIFIED"));
        // Unchanged rows post nothing; changed rows post per-row.
        assert!(tax_eco_changes(&tax, &eco).expect("no changes").is_empty());
        let mut changed = tax.clone();
        changed[0].rate_text = "0.06".into();
        let posts = tax_eco_changes(&changed, &eco).expect("valid change");
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].0, "/admin/tax-rates/t1");
        assert_eq!(posts[0].1["rate"], "0.06");
        let mut bad = tax.clone();
        bad[0].rate_text = "5%".into();
        assert!(tax_eco_changes(&bad, &eco).is_err());
    }
}
