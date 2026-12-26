//! Slice 20 modals (F3 misc item).

use crate::*;

impl App {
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
