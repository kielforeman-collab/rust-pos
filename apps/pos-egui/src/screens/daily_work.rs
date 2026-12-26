//! daily_work screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    /// Resume THAT hold (slice 11: Daily Work row action; the
    /// Till holds dropdown calls this too) into the Till cart,
    /// with its customer / job / PO, and switch to Till.
    /// Resuming removes the hold — abandoning the ticket loses
    /// it, same as quote convert.
    pub(crate) fn resume_hold_id(&mut self, id: &str) {
        let Some((base, token)) = self.edge_auth("Resume hold") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/holds/{id}/resume"),
            &serde_json::json!({}),
            Some(&token),
        ) {
            Ok((200, v)) => {
                let mut cart = Vec::new();
                let mut missing = 0;
                if let Some(lines) = v["lines"].as_array() {
                    for l in lines {
                        let pid = l["product_id"].as_str().unwrap_or("");
                        let qty: i64 = l["qty"]
                            .as_str()
                            .and_then(|q| q.parse::<rust_decimal::Decimal>().ok())
                            .map(|q| {
                                use rust_decimal::prelude::ToPrimitive;
                                q.round().to_i64().unwrap_or(1)
                            })
                            .or_else(|| l["qty"].as_i64())
                            .unwrap_or(1);
                        match self.products.iter().position(|p| p.id == pid) {
                            Some(i) => cart.push(CartLine {
                                product: i,
                                qty: qty.max(1),
                                note: None,
                                misc: None,
                                disc: None,
                                uom: None,
                            }),
                            None => missing += 1,
                        }
                    }
                }
                self.cart = cart;
                self.selected_line = if self.cart.is_empty() { None } else { Some(0) };
                self.return_tx = None;
                self.apply_ticket_customer(
                    v["customer_id"].as_str(),
                    v["job_name"].as_str(),
                    v["po_number"].as_str(),
                );
                self.refresh_holds();
                self.refresh_daily();
                self.screen = Screen::Till;
                self.status_msg = Some((
                    missing > 0,
                    format!(
                        "Hold resumed — {} lines{} on Till. The hold is closed; complete or re-hold it.",
                        self.cart.len(),
                        if missing > 0 {
                            format!(", {missing} unknown products skipped")
                        } else {
                            String::new()
                        }
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Resume failed: {}", plain_edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Resume failed: {e}"))),
        }
    }

    /// Attach a ticket's customer (by id, applying their price
    /// level like a manual attach) plus job / PO text. Shared by
    /// hold resume and quote convert (slice 11). Returns false
    /// when a customer id was given but is not in the loaded
    /// customer list (ticket loads as walk-in, caller warns).
    pub(crate) fn apply_ticket_customer(
        &mut self,
        customer_id: Option<&str>,
        job_name: Option<&str>,
        po_number: Option<&str>,
    ) -> bool {
        self.job_name = job_name.unwrap_or_default().to_string();
        self.po_number = po_number.unwrap_or_default().to_string();
        match customer_id {
            Some(cid) if !cid.is_empty() => match self.customers.iter().position(|c| c.id == cid) {
                Some(i) => {
                    self.till_customer = Some(i);
                    self.price_level = level_index_for_customer(&self.customers[i]);
                    true
                }
                None => {
                    self.till_customer = None;
                    self.price_level = 0;
                    false
                }
            },
            _ => {
                self.till_customer = None;
                self.price_level = 0;
                true
            }
        }
    }

    /// Convert THAT quote (slice 11): the edge closes it
    /// (`converted`) and returns lines + customer/job/PO, which
    /// load into the Till cart. Abandoning the ticket loses the
    /// quote — the status line says so.
    pub(crate) fn convert_quote_id(&mut self, id: &str) {
        let Some((base, token)) = self.edge_auth("Convert quote") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/quotes/{id}/convert"),
            &serde_json::json!({}),
            Some(&token),
        ) {
            Ok((200, v)) => {
                let doc = v["doc_number"].as_str().unwrap_or("Quote").to_string();
                let mut cart = Vec::new();
                let mut missing = 0;
                if let Some(lines) = v["lines"].as_array() {
                    for l in lines {
                        let pid = l["product_id"].as_str().unwrap_or("");
                        let qty: i64 = l["qty"]
                            .as_str()
                            .and_then(|q| q.parse::<rust_decimal::Decimal>().ok())
                            .map(|q| {
                                use rust_decimal::prelude::ToPrimitive;
                                q.round().to_i64().unwrap_or(1)
                            })
                            .unwrap_or(1);
                        match self.products.iter().position(|p| p.id == pid) {
                            Some(i) => cart.push(CartLine {
                                product: i,
                                qty: qty.max(1),
                                note: None,
                                misc: None,
                                disc: None,
                                uom: None,
                            }),
                            None => missing += 1,
                        }
                    }
                }
                self.cart = cart;
                self.selected_line = if self.cart.is_empty() { None } else { Some(0) };
                self.return_tx = None;
                let cust_ok = self.apply_ticket_customer(
                    v["customer_id"].as_str(),
                    v["job_name"].as_str(),
                    v["po_number"].as_str(),
                );
                self.refresh_daily();
                self.screen = Screen::Till;
                let mut msg = format!(
                    "Quote {doc} converted and closed — {} lines on Till. Complete or Hold it; abandoning the ticket loses the quote.",
                    self.cart.len()
                );
                if missing > 0 {
                    msg.push_str(&format!(" {missing} unknown products skipped."));
                }
                if !cust_ok {
                    msg.push_str(" Customer not in the loaded list — loaded as walk-in.");
                }
                self.status_msg = Some((missing > 0 || !cust_ok, msg));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Convert failed: {}", plain_edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Convert failed: {e}"))),
        }
    }

    /// Open the pay dialog for THAT layaway (slice 11). Needs
    /// edge + sign-in first, like every other write — a
    /// read-only click explains itself, never silently no-ops.
    pub(crate) fn open_layaway_pay(&mut self, row: QueueRow) {
        if self.edge_auth("Layaway payment").is_none() {
            return;
        }
        self.layaway_pay_text = format!(
            "{}.{:02}",
            row.balance_cents / 100,
            (row.balance_cents % 100).abs()
        );
        self.layaway_pay_kind = 0;
        self.layaway_pay_error = None;
        self.layaway_pay = Some(row);
    }

    /// Take the layaway payment from the dialog (slice 11).
    /// Errors stay in the dialog in plain language; success
    /// refreshes the queues and reports the new balance (or
    /// completion, with stock posted by the edge).
    pub(crate) fn take_layaway_payment(&mut self) {
        let Some(row) = self.layaway_pay.clone() else {
            return;
        };
        let cents = parse_cents(&self.layaway_pay_text);
        // Slice 16: $0 balance (deposited in full) completes with
        // a $0 cash tender — stock posts, goods hand over.
        if cents < 0 || (cents == 0 && row.balance_cents > 0) {
            self.layaway_pay_error = Some("Enter a payment over $0.".into());
            return;
        }
        if cents == 0 && self.layaway_pay_kind == 1 {
            self.layaway_pay_error =
                Some("Nothing owing — complete it with Cash, no card charge.".into());
            return;
        }
        if cents > row.balance_cents {
            self.layaway_pay_error = Some(format!(
                "That is more than the balance owing {} — no change due on a layaway.",
                money(row.balance_cents)
            ));
            return;
        }
        let Some((base, token)) = self.edge_auth("Layaway payment") else {
            self.layaway_pay = None;
            return;
        };
        let kind = ["Cash", "Card", "ChargeAccount"][self.layaway_pay_kind.min(2)];
        let body = serde_json::json!({"tender": {
            "kind": kind,
            "amount": {"amount": format!("{}.{:02}", cents / 100, cents % 100),
                       "currency": "Cad"},
            "reference": null,
        }});
        match http_post(
            &base,
            &format!("/pos/layaways/{}/payment", row.id),
            &body,
            Some(&token),
        ) {
            Ok((200, v)) => {
                let completed = v["completed"].as_bool().unwrap_or(false);
                let balance = parse_cents(v["balance_owing"].as_str().unwrap_or("0"));
                self.layaway_pay = None;
                self.layaway_pay_error = None;
                if completed {
                    // Stock posted — reload catalog + queues.
                    self.reload_catalog();
                } else {
                    self.refresh_daily();
                }
                self.status_msg = Some((
                    false,
                    if completed {
                        format!(
                            "Layaway {} paid in full and completed — stock posted. Hand over the goods.",
                            row.doc
                        )
                    } else {
                        format!(
                            "Payment {} taken on layaway {} — {} still owing.",
                            money(cents),
                            row.doc,
                            money(balance)
                        )
                    },
                ));
            }
            Ok((status, v)) => {
                self.layaway_pay_error = Some(plain_edge_error(status, &v));
            }
            Err(e) => {
                self.layaway_pay_error = Some(format!("Payment failed: {e}"));
            }
        }
    }

    /// Mark THAT will-call/pickup or delivery fulfilled
    /// (slice 11) via the existing edge route; money untouched.
    pub(crate) fn mark_fulfilled_id(&mut self, id: &str, doc: &str, done_label: &str) {
        let Some((base, token)) = self.edge_auth("Marking fulfilled") else {
            return;
        };
        match http_post(
            &base,
            &format!("/pos/orders/{id}/mark-fulfilled"),
            &serde_json::json!({}),
            Some(&token),
        ) {
            Ok((200, _)) => {
                self.refresh_daily();
                self.status_msg =
                    Some((false, format!("{doc} marked {done_label} — off the queue.")));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!(
                        "Could not mark {doc} {done_label}: {}",
                        plain_edge_error(status, &v)
                    ),
                ))
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Could not mark {doc} {done_label}: {e}")))
            }
        }
    }

    /// Open Purchasing with THAT PO preselected (slice 11).
    /// Never auto-receives — Receive Selected stays the
    /// operator's explicit click.
    pub(crate) fn receive_po_from_daily(&mut self, id: &str, doc: &str) {
        if self.edge_auth("Receiving a PO").is_none() {
            return;
        }
        self.screen = Screen::Purchasing;
        self.po_refresh();
        match self.po_list.iter().position(|(pid, _, _, _)| pid == id) {
            Some(i) => {
                self.po_pick = i;
                self.status_msg = Some((
                    false,
                    format!(
                        "{doc} selected — check it, then Receive Selected. Nothing received yet."
                    ),
                ));
            }
            None => {
                self.status_msg = Some((
                    true,
                    format!("{doc} is not in the PO list anymore — refresh and check its status."),
                ));
            }
        }
    }

    /// Daily Work (slice 5; slice 11 actions act on the row):
    /// pending queues pinned in the nav with a count badge.
    /// Every row button acts on THAT hold / quote / layaway /
    /// will-call / delivery / PO through the edge — nothing
    /// writes behind the edge's back, and a read-only click
    /// explains the sign-in requirement instead of no-oping.
    pub(crate) fn daily_work_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        self.header(ui, "Daily Work", "Pending queues — nothing buried");
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} open items. Row buttons act on that item; converting a quote closes it for good.",
                    self.daily.total()
                ))
                .color(theme.muted),
            );
            if ui.button("Refresh queues").clicked() {
                self.refresh_daily();
                self.status_msg = Some((false, "Daily Work queues refreshed.".into()));
            }
        });
        ui.add_space(8.0);
        // (title, rows, row button label, amount is balance-owing)
        let queues: [(&str, &Vec<QueueRow>, &str, bool); 6] = [
            ("Holds", &self.daily.holds, "Resume", false),
            ("Quotes", &self.daily.quotes, "Convert", false),
            ("Layaways", &self.daily.layaways, "Pay", true),
            (
                "Will-Call / Pickup",
                &self.daily.will_call,
                "Picked up",
                false,
            ),
            ("Deliveries", &self.daily.deliveries, "Delivered", false),
            (
                "Purchase Orders",
                &self.daily.purchase_orders,
                "Receive",
                false,
            ),
        ];
        enum DailyAction {
            Resume(String),
            Convert(String),
            Pay(QueueRow),
            Fulfilled(String, String, &'static str),
            ReceivePo(String, String),
        }
        let mut action: Option<DailyAction> = None;
        // Two columns of queue cards; lists scroll internally only.
        ui.horizontal_top(|ui| {
            let col_w = (ui.available_width() - 12.0) / 2.0;
            for col in 0..2 {
                ui.allocate_ui_with_layout(
                    egui::vec2(col_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        for (qi, (title, rows, verb, balance_amount)) in queues.iter().enumerate() {
                            if qi % 2 != col {
                                continue;
                            }
                            card(theme, ui, |ui| {
                                ui.set_width(col_w - 24.0);
                                ui.label(
                                    egui::RichText::new(format!("{title} ({})", rows.len()))
                                        .strong()
                                        .color(theme.accent),
                                );
                                if rows.is_empty() {
                                    ui.label(
                                        egui::RichText::new("Nothing pending.").color(theme.muted),
                                    );
                                }
                                egui::ScrollArea::vertical()
                                    .id_salt(format!("daily_{qi}"))
                                    .auto_shrink([false, false])
                                    .max_height(118.0)
                                    .show(ui, |ui| {
                                        for r in rows.iter() {
                                            ui.horizontal(|ui| {
                                                ui.add_sized(
                                                    [96.0, 30.0],
                                                    egui::Label::new(
                                                        egui::RichText::new(&r.doc).strong(),
                                                    )
                                                    .truncate(),
                                                );
                                                let detail = if r.when.is_empty() {
                                                    r.detail.clone()
                                                } else {
                                                    format!("{} · {}", r.detail, r.when)
                                                };
                                                ui.add_sized(
                                                    [col_w - 366.0, 30.0],
                                                    egui::Label::new(detail).truncate(),
                                                );
                                                let amount = if *balance_amount {
                                                    format!("owes {}", money(r.balance_cents))
                                                } else if r.amount_cents != 0 {
                                                    money(r.amount_cents)
                                                } else {
                                                    String::new()
                                                };
                                                ui.add_sized(
                                                    [104.0, 30.0],
                                                    egui::Label::new(
                                                        egui::RichText::new(amount).strong(),
                                                    )
                                                    .truncate(),
                                                );
                                                if ui
                                                    .add_sized(
                                                        [104.0, 30.0],
                                                        egui::Button::new(
                                                            egui::RichText::new(*verb).size(15.0),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    action = Some(match qi {
                                                        0 => DailyAction::Resume(r.id.clone()),
                                                        1 => DailyAction::Convert(r.id.clone()),
                                                        2 => DailyAction::Pay(r.clone()),
                                                        3 => DailyAction::Fulfilled(
                                                            r.id.clone(),
                                                            r.doc.clone(),
                                                            "picked up",
                                                        ),
                                                        4 => DailyAction::Fulfilled(
                                                            r.id.clone(),
                                                            r.doc.clone(),
                                                            "delivered",
                                                        ),
                                                        _ => DailyAction::ReceivePo(
                                                            r.id.clone(),
                                                            r.doc.clone(),
                                                        ),
                                                    });
                                                }
                                            });
                                        }
                                    });
                            });
                            ui.add_space(8.0);
                        }
                    },
                );
                if col == 0 {
                    ui.add_space(12.0);
                }
            }
        });
        match action {
            Some(DailyAction::Resume(id)) => self.resume_hold_id(&id),
            Some(DailyAction::Convert(id)) => self.convert_quote_id(&id),
            Some(DailyAction::Pay(row)) => self.open_layaway_pay(row),
            Some(DailyAction::Fulfilled(id, doc, label)) => {
                self.mark_fulfilled_id(&id, &doc, label)
            }
            Some(DailyAction::ReceivePo(id, doc)) => self.receive_po_from_daily(&id, &doc),
            None => {}
        }
        if let Some((is_err, msg)) = &self.status_msg {
            ui.label(egui::RichText::new(msg).size(15.0).color(if *is_err {
                theme.error
            } else {
                theme.success
            }));
        }
    }
}
