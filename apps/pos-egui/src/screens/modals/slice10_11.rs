//! Slice 10 & 11 modals (deposit, override PIN, Daily Work dialogs).

use crate::*;

impl App {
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
