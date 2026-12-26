//! till_ticket screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    pub(crate) fn sale_body(&self, with_tender: bool) -> serde_json::Value {
        // Slice 21: tender against the edge preview total when
        // present (contract/manual prices included), pre-surcharge.
        let total = self.tender_base_cents();
        // Slice 27 two-column tender: resolved (kind, cents)
        // pairs in column order; column 2 blank = single
        // payment. Validation runs in the modal/complete_sale
        // before this body is posted; on a resolution error
        // fall back to the single exact tender so a preview
        // body never carries a nonsense split.
        let resolved_tenders = resolve_two_tenders(
            self.tender_kind,
            &self.cash_text,
            self.tender2_kind,
            &self.tender2_text,
            total,
        )
        .map(|(rows, _)| rows)
        .unwrap_or_else(|_| vec![(self.tender_kind, total)]);
        let money = |cents: i64| {
            rp_domain::Money::new(
                rust_decimal::Decimal::new(cents, 2),
                rp_domain::Currency::Cad,
            )
        };
        // Slice 9 price-reason fix: entered unit price is LIST and
        // the real price_level_id rides the sale, so the edge
        // matrix rule (Gold 20% off list, seeded by
        // ensure_price_levels) prices the line and the audit trail
        // records a level discount — not a manual one. Sending the
        // already-discounted price here would double-discount.
        let lines: Vec<rp_edge::SaleLineInput> = self
            .cart
            .iter()
            .map(|l| {
                let pr = &self.products[l.product];
                rp_edge::SaleLineInput {
                    product_id: pr.id.parse().unwrap_or_default(),
                    sku: pr.sku.clone(),
                    // Slice 20 F3: entered description + price ride
                    // the MISC item; entered price is list, so the
                    // edge matrix/tax treat it like any line.
                    description: self.line_name(l),
                    qty: rust_decimal::Decimal::from(l.qty),
                    // Slice 27: selected alternate UOM code, else
                    // the base UOM. Price/cost are per selected
                    // unit, exact scale-4 Decimal; the edge
                    // re-derives the alternate list price and
                    // decrements stock by qty x factor.
                    uom: match &l.uom {
                        Some(code) if self.line_alt(l).is_some() => code.clone(),
                        _ if pr.uom.is_empty() => "Each".into(),
                        _ => pr.uom.clone(),
                    },
                    unit_price: rp_domain::Money::new(
                        match &l.misc {
                            Some((_, cents)) => rust_decimal::Decimal::new(*cents, 2),
                            None => self.line_list_decimal(l),
                        },
                        rp_domain::Currency::Cad,
                    ),
                    unit_cost: rp_domain::Money::new(
                        self.line_cost_decimal(l),
                        rp_domain::Currency::Cad,
                    ),
                    // Slice 21: manual discount/override. List
                    // stays the entered price; the explicit
                    // manual unit price is the final price (no
                    // level/contract stacking), pct + reason
                    // record why on the price exception.
                    list_unit_price: l.disc.as_ref().map(|_| money(self.line_list_cents(l))),
                    manual_discount_pct: l
                        .disc
                        .as_ref()
                        .map(|d| rust_decimal::Decimal::new(d.pct_x100, 2)),
                    manual_discount_reason: l.disc.as_ref().map(|d| d.reason.clone()),
                    manual_unit_price: l.disc.as_ref().map(|d| money(d.unit_cents)),
                    prompt_answers: Vec::new(),
                }
            })
            .collect();
        let input = rp_edge::SaleInput {
            customer_id: self
                .till_customer
                .and_then(|i| self.customers.get(i))
                .and_then(|c| c.id.parse().ok()),
            // Slice 21: picked customer job, so job contract
            // pricing rules apply at the edge.
            job_id: self.job_pick.as_ref().and_then(|id| id.parse().ok()),
            price_level_id: price_level_uuid(self.price_level),
            job_name: if self.job_name.trim().is_empty() {
                None
            } else {
                Some(self.job_name.trim().to_string())
            },
            // Slice 20: explicit rep pick, else None = the edge
            // cashier fallback (cashier's linked rep, else none).
            salesperson_id: self
                .salesperson_pick
                .and_then(|i| self.salespeople.get(i))
                .and_then(|(id, _)| id.parse().ok()),
            lines,
            tenders: if with_tender {
                resolved_tenders
                    .iter()
                    .map(|(kind, cents)| rp_edge::TenderInput {
                        kind: payment_tender_kind(*kind),
                        amount: Some(money(*cents)),
                        reference: None,
                    })
                    .collect()
            } else {
                Vec::new()
            },
            po_number: if self.po_number.trim().is_empty() {
                None
            } else {
                Some(self.po_number.trim().to_string())
            },
            signature: None,
            fulfilment_mode: None,
            required_by: None,
            ship_to: None,
            discount_card_number: None,
            // Slice 21: manager who PIN-approved this ticket.
            price_override_approver_id: self
                .override_approver_id
                .as_ref()
                .and_then(|id| id.parse().ok()),
            price_override_token: None,
        };
        let mut body = serde_json::to_value(&input).unwrap_or_default();
        // Audit S2: SaleInput serialization deliberately skips the
        // token (so parked holds never persist it); insert it here,
        // on the live checkout/layaway request only.
        if let Some(token) = &self.override_token {
            body["price_override_token"] = serde_json::json!(token);
        }
        body
    }

    /// Signature of everything the draft persists; autosave writes
    /// only when it changes (every mutation, no per-frame IO).
    pub(crate) fn ticket_sig(&self) -> String {
        format!(
            "{:?}|{:?}|{}|{}|{}|{}|{}|{:?}|{}|{:?}",
            self.cart
                .iter()
                .map(|l| (
                    l.product,
                    l.qty,
                    l.note.clone(),
                    l.misc.clone(),
                    l.disc.clone(),
                    l.uom.clone()
                ))
                .collect::<Vec<_>>(),
            self.till_customer,
            self.price_level,
            self.job_name,
            self.po_number,
            self.tender_kind,
            self.cash_text,
            self.salesperson_pick,
            self.order_type,
            self.job_pick
        )
    }

    pub(crate) fn current_draft(&self) -> DraftTicket {
        let cust = self.till_customer.and_then(|i| self.customers.get(i));
        DraftTicket {
            version: DRAFT_VERSION,
            saved_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            lines: self
                .cart
                .iter()
                .map(|l| {
                    let pr = &self.products[l.product];
                    DraftLine {
                        product_id: pr.id.clone(),
                        sku: pr.sku.clone(),
                        qty: l.qty,
                        note: l.note.clone(),
                        misc_desc: l.misc.as_ref().map(|(d, _)| d.clone()),
                        misc_unit_cents: l.misc.as_ref().map(|(_, c)| *c),
                        disc_unit_cents: l.disc.as_ref().map(|d| d.unit_cents),
                        disc_pct_x100: l.disc.as_ref().map(|d| d.pct_x100),
                        disc_reason: l.disc.as_ref().map(|d| d.reason.clone()),
                        uom: l.uom.clone(),
                    }
                })
                .collect(),
            customer_id: cust.map(|c| c.id.clone()),
            customer_label: cust
                .map(|c| format!("{} — {}", c.account, c.name))
                .unwrap_or_else(|| "Walk-in".into()),
            price_level: self.price_level,
            job_name: self.job_name.clone(),
            po_number: self.po_number.clone(),
            tender_kind: self.tender_kind,
            cash_text: self.cash_text.clone(),
            tender2_kind: self.tender2_kind,
            tender2_text: self.tender2_text.clone(),
            salesperson_id: self
                .salesperson_pick
                .and_then(|i| self.salespeople.get(i))
                .map(|(id, _)| id.clone()),
            order_type: self.order_type,
            job_id: self.job_pick.clone(),
        }
    }

    /// Persist the ticket on every mutation; an emptied cart
    /// removes the draft. Blocked while a recovery prompt is up
    /// (the seeded cart must never overwrite the crashed ticket).
    pub(crate) fn autosave_draft(&mut self) {
        if self.draft_prompt.is_some() {
            return;
        }
        let sig = self.ticket_sig();
        if sig == self.draft_sig {
            return;
        }
        self.draft_sig = sig;
        if self.cart.is_empty() {
            clear_draft_file();
        } else if let Err(e) = save_draft_to(&draft_path(), &self.current_draft()) {
            self.status_msg = Some((true, format!("Ticket autosave failed: {e}")));
        }
    }

    pub(crate) fn apply_draft(&mut self, draft: DraftTicket) {
        let mut cart = Vec::new();
        let mut missing = 0;
        for l in &draft.lines {
            match self.products.iter().position(|p| p.id == l.product_id) {
                Some(i) => cart.push(CartLine {
                    product: i,
                    qty: l.qty.max(1),
                    note: l.note.clone(),
                    misc: match (&l.misc_desc, l.misc_unit_cents) {
                        (Some(d), Some(c)) => Some((d.clone(), c)),
                        _ => None,
                    },
                    disc: match (l.disc_unit_cents, l.disc_pct_x100, &l.disc_reason) {
                        (Some(unit_cents), Some(pct_x100), Some(reason)) => Some(LineDiscount {
                            unit_cents,
                            pct_x100,
                            reason: reason.clone(),
                        }),
                        _ => None,
                    },
                    // Slice 27: restore the alternate UOM only
                    // when the product still has that sellable
                    // row; a deleted UOM falls back to base
                    // rather than failing checkout later.
                    uom: l.uom.clone().filter(|code| {
                        self.products[i]
                            .alt_uoms
                            .iter()
                            .any(|a| a.sellable && a.code.eq_ignore_ascii_case(code))
                    }),
                }),
                None => missing += 1,
            }
        }
        self.cart = cart;
        self.selected_line = if self.cart.is_empty() { None } else { Some(0) };
        self.till_customer = draft
            .customer_id
            .as_ref()
            .and_then(|id| self.customers.iter().position(|c| &c.id == id));
        self.price_level = draft.price_level.min(PRICE_LEVELS.len() - 1);
        self.job_name = draft.job_name;
        self.po_number = draft.po_number;
        // Slice 24: v1 [Cash, Card, Charge] migrates to v2; v2 clamps.
        self.tender_kind = map_draft_tender_kind(draft.version, draft.tender_kind);
        self.cash_text = draft.cash_text;
        self.tender2_kind = draft.tender2_kind.min(PAYMENT_KINDS.len() - 1);
        self.tender2_text = draft.tender2_text;
        self.salesperson_pick = draft
            .salesperson_id
            .as_ref()
            .and_then(|id| self.salespeople.iter().position(|(sid, _)| sid == id));
        self.order_type = draft.order_type.min(2);
        self.job_pick = draft.job_id;
        self.return_tx = None;
        self.preview = None;
        // Draft file stays until Complete/Void/Hold or the next
        // mutation rewrites it — a second crash still recovers.
        self.draft_sig = self.ticket_sig();
        self.status_msg = Some((
            missing > 0,
            format!(
                "Recovered unsaved ticket — {} lines{}.",
                self.cart.len(),
                if missing > 0 {
                    format!(", {missing} unknown products skipped")
                } else {
                    String::new()
                }
            ),
        ));
    }

    /// Screenshot/demo preview from the current cart, labelled
    /// DEMO — never presented as a real completed sale.
    pub(crate) fn demo_doc(&mut self, kind: &str) {
        let packing = kind == "packing";
        let (sub, gst, pst, total) = self.totals();
        let dec = |cents: i64| format!("{}.{:02}", cents / 100, (cents % 100).abs());
        let lines: Vec<serde_json::Value> = self
            .cart
            .iter()
            .map(|l| {
                let pr = &self.products[l.product];
                let unit = self.line_unit_cents(l);
                serde_json::json!({
                    "sku": pr.sku, "description": self.line_name(l), "qty": l.qty.to_string(),
                    "uom": l.uom.clone().unwrap_or_else(|| if pr.uom.is_empty() { "Each".into() } else { pr.uom.clone() }),
                    "unit_price": dec(unit), "line_total": dec(unit * l.qty),
                    "tint": l.note.as_ref().map(|n| serde_json::json!({
                        "color_code": "", "color_name": n, "formula": [] })),
                    "prompt_answers": []
                })
            })
            .collect();
        let v = serde_json::json!({
            "store_name": self.store_name, "invoice_number": "DEMO",
            "doc_number": "DEMO", "created_at": "",
            "customer": {"name": "Demo customer", "account_number": "DEMO"},
            "job_name": null, "po_number": null, "ship_to": null,
            "lines": lines,
            "totals": {"subtotal": dec(sub), "discounts": "0", "eco_fee_total": "0",
                       "gst": dec(gst), "pst": dec(pst), "grand_total": dec(total),
                       "change_due": "0"},
            "tenders": [{"label": "Cash", "amount": dec(total)}]
        });
        self.doc_view = Some(DocView {
            title: if packing {
                "Packing slip — DEMO preview".into()
            } else {
                "Invoice — DEMO preview".into()
            },
            file_stem: "demo".into(),
            text: render_doc_text(&v, packing),
        });
    }

    /// F8 invoice / F7 packing slip for the last completed
    /// transaction, rendered from the edge InvoiceView.
    pub(crate) fn fetch_doc(&mut self, packing: bool) {
        let what = if packing { "Packing slip" } else { "Invoice" };
        let Some(last) = self.last_txn.clone() else {
            self.status_msg = Some((
                true,
                format!("{what}: no completed sale yet this session — complete a sale first (F4)."),
            ));
            return;
        };
        let Some((base, token)) = self.edge_auth(what) else {
            return;
        };
        match http_get(
            &base,
            &format!("/pos/transactions/{}/invoice", last.id),
            Some(&token),
        ) {
            Ok((200, v)) => {
                self.doc_view = Some(DocView {
                    title: format!("{what} — {}", last.doc),
                    file_stem: format!(
                        "{}-{}",
                        if packing { "packing" } else { "invoice" },
                        last.doc
                    ),
                    text: render_doc_text(&v, packing),
                });
            }
            Ok((status, v)) => {
                self.status_msg =
                    Some((true, format!("{what} failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("{what} failed: {e}"))),
        }
    }

    /// F12: email the last invoice via the edge email queue. The
    /// returned row's real status is reported — queued (no SMTP)
    /// is never dressed up as sent.
    pub(crate) fn email_last(&mut self) {
        let Some(last) = self.last_txn.clone() else {
            self.status_msg = Some((
                true,
                "Email: no completed sale yet this session — complete a sale first (F4).".into(),
            ));
            return;
        };
        let email = if !last.customer_email.trim().is_empty() {
            last.customer_email.trim().to_string()
        } else {
            self.till_customer
                .and_then(|i| self.customers.get(i))
                .map(|c| c.email.trim().to_string())
                .unwrap_or_default()
        };
        if email.is_empty() || !email.contains('@') {
            self.status_msg = Some((
                true,
                format!(
                    "Email: {} has no email address on file — add one on the customer record, or print with F8.",
                    last.customer_name
                ),
            ));
            return;
        }
        let Some((base, token)) = self.edge_auth("Email") else {
            return;
        };
        let body_text = match http_get(
            &base,
            &format!("/pos/transactions/{}/invoice", last.id),
            Some(&token),
        ) {
            Ok((200, v)) => render_doc_text(&v, false),
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Email failed: {}", edge_error(status, &v))));
                return;
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Email failed: {e}")));
                return;
            }
        };
        let payload = serde_json::json!({
            "recipient": email,
            "subject": format!("Invoice {} — {}", last.doc, self.store_name),
            "body": body_text,
            "customer_id": last.customer_id,
            "transaction_id": last.id,
            "attachment_type": "invoice",
            "attachment_ref": last.doc,
        });
        match http_post(&base, "/pos/email/queue", &payload, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let row_status = v["status"].as_str().unwrap_or("queued").to_string();
                let err = v["error"].as_str().unwrap_or("").trim().to_string();
                self.status_msg = Some((
                    row_status == "failed",
                    match row_status.as_str() {
                        "sent" => format!("Invoice {} emailed to {email}.", last.doc),
                        "failed" => format!(
                            "Invoice {} email to {email} failed: {err} (kept in the sent log for retry).",
                            last.doc
                        ),
                        _ => format!(
                            "Invoice {} queued for {email} — not sent yet{}.",
                            last.doc,
                            if err.is_empty() {
                                String::new()
                            } else {
                                format!(" ({err})")
                            }
                        ),
                    },
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Email failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Email failed: {e}"))),
        }
    }

    pub(crate) fn open_void(&mut self) {
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Nothing to void — cart is empty.".into()));
            return;
        }
        if self.reason_codes.is_empty() {
            self.refresh_reasons();
        }
        self.void_reason.clear();
        self.void_open = true;
    }

    pub(crate) fn confirm_void(&mut self) {
        let reason = self.void_reason.trim().to_string();
        if reason.is_empty() {
            self.status_msg = Some((true, "Void needs a reason.".into()));
            return;
        }
        let n = self.cart.len();
        self.cart.clear();
        self.selected_line = None;
        self.return_tx = None;
        self.preview = None;
        self.void_open = false;
        clear_draft_file();
        self.draft_sig = self.ticket_sig();
        // The ticket was never persisted to the store DB, so there
        // is no transaction to void server-side; the reason is
        // recorded in the status line the operator sees.
        self.status_msg = Some((
            false,
            format!("Sale voided — {n} lines cleared. Reason: {reason}"),
        ));
    }
}
