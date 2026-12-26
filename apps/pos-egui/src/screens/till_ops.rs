//! till_ops screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    pub(crate) fn edge_auth(&mut self, what: &str) -> Option<(String, String)> {
        match (self.edge_base.clone(), self.session.clone()) {
            (Some(b), Some((t, _))) => Some((b, t)),
            _ => {
                self.status_msg = Some((
                    true,
                    format!(
                        "{what} needs sign-in. Use \"Enable live mode\" on Customers                          (or COPY MODE) and sign in on Till first."
                    ),
                ));
                None
            }
        }
    }

    /// Authoritative totals from POST /pos/carts/price-preview,
    /// refreshed only when the cart signature changes.
    pub(crate) fn refresh_preview(&mut self) {
        if self.cart.is_empty() || self.return_tx.is_some() {
            self.preview = None;
            self.preview_lines.clear();
            self.preview_sig.clear();
            return;
        }
        let sig = format!(
            "{}|{}|{:?}|{}|{:?}",
            self.price_level,
            self.till_customer.map(|i| i as i64).unwrap_or(-1),
            self.cart
                .iter()
                .map(|l| {
                    (
                        l.product,
                        l.qty,
                        l.misc.clone(),
                        l.disc.as_ref().map(|d| d.unit_cents),
                    )
                })
                .collect::<Vec<_>>(),
            self.tender_kind,
            self.job_pick
        );
        if sig == self.preview_sig {
            return;
        }
        self.preview_sig = sig;
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            self.preview = None;
            self.preview_lines.clear();
            return;
        };
        let body = self.sale_body(true);
        match http_post(&base, "/pos/carts/price-preview", &body, Some(&token)) {
            Ok((200, v)) => {
                self.preview = Some((
                    money_cents(&v["subtotal"]),
                    money_cents(&v["tax_total"]),
                    money_cents(&v["eco_fee_total"]),
                    money_cents(&v["pos_fee_total"]),
                    money_cents(&v["grand_total"]),
                ));
                // Slice 21: per-line edge prices, so a contract
                // (or promo/manual) unit price shows on the line
                // instead of the local level estimate.
                self.preview_lines = v["lines"]
                    .as_array()
                    .map(|lines| {
                        lines
                            .iter()
                            .map(|l| {
                                (
                                    money_cents(&l["unit_price"]),
                                    !l["rule_id"].is_null(),
                                    l["manual_price_applied"].as_bool().unwrap_or(false),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
            }
            Ok((status, v)) => {
                self.preview = None;
                self.preview_lines.clear();
                self.status_msg = Some((
                    true,
                    format!("Price preview failed: {}", edge_error(status, &v)),
                ));
            }
            Err(e) => {
                self.preview = None;
                self.preview_lines.clear();
                self.status_msg = Some((true, format!("Price preview failed: {e}")));
            }
        }
    }

    pub(crate) fn refresh_holds(&mut self) {
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            return;
        };
        if let Ok((200, v)) = http_get(&base, "/pos/holds", Some(&token)) {
            self.hold_ids = v["hold_ids"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            self.hold_pick = 0;
        }
    }

    pub(crate) fn refresh_reasons(&mut self) {
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            return;
        };
        if let Ok((200, v)) = http_get(&base, "/pos/return-reason-codes", Some(&token)) {
            if let Some(a) = v.as_array() {
                self.reason_codes = a
                    .iter()
                    .filter_map(|r| {
                        Some((
                            r["id"].as_str()?.to_string(),
                            r["name"]
                                .as_str()
                                .unwrap_or(r["code"].as_str()?)
                                .to_string(),
                        ))
                    })
                    .collect();
            }
        }
    }

    pub(crate) fn park_hold(&mut self) {
        let Some((base, token)) = self.edge_auth("Hold") else {
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty — nothing to hold.".into()));
            return;
        }
        let body = self.sale_body(false);
        match http_post(&base, "/pos/holds", &body, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let id = v["hold_id"].as_str().unwrap_or("?").to_string();
                self.cart.clear();
                self.order_type = 0;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.selected_line = None;
                self.preview = None;
                self.refresh_holds();
                self.status_msg = Some((
                    false,
                    format!(
                        "Held — hold {}… ({} parked). Resume from the Holds list.",
                        &id[..id.len().min(8)],
                        self.hold_ids.len()
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Hold failed: {}", edge_error(status, &v))))
            }
            Err(e) => self.status_msg = Some((true, format!("Hold failed: {e}"))),
        }
    }

    pub(crate) fn resume_hold(&mut self) {
        let Some(id) = self.hold_ids.get(self.hold_pick).cloned() else {
            // Still route through edge_auth so a signed-out click
            // explains itself instead of silently doing nothing.
            if self.edge_auth("Resume hold").is_some() {
                self.status_msg = Some((true, "No parked holds.".into()));
            }
            return;
        };
        self.resume_hold_id(&id);
    }

    pub(crate) fn record_quote(&mut self) {
        let Some((base, token)) = self.edge_auth("Quote") else {
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty — nothing to quote.".into()));
            return;
        }
        let body = self.sale_body(false);
        match http_post(&base, "/pos/quotes", &body, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let id = v["transaction_id"].as_str().unwrap_or("?").to_string();
                self.cart.clear();
                self.order_type = 0;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.selected_line = None;
                self.preview = None;
                self.status_msg = Some((
                    false,
                    format!(
                        "Quote saved — {}… Recorded in DB copy only.",
                        &id[..id.len().min(8)]
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Quote failed: {}", edge_error(status, &v))))
            }
            Err(e) => self.status_msg = Some((true, format!("Quote failed: {e}"))),
        }
    }

    pub(crate) fn find_return(&mut self) {
        let Some((base, token)) = self.edge_auth("Return lookup") else {
            return;
        };
        let q = self.return_doc.trim().to_string();
        if q.is_empty() {
            self.status_msg = Some((true, "Enter a document number to return.".into()));
            return;
        }
        let enc: String = q
            .chars()
            .map(|c| match c {
                'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' => c.to_string(),
                _ => format!("%{:02X}", c as u32),
            })
            .collect();
        match http_get(
            &base,
            &format!("/pos/transactions/search?q={enc}&doc_type=sale&page_size=8"),
            Some(&token),
        ) {
            Ok((200, v)) => {
                self.return_hits = v["rows"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|r| {
                                Some((
                                    r["id"].as_str()?.to_string(),
                                    r["doc_number"].as_str()?.to_string(),
                                    r["grand_total"].as_str().unwrap_or("?").to_string(),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.status_msg = Some((
                    self.return_hits.is_empty(),
                    format!(
                        "{} sale(s) match — pick one to load its lines.",
                        self.return_hits.len()
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Return lookup failed: {}", edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Return lookup failed: {e}"))),
        }
    }

    pub(crate) fn load_return(&mut self, tx_id: &str, doc: &str) {
        let Some((base, token)) = self.edge_auth("Return") else {
            return;
        };
        match http_get(&base, &format!("/pos/transactions/{tx_id}"), Some(&token)) {
            Ok((200, v)) => {
                let mut cart = Vec::new();
                if let Some(lines) = v["lines"].as_array() {
                    for l in lines {
                        let pid = l["product_id"].as_str().unwrap_or("");
                        let qty: i64 = l["qty"]
                            .as_str()
                            .and_then(|q| q.parse::<f64>().ok())
                            .or_else(|| l["qty"].as_f64())
                            .map(|q| q.round() as i64)
                            .unwrap_or(1);
                        if let Some(i) = self.products.iter().position(|p| p.id == pid) {
                            cart.push(CartLine {
                                product: i,
                                qty: qty.max(1),
                                note: Some(format!("Return of {doc}")),
                                misc: None,
                                disc: None,
                                uom: None,
                            });
                        }
                    }
                }
                if cart.is_empty() {
                    self.status_msg = Some((
                        true,
                        "That sale has no returnable lines in the catalog.".into(),
                    ));
                    return;
                }
                self.cart = cart;
                self.selected_line = Some(0);
                self.return_tx = Some((tx_id.to_string(), doc.to_string()));
                self.return_hits.clear();
                if self.reason_codes.is_empty() {
                    self.refresh_reasons();
                }
                self.status_msg = Some((
                    false,
                    format!(
                        "Returning {doc} — adjust quantities (x removes a line), \
                     pick a reason, then Process Return. Refund is priced \
                     from the original sale by the edge."
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Return load failed: {}", edge_error(status, &v)),
                ))
            }
            Err(e) => self.status_msg = Some((true, format!("Return load failed: {e}"))),
        }
    }

    pub(crate) fn process_return(&mut self) {
        let Some((base, token)) = self.edge_auth("Return") else {
            return;
        };
        let Some((tx_id, doc)) = self.return_tx.clone() else {
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "No lines to return.".into()));
            return;
        }
        let Some((reason_id, _)) = self.reason_codes.get(self.reason_pick).cloned() else {
            self.status_msg = Some((
                true,
                "No return reason codes loaded — sign in again.".into(),
            ));
            return;
        };
        let lines: Vec<serde_json::Value> = self
            .cart
            .iter()
            .map(|l| {
                serde_json::json!({
                    "product_id": self.products[l.product].id,
                    "qty": l.qty.to_string(),
                })
            })
            .collect();
        let body = serde_json::json!({
            "reason_code_id": reason_id, "lines": lines });
        match http_post(
            &base,
            &format!("/pos/transactions/{tx_id}/return"),
            &body,
            Some(&token),
        ) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let rdoc = v["doc_number"].as_str().unwrap_or("?").to_string();
                let grand = v["grand_total"]["amount"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string();
                self.last_txn = Some(LastTxn {
                    id: v["transaction_id"].as_str().unwrap_or("").to_string(),
                    doc: rdoc.clone(),
                    customer_id: self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|c| c.id.clone()),
                    customer_name: self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| "Walk-in".into()),
                    customer_email: self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|c| c.email.clone())
                        .unwrap_or_default(),
                });
                self.cart.clear();
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.selected_line = None;
                self.return_tx = None;
                self.preview = None;
                self.status_msg = Some((
                    false,
                    format!(
                        "Return {rdoc} for {doc} complete — refund ${grand}. \
                     Recorded in DB copy only."
                    ),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((true, format!("Return failed: {}", edge_error(status, &v))))
            }
            Err(e) => self.status_msg = Some((true, format!("Return failed: {e}"))),
        }
    }

    /// Slice 10 F11 Deposit: layaway deposit on the current
    /// ticket. Edge validates amount (positive, not over total);
    /// no inventory moves, balance stays owing on the layaway.
    pub(crate) fn take_deposit(&mut self) {
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            self.status_msg = Some((true, "Deposit needs sign-in (live/copy mode) first.".into()));
            return;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty — nothing to take a deposit on.".into()));
            return;
        }
        if self.below_cost_blocked() {
            return;
        }
        let cents = parse_cents(&self.deposit_text);
        let total = self.tender_base_cents();
        if cents <= 0 || cents > total {
            self.status_msg = Some((
                true,
                format!(
                    "Deposit must be over $0 and not over the total {}.",
                    money(total)
                ),
            ));
            return;
        }
        let mut sale = self.sale_body(false);
        sale["tenders"] = serde_json::json!([]);
        let deposit = serde_json::json!({
            "kind": if self.deposit_kind == 1 { "Card" } else { "Cash" },
            "amount": {"amount": format!("{}.{:02}", cents / 100, cents % 100), "currency": "Cad"},
            "reference": null,
        });
        match http_post(
            &base,
            "/pos/layaways",
            &serde_json::json!({"sale": sale, "deposit": deposit}),
            Some(&token),
        ) {
            Ok((status, v)) if status == 200 || status == 201 => {
                self.deposit_open = false;
                self.deposit_text.clear();
                self.cart.clear();
                self.tender2_text.clear();
                self.override_approved = None;
                self.override_approver_id = None;
                self.override_token = None;
                self.preview = None;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                self.status_msg = Some((
                    false,
                    format!(
                        "Deposit {} taken — layaway {} open, {} still owing. See Daily Work.",
                        money(cents),
                        v["transaction_id"].as_str().unwrap_or("?"),
                        money(total - cents)
                    ),
                ));
            }
            Ok((status, v)) => {
                // Stale single-use override: force a fresh PIN.
                if edge_error(status, &v).to_lowercase().contains("override") {
                    self.override_approved = None;
                    self.override_approver_id = None;
                    self.override_token = None;
                }
                self.status_msg =
                    Some((true, format!("Deposit failed: {}", edge_error(status, &v))));
            }
            Err(e) => self.status_msg = Some((true, format!("Deposit failed: {e}"))),
        }
    }

    /// Slice 10 manager override: approvers are Manager/Admin
    /// users loaded read-only from the store DB (id + label only,
    /// never PIN hashes). Verification is the edge's job and is
    /// audit-logged there; the PIN is cleared either way.
    pub(crate) fn open_override(&mut self) {
        if self.override_users.is_empty() {
            self.override_users = load_override_users(&self.db_path);
        }
        if self.override_reason.trim().is_empty() {
            self.override_reason = self
                .guardrail_blocked
                .clone()
                .unwrap_or_else(|| "counter override".into());
        }
        self.override_pin.clear();
        self.override_open = true;
    }

    pub(crate) fn verify_override(&mut self) {
        let Some((user_id, label)) = self.override_users.get(self.override_pick).cloned() else {
            self.status_msg = Some((
                true,
                "No Manager/Admin user found in the store DB to approve.".into(),
            ));
            return;
        };
        if self.override_pin.trim().is_empty() || self.override_reason.trim().is_empty() {
            self.status_msg = Some((true, "Override needs the manager PIN and a reason.".into()));
            return;
        }
        let Some(base) = self.edge_base.clone() else {
            self.status_msg = Some((
                true,
                "Override needs live/copy mode (edge) to verify the PIN.".into(),
            ));
            return;
        };
        let body = serde_json::json!({
            "user_id": user_id,
            "pin": self.override_pin.trim(),
            "reason_code": self.override_reason.trim(),
        });
        let token = self.session.as_ref().map(|(t, _)| t.clone());
        let result = http_post(&base, "/pos/auth/override-verify", &body, token.as_deref());
        self.override_pin.clear();
        match result {
            Ok((status, v)) if status == 200 || status == 201 => {
                self.override_open = false;
                self.override_approved = Some(label.clone());
                self.override_approver_id = Some(user_id.clone());
                // Audit S2: the single-use token this ticket presents
                // at checkout; bound to this session by the edge.
                self.override_token = v["override_token"].as_str().map(str::to_string);
                self.status_msg = Some((
                    false,
                    format!("Manager override approved by {label} — this ticket only. Complete the sale now."),
                ));
            }
            Ok((status, v)) => {
                self.status_msg = Some((
                    true,
                    format!("Override refused: {}", edge_error(status, &v)),
                ));
            }
            Err(e) => self.status_msg = Some((true, format!("Override failed: {e}"))),
        }
    }

    /// Slice 21 below-cost guard shared by Complete and
    /// Deposit: a manual price under cost needs a verified
    /// manager override PIN for this ticket. Returns true when
    /// blocked (override dialog opened). The edge enforces the
    /// same rule server-side, so this is the plain-language
    /// front door.
    pub(crate) fn below_cost_blocked(&mut self) -> bool {
        if self.override_approved.is_some() {
            return false;
        }
        let below: Vec<String> = self
            .cart
            .iter()
            .filter(|l| {
                l.disc
                    .as_ref()
                    .is_some_and(|d| d.unit_cents < self.products[l.product].cost_cents)
            })
            .map(|l| self.products[l.product].sku.clone())
            .collect();
        if below.is_empty() {
            return false;
        }
        let msg = format!(
            "Manual price below cost on {} — manager override PIN required.",
            below.join(", ")
        );
        self.guardrail_blocked = Some(msg.clone());
        self.override_reason = format!("Below-cost line discount: {}", below.join(", "));
        self.status_msg = Some((true, msg));
        self.open_override();
        true
    }

    /// Post the sale through the edge. Returns true only when the
    /// sale completed (the slice 24 tender modal closes only then;
    /// errors keep the modal open with status_text shown).
    pub(crate) fn complete_sale(&mut self) -> bool {
        if self.return_tx.is_some() {
            self.process_return();
            return false;
        }
        let (Some(base), Some((token, _))) = (self.edge_base.clone(), self.session.clone()) else {
            self.status_msg = Some((
                true,
                "Sign in on the Till to complete sales (live mode or COPY MODE).".into(),
            ));
            return false;
        };
        if self.cart.is_empty() {
            self.status_msg = Some((true, "Cart is empty.".into()));
            return false;
        }
        // Slice 21: split/guardrail checks run against the
        // edge preview total when present (contract/manual).
        let total = self.tender_base_cents();
        if self.below_cost_blocked() {
            return false;
        }
        // Slice 27 two-column tender: validate before anything
        // posts (exact cents; cash may overpay, non-cash may
        // not exceed the total — edge enforces too).
        let resolved = match resolve_two_tenders(
            self.tender_kind,
            &self.cash_text,
            self.tender2_kind,
            &self.tender2_text,
            total,
        ) {
            Ok((rows, _)) => rows,
            Err(e) => {
                self.status_msg = Some((true, e));
                return false;
            }
        };
        // Slice 9 guardrails: require PO/job, credit hold (On
        // Account). An On Account column in either parallel
        // tender counts as On Account. A verified manager
        // override bypasses the block once.
        let effective_kind = if resolved.iter().any(|(kind, _)| *kind == 6) {
            6
        } else {
            self.tender_kind
        };
        if self.override_approved.is_none() {
            if let Some(c) = self
                .till_customer
                .and_then(|i| self.customers.get(i))
                .cloned()
            {
                if let Some(block) =
                    guardrail_blocker(&c, &self.po_number, &self.job_name, effective_kind, total)
                {
                    self.guardrail_blocked = Some(block.clone());
                    self.status_msg = Some((
                        true,
                        format!("{block} Manager override PIN can approve this ticket."),
                    ));
                    return false;
                }
            }
        }
        let body = self.sale_body(true);
        match http_post(&base, "/pos/transactions", &body, Some(&token)) {
            Ok((status, v)) if status == 200 || status == 201 => {
                let doc = v["doc_number"].as_str().unwrap_or("?").to_string();
                let tx_id = v["transaction_id"].as_str().unwrap_or("").to_string();
                let grand = v["grand_total"]["amount"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string();
                let change = v["change_due"]["amount"]
                    .as_str()
                    .unwrap_or("0")
                    .to_string();
                let cust = self
                    .till_customer
                    .and_then(|i| self.customers.get(i))
                    .cloned();
                self.last_txn = Some(LastTxn {
                    id: tx_id,
                    doc: doc.clone(),
                    customer_id: cust.as_ref().map(|c| c.id.clone()),
                    customer_name: cust
                        .as_ref()
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| "Walk-in".into()),
                    customer_email: cust.map(|c| c.email).unwrap_or_default(),
                });
                self.cart.clear();
                self.cash_text.clear();
                self.tender_open = false;
                self.tender_focus_pending = false;
                self.tender2_text.clear();
                self.override_approved = None;
                self.override_approver_id = None;
                self.override_token = None;
                self.guardrail_blocked = None;
                self.selected_line = None;
                self.preview = None;
                clear_draft_file();
                self.draft_sig = self.ticket_sig();
                if self
                    .last_txn
                    .as_ref()
                    .and_then(|t| t.customer_id.clone())
                    .is_some()
                {
                    self.crm_note_text.clear();
                    self.crm_note_open = true;
                }
                self.status_msg = Some((
                    false,
                    format!(
                        "Sale {doc} complete — total ${grand}, change ${change}. \
                     F8 print invoice · F7 packing slip · F12 email."
                    ),
                ));
                true
            }
            Ok((status, v)) => {
                if edge_error(status, &v).to_lowercase().contains("override") {
                    self.override_approved = None;
                    self.override_approver_id = None;
                    self.override_token = None;
                }
                self.status_msg =
                    Some((true, format!("Checkout failed: {}", edge_error(status, &v))));
                false
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Checkout failed: {e}")));
                false
            }
        }
    }
    /// Slice 20 Order Type routing: the Complete button / F4
    /// runs Sale, Quote, or Hold per the selector; a loaded
    /// return always wins. Quote/Hold reuse the existing
    /// record_quote / park_hold actions (and reset to Sale).
    pub(crate) fn primary_action(&mut self) {
        match till_primary_action(self.order_type, self.return_tx.is_some()) {
            "quote" => self.record_quote(),
            "hold" => self.park_hold(),
            "return" => {
                self.complete_sale();
            }
            _ => {
                // Slice 24: Sale opens the tender modal (F4/button).
                // Checkout preconditions still fail fast in plain
                // language, before any dialog opens.
                if self.cart.is_empty() {
                    self.status_msg = Some((true, "Cart is empty.".into()));
                    return;
                }
                if self.edge_base.is_none() || self.session.is_none() {
                    self.status_msg = Some((
                        true,
                        "Sign in on the Till to complete sales (live mode or COPY MODE).".into(),
                    ));
                    return;
                }
                self.tender_open = true;
                self.tender_focus_pending = true;
            }
        }
    }

    /// Slice 20 F3 Misc: add the entered line on the catalog
    /// MISC item. No MISC item = clear refusal with the fix,
    /// never a fake product id (the edge would decrement stock
    /// for a product that does not exist).
    pub(crate) fn add_misc_line(&mut self) {
        let Some(product) = self.misc_product() else {
            self.status_msg = Some((
                true,
                "No MISC item in the catalog — create an item with SKU MISC in Inventory first, then F3 can add miscellaneous lines on it.".into(),
            ));
            return;
        };
        match misc_entry(&self.misc_desc, &self.misc_qty, &self.misc_price) {
            Ok((desc, qty, cents)) => {
                self.cart.push(CartLine {
                    product,
                    qty,
                    note: Some("Miscellaneous".into()),
                    misc: Some((desc.clone(), cents)),
                    disc: None,
                    uom: None,
                });
                self.selected_line = Some(self.cart.len() - 1);
                self.misc_open = false;
                self.misc_desc.clear();
                self.misc_qty = "1".into();
                self.misc_price.clear();
                self.status_msg = Some((
                    false,
                    format!("Misc line added: {qty} x {desc} @ {}.", money(cents)),
                ));
            }
            Err(e) => {
                self.status_msg = Some((true, e));
            }
        }
    }

    /// Slice 17 post-sale CRM/colour-room note prompt.
    pub(crate) fn save_crm_note(&mut self) {
        let note = self.crm_note_text.trim().to_string();
        if note.is_empty() {
            self.crm_note_open = false;
            return;
        }
        let Some(cust) = self.last_txn.as_ref().and_then(|t| t.customer_id.clone()) else {
            self.crm_note_open = false;
            return;
        };
        let doc = self
            .last_txn
            .as_ref()
            .map(|t| t.doc.clone())
            .unwrap_or_default();
        let Some((base, token)) = self.edge_auth("Customer note") else {
            return;
        };
        let body = serde_json::json!({"customer_id": cust, "activity_type": "note",
            "subject": format!("Sale {doc} note"), "notes": note, "created_by": null, "due_at": null});
        match http_post(&base, "/crm/activities", &body, Some(&token)) {
            Ok((200 | 201, _)) => {
                self.crm_note_open = false;
                self.crm_note_text.clear();
                self.status_msg = Some((false, "Customer note saved to contact activity.".into()));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Note failed: {}", edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, format!("Note failed: {e}"))),
        }
    }
}
