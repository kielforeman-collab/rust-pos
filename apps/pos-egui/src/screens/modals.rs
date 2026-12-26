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

    pub(crate) fn slice10_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if self.deposit_open {
            if modal_escape_pressed(ctx) {
                self.deposit_open = false;
            } else {
                let enter_take = modal_enter_pressed(ctx);
                let (_, _, _, total) = self.totals();
                let mut take = false;
                let mut cancel = false;
                let resp = egui::Window::new("F11 Deposit — layaway")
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
                lock_modal_layer(ctx, resp);
                if take || enter_take {
                    self.take_deposit();
                } else if cancel {
                    self.deposit_open = false;
                }
            }
        }
        if self.override_open {
            if modal_escape_pressed(ctx) {
                self.override_open = false;
                self.override_pin.clear();
            } else {
                let enter_approve = modal_enter_pressed(ctx);
                let mut verify = false;
                let mut cancel = false;
                let resp = egui::Window::new("Manager override PIN")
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
                lock_modal_layer(ctx, resp);
                if verify || enter_approve {
                    self.verify_override();
                } else if cancel {
                    self.override_open = false;
                    self.override_pin.clear();
                }
            }
        }
    }

    /// Slice 11 modals: layaway payment dialog + F1 Help.
    pub(crate) fn slice11_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if let Some(row) = self.layaway_pay.clone() {
            if modal_escape_pressed(ctx) {
                self.layaway_pay = None;
                self.layaway_pay_error = None;
            } else {
                let enter_take = modal_enter_pressed(ctx);
                let mut take = false;
                let mut cancel = false;
                let resp = egui::Window::new(format!("Layaway payment — {}", row.doc))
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
                        for (k, label) in ["Cash", "Card", "On Account"].iter().enumerate() {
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
                lock_modal_layer(ctx, resp);
                if take || enter_take {
                    self.take_layaway_payment();
                } else if cancel {
                    self.layaway_pay = None;
                    self.layaway_pay_error = None;
                }
            }
        }

        if self.crm_note_open {
            if modal_escape_pressed(ctx) {
                self.crm_note_open = false;
                self.crm_note_text.clear();
            } else {
                let enter_save = modal_enter_pressed(ctx);
                let mut save = false;
                let mut skip = false;
                let who = self
                    .last_txn
                    .as_ref()
                    .map(|t| format!("{} ({})", t.customer_name, t.doc))
                    .unwrap_or_else(|| "this customer".into());
                let resp = egui::Window::new("Customer note?")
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
                lock_modal_layer(ctx, resp);
                if save || enter_save {
                    self.save_crm_note();
                }
                if skip {
                    self.crm_note_open = false;
                    self.crm_note_text.clear();
                }
            }
        }
        if self.help_open {
            let esc = modal_escape_pressed(ctx);
            let mut open = true;
            if !esc {
                let resp = egui::Window::new("Help — F1")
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
                        "F1 Help · F2 Search · F3 Misc · F4 Complete",
                        "F5 Save (hold) · F6 Void · F7 Packing · F8 Print",
                        "F11 Deposit (layaway) · F12 Email  (F9/F10 not wired)",
                        "F3: misc line on MISC · hamburger menu (top) lists all actions",
                        "Order Type Sale/Quote/Hold routes F4; salesperson = cashier",
                    ] {
                        ui.label(line);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Keyboard & Tender")
                            .strong()
                            .color(theme.accent),
                    );
                    for line in [
                        "Tab = next field · F2 search: type code + Enter adds top match",
                        "Repeated Enter walks closing; F4 on Sale opens Tender modal",
                        "Quote/Hold/Return unchanged; Esc cancels, ticket untouched",
                        "Two tender columns: Amount Tendered above Select Tender",
                        "dropdown in each; second column optional (blank = single).",
                        "tender letters work when no text field has focus:",
                        "C Cash · V Visa · M Mastercard · A Amex · D Debit",
                        "E Interac e-Transfer · O On Account (never \"Charge\")",
                        "Amount field: digits/Tab/Enter/Esc; Enter completes when valid",
                        "Letters act on the focused column; cash may overpay,",
                        "other kinds may not exceed the total.",
                        "Card: key amount into Moneris manually; no card data in POS",
                        "On Account: credit hold/enabled/limit; below-cost needs PIN",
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
                        "Daily Work — holds/quotes/layaways/pickups/deliveries/POs (row buttons act on row).",
                        "Point of Sale — till: search/scan, colours, tender, split tender, returns.",
                        "Inventory — stock, items, pricing; Customers — records, jobs, charge accounts.",
                        "Purchasing — POs; Reports — edge reports (day-end/GL pending).",
                        "Settings — store, tax/eco rates (BC EHF UNVERIFIED), users, hardware, pricing, tint, backup, SMTP email.",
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
                lock_modal_layer(ctx, resp);
            }
            if !open || esc {
                self.help_open = false;
            }
        }
    }
}

impl App {
    /// Slice 20 modal: F3 Misc. (F10 Map removed slice 27.)
    pub(crate) fn slice20_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if self.misc_open {
            if modal_escape_pressed(ctx) {
                self.misc_open = false;
            } else {
                let enter_add = modal_enter_pressed(ctx);
                let mut add = false;
                let mut cancel = false;
                let misc_sku = self.misc_product().map(|i| self.products[i].sku.clone());
                let resp = egui::Window::new("F3 Misc — miscellaneous line")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(460.0);
                    match &misc_sku {
                        Some(sku) => {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Adds a line on the {sku} item with your description and price. The entered price is the list price: the price-level discount and store tax (GST+PST) apply exactly as for any other line, and the edge total is final. Stock decrements on {sku}."
                                ))
                                .size(15.0)
                                .color(theme.muted),
                            );
                        }
                        None => {
                            ui.label(
                                egui::RichText::new(
                                    "No MISC item in the catalog. Create an item with SKU MISC in Inventory first — F3 lines ride on it so tax, pricing, and the invoice stay honest.",
                                )
                                .size(15.0)
                                .color(theme.error)
                                .strong(),
                            );
                        }
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Description (prints on invoice)").size(15.0).color(theme.muted));
                    ui.add_sized(
                        [460.0, 34.0],
                        egui::TextEdit::singleline(&mut self.misc_desc)
                            .hint_text("e.g. Delivery charge, colour match fee"),
                    );
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Quantity").size(15.0).color(theme.muted));
                            ui.add_sized(
                                [110.0, 34.0],
                                egui::TextEdit::singleline(&mut self.misc_qty),
                            );
                        });
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Unit price $ (list)").size(15.0).color(theme.muted));
                            ui.add_sized(
                                [140.0, 34.0],
                                egui::TextEdit::singleline(&mut self.misc_price)
                                    .hint_text("0.00"),
                            );
                        });
                        let qty: i64 = self.misc_qty.trim().parse().unwrap_or(0);
                        let cents = parse_cents(&self.misc_price);
                        if qty > 0 && cents > 0 {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Extension {} before level discount + tax",
                                    money(qty * cents)
                                ))
                                .size(15.0)
                                .color(theme.success)
                                .strong(),
                            );
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let can = misc_sku.is_some();
                        if ui
                            .add_enabled(
                                can,
                                egui::Button::new(
                                    egui::RichText::new("Add misc line").color(theme.on_accent),
                                )
                                .fill(if can { theme.success } else { theme.muted })
                                .min_size(egui::vec2(210.0, 38.0)),
                            )
                            .clicked()
                        {
                            add = true;
                        }
                        if ui
                            .add_sized([210.0, 38.0], egui::Button::new("Cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
                lock_modal_layer(ctx, resp);
                if add || (enter_add && misc_sku.is_some()) {
                    self.add_misc_line();
                } else if cancel {
                    self.misc_open = false;
                }
            }
        }
    }
}

impl App {
    /// Slice 21: open the line discount dialog for the
    /// selected line, prefilled from any existing discount.
    pub(crate) fn open_discount(&mut self) {
        let Some(line) = self.selected_line.and_then(|i| self.cart.get(i)) else {
            self.status_msg = Some((true, "Select a cart line first, then Line discount.".into()));
            return;
        };
        match &line.disc {
            Some(d) => {
                self.disc_mode = 0;
                self.disc_pct_text =
                    format!("{}.{:02}", d.pct_x100 / 100, (d.pct_x100 % 100).abs());
                self.disc_price_text =
                    format!("{}.{:02}", d.unit_cents / 100, (d.unit_cents % 100).abs());
                self.disc_reason = d.reason.clone();
            }
            None => {
                self.disc_pct_text.clear();
                self.disc_price_text.clear();
                self.disc_reason.clear();
            }
        }
        self.disc_open = true;
    }

    pub(crate) fn apply_discount(&mut self) {
        let Some(idx) = self.selected_line else {
            self.disc_open = false;
            return;
        };
        let Some(line) = self.cart.get(idx) else {
            self.disc_open = false;
            return;
        };
        let list = self.line_list_cents(line);
        match discount_entry(
            self.disc_mode,
            &self.disc_pct_text,
            &self.disc_price_text,
            &self.disc_reason,
            list,
        ) {
            Ok(disc) => {
                let below_cost = disc.unit_cents < self.products[line.product].cost_cents;
                let sku = self.products[line.product].sku.clone();
                self.cart[idx].disc = Some(disc);
                self.disc_open = false;
                self.status_msg = Some((
                    below_cost,
                    if below_cost {
                        format!(
                            "Manual price on {sku} is below cost — a manager override PIN is required to complete this sale."
                        )
                    } else {
                        format!("Manual price applied to {sku}. It replaces level/contract pricing on that line.")
                    },
                ));
            }
            Err(e) => {
                self.status_msg = Some((true, e));
            }
        }
    }

    /// Slice 21 discount dialog. The entered price is the
    /// final unit price; below cost is called out here and
    /// enforced again at Complete + by the edge.
    pub(crate) fn slice21_modals(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        if !self.disc_open {
            return;
        }
        if modal_escape_pressed(ctx) {
            self.disc_open = false;
            return;
        }
        let enter_apply = modal_enter_pressed(ctx);
        let sel = self
            .selected_line
            .and_then(|i| self.cart.get(i).map(|l| (i, l.clone())));
        let mut apply = false;
        let mut cancel = false;
        let mut remove = false;
        let resp = egui::Window::new("Line discount / price override")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(470.0);
                match &sel {
                    None => {
                        ui.label("No line selected.");
                    }
                    Some((_, line)) => {
                        let pr = &self.products[line.product];
                        let list = self.line_list_cents(line);
                        ui.label(
                            egui::RichText::new(format!(
                                "{} — {} · list {}",
                                pr.sku,
                                self.line_name(line),
                                money(list)
                            ))
                            .strong()
                            .size(15.5),
                        );
                        ui.label(
                            egui::RichText::new(
                                "The manual price is the final unit price on this line: \
                                 price-level, contract and promo pricing do not stack on it. \
                                 Percent is off list. The reason is recorded with the sale.",
                            )
                            .size(15.0)
                            .color(theme.muted),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            for (i, label) in ["Percent off list", "Set unit price"].iter().enumerate() {
                                let btn = egui::Button::new(*label).fill(if self.disc_mode == i {
                                    theme.accent
                                } else {
                                    theme.panel
                                });
                                if ui.add_sized([160.0, 34.0], btn).clicked() {
                                    self.disc_mode = i;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        if self.disc_mode == 0 {
                            ui.label(egui::RichText::new("Discount % off list").size(15.0).color(theme.muted));
                            ui.add_sized(
                                [160.0, 36.0],
                                egui::TextEdit::singleline(&mut self.disc_pct_text).hint_text("e.g. 10"),
                            );
                        } else {
                            ui.label(egui::RichText::new("Unit price $").size(15.0).color(theme.muted));
                            ui.add_sized(
                                [160.0, 36.0],
                                egui::TextEdit::singleline(&mut self.disc_price_text).hint_text("0.00"),
                            );
                        }
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("Reason (required, recorded)").size(15.0).color(theme.muted));
                        ui.add_sized(
                            [470.0, 36.0],
                            egui::TextEdit::singleline(&mut self.disc_reason)
                                .hint_text("e.g. damaged can, contractor goodwill"),
                        );
                        // Live result + below-cost callout.
                        if let Ok(d) = discount_entry(
                            self.disc_mode,
                            &self.disc_pct_text,
                            &self.disc_price_text,
                            "preview",
                            list,
                        ) {
                            ui.add_space(6.0);
                            if d.unit_cents < pr.cost_cents {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "New unit price {} (−{}.{:02}%) — BELOW COST. A manager override PIN will be required to complete.",
                                        money(d.unit_cents),
                                        d.pct_x100 / 100,
                                        (d.pct_x100 % 100).abs()
                                    ))
                                    .strong()
                                    .size(15.0)
                                    .color(theme.error),
                                );
                            } else {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "New unit price {} (−{}.{:02}% off list)",
                                        money(d.unit_cents),
                                        d.pct_x100 / 100,
                                        (d.pct_x100 % 100).abs()
                                    ))
                                    .strong()
                                    .size(15.0)
                                    .color(theme.success),
                                );
                            }
                        }
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_sized(
                            [150.0, 38.0],
                            egui::Button::new(
                                egui::RichText::new("Apply discount").color(theme.on_accent),
                            )
                            .fill(theme.success),
                        )
                        .clicked()
                    {
                        apply = true;
                    }
                    if sel.as_ref().is_some_and(|(_, l)| l.disc.is_some())
                        && ui
                            .add_sized([150.0, 38.0], egui::Button::new("Remove discount"))
                            .clicked()
                    {
                        remove = true;
                    }
                    if ui
                        .add_sized([120.0, 38.0], egui::Button::new("Cancel"))
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        lock_modal_layer(ctx, resp);
        if apply || enter_apply {
            self.apply_discount();
        } else if remove {
            if let Some((idx, _)) = sel {
                self.cart[idx].disc = None;
                self.status_msg = Some((false, "Line discount removed.".into()));
            }
            self.disc_open = false;
        } else if cancel {
            self.disc_open = false;
        }
    }

    /// Complete Sale tender modal (F4 / Complete button on a
    /// Sale). Slice 27 Decor Express layout (Kiel): Amount
    /// Owing at the top, then TWO parallel payment flows side
    /// by side — each column is Amount Tendered directly
    /// above its Select Tender dropdown — then Complete Sale.
    /// Column 2 is optional (blank amount = single payment).
    /// Single-letter keys C/V/M/A/D/E/O pick the kind for the
    /// focused column; Tab walks amount -> dropdown -> amount
    /// -> dropdown -> Complete; Enter completes when valid;
    /// Esc cancels, ticket untouched. No card data in POS —
    /// card amounts are keyed into Moneris manually.
    pub(crate) fn tender_modal(&mut self, ctx: &egui::Context) {
        if !self.tender_open {
            return;
        }
        let theme = self.theme;
        let amount_id = |col: usize| egui::Id::new(("tender_amount", col));
        let total = self.tender_base_cents();
        let customer_name = self
            .till_customer
            .and_then(|i| self.customers.get(i))
            .map(|c| format!("{} — {}", c.account, c.name))
            .unwrap_or_else(|| "CASH — Walk-in".to_string());

        // Focus model: on open, column 1 amount requests focus
        // when it is cash (type the tendered amount, Tab to
        // the dropdown); otherwise no text field is focused so
        // letter shortcuts work immediately.
        if self.tender_focus_pending {
            self.tender_focus_pending = false;
            self.tender_focus_col = 0;
            if self.tender_kind == 0 {
                ctx.memory_mut(|m| m.request_focus(amount_id(0)));
            } else if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
        }

        // Esc cancels back to the ticket untouched. Dropdown
        // popups get Esc first.
        if modal_escape_pressed(ctx) {
            self.tender_open = false;
            self.tender_focus_pending = false;
            return;
        }

        // Focused column follows amount-field focus.
        let focused_id = ctx.memory(|m| m.focused());
        for col in 0..2 {
            if focused_id == Some(amount_id(col)) {
                self.tender_focus_col = col;
            }
        }
        let text_field_focused = focused_id.is_some() && ctx.text_edit_focused();

        // Single-letter payment shortcuts for the FOCUSED
        // column, only when no text field has focus and no
        // dropdown popup owns the keyboard.
        if !text_field_focused && !ctx.any_popup_open() {
            let letter_keys = [
                (egui::Key::C, 'C'),
                (egui::Key::V, 'V'),
                (egui::Key::M, 'M'),
                (egui::Key::A, 'A'),
                (egui::Key::D, 'D'),
                (egui::Key::E, 'E'),
                (egui::Key::O, 'O'),
            ];
            let mut picked: Option<usize> = None;
            for (key, letter) in letter_keys {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                    picked = payment_kind_for_letter(letter);
                    break;
                }
            }
            if let Some(k) = picked {
                if self.tender_focus_col == 1 {
                    self.tender2_kind = k;
                } else {
                    self.tender_kind = k;
                }
                // Cash in the focused column: jump to its
                // amount field. Other kinds surrender focus so
                // Enter completes / letters keep working.
                if k == 0 {
                    ctx.memory_mut(|m| m.request_focus(amount_id(self.tender_focus_col)));
                } else if let Some(id) = ctx.memory(|m| m.focused()) {
                    ctx.memory_mut(|m| m.surrender_focus(id));
                }
            }
        }

        let resolution = resolve_two_tenders(
            self.tender_kind,
            &self.cash_text,
            self.tender2_kind,
            &self.tender2_text,
            total,
        );
        // Enter completes when valid (repeated-Enter flow);
        // a focused dropdown/button keeps Enter for itself.
        if modal_enter_pressed(ctx) && resolution.is_ok() && self.complete_sale() {
            self.tender_open = false;
            self.tender_focus_pending = false;
            return;
        }

        let mut complete_clicked = false;
        let mut cancel_clicked = false;
        let resp = egui::Window::new("Complete Sale")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(600.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                // Amount Owing at the top, change/still-due
                // exact cents beside it (no summary below).
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Amount Owing").strong().size(16.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(money(total))
                                .strong()
                                .size(30.0)
                                .color(theme.accent),
                        );
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Customer: {customer_name}"))
                            .size(14.0)
                            .color(theme.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match &resolution {
                            Ok((_, change)) if *change > 0 => {
                                ui.label(
                                    egui::RichText::new(format!("Change due {}", money(*change)))
                                        .strong()
                                        .size(16.0)
                                        .color(theme.success),
                                );
                            }
                            Ok(_) => {
                                ui.label(
                                    egui::RichText::new("Exact").size(14.0).color(theme.success),
                                );
                            }
                            Err(_) => {}
                        }
                    });
                });
                ui.add_space(4.0);
                // Two parallel payment flows. Creation order is
                // the Tab order: amount 1, dropdown 1, amount
                // 2, dropdown 2, Complete, Cancel.
                ui.horizontal_top(|ui| {
                    for col in 0..2usize {
                        if col == 1 {
                            ui.add_space(12.0);
                        }
                        ui.vertical(|ui| {
                            ui.set_width(282.0);
                            let focused_col = self.tender_focus_col == col;
                            ui.label(
                                egui::RichText::new(if col == 0 {
                                    "Tender 1"
                                } else {
                                    "Tender 2 (optional)"
                                })
                                .strong()
                                .size(14.0)
                                .color(if focused_col {
                                    theme.accent_dark
                                } else {
                                    theme.muted
                                }),
                            );
                            ui.label(
                                egui::RichText::new("Amount Tendered")
                                    .size(15.0)
                                    .color(theme.ink),
                            );
                            let hint = if col == 0 {
                                format!("Exact — {}", money(total))
                            } else {
                                "Blank = single payment".to_string()
                            };
                            let text = if col == 0 {
                                &mut self.cash_text
                            } else {
                                &mut self.tender2_text
                            };
                            let amount_resp = ui.add_sized(
                                [240.0, 34.0],
                                egui::TextEdit::singleline(text)
                                    .id(amount_id(col))
                                    .hint_text(hint)
                                    .font(egui::FontId::new(16.0, egui::FontFamily::Proportional)),
                            );
                            if amount_resp.gained_focus() || amount_resp.clicked() {
                                self.tender_focus_col = col;
                            }
                            ui.label(
                                egui::RichText::new("Select Tender")
                                    .strong()
                                    .size(15.0)
                                    .color(theme.accent_dark),
                            );
                            let kind = if col == 0 {
                                &mut self.tender_kind
                            } else {
                                &mut self.tender2_kind
                            };
                            let (cur_label, cur_letter) =
                                PAYMENT_KINDS[(*kind).min(PAYMENT_KINDS.len() - 1)];
                            let combo = egui::ComboBox::from_id_salt(("tender_kind", col))
                                .width(240.0)
                                .height(34.0)
                                .selected_text(
                                    egui::RichText::new(format!("{cur_label}  ({cur_letter})"))
                                        .size(15.0),
                                )
                                .show_ui(ui, |ui| {
                                    for (k, (label, letter)) in PAYMENT_KINDS.iter().enumerate() {
                                        ui.selectable_value(
                                            kind,
                                            k,
                                            format!("{label}  ({letter})"),
                                        );
                                    }
                                });
                            if combo.response.gained_focus() || combo.response.clicked() {
                                self.tender_focus_col = col;
                            }
                            // Kind-specific instruction, one line
                            // per column (Moneris / e-Transfer /
                            // On Account rules unchanged).
                            let col_kind = if col == 0 {
                                self.tender_kind
                            } else {
                                self.tender2_kind
                            };
                            let col_amount = resolution
                                .as_ref()
                                .ok()
                                .and_then(|(rows, _)| rows.get(col))
                                .map(|(_, cents)| *cents);
                            let note = match (col_kind, col_amount) {
                                (1..=4, Some(cents)) => format!(
                                    "Key {} into Moneris. No card data in POS.",
                                    money(cents)
                                ),
                                (5, Some(cents)) => format!(
                                    "Request {} by e-Transfer; confirm receipt.",
                                    money(cents)
                                ),
                                (6, Some(cents)) => format!(
                                    "Post {} On Account; credit guardrails apply.",
                                    money(cents)
                                ),
                                _ => "Letters C/V/M/A/D/E/O pick this column.".to_string(),
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(note).size(13.0).color(theme.muted),
                                )
                                .wrap(),
                            );
                        });
                    }
                });
                if let Err(e) = &resolution {
                    ui.label(egui::RichText::new(e).size(14.0).color(theme.error));
                }
                if let Some((true, msg)) = &self.status_msg {
                    ui.label(egui::RichText::new(msg).size(13.0).color(theme.error));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let can_confirm = resolution.is_ok();
                    let complete = egui::Button::new(
                        egui::RichText::new("Complete Sale")
                            .size(16.0)
                            .strong()
                            .color(theme.on_accent),
                    )
                    .fill(if can_confirm {
                        theme.success
                    } else {
                        theme.muted
                    })
                    .min_size(egui::vec2(240.0, 42.0));
                    if ui.add_enabled(can_confirm, complete).clicked() {
                        complete_clicked = true;
                    }
                    if ui
                        .add_sized([160.0, 42.0], egui::Button::new("Cancel (Esc)"))
                        .clicked()
                    {
                        cancel_clicked = true;
                    }
                });
            });
        lock_modal_layer(ctx, resp);
        let committed =
            !cancel_clicked && complete_clicked && resolution.is_ok() && self.complete_sale();
        if cancel_clicked || committed {
            self.tender_open = false;
            self.tender_focus_pending = false;
        }
    }
}
