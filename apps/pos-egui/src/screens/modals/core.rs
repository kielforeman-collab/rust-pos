//! Core modals (doc preview, login, void, help).

use crate::*;

impl App {
    pub(crate) fn modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if let Some(draft) = self.draft_prompt.clone() {
            let mut recover = false;
            let mut discard = false;
            if modal_escape_pressed(ctx) {
                // Dismiss the prompt without deleting the saved draft;
                // silence autosave this frame so it is not cleared.
                self.draft_prompt = None;
                self.draft_sig = self.ticket_sig();
                self.status_msg = Some((
                    false,
                    "Recovery prompt dismissed — saved draft left on disk.".into(),
                ));
            } else {
                let enter = modal_enter_pressed(ctx);
                let resp = egui::Window::new("Recover unsaved ticket?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.set_width(440.0);
                        ui.label(format!(
                            "A ticket was autosaved and never completed: {} lines, customer {}.",
                            draft.lines.len(),
                            draft.customer_label
                        ));
                        for l in draft.lines.iter().take(8) {
                            ui.label(
                                egui::RichText::new(format!("  {} x {}", l.qty, l.sku))
                                    .color(theme.muted),
                            );
                        }
                        if draft.lines.len() > 8 {
                            ui.label(
                                egui::RichText::new(format!(
                                    "  …and {} more",
                                    draft.lines.len() - 8
                                ))
                                .color(theme.muted),
                            );
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized(
                                    [200.0, 38.0],
                                    egui::Button::new(
                                        egui::RichText::new("Recover ticket")
                                            .color(theme.on_accent),
                                    )
                                    .fill(theme.success),
                                )
                                .clicked()
                            {
                                recover = true;
                            }
                            if ui
                                .add_sized([200.0, 38.0], egui::Button::new("Discard ticket"))
                                .clicked()
                            {
                                discard = true;
                            }
                        });
                    });
                lock_modal_layer(ctx, resp);
                if enter {
                    recover = true;
                }
            }
            if recover {
                self.draft_prompt = None;
                self.screen = Screen::Till;
                self.apply_draft(draft);
            } else if discard {
                self.draft_prompt = None;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.status_msg = Some((false, "Unsaved ticket discarded.".into()));
            }
        }
        if self.void_open {
            let mut confirm = false;
            let mut cancel = false;
            let presets: Vec<String> = if self.reason_codes.is_empty() {
                [
                    "Customer changed mind",
                    "Wrong items",
                    "Duplicate ticket",
                    "Other",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect()
            } else {
                self.reason_codes.iter().map(|(_, n)| n.clone()).collect()
            };
            if modal_escape_pressed(ctx) {
                self.void_open = false;
            } else {
                // Enter is deliberately not bound here: voiding is
                // destructive and requires an explicit click/reason.
                let resp = egui::Window::new("Void this sale?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.set_width(440.0);
                        ui.label(format!(
                            "{} lines will be cleared. Pick or type a reason — void is never one accidental keypress.",
                            self.cart.len()
                        ));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for preset in &presets {
                                let selected = &self.void_reason == preset;
                                if ui.selectable_label(selected, preset).clicked() {
                                    self.void_reason = preset.clone();
                                }
                            }
                        });
                        ui.add_sized(
                            [440.0, 34.0],
                            egui::TextEdit::singleline(&mut self.void_reason)
                                .hint_text("Reason (required)"),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized(
                                    [200.0, 38.0],
                                    egui::Button::new(
                                        egui::RichText::new("Void sale").color(theme.on_accent),
                                    )
                                    .fill(theme.error),
                                )
                                .clicked()
                            {
                                confirm = true;
                            }
                            if ui
                                .add_sized([200.0, 38.0], egui::Button::new("Keep sale"))
                                .clicked()
                            {
                                cancel = true;
                            }
                        });
                    });
                lock_modal_layer(ctx, resp);
                if confirm {
                    self.confirm_void();
                } else if cancel {
                    self.void_open = false;
                }
            }
        }
        if let Some(doc) = self.doc_view.clone() {
            let mut close = false;
            let mut print = false;
            let mut save = false;
            if modal_escape_pressed(ctx) || modal_enter_pressed(ctx) {
                self.doc_view = None;
            } else {
                let resp = egui::Window::new(&doc.title)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.set_width(720.0);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(520.0)
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(&doc.text)
                                        .font(egui::FontId::new(13.5, egui::FontFamily::Monospace))
                                        .color(theme.ink),
                                );
                            });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized(
                                    [200.0, 38.0],
                                    egui::Button::new(
                                        egui::RichText::new("Print").color(theme.on_accent),
                                    )
                                    .fill(theme.accent),
                                )
                                .clicked()
                            {
                                print = true;
                            }
                            if ui
                                .add_sized([200.0, 38.0], egui::Button::new("Save .txt"))
                                .clicked()
                            {
                                save = true;
                            }
                            if ui
                                .add_sized([200.0, 38.0], egui::Button::new("Close"))
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                lock_modal_layer(ctx, resp);
                if print {
                    // Audit P5: `lp` runs off the render thread;
                    // a stalled print queue must not freeze the till.
                    let title = doc.title.clone();
                    let text = doc.text.clone();
                    self.spawn_bg_status("Printing", move || {
                        use std::io::Write;
                        let result = std::process::Command::new("lp")
                            .arg("-t")
                            .arg(&title)
                            .stdin(std::process::Stdio::piped())
                            .stdout(std::process::Stdio::piped())
                            .stderr(std::process::Stdio::piped())
                            .spawn()
                            .and_then(|mut child| {
                                if let Some(stdin) = child.stdin.as_mut() {
                                    let _ = stdin.write_all(text.as_bytes());
                                }
                                // wait_with_output reaps the child.
                                child.wait_with_output()
                            });
                        match result {
                            Ok(out) if out.status.success() => {
                                (false, format!("Sent {title} to the system printer."))
                            }
                            Ok(out) => (
                                true,
                                format!(
                                    "Print failed: {} — use Save .txt.",
                                    String::from_utf8_lossy(&out.stderr).trim()
                                ),
                            ),
                            Err(_) => (
                                true,
                                "No system printer command (lp) available — use Save .txt.".into(),
                            ),
                        }
                    });
                }
                if save {
                    let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
                        .join("Downloads");
                    let _ = std::fs::create_dir_all(&dir);
                    let path = dir.join(format!("{}.txt", doc.file_stem));
                    self.status_msg = Some(match std::fs::write(&path, &doc.text) {
                        Ok(()) => (false, format!("Saved {}", path.display())),
                        Err(e) => (true, format!("Save failed: {e}")),
                    });
                }
                if close {
                    self.doc_view = None;
                }
            }
        }
    }
}
