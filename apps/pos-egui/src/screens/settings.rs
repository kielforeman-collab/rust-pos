//! settings screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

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

/// Canonical SMTP TLS mode (`off` | `starttls` | `tls`), accepting
/// the aliases the backend/rp-mail use. `None` = unsupported.
pub(crate) fn canonical_smtp_tls(text: &str) -> Option<&'static str> {
    match text.trim().to_ascii_lowercase().as_str() {
        "off" | "none" | "plain" => Some("off"),
        "starttls" | "start-tls" => Some("starttls"),
        "tls" | "ssl" | "implicit" | "implicit-tls" => Some("tls"),
        _ => None,
    }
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

/// Validate SMTP fields and build the `POST /admin/smtp-settings`
/// body. Password is write-only: blank is sent as "" meaning
/// keep the saved password (per contract); it is never echoed
/// into errors or status text. All-blank host/from/username
/// means unconfigure (nulls), which the edge may accept or
/// refuse — its answer is reported honestly.
#[allow(clippy::too_many_arguments)]
pub(crate) fn smtp_post_body(
    host: &str,
    port: &str,
    tls: &str,
    username: &str,
    password: &str,
    from: &str,
    password_set: bool,
) -> Result<serde_json::Value, String> {
    let host = host.trim();
    let from = from.trim();
    let username = username.trim();
    let tls = canonical_smtp_tls(tls)
        .ok_or_else(|| "TLS mode must be Off, STARTTLS, or TLS.".to_string())?;
    if host.chars().any(|c| c.is_whitespace()) || host.contains("://") || host.contains('/') {
        return Err("SMTP host must be a hostname only (no scheme, path, or spaces).".into());
    }
    if !from.is_empty()
        && (from.chars().any(|c| c.is_whitespace())
            || from.matches('@').count() != 1
            || from.starts_with('@')
            || from.ends_with('@'))
    {
        return Err("From address must look like name@example.com.".into());
    }
    let port_value = if port.trim().is_empty() {
        serde_json::Value::Null
    } else {
        match port.trim().parse::<u32>() {
            Ok(n) if (1..=65535).contains(&n) => serde_json::json!(n),
            _ => return Err("SMTP port must be a number from 1 to 65535, or blank.".into()),
        }
    };
    let configuring = !host.is_empty() || !from.is_empty() || !username.is_empty();
    if configuring && (host.is_empty() || from.is_empty()) {
        return Err("SMTP needs both a host and a from address (or clear both).".into());
    }
    if !username.is_empty() && password.is_empty() && !password_set {
        return Err("SMTP username needs a password (none saved yet).".into());
    }
    if username.is_empty() && !password.is_empty() {
        return Err("Enter the SMTP username for that password, or clear the password.".into());
    }
    let opt = |t: &str| {
        if t.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::json!(t)
        }
    };
    Ok(serde_json::json!({
        "host": opt(host),
        // Unconfiguring (all blank) must also drop a leftover port,
        // else the edge refuses "host required when port is set".
        "port": if configuring { port_value } else { serde_json::Value::Null },
        "tls": tls,
        "username": opt(username),
        "password": password,
        // Clearing the username (or everything) must also clear
        // the saved credential, else the edge refuses the
        // username/password mismatch / kept password.
        "clear_password": username.is_empty(),
        "from_address": opt(from),
    }))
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
        let need_signin = |ui: &mut egui::Ui, what: &str| {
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
        };
        match self.settings_tab {
            0 => {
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
                    need_signin(ui, "Saving store setup");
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
            1 => {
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
                    need_signin(ui, "Editing tax/eco rates (Manager/Admin)");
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
                                        egui::TextEdit::singleline(&mut row.rate_text)
                                            .hint_text("0.05"),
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
                                                    egui::RichText::new(
                                                        row.category.replace('_', " "),
                                                    )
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
                                egui::Button::new(
                                    egui::RichText::new("Save rates").color(theme.on_accent),
                                )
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
            2 => {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(560.0);
                        card(theme, ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Users & roles")
                                        .strong()
                                        .color(theme.accent)
                                        .size(17.0),
                                );
                                if ui.button("Load users").clicked() {
                                    self.fetch_users();
                                }
                                if ui.button("+ New user").clicked() {
                                    self.user_sel = None;
                                    self.uf_email.clear();
                                    self.uf_name.clear();
                                    self.uf_role = 0;
                                    self.uf_active = true;
                                    self.uf_password.clear();
                                    self.uf_pin.clear();
                                }
                            });
                            need_signin(ui, "User management (Admin only)");
                            egui::ScrollArea::vertical()
                                .max_height(430.0)
                                .show(ui, |ui| {
                                    if self.admin_users.is_empty() {
                                        ui.label(
                                            egui::RichText::new(
                                                "No users loaded. Password/PIN hashes are never shown.",
                                            )
                                            .size(15.0)
                                            .color(theme.muted),
                                        );
                                    }
                                    let mut pick = None;
                                    for (i, u) in self.admin_users.iter().enumerate() {
                                        let label = format!(
                                            "{} — {} · {}{}{}",
                                            u.name,
                                            u.email,
                                            u.role,
                                            if u.active { "" } else { " · INACTIVE" },
                                            match (u.has_password, u.has_pin) {
                                                (true, true) => " · password+PIN",
                                                (true, false) => " · password",
                                                (false, true) => " · PIN set",
                                                (false, false) => "",
                                            }
                                        );
                                        if ui
                                            .selectable_label(self.user_sel == Some(i), label)
                                            .clicked()
                                        {
                                            pick = Some(i);
                                        }
                                    }
                                    if let Some(i) = pick {
                                        self.select_user(i);
                                    }
                                });
                        });
                    });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 580.0).max(340.0));
                        card(theme, ui, |ui| {
                            ui.label(
                                egui::RichText::new(if self.user_sel.is_some() {
                                    "Edit user"
                                } else {
                                    "New user"
                                })
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                            );
                            let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                                ui.horizontal(|ui| {
                                    ui.add_sized([130.0, 34.0], egui::Label::new(label));
                                    ui.add_sized([300.0, 34.0], egui::TextEdit::singleline(buf));
                                });
                            };
                            field(ui, "Name", &mut self.uf_name);
                            if self.user_sel.is_none() {
                                field(ui, "Email", &mut self.uf_email);
                            } else {
                                ui.label(format!("Email: {}", self.uf_email));
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Role");
                                for (i, r) in USER_ROLES.iter().enumerate() {
                                    if ui.selectable_label(self.uf_role == i, *r).clicked() {
                                        self.uf_role = i;
                                    }
                                }
                            });
                            ui.checkbox(&mut self.uf_active, "Active");
                            ui.horizontal(|ui| {
                                ui.add_sized([130.0, 34.0], egui::Label::new("Password"));
                                ui.add_sized(
                                    [300.0, 34.0],
                                    egui::TextEdit::singleline(&mut self.uf_password)
                                        .password(true)
                                        .hint_text(if self.user_sel.is_some() {
                                            "blank = keep current"
                                        } else {
                                            "at least 8 characters"
                                        }),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.add_sized([130.0, 34.0], egui::Label::new("Counter PIN"));
                                ui.add_sized(
                                    [300.0, 34.0],
                                    egui::TextEdit::singleline(&mut self.uf_pin)
                                        .password(true)
                                        .hint_text("blank = keep / none"),
                                );
                            });
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(if self.user_sel.is_some() {
                                                "Save user"
                                            } else {
                                                "Create user"
                                            })
                                            .color(theme.on_accent),
                                        )
                                        .fill(theme.accent),
                                    )
                                    .clicked()
                                {
                                    self.save_user();
                                }
                                if self.user_sel.is_some() {
                                    if ui
                                        .button(if self.uf_active {
                                            "Deactivate"
                                        } else {
                                            "Reactivate"
                                        })
                                        .clicked()
                                    {
                                        self.uf_active = !self.uf_active;
                                        self.save_user();
                                    }
                                    if ui.button("Revoke sessions").clicked() {
                                        self.revoke_user_sessions();
                                    }
                                }
                            });
                            ui.label(
                                egui::RichText::new(
                                    "New users need a password or a counter PIN. You cannot \
                                     deactivate or demote your own Admin account (edge enforces).",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        });
                    });
                });
            }
            3 => {
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Hardware — printers & payment terminal")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(470.0);
                            let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                                ui.horizontal(|ui| {
                                    ui.add_sized([190.0, 34.0], egui::Label::new(label));
                                    ui.add_sized([240.0, 34.0], egui::TextEdit::singleline(buf));
                                });
                            };
                            field(ui, "Receipt printer host", &mut self.hw_receipt_host);
                            field(ui, "Receipt printer port", &mut self.hw_receipt_port);
                            field(ui, "ZPL label printer host", &mut self.hw_zpl_host);
                            field(ui, "ZPL label printer port", &mut self.hw_zpl_port);
                            field(ui, "Terminal provider", &mut self.hw_provider);
                            field(ui, "Terminal reader id", &mut self.hw_reader);
                            field(ui, "Terminal location id", &mut self.hw_location);
                            ui.label(
                                egui::RichText::new(
                                    "Provider: standalone / mock / stripe_terminal / moneris. \
                                     Blank = unset (defaults apply). Printer needs host + port together.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                            ui.horizontal(|ui| {
                                if ui.button("Load hardware").clicked() {
                                    self.fetch_hardware();
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("Save hardware")
                                                .color(theme.on_accent),
                                        )
                                        .fill(theme.accent),
                                    )
                                    .clicked()
                                {
                                    self.save_hardware();
                                }
                                if ui.button("Run diagnostics").clicked() {
                                    self.run_diagnostics();
                                }
                                if ui.button("Test print").clicked() {
                                    self.test_print();
                                }
                            });
                            need_signin(ui, "Hardware settings (Admin save)");
                        });
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.set_width(600.0);
                            egui::ScrollArea::vertical()
                                .max_height(380.0)
                                .show(ui, |ui| {
                                    if self.hw_lines.is_empty() {
                                        ui.label(
                                            egui::RichText::new(
                                                "Nothing loaded yet. Diagnostics runs the real \
                                                 printer/drawer/scanner/label/terminal checks.",
                                            )
                                            .size(15.0)
                                            .color(theme.muted),
                                        );
                                    }
                                    for line in &self.hw_lines {
                                        ui.label(egui::RichText::new(line).size(15.0));
                                    }
                                });
                        });
                    });
                    ui.label(
                        egui::RichText::new(
                            "Payments: integrated payments NOT configured (stub). Card = standalone \
                             terminal, amount keyed there; Stripe/Moneris need Kiel's credentials + \
                             terminal test. No card data ever in POS (P2PE). Test print sends a \
                             labelled test page through the configured receipt printer and reports \
                             printed/error honestly (bytes accepted is not proof paper came out); \
                             diagnostics above is the full check.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
            }
            4 => {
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
                            need_signin(ui, "Pricing");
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
            5 => {
                // Audit S4: MCP commands execute a local program, so
                // viewing/editing/testing them is Manager/Admin only.
                let can_mcp = self.can_manage_mcp();
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new("Tint MCP — ColorX (Gennex 32) & Sansin (48)")
                            .strong()
                            .color(theme.accent)
                            .size(17.0),
                    );
                    ui.label(
                        egui::RichText::new(if can_mcp {
                            "Commands are saved in the GUI config file and beat autodiscovery; \
                             an environment variable, if set, still overrides. Shots per fl oz \
                             are never converted between systems. Only colorx-mcp / tint-mcp \
                             binaries are accepted."
                        } else {
                            "Manager/Admin sign-in required to view, edit or test Tint MCP \
                             commands. Tint lookups at the Till still work for every role."
                        })
                        .size(15.0)
                        .color(if can_mcp {
                            theme.muted
                        } else {
                            theme.amber_text
                        }),
                    );
                    let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                        ui.horizontal(|ui| {
                            ui.add_sized([190.0, 36.0], egui::Label::new(label));
                            ui.add_sized(
                                [620.0, 36.0],
                                egui::TextEdit::singleline(buf)
                                    .interactive(can_mcp)
                                    .hint_text("blank = autodiscover install"),
                            );
                        });
                    };
                    if can_mcp {
                        field(ui, "ColorX MCP command", &mut self.mcp_colorx_text);
                        field(ui, "Sansin MCP command", &mut self.mcp_sansin_text);
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                can_mcp,
                                egui::Button::new(
                                    egui::RichText::new("Save MCP commands")
                                        .color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.save_mcp_commands();
                        }
                        // Audit P5: MCP tests run off the render
                        // thread (up to 3 s), result via status_msg.
                        if ui
                            .add_enabled(can_mcp, egui::Button::new("Test Sansin: Cloud White search"))
                            .clicked()
                        {
                            self.spawn_bg_status("Testing Sansin tint-mcp", || {
                                match mcp_call(
                                    "Sansin",
                                    "search_colours",
                                    serde_json::json!({"query": "Cloud Wh", "limit": 5}),
                                ) {
                                    Ok(p) => {
                                        let n =
                                            p["results"].as_array().map(|a| a.len()).unwrap_or(0);
                                        (
                                            false,
                                            format!(
                                                "Sansin tint-mcp OK: {n} Cloud White identities (48 shots/fl oz)"
                                            ),
                                        )
                                    }
                                    Err(e) => (true, format!("Sansin test failed: {e}")),
                                }
                            });
                        }
                        if ui
                            .add_enabled(can_mcp, egui::Button::new("Test ColorX: OC-130 / F549 gallon"))
                            .clicked()
                        {
                            self.spawn_bg_status("Testing ColorX MCP", || {
                                match mcp_get_formula("Gennex", "OC-130", "F549", "gallon") {
                                    Ok(c) => (
                                        false,
                                        format!(
                                            "ColorX OC-130 OK: {}",
                                            c.iter()
                                                .map(|(a, b, d)| format!("{a} {b}x{d}"))
                                                .collect::<Vec<_>>()
                                                .join(" + ")
                                        ),
                                    ),
                                    Err(e) => (true, format!("ColorX test failed: {e}")),
                                }
                            });
                        }
                    });
                    for (label, system, var) in if can_mcp {
                        [
                            ("ColorX", "Gennex", "RP_COLORX_MCP_CMD"),
                            ("Sansin", "Sansin", "RP_SANSIN_MCP_CMD"),
                        ]
                        .as_slice()
                    } else {
                        [].as_slice()
                    } {
                        let resolved = mcp_cmd(system).unwrap_or_else(|e| e);
                        let env_note = if std::env::var(var)
                            .map(|v| !v.trim().is_empty())
                            .unwrap_or(false)
                        {
                            format!(" (env {var} overrides the GUI value)")
                        } else {
                            String::new()
                        };
                        ui.label(
                            egui::RichText::new(format!("{label} resolved: {resolved}{env_note}"))
                                .size(15.0)
                                .color(theme.muted),
                        );
                    }
                    ui.label(
                        egui::RichText::new(format!("Config file: {}", config_path().display()))
                            .size(15.0)
                            .color(theme.muted),
                    );
                });
            }
            6 => {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(560.0);
                        card(theme, ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Backups")
                                        .strong()
                                        .color(theme.accent)
                                        .size(17.0),
                                );
                                if ui.button("Load backups").clicked() {
                                    self.fetch_backups();
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("Back up now")
                                                .color(theme.on_accent),
                                        )
                                        .fill(theme.accent),
                                    )
                                    .clicked()
                                {
                                    self.backup_now();
                                }
                            });
                            need_signin(ui, "Backups (Admin only)");
                            if !self.backups_dir.is_empty() {
                                ui.label(
                                    egui::RichText::new(format!("Folder: {}", self.backups_dir))
                                        .size(15.0)
                                        .color(theme.muted),
                                );
                            }
                            if !self.pending_restore.is_empty() {
                                ui.label(
                                    egui::RichText::new(&self.pending_restore)
                                        .size(15.0)
                                        .color(theme.amber_text),
                                );
                            }
                            egui::ScrollArea::vertical()
                                .max_height(200.0)
                                .show(ui, |ui| {
                                    if self.backups.is_empty() {
                                        ui.label(
                                            egui::RichText::new("No backups loaded.")
                                                .size(15.0)
                                                .color(theme.muted),
                                        );
                                    }
                                    let mut restore = None;
                                    for b in &self.backups {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{} · {} · {} KB",
                                                    b.name,
                                                    b.created,
                                                    b.size_bytes / 1024
                                                ))
                                                .size(15.0),
                                            );
                                            if ui.button("Restore…").clicked() {
                                                restore = Some(b.name.clone());
                                            }
                                        });
                                    }
                                    if let Some(name) = restore {
                                        self.restore_confirm = Some(name);
                                    }
                                });
                            ui.label(
                                egui::RichText::new(
                                    "Restore is staged and applies on the next restart — \
                                     never swapped live under the running database.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        });
                        ui.add_space(10.0);
                        card(theme, ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Sync & HQ / Email")
                                        .strong()
                                        .color(theme.accent)
                                        .size(17.0),
                                );
                                if ui.button("Refresh status").clicked() {
                                    self.fetch_sync_email();
                                }
                            });
                            ui.label(
                                egui::RichText::new(if self.sync_line.is_empty() {
                                    "Sync: not loaded yet."
                                } else {
                                    &self.sync_line
                                })
                                .size(15.0),
                            );
                            ui.label(
                                egui::RichText::new(if self.email_line.is_empty() {
                                    "Email: not loaded yet."
                                } else {
                                    &self.email_line
                                })
                                .size(15.0),
                            );
                        });
                    });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 580.0).max(340.0));
                        card(theme, ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Email / SMTP settings")
                                        .strong()
                                        .color(theme.accent)
                                        .size(17.0),
                                );
                                if ui.button("Load SMTP").clicked() {
                                    self.fetch_smtp_settings();
                                }
                                ui.label(
                                    egui::RichText::new(if self.smtp_configured {
                                        "Configured"
                                    } else {
                                        "Not configured — mail queues, not sent"
                                    })
                                    .size(15.0)
                                    .color(
                                        if self.smtp_configured {
                                            theme.accent_dark
                                        } else {
                                            theme.amber_text
                                        },
                                    ),
                                );
                            });
                            need_signin(ui, "SMTP settings (Manager/Admin)");
                            // Tab order: host, port, TLS, username,
                            // password, from, then Save.
                            let field =
                                |ui: &mut egui::Ui, label: &str, buf: &mut String, hint: &str| {
                                    ui.horizontal(|ui| {
                                        ui.add_sized([150.0, 32.0], egui::Label::new(label));
                                        ui.add_sized(
                                            [330.0, 32.0],
                                            egui::TextEdit::singleline(buf).hint_text(hint),
                                        );
                                    });
                                };
                            field(ui, "SMTP host", &mut self.smtp_host, "mail.example.com");
                            ui.horizontal(|ui| {
                                ui.add_sized([150.0, 32.0], egui::Label::new("Port"));
                                ui.add_sized(
                                    [90.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.smtp_port)
                                        .hint_text("587"),
                                );
                                ui.label("TLS");
                                for (value, label) in
                                    [("off", "Off"), ("starttls", "STARTTLS"), ("tls", "TLS")]
                                {
                                    if ui.selectable_label(self.smtp_tls == value, label).clicked()
                                    {
                                        self.smtp_tls = value.to_string();
                                    }
                                }
                            });
                            field(
                                ui,
                                "Username",
                                &mut self.smtp_username,
                                "blank = no auth (clears saved password)",
                            );
                            ui.horizontal(|ui| {
                                ui.add_sized([150.0, 32.0], egui::Label::new("Password"));
                                ui.add_sized(
                                    [330.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.smtp_password)
                                        .password(true)
                                        .hint_text(if self.smtp_password_set {
                                            "saved — blank = keep current"
                                        } else {
                                            "not saved yet"
                                        }),
                                );
                            });
                            field(ui, "From address", &mut self.smtp_from, "store@example.com");
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("Save SMTP settings")
                                                .color(theme.on_accent),
                                        )
                                        .fill(theme.accent),
                                    )
                                    .clicked()
                                {
                                    self.save_smtp_settings();
                                }
                                if !self.smtp_status.is_empty() {
                                    ui.label(egui::RichText::new(&self.smtp_status).size(15.0));
                                }
                            });
                            ui.label(
                                egui::RichText::new(
                                    "Password is write-only: masked, never shown back or logged; \
                                     blank keeps the saved one. WARNING: a saved password is \
                                     stored plaintext in the store database, so backups contain \
                                     it — treat backups as credential-bearing, or clear these \
                                     settings and use RP_SMTP_* environment variables. Queued \
                                     mail is not sent yet — saving settings does not mark \
                                     anything sent; the sent-log status (left) is the truth.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        });
                        ui.add_space(10.0);
                        card(theme, ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Audit log (recent)")
                                        .strong()
                                        .color(theme.accent)
                                        .size(17.0),
                                );
                                if ui.button("Load audit log").clicked() {
                                    self.fetch_audit();
                                }
                            });
                            need_signin(ui, "Audit log (Admin only)");
                            egui::ScrollArea::vertical()
                                .max_height(170.0)
                                .show(ui, |ui| {
                                    if self.audit_lines.is_empty() {
                                        ui.label(
                                            egui::RichText::new("No audit entries loaded.")
                                                .size(15.0)
                                                .color(theme.muted),
                                        );
                                    }
                                    for line in &self.audit_lines {
                                        ui.label(egui::RichText::new(line).size(15.0));
                                    }
                                });
                        });
                    });
                });
                // Restore confirm dialog.
                if let Some(name) = self.restore_confirm.clone() {
                    if modal_escape_pressed(ui.ctx()) {
                        self.restore_confirm = None;
                    } else {
                        let mut open = true;
                        let resp = egui::Window::new("Restore backup?")
                            .open(&mut open)
                            .collapsible(false)
                            .resizable(false)
                            .show(ui.ctx(), |ui| {
                                ui.label(format!(
                                    "Stage {name} to replace the database on the next restart? \
                                     The running database is untouched until then. \
                                     Take a fresh backup first if unsure."
                                ));
                                ui.horizontal(|ui| {
                                    // Destructive/restart-affecting: Tab to
                                    // the button and press Enter/Space.
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("Stage restore")
                                                    .color(theme.on_accent),
                                            )
                                            .fill(theme.error),
                                        )
                                        .clicked()
                                    {
                                        self.restore_confirm = None;
                                        self.stage_restore(&name);
                                    }
                                    if ui.button("Cancel").clicked() {
                                        self.restore_confirm = None;
                                    }
                                });
                            });
                        lock_modal_layer(ui.ctx(), resp);
                        if !open {
                            self.restore_confirm = None;
                        }
                    }
                }
            }
            7 => {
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
            _ => {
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
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                theme.error
            } else {
                theme.accent_dark
            }));
        }
    }

    pub(crate) fn select_user(&mut self, i: usize) {
        if let Some(u) = self.admin_users.get(i).cloned() {
            self.user_sel = Some(i);
            self.uf_email = u.email;
            self.uf_name = u.name;
            self.uf_role = USER_ROLES.iter().position(|r| *r == u.role).unwrap_or(0);
            self.uf_active = u.active;
            self.uf_password.clear();
            self.uf_pin.clear();
        }
    }

    pub(crate) fn fetch_users(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading users") else {
            return;
        };
        match http_get(&base, "/admin/users", Some(&tok)) {
            Ok((200, v)) => {
                self.admin_users = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|u| AdminUserRow {
                                id: u["id"].as_str().unwrap_or("").to_string(),
                                email: u["email"].as_str().unwrap_or("").to_string(),
                                name: u["display_name"].as_str().unwrap_or("").to_string(),
                                role: u["role"].as_str().unwrap_or("").to_string(),
                                active: u["active"].as_bool().unwrap_or(false),
                                has_password: u["has_password"].as_bool().unwrap_or(false),
                                has_pin: u["has_pin"].as_bool().unwrap_or(false),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.status_msg = Some((
                    false,
                    format!("{} users loaded (Admin).", self.admin_users.len()),
                ));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Users: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn save_user(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving a user") else {
            return;
        };
        let role = USER_ROLES[self.uf_role.min(USER_ROLES.len() - 1)];
        let (path, body) = match self.user_sel.and_then(|i| self.admin_users.get(i)) {
            Some(u) => {
                let mut body = serde_json::json!({
                    "display_name": self.uf_name.trim(),
                    "role": role,
                    "active": self.uf_active,
                });
                if !self.uf_password.is_empty() {
                    body["password"] = serde_json::json!(self.uf_password);
                }
                if !self.uf_pin.trim().is_empty() {
                    body["pin"] = serde_json::json!(self.uf_pin.trim());
                }
                (format!("/admin/users/{}", u.id), body)
            }
            None => {
                if self.uf_email.trim().is_empty() {
                    self.status_msg = Some((true, "New user needs an email.".into()));
                    return;
                }
                if self.uf_password.is_empty() && self.uf_pin.trim().is_empty() {
                    self.status_msg =
                        Some((true, "New user needs a password or a counter PIN.".into()));
                    return;
                }
                let mut body = serde_json::json!({
                    "email": self.uf_email.trim(),
                    "display_name": self.uf_name.trim(),
                    "role": role,
                    "active": self.uf_active,
                });
                if !self.uf_password.is_empty() {
                    body["password"] = serde_json::json!(self.uf_password);
                }
                if !self.uf_pin.trim().is_empty() {
                    body["pin"] = serde_json::json!(self.uf_pin.trim());
                }
                ("/admin/users".to_string(), body)
            }
        };
        match http_post(&base, &path, &body, Some(&tok)) {
            Ok((200, _)) | Ok((201, _)) => {
                self.uf_password.clear();
                self.uf_pin.clear();
                self.status_msg = Some((false, "User saved.".into()));
                self.fetch_users();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("User: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn revoke_user_sessions(&mut self) {
        let Some((base, tok)) = self.edge_auth("Revoking sessions") else {
            return;
        };
        let Some(u) = self.user_sel.and_then(|i| self.admin_users.get(i)).cloned() else {
            return;
        };
        match http_post(
            &base,
            &format!("/admin/users/{}/revoke-sessions", u.id),
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                self.status_msg = Some((
                    false,
                    format!("Revoked {} session(s) for {}.", v["revoked_count"], u.name),
                ))
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Revoke: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn fetch_hardware(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading hardware") else {
            return;
        };
        match http_get(&base, "/admin/hardware", Some(&tok)) {
            Ok((200, v)) => {
                let s = &v["settings"];
                let text = |k: &str| s[k].as_str().unwrap_or("").to_string();
                let port = |k: &str| s[k].as_i64().map(|n| n.to_string()).unwrap_or_default();
                self.hw_receipt_host = text("receipt_printer_host");
                self.hw_receipt_port = port("receipt_printer_port");
                self.hw_zpl_host = text("zpl_printer_host");
                self.hw_zpl_port = port("zpl_printer_port");
                self.hw_provider = text("terminal_provider");
                self.hw_reader = text("terminal_reader_id");
                self.hw_location = text("terminal_location_id");
                self.hw_lines = vec![
                    format!(
                        "Effective terminal: {} (from {})",
                        v["effective_terminal_provider"].as_str().unwrap_or("?"),
                        v["terminal_provider_source"].as_str().unwrap_or("?")
                    ),
                    format!(
                        "Reader: {} (from {}) · Location: {} (from {})",
                        v["effective_terminal_reader_id"].as_str().unwrap_or("—"),
                        v["terminal_reader_source"].as_str().unwrap_or("?"),
                        v["effective_terminal_location_id"].as_str().unwrap_or("—"),
                        v["terminal_location_source"].as_str().unwrap_or("?")
                    ),
                    format!(
                        "Stripe secret configured on edge: {} (secret itself never shown)",
                        if v["stripe_secret_configured"].as_bool() == Some(true) {
                            "yes"
                        } else {
                            "no"
                        }
                    ),
                ];
                self.status_msg = Some((false, "Hardware settings loaded.".into()));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Hardware: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn save_hardware(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving hardware") else {
            return;
        };
        let opt_text = |t: &str| {
            let t = t.trim();
            if t.is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::json!(t)
            }
        };
        let opt_port = |t: &str| match t.trim().parse::<i64>() {
            Ok(n) => serde_json::json!(n),
            Err(_) => serde_json::Value::Null,
        };
        for (label, port) in [
            ("Receipt printer port", &self.hw_receipt_port),
            ("ZPL printer port", &self.hw_zpl_port),
        ] {
            if !port.trim().is_empty() && port.trim().parse::<i64>().is_err() {
                self.status_msg = Some((true, format!("{label} must be a number (1-65535).")));
                return;
            }
        }
        let body = serde_json::json!({
            "receipt_printer_host": opt_text(&self.hw_receipt_host),
            "receipt_printer_port": opt_port(&self.hw_receipt_port),
            "zpl_printer_host": opt_text(&self.hw_zpl_host),
            "zpl_printer_port": opt_port(&self.hw_zpl_port),
            "terminal_provider": opt_text(&self.hw_provider),
            "terminal_reader_id": opt_text(&self.hw_reader),
            "terminal_location_id": opt_text(&self.hw_location),
        });
        match http_post(&base, "/admin/hardware", &body, Some(&tok)) {
            Ok((200, v)) => {
                let applied = &v["applied"];
                self.status_msg = Some((
                    false,
                    format!(
                        "Hardware saved and applied: terminal {}, receipt printer {}, label printer {}.{}",
                        applied["terminal_provider"].as_str().unwrap_or("?"),
                        applied["receipt_printer"].as_str().unwrap_or("not installed"),
                        applied["zpl_printer"].as_str().unwrap_or("not installed"),
                        applied["note"]
                            .as_str()
                            .filter(|n| !n.is_empty())
                            .map(|n| format!(" {n}"))
                            .unwrap_or_default()
                    ),
                ));
                self.fetch_hardware();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Hardware: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn run_diagnostics(&mut self) {
        let Some((base, tok)) = self.edge_auth("Hardware diagnostics") else {
            return;
        };
        match http_post(
            &base,
            "/pos/hardware/diagnostics",
            &serde_json::json!({"scanner_samples": []}),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                let mut lines = vec![format!(
                    "Diagnostics: {}",
                    v["summary"].as_str().unwrap_or("")
                )];
                for group in ["printer", "scanner", "labels"] {
                    if let Some(checks) = v[group].as_array() {
                        for c in checks {
                            lines.push(format!(
                                "{} {} — {}",
                                if c["passed"].as_bool() == Some(true) {
                                    "PASS"
                                } else {
                                    "FAIL"
                                },
                                c["name"].as_str().unwrap_or(group),
                                c["detail"].as_str().unwrap_or("")
                            ));
                        }
                    }
                }
                let t = &v["terminal"];
                lines.push(format!(
                    "{} {} — {}",
                    if t["passed"].as_bool() == Some(true) {
                        "PASS"
                    } else {
                        "FAIL"
                    },
                    t["name"].as_str().unwrap_or("terminal"),
                    t["detail"].as_str().unwrap_or("")
                ));
                self.hw_lines = lines;
                self.status_msg = Some((false, "Diagnostics finished (see panel).".into()));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Diagnostics: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn test_print(&mut self) {
        let Some((base, tok)) = self.edge_auth("Test print") else {
            return;
        };
        match http_post(
            &base,
            "/pos/hardware/test-print",
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                let status = v["status"].as_str().unwrap_or("error");
                let detail = v["detail"].as_str().unwrap_or("no detail");
                let printer = v["printer"].as_str().unwrap_or("no printer");
                let (is_error, msg) = match status {
                    "printed" => (
                        false,
                        format!("Test print: printed via {printer} — {detail}"),
                    ),
                    "queued" => (false, format!("Test print: queued — {detail}")),
                    _ => (true, format!("Test print: error — {detail}")),
                };
                self.hw_lines.push(format!(
                    "TEST PRINT {} — {} (printer: {printer})",
                    status.to_uppercase(),
                    detail
                ));
                self.status_msg = Some((is_error, msg));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Test print: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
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

    pub(crate) fn save_mcp_commands(&mut self) {
        // Audit S4: role gate enforced here too, not just in the UI.
        if !self.can_manage_mcp() {
            self.status_msg = Some((
                true,
                "Tint MCP commands need a Manager/Admin sign-in.".into(),
            ));
            return;
        }
        for (label, text) in [
            ("ColorX", &self.mcp_colorx_text),
            ("Sansin", &self.mcp_sansin_text),
        ] {
            if let Err(e) = validate_mcp_command(label, text) {
                self.status_msg = Some((true, format!("{label} MCP command not saved: {e}")));
                return;
            }
            let prog = text.split_whitespace().next().unwrap_or("");
            if prog.contains('/') && !std::path::Path::new(prog).exists() {
                self.status_msg = Some((
                    true,
                    format!(
                        "{label} MCP command not saved: {prog} does not exist on this machine."
                    ),
                ));
                return;
            }
        }
        let save = |key: &str, text: &str| {
            let t = text.trim();
            config_set(key, if t.is_empty() { None } else { Some(t) })
        };
        match save("colorx_mcp", &self.mcp_colorx_text)
            .and_then(|_| save("sansin_mcp", &self.mcp_sansin_text))
        {
            Ok(()) => {
                // Long-lived Sansin child must respawn on the new command.
                self.sansin_mcp = None;
                self.sansin_mcp_failed = false;
                self.status_msg = Some((
                    false,
                    "MCP commands saved to the GUI config (blank = autodiscover).".into(),
                ));
            }
            Err(e) => self.status_msg = Some((true, format!("MCP config: {e}"))),
        }
    }

    pub(crate) fn fetch_backups(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading backups") else {
            return;
        };
        match http_get(&base, "/admin/backups", Some(&tok)) {
            Ok((200, v)) => {
                self.backups_dir = v["backups_dir"].as_str().unwrap_or("").to_string();
                self.pending_restore = match v["pending_restore"].as_object() {
                    Some(p) => format!(
                        "Restore staged: {} (staged {}) — applies on next restart.",
                        p["backup_name"].as_str().unwrap_or("?"),
                        p["staged_at"].as_str().unwrap_or("?")
                    ),
                    None => String::new(),
                };
                self.backups = v["backups"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|b| BackupRow {
                                name: b["file_name"].as_str().unwrap_or("").to_string(),
                                created: b["created_at"].as_str().unwrap_or("").to_string(),
                                size_bytes: b["size_bytes"].as_u64().unwrap_or(0),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let replica = match v["replication"].as_object() {
                    Some(r) => format!(
                        " Off-machine replication last attempt: {}.",
                        r["last_attempt_at"].as_str().unwrap_or("never")
                    ),
                    None => " No off-machine replication configured/recorded.".to_string(),
                };
                self.status_msg = Some((
                    false,
                    format!("{} backups listed.{replica}", self.backups.len()),
                ));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Backups: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn backup_now(&mut self) {
        let Some((base, tok)) = self.edge_auth("Backing up") else {
            return;
        };
        match http_post(&base, "/admin/backups", &serde_json::json!({}), Some(&tok)) {
            Ok((201, v)) | Ok((200, v)) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Backup taken: {} ({} KB).",
                        v["file_name"].as_str().unwrap_or("?"),
                        v["size_bytes"].as_u64().unwrap_or(0) / 1024
                    ),
                ));
                self.fetch_backups();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Backup: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn stage_restore(&mut self, name: &str) {
        let Some((base, tok)) = self.edge_auth("Restoring a backup") else {
            return;
        };
        match http_post(
            &base,
            &format!("/admin/backups/{name}/restore"),
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((202, v)) | Ok((200, v)) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Restore staged: {} — restart the POS to apply it. Live database untouched until then.",
                        v["backup_name"].as_str().unwrap_or(name)
                    ),
                ));
                self.fetch_backups();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Restore: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn fetch_audit(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading the audit log") else {
            return;
        };
        match http_get(&base, "/admin/audit-logs?limit=50", Some(&tok)) {
            Ok((200, v)) => {
                self.audit_lines = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| {
                                format!(
                                    "{} · {} · {} {} · by {}{}",
                                    e["created_at"]
                                        .as_str()
                                        .unwrap_or("")
                                        .chars()
                                        .take(16)
                                        .collect::<String>(),
                                    e["action"].as_str().unwrap_or("?"),
                                    e["entity_type"].as_str().unwrap_or(""),
                                    e["entity_id"].as_str().unwrap_or(""),
                                    e["actor_name"]
                                        .as_str()
                                        .or_else(|| e["actor_email"].as_str())
                                        .unwrap_or("?"),
                                    e["reason_code"]
                                        .as_str()
                                        .map(|r| format!(" · {r}"))
                                        .unwrap_or_default()
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if self.audit_lines.is_empty() {
                    self.audit_lines = vec!["(no audit entries yet)".into()];
                }
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Audit: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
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

    /// Apply a `/admin/smtp-settings` response. The password is
    /// never in the response (only `password_set`); the local
    /// password field is always cleared here.
    pub(crate) fn apply_smtp_response(&mut self, v: &serde_json::Value) {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        self.smtp_host = text("host");
        self.smtp_port = match &v["port"] {
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(t) => t.clone(),
            _ => String::new(),
        };
        self.smtp_tls = canonical_smtp_tls(&text("tls"))
            .unwrap_or("starttls")
            .to_string();
        self.smtp_username = text("username");
        self.smtp_from = text("from_address");
        self.smtp_password.clear();
        self.smtp_password_set = v["password_set"].as_bool().unwrap_or(false);
        self.smtp_configured = v["configured"]
            .as_bool()
            .unwrap_or(!self.smtp_host.is_empty() && !self.smtp_from.is_empty());
        self.smtp_status = if self.smtp_configured {
            format!(
                "Configured: {}:{} ({}) from {}.",
                self.smtp_host,
                if self.smtp_port.is_empty() {
                    "default port"
                } else {
                    &self.smtp_port
                },
                self.smtp_tls,
                self.smtp_from
            )
        } else {
            "Not configured — email queues, not sent.".into()
        };
    }

    pub(crate) fn fetch_smtp_settings(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading SMTP settings") else {
            return;
        };
        match http_get(&base, "/admin/smtp-settings", Some(&tok)) {
            Ok((200, v)) => {
                self.apply_smtp_response(&v);
                self.status_msg = Some((false, format!("SMTP: {}", self.smtp_status)));
            }
            Ok((st, v)) => {
                self.smtp_status = format!("Load failed: {}", plain_edge_error(st, &v));
                self.status_msg = Some((true, format!("SMTP: {}", self.smtp_status)));
            }
            Err(e) => {
                self.smtp_status = format!("Load failed: {e}");
                self.status_msg = Some((true, e));
            }
        }
    }

    pub(crate) fn save_smtp_settings(&mut self) {
        let body = match smtp_post_body(
            &self.smtp_host,
            &self.smtp_port,
            &self.smtp_tls,
            &self.smtp_username,
            &self.smtp_password,
            &self.smtp_from,
            self.smtp_password_set,
        ) {
            Ok(b) => b,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        let Some((base, tok)) = self.edge_auth("Saving SMTP settings") else {
            return;
        };
        match http_post(&base, "/admin/smtp-settings", &body, Some(&tok)) {
            Ok((200, v)) | Ok((201, v)) => {
                if v.get("host").is_some() || v.get("configured").is_some() {
                    self.apply_smtp_response(&v);
                } else {
                    self.smtp_password.clear();
                    self.fetch_smtp_settings();
                }
                self.status_msg = Some((
                    false,
                    format!(
                        "SMTP settings saved. {} Queued mail stays queued until the edge sends it.",
                        self.smtp_status
                    ),
                ));
                self.fetch_sync_email();
            }
            Ok((st, v)) => {
                // Keep the typed password (masked) for a retry;
                // never put it in the status text.
                self.status_msg =
                    Some((true, format!("SMTP settings: {}", plain_edge_error(st, &v))));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn fetch_sync_email(&mut self) {
        let Some((base, tok)) = self.edge_auth("Sync/email status") else {
            return;
        };
        self.sync_line = match http_get(&base, "/pos/sync/state", Some(&tok)) {
            Ok((200, v)) => format!(
                "Sync & HQ: {} pending, {} dead-letter, last synced {}.",
                v["pending_count"],
                v["dead_letter_count"],
                v["last_synced_at"].as_str().unwrap_or("never")
            ),
            Ok((st, v)) => format!("Sync & HQ: {}", plain_edge_error(st, &v)),
            Err(e) => format!("Sync & HQ: {e}"),
        };
        self.email_line = match http_get(&base, "/pos/email/log?limit=5", Some(&tok)) {
            Ok((200, v)) => {
                let rows = v.as_array().cloned().unwrap_or_default();
                match rows.first() {
                    Some(r) => format!(
                        "Email: {} recent in sent log; latest {} to {} ({}). Queued = not sent yet; SMTP editor is on this tab.",
                        rows.len(),
                        r["status"].as_str().unwrap_or("?"),
                        r["recipient"].as_str().unwrap_or("?"),
                        r["subject"].as_str().unwrap_or("")
                    ),
                    None => "Email: sent log empty. Queued = not sent yet; SMTP editor is on this tab.".into(),
                }
            }
            Ok((st, v)) => format!("Email: {}", plain_edge_error(st, &v)),
            Err(e) => format!("Email: {e}"),
        };
    }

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

    #[test]
    fn smtp_body_blank_password_keeps_and_validates() {
        let body = smtp_post_body(
            "mail.example.com",
            "587",
            "STARTTLS",
            "store@example.com",
            "",
            "store@example.com",
            true,
        )
        .expect("valid smtp");
        assert_eq!(body["password"], "");
        assert_eq!(body["tls"], "starttls");
        assert_eq!(body["port"], 587);
        // Username with no saved/typed password is refused.
        assert!(smtp_post_body("h.example.com", "", "tls", "u", "", "a@b.co", false).is_err());
        // Host/from must come together; bad port/host/from refused.
        assert!(smtp_post_body("h.example.com", "", "tls", "", "", "", false).is_err());
        assert!(
            smtp_post_body("https://h.example.com", "", "tls", "", "", "a@b.co", false).is_err()
        );
        assert!(smtp_post_body("h.example.com", "99999", "tls", "", "", "a@b.co", false).is_err());
        assert!(smtp_post_body("h.example.com", "", "tls", "", "", "no-at", false).is_err());
        // Unconfigure drops a leftover port + clears the password.
        let cleared = smtp_post_body("", "587", "starttls", "", "", "", true).expect("clear smtp");
        assert!(cleared["host"].is_null() && cleared["port"].is_null());
        assert_eq!(cleared["clear_password"], true);
        assert_eq!(canonical_smtp_tls("ssl"), Some("tls"));
        assert_eq!(canonical_smtp_tls("bogus"), None);
    }
}
