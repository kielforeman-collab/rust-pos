//! Till totals, status, sign-in, and Complete Sale pane.

use crate::*;

impl App {
    pub(super) fn till_totals_pane(
        &mut self,
        ui: &mut egui::Ui,
        theme: Theme,
        main_h: f32,
    ) -> bool {
        let mut complete_action = false;
        card(theme, ui, |ui| {
            ui.set_min_height((main_h - 24.0).max(0.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            let (est_sub, est_gst, est_pst, est_total) = self.totals();
            // Edge price-preview is authoritative when present;
            // tax split GST 5/12, PST remainder (BC).
            let (subtotal, gst, pst, fees, total) = match self.preview {
                Some((sub, tax, eco, pos_fee, grand)) => {
                    let gst = tax * 5 / 12;
                    (sub, gst, tax - gst, eco + pos_fee, grand)
                }
                None => (est_sub, est_gst, est_pst, 0, est_total),
            };
            for (label, val) in [
                ("Subtotal", subtotal),
                ("GST", gst),
                ("PST", pst),
                ("Eco / fees", fees),
            ] {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(label).size(14.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(money(val)).size(14.0));
                    });
                });
            }
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Total").strong().size(17.0));
                ui.label(
                    egui::RichText::new(if self.return_tx.is_some() {
                        "refund by edge"
                    } else if self.preview.is_some() {
                        "edge preview"
                    } else {
                        "estimate"
                    })
                    .size(13.0)
                    .color(theme.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(money(total))
                            .strong()
                            .size(22.0)
                            .color(theme.accent),
                    );
                });
            });
            ui.add_space(2.0);
            if ui
                .add_sized(
                    [ui.available_width(), 28.0],
                    egui::Button::new("Override PIN"),
                )
                .clicked()
            {
                self.open_override();
            }
            if let Some(by) = &self.override_approved {
                ui.label(
                    egui::RichText::new(format!("Override approved by {by} (this ticket)"))
                        .size(13.0)
                        .color(theme.success)
                        .strong(),
                );
            }
            if let Some((is_err, msg)) = &self.status_msg {
                ui.add(
                    egui::Label::new(egui::RichText::new(msg).size(13.0).color(if *is_err {
                        theme.error
                    } else {
                        theme.success
                    }))
                    .wrap(),
                );
            }
            ui.add_space(2.0);
            // Sign-in / session / read-only state (compact,
            // never scrolled).
            if self.edge_base.is_none() {
                egui::Frame::new()
                    .fill(theme.amber_bg)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Read-only. Enable live mode (close Tauri first).")
                                .size(13.0)
                                .color(theme.amber_text),
                        );
                        if ui
                            .add_sized(
                                [ui.available_width(), 26.0],
                                egui::Button::new("Enable live mode"),
                            )
                            .clicked()
                        {
                            self.enable_live_mode();
                        }
                    });
            } else if let Some(name) = self.session.as_ref().map(|(_, n)| n.clone()) {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Signed in: {name}"))
                            .size(13.5)
                            .color(theme.success)
                            .strong(),
                    );
                    if ui.small_button("Sign out").clicked() {
                        self.session = None;
                        self.session_user_id.clear();
                        self.session_role.clear();
                    }
                });
                ui.label(
                    egui::RichText::new(
                        self.checkout_db_label.as_deref().unwrap_or("").to_string(),
                    )
                    .size(12.0)
                    .color(theme.muted),
                );
            } else {
                ui.label(
                    egui::RichText::new("Sign in to complete sales")
                        .size(13.5)
                        .strong()
                        .color(theme.accent),
                );
                ui.add_sized(
                    [ui.available_width(), 26.0],
                    egui::TextEdit::singleline(&mut self.login_email)
                        .hint_text("Email")
                        .font(egui::FontId::new(13.5, egui::FontFamily::Proportional)),
                );
                ui.add_sized(
                    [ui.available_width(), 26.0],
                    egui::TextEdit::singleline(&mut self.login_password)
                        .password(true)
                        .hint_text("Password")
                        .font(egui::FontId::new(13.5, egui::FontFamily::Proportional)),
                );
                if ui
                    .add_sized([ui.available_width(), 28.0], egui::Button::new("Sign In"))
                    .clicked()
                {
                    self.do_login();
                }
                ui.label(
                    egui::RichText::new(
                        self.checkout_db_label.as_deref().unwrap_or("").to_string(),
                    )
                    .size(12.0)
                    .color(theme.muted),
                );
            }
            // Complete pinned to the bottom of the pane
            // when there is spare height; still last in
            // normal flow so it never leaves the screen.
            let spare = (ui.available_height() - 44.0).max(2.0);
            ui.add_space(spare);
            let can_complete =
                self.edge_base.is_some() && self.session.is_some() && !self.cart.is_empty();
            let complete = egui::Button::new(
                egui::RichText::new(
                    match till_primary_action(self.order_type, self.return_tx.is_some()) {
                        "return" => "Process Return  (F4)",
                        "quote" => "Save Quote  (F4)",
                        "hold" => "Hold Sale  (F4)",
                        _ => "Complete  (F4)",
                    },
                )
                .size(17.0)
                .strong()
                .color(theme.on_accent),
            )
            .fill(if can_complete {
                theme.success
            } else {
                theme.muted
            })
            .min_size(egui::vec2(ui.available_width(), 42.0));
            if ui.add_enabled(can_complete, complete).clicked() {
                complete_action = true;
            }
        });
        complete_action
    }
}
