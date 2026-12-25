//! modals screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    /// Slice 9 modals: recovery prompt, void confirm, doc preview.
    pub(crate) fn modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if let Some(draft) = self.draft_prompt.clone() {
            let mut recover = false;
            let mut discard = false;
            egui::Window::new("Recover unsaved ticket?")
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
                            egui::RichText::new(format!("  …and {} more", draft.lines.len() - 8))
                                .color(theme.muted),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("Recover ticket").color(theme.on_accent),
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
            egui::Window::new("Void this sale?")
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
            if confirm {
                self.confirm_void();
            } else if cancel {
                self.void_open = false;
            }
        }
        if let Some(doc) = self.doc_view.clone() {
            let mut close = false;
            let mut print = false;
            let mut save = false;
            egui::Window::new(&doc.title)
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
            if print {
                use std::io::Write;
                let result = std::process::Command::new("lp")
                    .arg("-t")
                    .arg(&doc.title)
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .and_then(|mut child| {
                        if let Some(stdin) = child.stdin.as_mut() {
                            let _ = stdin.write_all(doc.text.as_bytes());
                        }
                        child.wait_with_output()
                    });
                self.status_msg = Some(match result {
                    Ok(out) if out.status.success() => {
                        (false, format!("Sent {} to the system printer.", doc.title))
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

    pub(crate) fn slice10_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if self.deposit_open {
            let (_, _, _, total) = self.totals();
            let mut take = false;
            let mut cancel = false;
            egui::Window::new("F11 Deposit — layaway")
                .collapsible(false).resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(format!("Ticket total {}. Deposit now, balance owing on the layaway (Daily Work). No stock moves yet.", money(total)));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Deposit $");
                        ui.add_sized([120.0, 34.0],
                            egui::TextEdit::singleline(&mut self.deposit_text).hint_text("0.00"));
                        for pct in [25i64, 50] {
                            if ui.small_button(format!("{pct}%")).clicked() {
                                let c = total * pct / 100;
                                self.deposit_text = format!("{}.{:02}", c / 100, c % 100);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        for (k, label) in ["Cash", "Card"].iter().enumerate() {
                            let b = egui::Button::new(*label).fill(
                                if self.deposit_kind == k { theme.accent } else { theme.panel });
                            if ui.add_sized([90.0, 32.0], b).clicked() { self.deposit_kind = k; }
                        }
                    });
                    if self.deposit_kind == 1 {
                        ui.label(egui::RichText::new("Card: standalone terminal — key the deposit amount there.")
                            .size(15.0).color(theme.muted));
                    }
                    let cents = parse_cents(&self.deposit_text);
                    if cents > 0 && cents <= total {
                        ui.label(egui::RichText::new(format!("Balance owing after deposit: {}", money(total - cents)))
                            .color(theme.success).strong());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_sized([200.0, 38.0],
                            egui::Button::new(egui::RichText::new("Take deposit").color(theme.on_accent)).fill(theme.success)).clicked() {
                            take = true;
                        }
                        if ui.add_sized([200.0, 38.0], egui::Button::new("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            if take {
                self.take_deposit();
            } else if cancel {
                self.deposit_open = false;
            }
        }
        if self.override_open {
            let mut verify = false;
            let mut cancel = false;
            egui::Window::new("Manager override PIN")
                .collapsible(false).resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label("A Manager/Admin approves this ticket only. The edge audit-logs the approval; the PIN is never stored.");
                    ui.add_space(6.0);
                    if self.override_users.is_empty() {
                        ui.label(egui::RichText::new("No Manager/Admin user found in the store DB.")
                            .color(theme.error).strong());
                    } else {
                        let current = self.override_users
                            .get(self.override_pick)
                            .map(|(_, l)| l.clone())
                            .unwrap_or_default();
                        egui::ComboBox::from_label("Approver")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (i, (_, label)) in self.override_users.iter().enumerate() {
                                    ui.selectable_value(&mut self.override_pick, i, label);
                                }
                            });
                    }
                    ui.add_sized([440.0, 34.0],
                        egui::TextEdit::singleline(&mut self.override_pin).password(true).hint_text("Manager PIN"));
                    ui.add_sized([440.0, 34.0],
                        egui::TextEdit::singleline(&mut self.override_reason).hint_text("Reason (required, audit-logged)"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_sized([200.0, 38.0],
                            egui::Button::new(egui::RichText::new("Approve").color(theme.on_accent)).fill(theme.success)).clicked() {
                            verify = true;
                        }
                        if ui.add_sized([200.0, 38.0], egui::Button::new("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            if verify {
                self.verify_override();
            } else if cancel {
                self.override_open = false;
                self.override_pin.clear();
            }
        }
    }

    /// Slice 11 modals: layaway payment dialog + F1 Help.
    pub(crate) fn slice11_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if let Some(row) = self.layaway_pay.clone() {
            let mut take = false;
            let mut cancel = false;
            egui::Window::new(format!("Layaway payment — {}", row.doc))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(format!(
                        "{} · total {} · balance owing {}",
                        row.detail,
                        money(row.amount_cents),
                        money(row.balance_cents)
                    ));
                    ui.label(
                        egui::RichText::new(if row.balance_cents == 0 {
                            "Paid in full already — Complete posts the stock, then hand over the goods. No payment taken."
                        } else {
                            "Paying the full balance completes the layaway and posts the stock — hand over the goods then."
                        })
                        .size(15.0)
                        .color(theme.muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Payment $");
                        ui.add_sized(
                            [120.0, 34.0],
                            egui::TextEdit::singleline(&mut self.layaway_pay_text)
                                .hint_text("0.00"),
                        );
                        if ui.small_button("Full balance").clicked() {
                            self.layaway_pay_text = format!(
                                "{}.{:02}",
                                row.balance_cents / 100,
                                (row.balance_cents % 100).abs()
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        for (k, label) in ["Cash", "Card", "Charge"].iter().enumerate() {
                            let b = egui::Button::new(*label).fill(if self.layaway_pay_kind == k {
                                theme.accent
                            } else {
                                theme.panel
                            });
                            if ui.add_sized([90.0, 32.0], b).clicked() {
                                self.layaway_pay_kind = k;
                            }
                        }
                    });
                    if self.layaway_pay_kind == 1 {
                        ui.label(
                            egui::RichText::new(
                                "Card: standalone terminal — key the payment amount there. A card surcharge may apply.",
                            )
                            .size(15.0)
                            .color(theme.muted),
                        );
                    }
                    let cents = parse_cents(&self.layaway_pay_text);
                    if cents > 0 && cents < row.balance_cents {
                        ui.label(
                            egui::RichText::new(format!(
                                "Balance owing after this payment: {}",
                                money(row.balance_cents - cents)
                            ))
                            .color(theme.success)
                            .strong(),
                        );
                    } else if cents == row.balance_cents && cents > 0 {
                        ui.label(
                            egui::RichText::new("This pays it off — layaway completes.")
                                .color(theme.success)
                                .strong(),
                        );
                    }
                    if let Some(err) = &self.layaway_pay_error {
                        ui.label(
                            egui::RichText::new(err)
                                .color(theme.error)
                                .strong()
                                .size(15.0),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("Take payment").color(theme.on_accent),
                                )
                                .fill(theme.success),
                            )
                            .clicked()
                        {
                            take = true;
                        }
                        if ui.add_sized([200.0, 38.0], egui::Button::new("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            if take {
                self.take_layaway_payment();
            } else if cancel {
                self.layaway_pay = None;
                self.layaway_pay_error = None;
            }
        }

        if self.crm_note_open {
            let mut save = false;
            let mut skip = false;
            let who = self
                .last_txn
                .as_ref()
                .map(|t| format!("{} ({})", t.customer_name, t.doc))
                .unwrap_or_else(|| "this customer".into());
            egui::Window::new("Customer note?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(format!(
                        "Anything to remember for {who}? Saved to contact activity."
                    ));
                    ui.add_sized(
                        [440.0, 34.0],
                        egui::TextEdit::singleline(&mut self.crm_note_text)
                            .hint_text("e.g. colour-room: Cloud White OC-130, eggshell"),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [200.0, 38.0],
                                egui::Button::new(
                                    egui::RichText::new("Save note").color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            save = true;
                        }
                        if ui
                            .add_sized([200.0, 38.0], egui::Button::new("Skip"))
                            .clicked()
                        {
                            skip = true;
                        }
                    });
                });
            if save {
                self.save_crm_note();
            }
            if skip {
                self.crm_note_open = false;
                self.crm_note_text.clear();
            }
        }
        if self.help_open {
            let mut open = true;
            egui::Window::new("Help — F1")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(540.0);
                    ui.label(
                        egui::RichText::new("Till F-keys")
                            .strong()
                            .color(theme.accent),
                    );
                    for line in [
                        "F1 Help (this overlay) · F2 Search field",
                        "F4 Complete sale · F5 Save (hold) · F6 Void ticket",
                        "F7 Packing slip · F8 Print invoice · F12 Email invoice",
                        "F11 Deposit — layaway deposit on the current ticket",
                        "F3 Misc and F10 Map are not wired yet.",
                    ] {
                        ui.label(line);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Screens")
                            .strong()
                            .color(theme.accent),
                    );
                    for line in [
                        "Daily Work — holds, quotes, layaways, will-call/pickup, deliveries, POs. Row buttons act on that item.",
                        "Point of Sale — till: search/scan, colours, tender, split tender, returns.",
                        "Inventory — stock states, item record, pricing/costs.",
                        "Customers — records, jobs, statements, charge accounts.",
                        "Purchasing — create POs, receive selected PO.",
                        "Reports — standard edge reports (day-end/GL pending).",
                        "Settings — store, tax & eco, users, hardware, pricing, tint MCP, data/backup, appearance, about.",
                    ] {
                        ui.label(line);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Writes need sign-in: Enable live mode (Customers) or COPY MODE, then sign in on Till. Default launch is read-only. Converting a quote or resuming a hold closes it — abandoning the ticket loses it.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
            if !open {
                self.help_open = false;
            }
        }
    }
}
