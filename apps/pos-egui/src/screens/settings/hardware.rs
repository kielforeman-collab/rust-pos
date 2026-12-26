//! Settings tab 3: Hardware config, diagnostics, and test print.

use super::need_signin;
use crate::*;

impl App {
    pub(super) fn settings_tab_hardware(
        &mut self,
        ui: &mut egui::Ui,
        theme: Theme,
        signed_in: bool,
    ) {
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
                            need_signin(theme, signed_in, ui, "Hardware settings (Admin save)");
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
}
