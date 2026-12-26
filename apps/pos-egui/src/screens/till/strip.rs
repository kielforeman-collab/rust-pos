//! Till customer/job strip columns and status flags.

use super::{till_strip_rows, TILL_STRIP_WIDTHS};
use crate::*;

fn till_strip_column(app: &mut App, theme: Theme, ui: &mut egui::Ui, col: usize) {
    match col {
        0 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Order Type")
                        .size(15.0)
                        .color(theme.muted),
                );
                // Slice 20: Sale / Quote / Hold routes the
                // primary action (Complete button + F4).
                egui::ComboBox::from_id_salt("order_type")
                    .width(TILL_STRIP_WIDTHS[0])
                    .height(34.0)
                    .selected_text(egui::RichText::new(ORDER_TYPES[app.order_type]).size(15.0))
                    .show_ui(ui, |ui| {
                        for (i, name) in ORDER_TYPES.iter().enumerate() {
                            ui.selectable_value(&mut app.order_type, i, *name);
                        }
                    });
            });
        }
        1 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Customer")
                        .size(15.0)
                        .color(theme.muted),
                );
                ui.horizontal(|ui| {
                    let who = app
                        .till_customer
                        .and_then(|i| app.customers.get(i))
                        .map(|c| format!("{} — {}", c.account, c.name))
                        .unwrap_or_else(|| "CASH — Walk-in".to_string());
                    ui.add_sized(
                        [TILL_STRIP_WIDTHS[1], 34.0],
                        egui::Label::new(egui::RichText::new(who).strong()),
                    );
                    if app.till_customer.is_some() && ui.button("Clear").clicked() {
                        app.till_customer = None;
                        app.price_level = 0;
                        app.job_pick = None;
                    }
                });
            });
        }
        2 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Job Name")
                        .size(15.0)
                        .color(theme.muted),
                );
                // Slice 21: when the attached customer has jobs on
                // file, pick the real job (job_id rides the sale, so
                // job contract pricing applies); otherwise free-text.
                let cust_id = app
                    .till_customer
                    .and_then(|i| app.customers.get(i))
                    .map(|c| c.id.clone());
                if let Some(cid) = &cust_id {
                    let stale = app
                        .job_cache
                        .as_ref()
                        .map(|(id, _)| id != cid)
                        .unwrap_or(true);
                    if stale {
                        let jobs = load_customer_jobs(&app.view_db_path(), cid);
                        app.job_cache = Some((cid.clone(), jobs));
                    }
                }
                let jobs: Vec<(String, String)> = match (&cust_id, &app.job_cache) {
                    (Some(cid), Some((id, jobs))) if id == cid => jobs.clone(),
                    _ => Vec::new(),
                };
                if jobs.is_empty() {
                    ui.add_sized(
                        [TILL_STRIP_WIDTHS[2], 34.0],
                        egui::TextEdit::singleline(&mut app.job_name)
                            .hint_text("Temp - for this order only"),
                    );
                } else {
                    let current = app
                        .job_pick
                        .as_ref()
                        .and_then(|pick| {
                            jobs.iter()
                                .find(|(id, _)| id == pick)
                                .map(|(_, l)| l.clone())
                        })
                        .unwrap_or_else(|| "No job / temp".to_string());
                    egui::ComboBox::from_id_salt("till_job")
                        .width(TILL_STRIP_WIDTHS[2])
                        .height(34.0)
                        .selected_text(egui::RichText::new(current).size(15.0))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(app.job_pick.is_none(), "No job / temp")
                                .clicked()
                            {
                                app.job_pick = None;
                                app.job_name.clear();
                            }
                            for (id, label) in &jobs {
                                if ui
                                    .selectable_label(
                                        app.job_pick.as_deref() == Some(id.as_str()),
                                        label,
                                    )
                                    .clicked()
                                {
                                    app.job_pick = Some(id.clone());
                                    app.job_name = label.clone();
                                }
                            }
                        });
                }
            });
        }
        3 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Customer PO")
                        .size(15.0)
                        .color(theme.muted),
                );
                ui.add_sized(
                    [TILL_STRIP_WIDTHS[3], 34.0],
                    egui::TextEdit::singleline(&mut app.po_number).hint_text("Customer PO #"),
                );
            });
        }
        4 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Price Level")
                        .size(15.0)
                        .color(theme.muted),
                );
                egui::ComboBox::from_id_salt("price_level")
                    .width(TILL_STRIP_WIDTHS[4])
                    .height(34.0)
                    .selected_text(egui::RichText::new(PRICE_LEVELS[app.price_level].0).size(15.0))
                    .show_ui(ui, |ui| {
                        for (i, (name, _, _)) in PRICE_LEVELS.iter().enumerate() {
                            ui.selectable_value(&mut app.price_level, i, *name);
                        }
                    });
            });
        }
        5 => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Salesperson")
                        .size(15.0)
                        .color(theme.muted),
                );
                // Slice 20: real reps from salespeople; the default
                // sends no salesperson_id and the edge falls back to
                // the cashier's linked rep.
                let current = app
                    .salesperson_pick
                    .and_then(|i| app.salespeople.get(i))
                    .map(|(_, label)| label.clone())
                    .unwrap_or_else(|| "Cashier (default)".to_string());
                egui::ComboBox::from_id_salt("salesperson")
                    .width(TILL_STRIP_WIDTHS[5])
                    .height(34.0)
                    .selected_text(egui::RichText::new(current).size(15.0))
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(app.salesperson_pick.is_none(), "Cashier (default)")
                            .clicked()
                        {
                            app.salesperson_pick = None;
                        }
                        for i in 0..app.salespeople.len() {
                            let label = app.salespeople[i].1.clone();
                            if ui
                                .selectable_label(app.salesperson_pick == Some(i), label)
                                .clicked()
                            {
                                app.salesperson_pick = Some(i);
                            }
                        }
                        if app.salespeople.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "No salespeople on file — cashier fallback applies.",
                                )
                                .size(15.0)
                                .color(theme.muted),
                            );
                        }
                    });
            });
        }
        _ => {}
    }
}

impl App {
    pub(super) fn till_customer_strip(&mut self, ui: &mut egui::Ui, theme: Theme) {
        // Customer / job strip (legacy counter top). Wide content
        // stays on one row; narrow widths wrap columns so the
        // right-hand Salesperson field is never clipped.
        card(theme, ui, |ui| {
            let has_customer = self.till_customer.is_some();
            let rows = till_strip_rows(ui.available_width(), has_customer);
            for (ri, row) in rows.iter().enumerate() {
                if ri > 0 {
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (ci, &col) in row.iter().enumerate() {
                        if ci > 0 {
                            ui.add_space(6.0);
                        }
                        till_strip_column(self, theme, ui, col);
                    }
                });
            }
        });
        if let Some(c) = self
            .till_customer
            .and_then(|i| self.customers.get(i))
            .cloned()
        {
            let mut flags: Vec<String> = Vec::new();
            if c.require_po {
                flags.push(if self.po_number.trim().is_empty() {
                    "PO REQUIRED (missing)".into()
                } else {
                    "PO required ✓".into()
                });
            }
            if c.require_job {
                flags.push(if self.job_name.trim().is_empty() {
                    "JOB REQUIRED (missing)".into()
                } else {
                    "Job required ✓".into()
                });
            }
            if c.credit_hold {
                flags.push("CREDIT HOLD — On Account blocked".into());
            } else if !c.charge_enabled {
                flags.push("On Account not enabled".into());
            }
            if !flags.is_empty() {
                ui.label(
                    egui::RichText::new(flags.join("  ·  "))
                        .strong()
                        .size(15.0)
                        .color(theme.error),
                );
            }
            // Slice 20 balance/overdue callout: ar_ledger +
            // ar_allocations, read-only, cached per customer.
            // Refreshed only when the attached customer changes.
            let stale = self
                .ar_cache
                .as_ref()
                .map(|(id, _)| id != &c.id)
                .unwrap_or(true);
            if stale {
                let ar = load_customer_ar(&self.view_db_path(), &c.id);
                self.ar_cache = Some((c.id.clone(), ar));
            }
            let ar = self.ar_cache.as_ref().and_then(|(_, ar)| *ar);
            match ar {
                Some((balance, overdue, open)) => {
                    let (text, color) = if overdue > 0 {
                        (
                            format!(
                                "Balance owing {} · OVERDUE (31+ days) {} · {open} open On Account sale(s) — AR ledger",
                                money(balance),
                                money(overdue)
                            ),
                            theme.error,
                        )
                    } else if balance > 0 {
                        (
                            format!(
                                "Balance owing {} · nothing overdue · {open} open On Account sale(s) — AR ledger",
                                money(balance)
                            ),
                            theme.accent_dark,
                        )
                    } else {
                        (
                            "Balance $0.00 · nothing overdue — AR ledger".to_string(),
                            theme.muted,
                        )
                    };
                    ui.label(egui::RichText::new(text).strong().size(15.0).color(color));
                }
                None => {
                    ui.label(
                        egui::RichText::new(
                            "Balance unavailable — AR ledger not readable in this database.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                }
            }
        }
    }
}
