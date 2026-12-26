//! Settings tab 5: ColorX / Sansin Tint MCP configuration.

use crate::*;

impl App {
    pub(super) fn settings_tab_tint_mcp(&mut self, ui: &mut egui::Ui, theme: Theme) {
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
}
