//! Complete Sale tender modal.

use crate::*;

impl App {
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
