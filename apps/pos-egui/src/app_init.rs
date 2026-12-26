//! `App::new` initialization and startup wiring (Phase 3C, moved verbatim from main.rs).

use crate::*;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        db_path: String,
        screen: Screen,
        screenshot_out: Option<String>,
        started: Instant,
        till_search_arg: String,
        inv_detail_arg: bool,
        cust_detail_arg: bool,
        checkout_db: Option<String>,
    ) -> Self {
        let (products, customers, vendors, store_name, store_id, org_id, db_load_ms, sf) =
            load_db(&db_path);
        // Embedded edge ONLY on an explicit DB copy (Edge::open writes)
        // — or on a fresh DB path (missing/empty file), where first-run
        // setup is the whole point and there is no real DB to protect.
        let fresh_path = std::fs::metadata(&db_path)
            .map(|m| m.len() == 0)
            .unwrap_or(true);
        let mut fresh_live = false;
        let (edge_base, checkout_db_label) = match &checkout_db {
            Some(copy_path) => match start_edge(copy_path, &store_id, &org_id, &store_name) {
                Ok(base) => (Some(base), Some(copy_path.clone())),
                Err(e) => {
                    eprintln!("checkout edge failed to start on copy: {e}");
                    (None, Some(format!("{copy_path} (edge failed: {e})")))
                }
            },
            None if fresh_path => match start_edge(&db_path, &store_id, &org_id, &store_name) {
                Ok(base) => {
                    fresh_live = true;
                    (Some(base), Some(format!("LIVE (new database): {db_path}")))
                }
                Err(e) => {
                    eprintln!("first-run edge failed to start on fresh DB: {e}");
                    (None, None)
                }
            },
            None => (None, None),
        };
        // Seed a realistic counter cart from real catalog rows.
        let find = |sku: &str| products.iter().position(|p| p.sku == sku);
        let find_name = |vendor: &str, needle: &str| {
            products
                .iter()
                .position(|p| p.vendor == vendor && p.name.to_lowercase().contains(needle))
        };
        let mut cart = Vec::new();
        if let Some(i) = find("F4031X-001") {
            cart.push(CartLine {
                product: i,
                qty: 2,
                note: Some("Gennex 32 shots/fl oz · OC-130".into()),
                misc: None,
                disc: None,
                uom: None,
            });
        }
        if let Some(i) = find("8110-001") {
            cart.push(CartLine {
                product: i,
                qty: 1,
                note: Some("Sansin · 48 shots/fl oz".into()),
                misc: None,
                disc: None,
                uom: None,
            });
        }
        if let Some(i) = find_name("Bennett", "roller") {
            cart.push(CartLine {
                product: i,
                qty: 1,
                note: None,
                misc: None,
                disc: None,
                uom: None,
            });
        }
        if let Some(i) = find_name("Pintar", "brush") {
            cart.push(CartLine {
                product: i,
                qty: 2,
                note: None,
                misc: None,
                disc: None,
                uom: None,
            });
        }
        let inv_detail = if inv_detail_arg && !products.is_empty() {
            Some(0)
        } else {
            None
        };
        let cust_detail = if cust_detail_arg && !customers.is_empty() {
            Some(0)
        } else {
            None
        };
        let daily = load_daily_work(&db_path);
        let colours = load_colours(&db_path);
        let salespeople = load_salespeople(&db_path);
        let mut app = Self {
            products,
            customers,
            vendors,
            db_path,
            db_load_ms,
            store_name: store_name.clone(),
            screen,
            till_search: till_search_arg,
            cart,
            price_level: 0,
            till_customer: None,
            job_name: String::new(),
            po_number: String::new(),
            selected_line: Some(0),
            tender_kind: 0,
            cash_text: String::new(),
            tender2_kind: 1,
            tender2_text: String::new(),
            tender_focus_col: 0,
            tender_open: false,
            tender_focus_pending: false,
            order_type: 0,
            salespeople,
            salesperson_pick: None,
            misc_open: false,
            misc_desc: String::new(),
            misc_qty: "1".into(),
            misc_price: String::new(),
            ar_cache: None,
            disc_open: false,
            disc_mode: 0,
            disc_pct_text: String::new(),
            disc_price_text: String::new(),
            disc_reason: String::new(),
            job_pick: None,
            job_cache: None,
            preview_lines: Vec::new(),
            status_msg: None,
            preview: None,
            preview_sig: String::new(),
            hold_ids: Vec::new(),
            hold_pick: 0,
            return_doc: String::new(),
            return_hits: Vec::new(),
            return_tx: None,
            reason_codes: Vec::new(),
            reason_pick: 0,
            edge_base,
            checkout_db_label,
            store_id,
            org_id,
            live_mode: fresh_live,
            login_email: String::new(),
            login_password: String::new(),
            session: None,
            inv_search: String::new(),
            inv_vendor: "All vendors".into(),
            inv_filtered: Vec::new(),
            inv_filter_ms: 0.0,
            inv_dirty: true,
            inv_detail,
            inv_tab: 0,
            inv_tab_lines: Vec::new(),
            reorder_min: String::new(),
            reorder_max: String::new(),
            reorder_qty: String::new(),
            cust_search: String::new(),
            cust_filtered: Vec::new(),
            cust_dirty: true,
            cust_detail,
            cust_tab: 0,
            cust_tab_lines: Vec::new(),
            cust_form: None,
            cf_name: String::new(),
            cf_contact: String::new(),
            cf_type: "retail".into(),
            cf_phone: String::new(),
            cf_email: String::new(),
            cf_address: String::new(),
            cf_city: String::new(),
            cf_province: String::new(),
            cf_postal: String::new(),
            cf_terms: "NET30".into(),
            cf_notes: String::new(),
            job_code: String::new(),
            job_name_new: String::new(),
            contact_rows: Vec::new(),
            contact_edit_id: String::new(),
            ct_name: String::new(),
            ct_role: String::new(),
            ct_email: String::new(),
            ct_phone: String::new(),
            ct_primary: false,
            crm_note_open: false,
            crm_note_text: String::new(),
            po_vendor: String::new(),
            po_search: String::new(),
            po_lines: Vec::new(),
            po_list: Vec::new(),
            po_pick: 0,
            po_recv_lines: Vec::new(),
            po_recv_for: String::new(),
            po_tab: 0,
            sugg_days: "30".into(),
            sugg_lead: "7".into(),
            sugg_groups: Vec::new(),
            minmax_lines: Vec::new(),
            vendor_rows: Vec::new(),
            vendor_edit_id: String::new(),
            vf_name: String::new(),
            vf_contact: String::new(),
            vf_email: String::new(),
            vf_phone: String::new(),
            inv_mode: 0,
            count_name: String::new(),
            count_id: String::new(),
            count_status: String::new(),
            count_search: String::new(),
            count_qty: String::new(),
            count_pick: None,
            count_lines: Vec::new(),
            count_confirm: false,
            imp_path: String::new(),
            imp_refresh_type_uom: false,
            imp_rows: Vec::new(),
            imp_result_lines: Vec::new(),
            label_search: String::new(),
            label_queue: Vec::new(),
            label_host: String::new(),
            label_port: String::new(),
            edi_vendor: String::new(),
            edi_out_dir: String::new(),
            edi_doc_type: 0,
            edi_intake_path: String::new(),
            edi_intake_text: String::new(),
            edi_price_app_id: String::new(),
            edi_reviewed_by: String::new(),
            edi_catalog_path: String::new(),
            edi_lines: Vec::new(),
            inv_stock_filter: 0,
            report_pick: 0,
            report_from: String::new(),
            report_to: String::new(),
            report_title: String::new(),
            report_lines: Vec::new(),
            report_tab: 0,
            report_table: None,
            session_user_id: String::new(),
            session_role: String::new(),
            bg_status_rx: None,
            bg_status_label: String::new(),
            till_id: String::new(),
            till_line: String::new(),
            opening_float_text: "150.00".into(),
            counted_text: String::new(),
            retained_text: String::new(),
            close_notes: String::new(),
            closeout_lines: Vec::new(),
            closeout_csv: None,
            close_confirm: false,
            sf_code: sf[0].clone(),
            sf_name: store_name.clone(),
            sf_country: sf[1].clone(),
            sf_region: sf[2].clone(),
            sf_postal: sf[3].clone(),
            sf_currency: sf[4].clone(),
            sf_timezone: sf[5].clone(),
            settings_tax_line: String::new(),
            inv_edit_for: None,
            inv_edit_name: String::new(),
            inv_edit_list: String::new(),
            inv_edit_cost: String::new(),
            inv_edit_upc: String::new(),
            inv_edit_category: String::new(),
            inv_edit_uom: String::new(),
            alt_uom_code: String::new(),
            alt_uom_factor: String::new(),
            alt_uom_price: String::new(),
            alt_uom_sellable: true,
            alt_uom_purchasable: false,
            demo_menu_open: false,
            daily,
            colours,
            colour_query_cached: String::new(),
            colour_hits: Vec::new(),
            pending_colour: None,
            colour_history_open: false,
            colour_history_lines: Vec::new(),
            colour_ms: 0.0,
            sansin_mcp: None,
            sansin_mcp_failed: false,
            sansin_queried: Vec::new(),
            nav_top: load_nav_top(),
            theme: load_theme(),
            last_txn: None,
            doc_view: None,
            void_open: false,
            void_reason: String::new(),
            draft_prompt: load_draft_from(&draft_path()),
            draft_sig: String::new(),
            deposit_open: false,
            deposit_text: String::new(),
            deposit_kind: 0,
            override_open: false,
            override_users: Vec::new(),
            override_pick: 0,
            override_pin: String::new(),
            override_reason: String::new(),
            override_approved: None,
            override_approver_id: None,
            override_token: None,
            guardrail_blocked: None,
            help_open: false,
            layaway_pay: None,
            layaway_pay_text: String::new(),
            layaway_pay_kind: 0,
            layaway_pay_error: None,
            settings_tab: 0,
            settings_fetched: [false; 9],
            tax_lines: Vec::new(),
            admin_users: Vec::new(),
            user_sel: None,
            uf_email: String::new(),
            uf_name: String::new(),
            uf_role: 0,
            uf_active: true,
            uf_password: String::new(),
            uf_pin: String::new(),
            hw_receipt_host: String::new(),
            hw_receipt_port: String::new(),
            hw_zpl_host: String::new(),
            hw_zpl_port: String::new(),
            hw_provider: String::new(),
            hw_reader: String::new(),
            hw_location: String::new(),
            hw_lines: Vec::new(),
            price_level_lines: Vec::new(),
            price_level_edits: Vec::new(),
            pricing_rules: Vec::new(),
            rule_sel: None,
            rule_method: String::new(),
            rule_value: String::new(),
            rule_margin: String::new(),
            mcp_colorx_text: config_get("colorx_mcp").unwrap_or_default(),
            mcp_sansin_text: config_get("sansin_mcp").unwrap_or_default(),
            backups: Vec::new(),
            backups_dir: String::new(),
            pending_restore: String::new(),
            restore_confirm: None,
            audit_lines: Vec::new(),
            sync_line: String::new(),
            email_line: String::new(),
            tax_rate_edits: Vec::new(),
            eco_rate_edits: Vec::new(),
            tax_eco_unverified: String::new(),
            smtp_host: String::new(),
            smtp_port: String::new(),
            smtp_tls: "starttls".into(),
            smtp_username: String::new(),
            smtp_password: String::new(),
            smtp_from: String::new(),
            smtp_password_set: false,
            smtp_configured: false,
            smtp_status: String::new(),
            needs_setup: false,
            setup_banner: false,
            setup_dismissed: false,
            setup_demo: false,
            su_store_name: if store_name == "New store" {
                String::new()
            } else {
                store_name.clone()
            },
            su_store_code: sf[0].clone(),
            su_country: if sf[1].is_empty() {
                "CA".into()
            } else {
                sf[1].clone()
            },
            su_region: if sf[2].is_empty() {
                "BC".into()
            } else {
                sf[2].clone()
            },
            su_currency: if sf[4].is_empty() {
                "CAD".into()
            } else {
                sf[4].clone()
            },
            su_timezone: if sf[5].is_empty() {
                "America/Vancouver".into()
            } else {
                sf[5].clone()
            },
            su_admin_name: String::new(),
            su_admin_email: String::new(),
            su_password: String::new(),
            su_password2: String::new(),
            screenshot_out,
            frames: 0,
            started,
            first_frame_ms: None,
        };
        // Autosave baseline = the seeded cart, so merely launching
        // never writes a draft; the first real mutation does. A
        // pending recovery prompt also blocks autosave until the
        // operator chooses (see autosave_draft).
        app.draft_sig = app.ticket_sig();
        // Screenshot/demo harness (labelled DEMO in the preview):
        // --demo-doc invoice|packing, --demo-void.
        let args: Vec<String> = std::env::args().collect();
        for w in args.windows(2) {
            if w[0] == "--demo-doc" {
                app.demo_doc(&w[1]);
            }
        }
        if args.iter().any(|a| a == "--demo-void") {
            app.void_open = true;
        }
        if args.iter().any(|a| a == "--demo-split") {
            // Slice 27 two-column tender demo: Mastercard +
            // Visa side by side (amounts filled at screenshot
            // time from the seeded cart total by the harness
            // operator; blank = remainder/exact rules apply).
            app.tender_kind = 2; // Mastercard
            app.cash_text = "50.00".into();
            app.tender2_kind = 1; // Visa
            app.tender2_text = String::new();
            app.tender_focus_col = 1;
            app.tender_open = true;
            app.tender_focus_pending = true;
        }
        if args.iter().any(|a| a == "--demo-tender") {
            // Screenshot harness: open the Complete Sale tender modal
            // (labelled demo via --demo-* capture; cart is real seed).
            app.tender_open = true;
            app.tender_focus_pending = true;
        }
        if args.iter().any(|a| a == "--demo-deposit") {
            app.deposit_open = true;
        }
        if args.iter().any(|a| a == "--demo-override") {
            app.open_override();
        }
        if args.iter().any(|a| a == "--demo-crm-note") {
            app.crm_note_open = true;
        }
        if args.iter().any(|a| a == "--demo-contacts") {
            app.screen = Screen::Customers;
            if !app.customers.is_empty() {
                app.cust_detail = Some(0);
                app.cust_tab = 1;
                let c = app.customers[0].clone();
                app.cust_fetch_tab(&c);
            }
        }
        if args.iter().any(|a| a == "--demo-ccp") {
            app.screen = Screen::Reports;
            app.ccp_capture();
        }
        if args.iter().any(|a| a == "--demo-help") {
            app.help_open = true;
        }
        if args.iter().any(|a| a == "--demo-misc") {
            // Screenshot harness (seed/selftest DB): F3 dialog
            // prefilled, first customer attached so the balance
            // callout + salesperson picker show with real rows.
            app.screen = Screen::Till;
            if !app.customers.is_empty() {
                app.till_customer = Some(0);
                app.price_level = level_index_for_customer(&app.customers[0]);
            }
            if !app.salespeople.is_empty() {
                app.salesperson_pick = Some(0);
            }
            app.misc_desc = "Delivery / misc charge (seed demo)".into();
            app.misc_qty = "1".into();
            app.misc_price = "25.00".into();
            app.misc_open = true;
        }
        if args.iter().any(|a| a == "--demo-discount") {
            // Screenshot harness (seed/selftest DB): Till with a
            // manual line discount applied + cash tendered, so
            // denominations/Complete pinned layout shows.
            app.screen = Screen::Till;
            if !app.customers.is_empty() {
                app.till_customer = Some(0);
                app.price_level = level_index_for_customer(&app.customers[0]);
            }
            if app.cart.is_empty() {
                // First priced product (MISC is $0, no discount).
                if let Some(idx) = app.products.iter().position(|pr| pr.list_cents > 0) {
                    app.cart.push(CartLine {
                        product: idx,
                        qty: 1,
                        note: None,
                        misc: None,
                        disc: None,
                        uom: None,
                    });
                }
            }
            if let Some(line) = app.cart.first_mut() {
                let list = app.products[line.product].list_cents;
                line.disc = discount_entry(0, "10", "", "seed demo discount", list).ok();
            }
            app.selected_line = Some(0);
            app.tender_kind = 0;
            app.cash_text = "100.00".into();
            app.draft_sig = app.ticket_sig();
        }
        if args.iter().any(|a| a == "--demo-uom") {
            // Screenshot harness (seed/selftest DB): first priced
            // product gets an in-memory case=12 alternate UOM
            // (labelled demo; nothing written), cart line sells
            // 2 cases, Job Name + Customer PO filled.
            app.screen = Screen::Till;
            if let Some(idx) = app.products.iter().position(|pr| pr.list_cents > 0) {
                if app.products[idx].alt_uoms.is_empty() {
                    app.products[idx].alt_uoms.push(AltUom {
                        id: "demo-case".into(),
                        code: "case".into(),
                        factor: rust_decimal::Decimal::from(12),
                        list_price: None,
                        sellable: true,
                        purchasable: true,
                    });
                }
                app.cart.clear();
                app.cart.push(CartLine {
                    product: idx,
                    qty: 2,
                    note: None,
                    misc: None,
                    disc: None,
                    uom: Some("case".into()),
                });
                app.selected_line = Some(0);
            }
            app.job_name = "Kitchen repaint".into();
            app.po_number = "PO-1042".into();
            app.draft_sig = app.ticket_sig();
        }
        if args.iter().any(|a| a == "--demo-menu") {
            app.screen = Screen::Till;
            app.demo_menu_open = true;
        }
        if args.iter().any(|a| a == "--demo-layaway-pay") {
            // Screenshot harness: open the pay dialog on the first
            // real layaway row from the (seed) DB; labelled demo
            // row only when the DB has none.
            let row = app.daily.layaways.first().cloned().unwrap_or(QueueRow {
                id: String::new(),
                doc: "TX-DEMO".into(),
                detail: "Demo customer (seed data)".into(),
                amount_cents: 11200,
                when: String::new(),
                balance_cents: 9200,
            });
            app.layaway_pay_text = format!(
                "{}.{:02}",
                row.balance_cents / 100,
                (row.balance_cents % 100).abs()
            );
            app.layaway_pay = Some(row);
        }
        // Slice 12: --settings-tab <name> (screenshots), labelled
        // demo rows, and the first-run check. With an edge up
        // (COPY/live/fresh) setup-status is truth: needs_setup is
        // exactly "users table empty", so Kiel's real DB (users
        // exist) can never trigger the setup screen. With no edge,
        // a zero-user DB only banners — read-only browsing is
        // never blocked.
        for w in args.windows(2) {
            if w[0] == "--settings-tab" {
                let want = w[1].to_lowercase();
                if let Some(i) = SETTINGS_TABS
                    .iter()
                    .position(|t| t.to_lowercase().starts_with(&want))
                {
                    app.settings_tab = i;
                    app.screen = Screen::Settings;
                }
            }
        }
        if args
            .iter()
            .any(|a| a == "--demo-reports" || a == "--demo-closeout")
        {
            app.demo_reports_rows(args.iter().any(|a| a == "--demo-closeout"));
        }
        if args.iter().any(|a| a == "--demo-colour") {
            app.demo_colour_rows();
        }
        if args.iter().any(|a| a == "--demo-inventory") {
            app.demo_inventory_rows();
        }
        if args.iter().any(|a| a == "--demo-receive") {
            app.demo_receive_rows();
        }
        if args.iter().any(|a| a == "--demo-suggested") {
            app.demo_suggested_rows();
        }
        if args.iter().any(|a| a == "--demo-count") {
            app.demo_count_rows();
        }
        if args.iter().any(|a| a == "--demo-price-import") {
            app.demo_price_import_rows();
        }
        if args.iter().any(|a| a == "--demo-labels") {
            app.demo_labels_rows();
        }
        if args.iter().any(|a| a == "--demo-edi") {
            app.demo_edi_rows();
        }
        if args.iter().any(|a| a == "--demo-settings") {
            app.demo_settings_rows();
        }
        if args.iter().any(|a| a == "--demo-firstrun") {
            app.needs_setup = true;
            app.setup_demo = true;
        } else if app.edge_base.is_some() {
            app.check_setup_status();
        } else if db_user_count(&app.db_path) == Some(0) {
            app.setup_banner = true;
        }
        app
    }

    /// Slice 20: a cart line's list price — the entered misc
    /// price for an F3 line, else the catalog list. The price
    /// level discount then applies the same way the edge matrix
    /// applies it, so GUI estimate and edge preview agree.
    pub(crate) fn line_list_cents(&self, l: &CartLine) -> i64 {
        match &l.misc {
            Some((_, cents)) => *cents,
            // Slice 27: alternate-UOM list (override, else base
            // list x factor) rounded to cents for display; the
            // payload carries the exact scale-4 Decimal.
            None => decimal_cents(self.line_list_decimal(l)),
        }
    }

    /// Slice 27: the line's selected alternate UOM row, when
    /// one is picked and still exists on the product.
    pub(crate) fn line_alt<'a>(&'a self, l: &CartLine) -> Option<&'a AltUom> {
        let code = l.uom.as_ref()?;
        self.products[l.product]
            .alt_uoms
            .iter()
            .find(|a| a.code.eq_ignore_ascii_case(code))
    }

    /// Exact list price per selected unit (scale 4).
    pub(crate) fn line_list_decimal(&self, l: &CartLine) -> rust_decimal::Decimal {
        let pr = &self.products[l.product];
        match self.line_alt(l) {
            Some(alt) => alt_list_decimal(pr.list_cents, alt.factor, alt.list_price),
            None => rust_decimal::Decimal::new(pr.list_cents, 2),
        }
    }

    /// Exact cost per selected unit: base standard cost x
    /// factor (scale 4), so margin/below-cost math at the
    /// edge compares like with like.
    pub(crate) fn line_cost_decimal(&self, l: &CartLine) -> rust_decimal::Decimal {
        let pr = &self.products[l.product];
        let base = rust_decimal::Decimal::new(pr.cost_cents, 2);
        let mut v = match self.line_alt(l) {
            Some(alt) => base * alt.factor,
            None => base,
        };
        v.rescale(4);
        v
    }

    /// Base units this line moves out of stock: qty x factor,
    /// exact Decimal (qty alone in the base UOM).
    pub(crate) fn line_base_qty(&self, l: &CartLine) -> rust_decimal::Decimal {
        let qty = rust_decimal::Decimal::from(l.qty);
        match self.line_alt(l) {
            Some(alt) => qty * alt.factor,
            None => qty,
        }
    }

    pub(crate) fn line_unit_cents(&self, l: &CartLine) -> i64 {
        // Slice 21: a manual discount/override price IS the
        // final unit price — the level does not stack on it.
        if let Some(d) = &l.disc {
            return d.unit_cents;
        }
        let off = PRICE_LEVELS[self.price_level].1;
        self.line_list_cents(l) * (100 - off) / 100
    }

    /// Pre-surcharge total for the tender amount itself: the
    /// card surcharge is added by the edge on top of the
    /// tendered amount, so tendering the preview grand (which
    /// includes the fee) would over-tender a card.
    pub(crate) fn tender_base_cents(&self) -> i64 {
        match self.preview {
            Some((sub, tax, eco, _, _)) => sub + tax + eco,
            None => self.totals().3,
        }
    }

    pub(crate) fn line_name(&self, l: &CartLine) -> String {
        match &l.misc {
            Some((desc, _)) => desc.clone(),
            None => self.products[l.product].name.clone(),
        }
    }

    /// The catalog MISC item an F3 line rides on, if one exists.
    /// Exact SKU "MISC" (case-insensitive) — never a guess at a
    /// near-match, which could be a real stocked product.
    pub(crate) fn misc_product(&self) -> Option<usize> {
        misc_product_index(&self.products)
    }

    pub(crate) fn refilter_inventory(&mut self) {
        let t = Instant::now();
        let q = self.inv_search.trim().to_lowercase();
        self.inv_filtered = self
            .products
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                let on_hand = parse_decimal(&p.on_hand).unwrap_or_default();
                let stock_ok = match self.inv_stock_filter {
                    1 => on_hand > rust_decimal::Decimal::ZERO,
                    2 => on_hand == rust_decimal::Decimal::ZERO,
                    3 => on_hand < rust_decimal::Decimal::ZERO,
                    4 => p.upc.trim().is_empty(),
                    5 => p.cost_cents == 0,
                    _ => true,
                };
                stock_ok
                    && (self.inv_vendor == "All vendors" || p.vendor == self.inv_vendor)
                    && (q.is_empty() || p.search_text.contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        self.inv_filter_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.inv_dirty = false;
    }

    pub(crate) fn refilter_customers(&mut self) {
        let q = self.cust_search.trim().to_lowercase();
        self.cust_filtered = self
            .customers
            .iter()
            .enumerate()
            .filter(|(_, c)| q.is_empty() || c.search_text.contains(&q))
            .map(|(i, _)| i)
            .collect();
        self.cust_dirty = false;
    }

    pub(crate) fn totals(&self) -> (i64, i64, i64, i64) {
        // Local estimate (GST 5% + PST 7% BC). Checkout response is authoritative.
        let subtotal: i64 = self
            .cart
            .iter()
            .map(|l| self.line_unit_cents(l) * l.qty)
            .sum();
        let gst = subtotal * 5 / 100;
        let pst = subtotal * 7 / 100;
        (subtotal, gst, pst, subtotal + gst + pst)
    }
}
