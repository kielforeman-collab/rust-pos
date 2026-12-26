//! Line discount modal and slice 21 dialogs.

use crate::*;

impl App {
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
}
