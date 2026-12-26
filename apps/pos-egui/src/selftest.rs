//! Disposable-DB end-to-end selftest (--selftest-checkout).
//! Slice 16 modular split step 7: moved verbatim from
//! main.rs; never touches a real store DB.
use crate::*;

/// Users in the DB, read-only; `None` when unreadable/no table.
/// First-run banner logic only — the edge setup-status is truth.
pub(crate) fn db_user_count(path: &str) -> Option<i64> {
    let conn = open_ro(path)?;
    conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
        .ok()
}
/// Disposable-DB end-to-end checkout proof: fresh file, first-admin
/// setup there (throwaway), one seeded product, cash sale through the
/// same HTTP path the GUI uses. Never touches a real store DB.

pub(crate) fn selftest_checkout() -> i32 {
    let dir = std::env::temp_dir().join("rust-pos-egui-selftest");
    let _ = std::fs::create_dir_all(&dir);
    let db = dir.join("selftest.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", db.display()));
    }
    let store_id = "00000000-0000-0000-0000-00000000a000";
    let org_id = "00000000-0000-0000-0000-00000000b000";
    let base = match start_edge(&db.to_string_lossy(), store_id, org_id, "Selftest Store") {
        Ok(b) => b,
        Err(e) => {
            eprintln!("SELFTEST FAIL edge start: {e}");
            return 1;
        }
    };
    // Seed one product directly in the disposable DB.
    let product_id = uuid::Uuid::now_v7().to_string();
    {
        let conn = rusqlite::Connection::open(&db).expect("open selftest db");
        conn.execute(
            "INSERT INTO products (id, org_id, sku, name, department_id, product_type, \
             base_uom, list_price, standard_cost, avg_cost, tax_class_id, is_active) \
             VALUES (?1, ?2, 'SELFTEST-1', 'Selftest Gallon', ?3, 'paint_base', 'gal', \
             '100.0000', '50.0000', '50.0000', ?4, 1)",
            rusqlite::params![
                product_id,
                org_id,
                uuid::Uuid::now_v7().to_string(),
                uuid::Uuid::now_v7().to_string()
            ],
        )
        .expect("seed product");
    }
    let (status, setup) = http_post(
        &base,
        "/pos/auth/setup",
        &serde_json::json!({
            "email": "selftest@example.invalid",
            "display_name": "Selftest",
            "password": "selftest-throwaway-password",
        }),
        None,
    )
    .expect("setup request");
    if status != 201 && status != 200 {
        eprintln!("SELFTEST FAIL setup: {}", edge_error(status, &setup));
        return 1;
    }
    let token = setup["token"].as_str().unwrap_or_default().to_string();
    let input = rp_edge::SaleInput {
        customer_id: None,
        job_id: None,
        price_level_id: None,
        job_name: None,
        salesperson_id: None,
        lines: vec![rp_edge::SaleLineInput {
            product_id: product_id.parse().unwrap(),
            sku: "SELFTEST-1".into(),
            description: "Selftest Gallon".into(),
            qty: rust_decimal::Decimal::from(1),
            uom: "gal".into(),
            unit_price: rp_domain::Money::new(
                rust_decimal::Decimal::new(10000, 2),
                rp_domain::Currency::Cad,
            ),
            unit_cost: rp_domain::Money::new(
                rust_decimal::Decimal::new(5000, 2),
                rp_domain::Currency::Cad,
            ),
            list_unit_price: None,
            manual_discount_pct: None,
            manual_discount_reason: None,
            manual_unit_price: None,
            prompt_answers: Vec::new(),
        }],
        tenders: vec![rp_edge::TenderInput {
            kind: rp_edge::TenderKind::Cash,
            amount: Some(rp_domain::Money::new(
                rust_decimal::Decimal::new(12000, 2),
                rp_domain::Currency::Cad,
            )),
            reference: None,
        }],
        po_number: None,
        signature: None,
        fulfilment_mode: None,
        required_by: None,
        ship_to: None,
        discount_card_number: None,
        price_override_approver_id: None,
        price_override_token: None,
    };
    let body = serde_json::to_value(&input).expect("serialize sale");
    let (status, sale) =
        http_post(&base, "/pos/transactions", &body, Some(&token)).expect("checkout request");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL checkout: {}", edge_error(status, &sale));
        return 1;
    }
    let doc = sale["doc_number"].as_str().unwrap_or("?").to_string();
    let tx_id = sale["transaction_id"].as_str().unwrap_or("").to_string();
    // Price-preview totals from edge.
    let (status, prev) =
        http_post(&base, "/pos/carts/price-preview", &body, Some(&token)).expect("preview request");
    if status != 200 || money_cents(&prev["grand_total"]) != 11200 {
        eprintln!("SELFTEST FAIL preview: {}", edge_error(status, &prev));
        return 1;
    }
    // Hold park/list/resume.
    let (status, hold) = http_post(&base, "/pos/holds", &body, Some(&token)).expect("hold request");
    let hold_id = hold["hold_id"].as_str().unwrap_or("").to_string();
    if (status != 200 && status != 201) || hold_id.is_empty() {
        eprintln!("SELFTEST FAIL hold: {}", edge_error(status, &hold));
        return 1;
    }
    let (status, holds) = http_get(&base, "/pos/holds", Some(&token)).expect("holds list");
    if status != 200
        || !holds["hold_ids"]
            .as_array()
            .map(|a| a.iter().any(|x| x.as_str() == Some(&hold_id)))
            .unwrap_or(false)
    {
        eprintln!("SELFTEST FAIL holds list: {}", edge_error(status, &holds));
        return 1;
    }
    let (status, resumed) = http_post(
        &base,
        &format!("/pos/holds/{hold_id}/resume"),
        &serde_json::json!({}),
        Some(&token),
    )
    .expect("resume request");
    if status != 200 || resumed["lines"].as_array().map(|a| a.len()) != Some(1) {
        eprintln!("SELFTEST FAIL resume: {}", edge_error(status, &resumed));
        return 1;
    }
    // Quote.
    let (status, quote) =
        http_post(&base, "/pos/quotes", &body, Some(&token)).expect("quote request");
    if (status != 200 && status != 201) || quote["transaction_id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL quote: {}", edge_error(status, &quote));
        return 1;
    }
    // Return lookup + process with seeded reason code.
    let (status, found) = http_get(
        &base,
        &format!("/pos/transactions/search?q={doc}&doc_type=sale"),
        Some(&token),
    )
    .expect("return search");
    if status != 200 || found["rows"].as_array().map(|a| a.len()) != Some(1) {
        eprintln!(
            "SELFTEST FAIL return search: {}",
            edge_error(status, &found)
        );
        return 1;
    }
    let (status, reasons) =
        http_get(&base, "/pos/return-reason-codes", Some(&token)).expect("reasons");
    let reason_id = reasons
        .as_array()
        .and_then(|a| a.first())
        .and_then(|r| r["id"].as_str())
        .unwrap_or("")
        .to_string();
    if status != 200 || reason_id.is_empty() {
        eprintln!("SELFTEST FAIL reasons: {}", edge_error(status, &reasons));
        return 1;
    }
    let (status, ret) = http_post(
        &base,
        &format!("/pos/transactions/{tx_id}/return"),
        &serde_json::json!({"reason_code_id": reason_id,
            "lines": [{"product_id": product_id, "qty": "1"}]}),
        Some(&token),
    )
    .expect("return request");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL return: {}", edge_error(status, &ret));
        return 1;
    }
    // Customer create + job + PO create/receive (slice 3).
    let (status, cust) = http_post(
        &base,
        "/pos/customers",
        &serde_json::json!({"company_name":"Selftest Painters","customer_type":"contractor",
            "email":"crew@example.invalid","payment_terms":"NET30"}),
        Some(&token),
    )
    .expect("customer");
    let cust_id = cust["id"].as_str().unwrap_or("").to_string();
    if (status != 200 && status != 201) || cust_id.is_empty() {
        eprintln!("SELFTEST FAIL customer: {}", edge_error(status, &cust));
        return 1;
    }
    let (status, job) = http_post(
        &base,
        &format!("/pos/customers/{cust_id}/jobs"),
        &serde_json::json!({"job_code":"JOB-1","job_name":"Selftest Site","is_active":true}),
        Some(&token),
    )
    .expect("job");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL job: {}", edge_error(status, &job));
        return 1;
    }
    let (status, po) = http_post(
        &base,
        "/purchasing/orders",
        &serde_json::json!({"vendor_id":"Benjamin Moore","lines":[
            {"product_id":product_id,"qty":"2","uom":"gal","unit_cost":"50.00"}]}),
        Some(&token),
    )
    .expect("po");
    let po_id = po["id"].as_str().unwrap_or("").to_string();
    if (status != 200 && status != 201) || po_id.is_empty() {
        eprintln!("SELFTEST FAIL po: {}", edge_error(status, &po));
        return 1;
    }
    let line_id = po["lines"][0]["id"].clone();
    let (status, recv) = http_post(
        &base,
        &format!("/purchasing/orders/{po_id}/receive"),
        &serde_json::json!({"lines":[{"line_id":line_id,"product_id":product_id,"qty":"2"}]}),
        Some(&token),
    )
    .expect("receive");
    if status != 200 && status != 201 {
        eprintln!("SELFTEST FAIL receive: {}", edge_error(status, &recv));
        return 1;
    }
    eprintln!(
        "SELFTEST slice3 customer={} po={} received",
        cust["account_number"], po["po_number"]
    );
    // Slice 4: store settings save + report endpoints the Reports
    // screen runs (same HTTP paths, disposable DB).
    let (status, store) = http_get(&base, "/admin/store", Some(&token)).expect("store get");
    if status != 200 || store["store"]["name"].as_str().is_none() {
        eprintln!("SELFTEST FAIL store get: {}", edge_error(status, &store));
        return 1;
    }
    let (status, saved) = http_post(
        &base,
        "/admin/store",
        &serde_json::json!({"name":"Selftest Store","country_code":"CA","region_code":"BC",
            "currency":"CAD","timezone":"America/Vancouver"}),
        Some(&token),
    )
    .expect("store save");
    if status != 200 || saved["store"]["timezone"].as_str() != Some("America/Vancouver") {
        eprintln!("SELFTEST FAIL store save: {}", edge_error(status, &saved));
        return 1;
    }
    for path in [
        "/pos/reports/daily-usage",
        "/pos/reports/low-stock",
        "/bi/inventory-valuation",
        "/bi/sales-reports",
        "/bi/tax-remittance",
        "/bi/sales-breakdown?dimension=vendor",
    ] {
        let (status, v) = http_get(&base, path, Some(&token)).expect("report");
        if status != 200 {
            eprintln!("SELFTEST FAIL report {path}: {}", edge_error(status, &v));
            return 1;
        }
    }
    eprintln!("SELFTEST slice4 store settings + 6 reports ok");
    // Slice 5: Daily Work queues, real allocated/on-order,
    // customer local tabs, unified colour index. Seed colour
    // catalog (3 BM Cloud Whites + Sansin 2003), a contract
    // pricing rule, an email-log row and a CRM activity for the
    // selftest customer; park a hold, record a layaway, leave a
    // second PO unreceived.
    {
        let conn = rusqlite::Connection::open(&db).expect("open selftest db slice5");
        for (mfr, code, name) in [
            ("Benjamin Moore", "OC-130", "Cloud White"),
            ("Benjamin Moore", "CC-40", "Cloud White"),
            ("Benjamin Moore", "967", "Cloud White"),
            ("Sansin", "2003", "CLOUD WHITE"),
        ] {
            conn.execute(
                "INSERT INTO color_catalog (id, org_id, manufacturer, color_code, color_name) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, mfr, code, name],
            )
            .expect("seed colour");
        }
        conn.execute(
            "INSERT INTO pricing_rules (id, org_id, priority, customer_id, product_id, \
             min_qty, calc_method, calc_value) VALUES (?1, ?2, 1, ?3, ?4, '1', 'fixed', '88.00')",
            rusqlite::params![
                uuid::Uuid::now_v7().to_string(),
                org_id,
                cust_id,
                product_id
            ],
        )
        .expect("seed pricing rule");
        conn.execute(
            "INSERT INTO email_sent_log (id, org_id, customer_id, recipient, subject, body, \
             status, created_at) VALUES (?1, ?2, ?3, 'crew@example.invalid', \
             'Selftest invoice', 'body', 'queued', '2026-12-24T00:00:00Z')",
            rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, cust_id],
        )
        .expect("seed email log");
        conn.execute(
            "INSERT INTO crm_activities (id, org_id, store_id, customer_id, activity_type, \
             subject, created_at) VALUES (?1, ?2, ?3, ?4, 'call', 'Selftest call', \
             '2026-12-24T00:00:00Z')",
            rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, store_id, cust_id],
        )
        .expect("seed crm activity");
    }
    let (status, hold2) = http_post(&base, "/pos/holds", &body, Some(&token)).expect("hold2");
    if (status != 200 && status != 201) || hold2["hold_id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL hold2: {}", edge_error(status, &hold2));
        return 1;
    }
    let mut layaway_sale = body.clone();
    layaway_sale["tenders"] = serde_json::json!([]);
    layaway_sale["customer_id"] = serde_json::json!(cust_id);
    let mut deposit = body["tenders"][0].clone();
    deposit["amount"]["amount"] = serde_json::json!("20.0000");
    let (status, lay) = http_post(
        &base,
        "/pos/layaways",
        &serde_json::json!({"sale": layaway_sale, "deposit": deposit}),
        Some(&token),
    )
    .expect("layaway");
    if (status != 200 && status != 201) || lay["transaction_id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL layaway: {}", edge_error(status, &lay));
        return 1;
    }
    let (status, po2) = http_post(
        &base,
        "/purchasing/orders",
        &serde_json::json!({"vendor_id":"Benjamin Moore","lines":[
            {"product_id":product_id,"qty":"3","uom":"gal","unit_cost":"50.00"}]}),
        Some(&token),
    )
    .expect("po2");
    if (status != 200 && status != 201) || po2["id"].as_str().is_none() {
        eprintln!("SELFTEST FAIL po2: {}", edge_error(status, &po2));
        return 1;
    }
    let dw = load_daily_work(&db.to_string_lossy());
    if dw.holds.len() != 1
        || dw.quotes.len() != 1
        || dw.layaways.len() != 1
        || dw.purchase_orders.len() != 1
    {
        eprintln!(
            "SELFTEST FAIL daily queues holds={} quotes={} layaways={} will_call={} deliveries={} pos={}",
            dw.holds.len(),
            dw.quotes.len(),
            dw.layaways.len(),
            dw.will_call.len(),
            dw.deliveries.len(),
            dw.purchase_orders.len()
        );
        return 1;
    }
    let colours = load_colours(&db.to_string_lossy());
    let cloud: Vec<&Colour> = colours
        .iter()
        .filter(|c| c.search_text.contains("cloud wh"))
        .collect();
    if colours.len() != 4
        || cloud.len() != 4
        || !cloud
            .iter()
            .any(|c| c.code == "OC-130" && c.shots_per_fl_oz == 32)
        || !cloud
            .iter()
            .any(|c| c.code == "2003" && c.shots_per_fl_oz == 48)
    {
        eprintln!(
            "SELFTEST FAIL colours n={} cloud={}",
            colours.len(),
            cloud.len()
        );
        return 1;
    }
    let (products, _, _, _, _, _, _, _) = load_db(&db.to_string_lossy());
    let pr = products
        .iter()
        .find(|x| x.sku == "SELFTEST-1")
        .expect("selftest product reload");
    // On hand: -1 sale +1 return +2 PO receive = 2. Allocated:
    // 1 layaway. On order: 3 unreceived PO. Available: 2-1 = 1.
    if pr.on_hand != "2" || pr.allocated != "1" || pr.on_order != "3" || pr.available != "1" {
        eprintln!(
            "SELFTEST FAIL stock states on_hand={} allocated={} on_order={} available={}",
            pr.on_hand, pr.allocated, pr.on_order, pr.available
        );
        return 1;
    }
    eprintln!("SELFTEST slice5 daily queues + colours(4, 32/48) + stock states ok");
    // Slice 6: fake ColorX MCP stdio server -> get_formula parse
    // (fractional shots) -> snapshot POST -> history list; AR
    // statement preview; payments stub is label-only (no fake auth).
    {
        let fake = db.with_extension("fake-mcp.py");
        std::fs::write(
            &fake,
            concat!(
                "import sys,json\n",
                "for line in sys.stdin:\n",
                " v=json.loads(line)\n",
                " if v.get('id')==2:\n",
                "  print(json.dumps({'jsonrpc':'2.0','id':2,'result':",
                "{'content':[{'type':'text','text':json.dumps({'color':'OC-130 Cloud White','base':'1X','lines':[",
                "{'code':'Y3','name':'OXIDE YELLOW','gallon_shots':2.5,'amount':'0 x 2.5000'},",
                "{'code':'S2','name':'GRAY','gallon_shots':13,'amount':'0 x 13.0000'}]})}]}}),flush=True)\n"
            ),
        )
        .expect("write fake mcp");
        std::env::set_var("RP_COLORX_MCP_CMD", format!("python3 {}", fake.display()));
        let fetched =
            mcp_get_formula("Gennex", "OC-130", "F549", "gallon").expect("fake MCP get_formula");
        if fetched.len() != 2 || fetched[0].2 != "2.5" {
            eprintln!("SELFTEST FAIL mcp fetch {fetched:?}");
            return 1;
        }
        // Slice 8: fake Sansin tint-mcp (search_colours identity +
        // get_formula ounces/shots at 48; quart refused, not scaled).
        {
            let fake_s = db.with_extension("fake-sansin-mcp.py");
            std::fs::write(
                &fake_s,
                concat!(
                    "import sys,json\n",
                    "for line in sys.stdin:\n",
                    " v=json.loads(line)\n",
                    " if v.get('method')=='tools/call':\n",
                    "  name=v['params']['name']; args=v['params']['arguments']\n",
                    "  if name=='search_colours':\n",
                    "   payload={'results':[{'tint_system':'Sansin','shots_per_fl_oz':48,'interior':False,'product':'ENS','family':'SOLID HIDE','base':'WHITE BASE','code':'2003','colour':'CLOUD WHITE','sizes_oz':[0,0.25,1,5],'source':'imported'}]}\n",
                    "  else:\n",
                    "   assert args['shots_per_fl_oz']==48 and args['size_oz']==1, args\n",
                    "   payload={'tint_system':'Sansin','shots_per_fl_oz':48,'code':'2003','colour':'CLOUD WHITE','lines':[{'code':'LTW','ounces':'2','shots':'13.5','total_shots':'109.5'}]}\n",
                    "  print(json.dumps({'jsonrpc':'2.0','id':v['id'],'result':{'content':[{'type':'text','text':json.dumps(payload)}],'structuredContent':payload,'isError':False}}),flush=True)\n"
                ),
            )
            .expect("write fake sansin mcp");
            std::env::set_var("RP_SANSIN_MCP_CMD", format!("python3 {}", fake_s.display()));
            let fetched = sansin_get_formula_identity(
                false,
                "ENS",
                "SOLID HIDE",
                "2003",
                "CLOUD WHITE",
                "gallon",
            )
            .expect("fake sansin get_formula");
            if fetched != vec![("LTW".to_string(), "2".to_string(), "13.5".to_string())] {
                eprintln!("SELFTEST FAIL sansin fetch {fetched:?}");
                return 1;
            }
            // Ambiguous/identity-less path resolves single exact code.
            let fetched2 =
                mcp_get_formula("Sansin", "2003", "", "gallon").expect("fake sansin search+fetch");
            if fetched2 != fetched {
                eprintln!("SELFTEST FAIL sansin search+fetch {fetched2:?}");
                return 1;
            }
            if sansin_get_formula_identity(
                false,
                "ENS",
                "SOLID HIDE",
                "2003",
                "CLOUD WHITE",
                "quart",
            )
            .is_ok()
            {
                eprintln!("SELFTEST FAIL sansin quart must refuse (no stored size)");
                return 1;
            }
            eprintln!("SELFTEST slice8 sansin MCP identity+48+quart-refused ok");
        }
        // Seed colorants so snapshot validates (Gennex 32).
        let conn = rusqlite::Connection::open(&db).expect("open db slice6");
        for code in ["Y3", "S2"] {
            conn.execute(
                "INSERT OR IGNORE INTO colorants (id, org_id, system_name, code, name, \
                 cost_per_fl_oz, shots_per_fl_oz) VALUES (?1,?2,'Gennex',?3,?3,'1.00',32)",
                rusqlite::params![uuid::Uuid::now_v7().to_string(), org_id, code],
            )
            .expect("seed colorant");
        }
        drop(conn);
        let (status, v) = http_post(
            &base,
            "/pos/tinting/formulas",
            &serde_json::json!({"customer_id": cust_id, "job_id": null,
                "color_code": "OC-130", "color_name": "Cloud White",
                "base_product_id": product_id, "container_volume_ml": 3785,
                "sheen": null,
                "colorants": [{"code":"Y3","oz":"0.078","shots":0},
                              {"code":"S2","oz":"0.406","shots":0}],
                "external_formula_ref": "Gennex:OC-130",
                "tint_system": "Gennex", "shots_per_fl_oz": 32}),
            Some(&token),
        )
        .expect("snapshot post");
        if status != 200 && status != 201 {
            eprintln!("SELFTEST FAIL snapshot: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/ar/statements?customer_id={cust_id}"),
            Some(&token),
        )
        .expect("statement preview");
        if status != 200 {
            eprintln!("SELFTEST FAIL statement list: {}", edge_error(status, &v));
            return 1;
        }
        eprintln!("SELFTEST slice6 MCP formula + snapshot + statement run/list ok");
    }
    // Slice 9: draft round-trip, void-reason/guardrail refusals,
    // price-level body, invoice/packing render, live invoice fetch
    // + email queue (real status), Gold preview via price_level_id.
    {
        let draft = DraftTicket {
            version: 1,
            saved_unix: 1,
            lines: vec![DraftLine {
                product_id: product_id.clone(),
                sku: "SELFTEST-1".into(),
                qty: 3,
                note: Some("Gennex 32 shots/fl oz · OC-130".into()),
                misc_desc: None,
                misc_unit_cents: None,
                disc_unit_cents: None,
                disc_pct_x100: None,
                disc_reason: None,
                uom: None,
            }],
            customer_id: Some(cust_id.clone()),
            customer_label: "Selftest Painters".into(),
            price_level: 1,
            job_name: "Site A".into(),
            po_number: "PO-9".into(),
            tender_kind: 2,
            cash_text: String::new(),
            tender2_kind: 1,
            tender2_text: String::new(),
            salesperson_id: None,
            order_type: 0,
            job_id: None,
        };
        let draft_file = dir.join("ticket-draft-selftest.json");
        save_draft_to(&draft_file, &draft).expect("save draft");
        let back = load_draft_from(&draft_file).expect("load draft");
        if back.lines.len() != 1
            || back.lines[0].qty != 3
            || back.customer_id.as_deref() != Some(cust_id.as_str())
            || back.price_level != 1
            || back.po_number != "PO-9"
            || back.tender_kind != 2
        {
            eprintln!("SELFTEST FAIL draft round-trip");
            return 1;
        }
        let cust = Customer {
            id: cust_id.clone(),
            account: "ST-1".into(),
            cust_type: "contractor".into(),
            name: "Selftest Painters".into(),
            contact: String::new(),
            email: "crew@example.invalid".into(),
            phone: String::new(),
            address: String::new(),
            city: String::new(),
            province: String::new(),
            postal: String::new(),
            price_level: "Gold".into(),
            price_level_id: PRICE_LEVELS[1].2.to_string(),
            credit_limit_cents: 50000,
            charge_enabled: true,
            credit_hold: false,
            terms: "NET30".into(),
            require_po: true,
            require_job: true,
            notes: String::new(),
            search_text: String::new(),
            address2: String::new(),
            ship_name: String::new(),
            ship_address: String::new(),
            ship_address2: String::new(),
            ship_city: String::new(),
            ship_province: String::new(),
            ship_postal: String::new(),
            ship_phone: String::new(),
            ship_instructions: String::new(),
        };
        if level_index_for_customer(&cust) != 1
            || price_level_uuid(1).map(|u| u.to_string()).as_deref() != Some(PRICE_LEVELS[1].2)
        {
            eprintln!("SELFTEST FAIL customer price level auto-apply");
            return 1;
        }
        // require-PO refusal, then require-job, then clean pass.
        if guardrail_blocker(&cust, "", "Site A", 0, 10000).map(|m| m.contains("PO number"))
            != Some(true)
            || guardrail_blocker(&cust, "PO-9", "", 0, 10000).map(|m| m.contains("job name"))
                != Some(true)
            || guardrail_blocker(&cust, "PO-9", "Site A", 0, 10000).is_some()
        {
            eprintln!("SELFTEST FAIL require PO/job guardrail");
            return 1;
        }
        let mut held = cust.clone();
        held.credit_hold = true;
        if guardrail_blocker(&held, "PO-9", "Site A", 6, 10000)
            .map(|m| m.contains("CREDIT HOLD") && m.contains("On Account"))
            != Some(true)
            || guardrail_blocker(&held, "PO-9", "Site A", 0, 10000).is_some()
            || guardrail_blocker(&cust, "PO-9", "Site A", 6, 10000).is_some()
        {
            eprintln!("SELFTEST FAIL On Account credit-hold guardrail (blocked, cash allowed)");
            return 1;
        }
        // Invoice vs packing render: tint line present in both,
        // prices/totals only on the invoice.
        let inv = serde_json::json!({
            "store_name": "Selftest Store", "invoice_number": doc,
            "doc_number": doc, "created_at": "2026-12-25T10:00:00Z",
            "customer": {"name": "Selftest Painters", "account_number": "ST-1"},
            "job_name": "Site A", "po_number": "PO-9", "ship_to": null,
            "lines": [{"sku": "SELFTEST-1", "description": "Selftest Gallon",
                       "qty": "1", "uom": "gal", "unit_price": "80.0000",
                       "line_total": "80.0000",
                       "tint": {"color_code": "OC-130", "color_name": "Cloud White",
                                "formula": [{"code": "Y3", "oz": "0.078"}]},
                       "prompt_answers": []}],
            "totals": {"subtotal": "80.0000", "discounts": "0", "eco_fee_total": "0",
                       "gst": "4.0000", "pst": "5.6000", "grand_total": "89.6000",
                       "change_due": "0"},
            "tenders": [{"label": "Cash", "amount": "89.6000"}]
        });
        let invoice_text = render_doc_text(&inv, false);
        let packing_text = render_doc_text(&inv, true);
        if !invoice_text.contains("INVOICE")
            || !invoice_text.contains("Tint: OC-130 Cloud White")
            || !invoice_text.contains("TOTAL: $89.60")
            || !packing_text.contains("PACKING SLIP")
            || !packing_text.contains("Tint: OC-130")
            || packing_text.contains('$')
            || packing_text.contains("TOTAL")
            || fmt_dec_money(&serde_json::json!("1.005")) != "$1.01"
        {
            eprintln!("SELFTEST FAIL invoice/packing render:\n{invoice_text}\n---\n{packing_text}");
            return 1;
        }
        // Live edge: invoice fetch for the completed sale, email
        // queue with real status, Gold preview via price_level_id
        // (entered price stays list $100, level rule makes $80).
        let (status, fetched) = http_get(
            &base,
            &format!("/pos/transactions/{tx_id}/invoice"),
            Some(&token),
        )
        .expect("invoice fetch");
        if status != 200 || fetched["doc_number"].as_str() != Some(doc.as_str()) {
            eprintln!(
                "SELFTEST FAIL invoice fetch: {}",
                edge_error(status, &fetched)
            );
            return 1;
        }
        let (status, queued) = http_post(
            &base,
            "/pos/email/queue",
            &serde_json::json!({
                "recipient": "crew@example.invalid",
                "subject": format!("Invoice {doc} — Selftest Store"),
                "body": invoice_text,
                "customer_id": cust_id,
                "transaction_id": tx_id,
                "attachment_type": "invoice",
                "attachment_ref": doc,
            }),
            Some(&token),
        )
        .expect("email queue");
        let row_status = queued["status"].as_str().unwrap_or("");
        if (status != 200 && status != 201) || !matches!(row_status, "queued" | "sent" | "failed") {
            eprintln!("SELFTEST FAIL email queue: {}", edge_error(status, &queued));
            return 1;
        }
        let mut gold = body.clone();
        gold["price_level_id"] = serde_json::json!(PRICE_LEVELS[1].2);
        if !gold["lines"][0]["manual_discount_pct"].is_null() {
            eprintln!("SELFTEST FAIL level sale must not carry manual_discount_pct");
            return 1;
        }
        let (status, prev) = http_post(&base, "/pos/carts/price-preview", &gold, Some(&token))
            .expect("gold preview");
        if status != 200 || money_cents(&prev["subtotal"]) != 8000 {
            eprintln!(
                "SELFTEST FAIL gold preview subtotal={} {}",
                prev["subtotal"],
                edge_error(status, &prev)
            );
            return 1;
        }
        eprintln!(
            "SELFTEST slice9 draft+guardrails+invoice/packing+email({row_status})+gold-level ok"
        );
    }
    // Slice 10: split tender pure checks + a real split sale
    // through the edge (cash $60 + card $52 = $112), and manager
    // override PIN (wrong refused, right approved, audit route).
    {
        if split_tender_check(&[(0, 6000), (1, 5200)], 11200) != Ok((11200, 0))
            || split_tender_check(&[(0, 12000)], 11200) != Ok((12000, 800))
            || split_tender_check(&[(1, 12000)], 11200).is_ok()
            || split_tender_check(&[(0, 5000)], 11200).is_ok()
            || split_tender_check(&[(0, 0), (1, 11200)], 11200).is_ok()
        {
            eprintln!("SELFTEST FAIL split_tender_check");
            return 1;
        }
        let mut split = body.clone();
        split["tenders"] = serde_json::json!([
            {"kind": "Cash", "amount": {"amount": "60.0000", "currency": "Cad"}, "reference": null},
            {"kind": "Card", "amount": {"amount": "52.0000", "currency": "Cad"}, "reference": null},
        ]);
        let (status, split_sale) =
            http_post(&base, "/pos/transactions", &split, Some(&token)).expect("split sale");
        if (status != 200 && status != 201) || money_cents(&split_sale["grand_total"]) != 11356 {
            // 113.56 = 112 + 3% card surcharge on the $52 card portion
            eprintln!(
                "SELFTEST FAIL split sale: {}",
                edge_error(status, &split_sale)
            );
            return 1;
        }
        // Override: give the setup admin a PIN in the disposable
        // DB, then verify wrong/right through the real route.
        let admin_id: String = {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db");
            let id: String = conn
                .query_row("SELECT id FROM users LIMIT 1", [], |r| r.get(0))
                .expect("admin id");
            conn.execute(
                "UPDATE users SET counter_pin_hash = ?1 WHERE id = ?2",
                rusqlite::params![rp_auth::hash_pin("4821").expect("hash pin"), id],
            )
            .expect("set pin");
            id
        };
        let approvers = load_override_users(&db.to_string_lossy());
        if !approvers.iter().any(|(id, _)| *id == admin_id) {
            eprintln!("SELFTEST FAIL override approver list: {approvers:?}");
            return 1;
        }
        let (status, _) = http_post(
            &base,
            "/pos/auth/override-verify",
            &serde_json::json!({"user_id": admin_id, "pin": "0000", "reason_code": "selftest"}),
            Some(&token),
        )
        .expect("override wrong pin");
        if status == 200 {
            eprintln!("SELFTEST FAIL override accepted wrong PIN");
            return 1;
        }
        let (status, ok) = http_post(
            &base,
            "/pos/auth/override-verify",
            &serde_json::json!({"user_id": admin_id, "pin": "4821", "reason_code": "selftest credit hold"}),
            Some(&token),
        )
        .expect("override right pin");
        if status != 200 {
            eprintln!(
                "SELFTEST FAIL override right PIN: {}",
                edge_error(status, &ok)
            );
            return 1;
        }
        eprintln!("SELFTEST slice10 split-tender+deposit(layaway above)+override-pin ok");
    }
    // Slice 11: Daily Work row actions — layaway further
    // payment (partial / overpay refused / gift card refused /
    // payoff completes + stock ledger), quote convert (lines
    // back, leaves queue, second convert refused), will-call +
    // delivery split queues and mark-fulfilled, row ids present.
    // State here: quote + layaway from slice 5 (customer's $88
    // contract rule prices it: $98.56 total, $20 deposit,
    // $78.56 owing), hold, one open PO.
    {
        let quote_id = quote["transaction_id"].as_str().unwrap_or("").to_string();
        let layaway_id = lay["transaction_id"].as_str().unwrap_or("").to_string();
        let dw = load_daily_work(&db.to_string_lossy());
        let ids_ok = [&dw.holds, &dw.quotes, &dw.layaways, &dw.purchase_orders]
            .iter()
            .all(|q| q.iter().all(|r| !r.id.is_empty()));
        if !ids_ok
            || dw.quotes.first().map(|r| r.id.as_str()) != Some(quote_id.as_str())
            || dw.layaways.first().map(|r| r.id.as_str()) != Some(layaway_id.as_str())
            || dw.layaways.first().map(|r| r.balance_cents) != Some(7856)
        {
            eprintln!(
                "SELFTEST FAIL slice11 row ids/balance quote={:?} layaway={:?}",
                dw.quotes.first().map(|r| (&r.id, r.balance_cents)),
                dw.layaways.first().map(|r| (&r.id, r.balance_cents))
            );
            return 1;
        }
        let pay = |kind: &str, amount: &str| {
            http_post(
                &base,
                &format!("/pos/layaways/{layaway_id}/payment"),
                &serde_json::json!({"tender": {"kind": kind,
                    "amount": {"amount": amount, "currency": "Cad"},
                    "reference": null}}),
                Some(&token),
            )
            .expect("layaway payment request")
        };
        // Overpay and gift-card refused before any money moves.
        let (status, v) = pay("Cash", "78.57");
        if status != 400 {
            eprintln!(
                "SELFTEST FAIL layaway overpay accepted: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = pay("GiftCard", "10.00");
        if status != 400 {
            eprintln!(
                "SELFTEST FAIL layaway gift card accepted: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // Partial payment: $32 of $78.56, still open, $46.56 left.
        let (status, v) = pay("Cash", "32.00");
        if status != 200
            || v["completed"].as_bool() != Some(false)
            || parse_cents(v["balance_owing"].as_str().unwrap_or("")) != 4656
        {
            eprintln!("SELFTEST FAIL layaway partial: {}", edge_error(status, &v));
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if dw.layaways.len() != 1 || dw.layaways[0].balance_cents != 4656 {
            eprintln!("SELFTEST FAIL layaway queue after partial");
            return 1;
        }
        // Payoff: completes, leaves the queue, stock ledger posts.
        let (status, v) = pay("Cash", "46.56");
        if status != 200
            || v["completed"].as_bool() != Some(true)
            || parse_cents(v["balance_owing"].as_str().unwrap_or("")) != 0
        {
            eprintln!("SELFTEST FAIL layaway payoff: {}", edge_error(status, &v));
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if !dw.layaways.is_empty() {
            eprintln!("SELFTEST FAIL completed layaway still queued");
            return 1;
        }
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db slice11");
            let (status_col, deposit, completed_at): (String, String, Option<String>) = conn
                .query_row(
                    "SELECT status, deposit_paid, completed_at FROM transactions WHERE id = ?1",
                    rusqlite::params![layaway_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .expect("layaway row");
            let ledger: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM inventory_ledger WHERE reference_id = ?1 \
                     AND reason_type = 'sale' AND CAST(delta_on_hand AS REAL) = -1",
                    rusqlite::params![layaway_id],
                    |r| r.get(0),
                )
                .expect("layaway ledger count");
            let payments: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM payments WHERE transaction_id = ?1",
                    rusqlite::params![layaway_id],
                    |r| r.get(0),
                )
                .expect("layaway payments count");
            if status_col != "completed"
                || parse_cents(&deposit) != 9856
                || completed_at.is_none()
                || ledger != 1
                || payments != 3
            {
                eprintln!(
                    "SELFTEST FAIL layaway completion status={status_col} deposit={deposit} \
                     completed_at={completed_at:?} ledger={ledger} payments={payments}"
                );
                return 1;
            }
        }
        // Quote convert: lines back, leaves open queue, second refused.
        let (status, v) = http_post(
            &base,
            &format!("/pos/quotes/{quote_id}/convert"),
            &serde_json::json!({}),
            Some(&token),
        )
        .expect("quote convert request");
        if status != 200
            || v["lines"].as_array().map(|a| a.len()) != Some(1)
            || v["lines"][0]["product_id"].as_str() != Some(product_id.as_str())
            || v["doc_number"].as_str().is_none()
        {
            eprintln!("SELFTEST FAIL quote convert: {}", edge_error(status, &v));
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if !dw.quotes.is_empty() {
            eprintln!("SELFTEST FAIL converted quote still queued");
            return 1;
        }
        let (status, v) = http_post(
            &base,
            &format!("/pos/quotes/{quote_id}/convert"),
            &serde_json::json!({}),
            Some(&token),
        )
        .expect("quote re-convert request");
        if status != 400 {
            eprintln!(
                "SELFTEST FAIL second convert accepted: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // Will-call + delivery sales land in split queues;
        // mark-fulfilled removes each row.
        let mut fulfil_ids = Vec::new();
        for mode in ["will_call", "delivery"] {
            let mut sale = body.clone();
            sale["fulfilment_mode"] = serde_json::json!(mode);
            let (status, v) = http_post(&base, "/pos/transactions", &sale, Some(&token))
                .expect("fulfilment sale request");
            if (status != 200 && status != 201) || v["transaction_id"].as_str().is_none() {
                eprintln!("SELFTEST FAIL {mode} sale: {}", edge_error(status, &v));
                return 1;
            }
            fulfil_ids.push(v["transaction_id"].as_str().unwrap_or("").to_string());
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if dw.will_call.len() != 1
            || dw.deliveries.len() != 1
            || dw.will_call[0].id != fulfil_ids[0]
            || dw.deliveries[0].id != fulfil_ids[1]
        {
            eprintln!(
                "SELFTEST FAIL fulfilment split will_call={} deliveries={}",
                dw.will_call.len(),
                dw.deliveries.len()
            );
            return 1;
        }
        for id in &fulfil_ids {
            let (status, v) = http_post(
                &base,
                &format!("/pos/orders/{id}/mark-fulfilled"),
                &serde_json::json!({}),
                Some(&token),
            )
            .expect("mark fulfilled request");
            if status != 200 {
                eprintln!("SELFTEST FAIL mark-fulfilled: {}", edge_error(status, &v));
                return 1;
            }
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if !dw.will_call.is_empty() || !dw.deliveries.is_empty() {
            eprintln!("SELFTEST FAIL fulfilled rows still queued");
            return 1;
        }
        eprintln!("SELFTEST slice11 layaway-pay+quote-convert+fulfilment-split+row-ids ok");
    }
    // Slice 16: paid-in-full layaway ($0 balance at creation)
    // completes with a $0 cash tender — stock posts, no extra
    // payment row; $0 on card refused.
    {
        let mut sale = body.clone();
        sale["tenders"] = serde_json::json!([]);
        sale["customer_id"] = serde_json::json!(cust_id);
        let mut deposit = body["tenders"][0].clone();
        deposit["amount"]["amount"] = serde_json::json!("98.5600");
        let (status, lay) = http_post(
            &base,
            "/pos/layaways",
            &serde_json::json!({"sale": sale, "deposit": deposit}),
            Some(&token),
        )
        .expect("full-deposit layaway");
        let id = lay["transaction_id"].as_str().unwrap_or("").to_string();
        if (status != 200 && status != 201) || id.is_empty() {
            eprintln!(
                "SELFTEST FAIL full-deposit layaway: {}",
                edge_error(status, &lay)
            );
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        if dw.layaways.len() != 1 || dw.layaways[0].balance_cents != 0 {
            eprintln!(
                "SELFTEST FAIL full-deposit queue balance {:?}",
                dw.layaways.first().map(|r| r.balance_cents)
            );
            return 1;
        }
        let pay0 = |kind: &str| {
            http_post(
                &base,
                &format!("/pos/layaways/{id}/payment"),
                &serde_json::json!({"tender": {"kind": kind,
                    "amount": {"amount": "0", "currency": "Cad"},
                    "reference": null}}),
                Some(&token),
            )
            .expect("zero layaway payment request")
        };
        let (status, v) = pay0("Card");
        if status != 400 {
            eprintln!(
                "SELFTEST FAIL zero card completion accepted: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = pay0("Cash");
        if status != 200 || v["completed"].as_bool() != Some(true) {
            eprintln!("SELFTEST FAIL zero completion: {}", edge_error(status, &v));
            return 1;
        }
        let dw = load_daily_work(&db.to_string_lossy());
        let conn = rusqlite::Connection::open(&db).expect("open selftest db slice16");
        let payments: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM payments WHERE transaction_id = ?1",
                rusqlite::params![id],
                |r| r.get(0),
            )
            .expect("payments count");
        let ledger: i64 = conn.query_row(
            "SELECT COUNT(*) FROM inventory_ledger WHERE reference_id = ?1 AND reason_type = 'sale'",
            rusqlite::params![id], |r| r.get(0)).expect("ledger count");
        if !dw.layaways.is_empty() || payments != 1 || ledger != 1 {
            eprintln!(
                "SELFTEST FAIL zero completion state queued={} payments={payments} ledger={ledger}",
                dw.layaways.len()
            );
            return 1;
        }
        eprintln!("SELFTEST slice16 zero-balance layaway completion ok");
    }
    // Slice 12: Settings depth + first-run setup. Main disposable
    // DB already has users: setup-status false, second setup 409.
    // A second fresh DB proves the first-run round-trip; settings
    // endpoints run against the disposable DBs only.
    {
        let (status, v) = http_get(&base, "/pos/auth/setup-status", None).expect("setup-status");
        if status != 200 || v["needs_setup"].as_bool() != Some(false) {
            eprintln!("SELFTEST FAIL slice12 setup-status with users: {v}");
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/pos/auth/setup",
            &serde_json::json!({"email":"second@example.invalid","display_name":"Second",
                "password":"selftest-throwaway-password"}),
            None,
        )
        .expect("second setup");
        if status != 409 {
            eprintln!(
                "SELFTEST FAIL slice12 second setup not 409: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // Fresh DB first-run: needs_setup -> setup -> store save ->
        // status false -> second setup refused -> backup + staged
        // restore on this disposable DB only.
        let fresh_db = dir.join("fresh12.db");
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", fresh_db.display()));
        }
        let fresh_base = match start_edge(
            &fresh_db.to_string_lossy(),
            "00000000-0000-0000-0000-00000000a012",
            "00000000-0000-0000-0000-00000000b012",
            "Fresh Store",
        ) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("SELFTEST FAIL slice12 fresh edge: {e}");
                return 1;
            }
        };
        let (status, v) =
            http_get(&fresh_base, "/pos/auth/setup-status", None).expect("fresh status");
        if status != 200 || v["needs_setup"].as_bool() != Some(true) {
            eprintln!("SELFTEST FAIL slice12 fresh needs_setup: {v}");
            return 1;
        }
        let (status, v) = http_post(
            &fresh_base,
            "/pos/auth/setup",
            &serde_json::json!({"email":"fresh-admin@example.invalid","display_name":"Fresh Admin",
                "password":"selftest-throwaway-password"}),
            None,
        )
        .expect("fresh setup");
        if status != 201 || v["token"].as_str().is_none() {
            eprintln!(
                "SELFTEST FAIL slice12 fresh setup: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let fresh_token = v["token"].as_str().unwrap_or_default().to_string();
        let (status, v) = http_post(
            &fresh_base,
            "/admin/store",
            &serde_json::json!({"name":"Fresh Store","code":"MAIN","country_code":"CA",
                "region_code":"BC","currency":"CAD","timezone":"America/Vancouver"}),
            Some(&fresh_token),
        )
        .expect("fresh store save");
        if status != 200
            || v["store"]["name"].as_str() != Some("Fresh Store")
            || v["active_tax_preset"]["region_code"].as_str() != Some("BC")
        {
            eprintln!(
                "SELFTEST FAIL slice12 fresh store: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) =
            http_get(&fresh_base, "/pos/auth/setup-status", None).expect("fresh status 2");
        if status != 200 || v["needs_setup"].as_bool() != Some(false) {
            eprintln!("SELFTEST FAIL slice12 fresh status after setup: {v}");
            return 1;
        }
        let (status, _) = http_post(
            &fresh_base,
            "/pos/auth/setup",
            &serde_json::json!({"email":"again@example.invalid","display_name":"Again",
                "password":"selftest-throwaway-password"}),
            None,
        )
        .expect("fresh second setup");
        if status != 409 {
            eprintln!("SELFTEST FAIL slice12 fresh second setup not 409: {status}");
            return 1;
        }
        let (status, v) = http_post(
            &fresh_base,
            "/admin/backups",
            &serde_json::json!({}),
            Some(&fresh_token),
        )
        .expect("fresh backup");
        let backup_name = v["file_name"].as_str().unwrap_or("").to_string();
        if status != 201 || backup_name.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice12 backup-now: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(
            &fresh_base,
            &format!("/admin/backups/{backup_name}/restore"),
            &serde_json::json!({}),
            Some(&fresh_token),
        )
        .expect("fresh restore stage");
        if status != 202 || v["restart_required"].as_bool() != Some(true) {
            eprintln!(
                "SELFTEST FAIL slice12 staged restore: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // Settings fetches on the main disposable DB.
        let (status, v) = http_get(&base, "/admin/users", Some(&token)).expect("users");
        let users_text = v.to_string();
        if status != 200
            || !users_text.contains("selftest@example.invalid")
            || users_text.contains("password_hash")
            || users_text.contains("counter_pin_hash")
        {
            eprintln!(
                "SELFTEST FAIL slice12 users list/hash leak: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/admin/users",
            &serde_json::json!({"email":"clerk12@example.invalid","display_name":"Clerk Twelve",
                "role":"Cashier","pin":"2468","active":true}),
            Some(&token),
        )
        .expect("create user");
        let clerk_id = v["id"].as_str().unwrap_or("").to_string();
        if status != 201 || clerk_id.is_empty() || v["has_pin"].as_bool() != Some(true) {
            eprintln!(
                "SELFTEST FAIL slice12 create user: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(
            &base,
            &format!("/admin/users/{clerk_id}"),
            &serde_json::json!({"role":"SalesAssociate","active":false,"pin":"1357"}),
            Some(&token),
        )
        .expect("update user");
        if status != 200
            || v["active"].as_bool() != Some(false)
            || v["role"].as_str() != Some("SalesAssociate")
        {
            eprintln!(
                "SELFTEST FAIL slice12 update/deactivate user: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/admin/hardware", Some(&token)).expect("hardware");
        if status != 200 || v["effective_terminal_provider"].as_str().is_none() {
            eprintln!(
                "SELFTEST FAIL slice12 hardware get: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/admin/hardware",
            &serde_json::json!({"receipt_printer_host":null,"receipt_printer_port":null,
                "zpl_printer_host":null,"zpl_printer_port":null,
                "terminal_provider":"standalone","terminal_reader_id":null,
                "terminal_location_id":null}),
            Some(&token),
        )
        .expect("hardware save");
        if status != 200 || v["settings"]["terminal_provider"].as_str() != Some("standalone") {
            eprintln!(
                "SELFTEST FAIL slice12 hardware save: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/pos/hardware/diagnostics",
            &serde_json::json!({"scanner_samples":[]}),
            Some(&token),
        )
        .expect("diagnostics");
        if status != 200 || v["summary"].as_str().is_none() || v["terminal"].is_null() {
            eprintln!(
                "SELFTEST FAIL slice12 diagnostics: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // Test print with no receipt printer saved must report an
        // honest error status (never a fake success).
        let (status, v) = http_post(
            &base,
            "/pos/hardware/test-print",
            &serde_json::json!({}),
            Some(&token),
        )
        .expect("test print");
        if status != 200
            || v["status"].as_str() != Some("error")
            || v["detail"].as_str().is_none()
            || !v["printer"].is_null()
        {
            eprintln!(
                "SELFTEST FAIL slice12 test print (unconfigured): {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/pricing/levels", Some(&token)).expect("levels");
        let levels_text = v.to_string();
        if status != 200
            || !levels_text.contains("Retail")
            || !levels_text.contains("Gold")
            || !levels_text.contains("Platinum")
        {
            eprintln!(
                "SELFTEST FAIL slice12 price levels: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/pricing/rules", Some(&token)).expect("rules");
        if status != 200 || !v.is_array() {
            eprintln!(
                "SELFTEST FAIL slice12 pricing rules: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        if let Some(rule) = v.as_array().and_then(|a| a.first()).cloned() {
            let (status, v) = http_post(
                &base,
                "/pricing/rules",
                &serde_json::json!({"rules":[{
                    "id": rule["id"],
                    "calc_method": rule["calc_method"],
                    "calc_value": rule["calc_value"],
                    "min_margin_floor": rule["min_margin_floor"],
                }]}),
                Some(&token),
            )
            .expect("rule save same value");
            if status != 200 {
                eprintln!(
                    "SELFTEST FAIL slice12 rule save: {}",
                    edge_error(status, &v)
                );
                return 1;
            }
        }
        let (status, v) = http_get(&base, "/admin/backups", Some(&token)).expect("backups");
        if status != 200 || !v["backups"].is_array() {
            eprintln!(
                "SELFTEST FAIL slice12 backups list: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) =
            http_get(&base, "/admin/audit-logs?limit=5", Some(&token)).expect("audit");
        if status != 200 || !v.is_array() {
            eprintln!(
                "SELFTEST FAIL slice12 audit logs: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/pos/sync/state", Some(&token)).expect("sync");
        if status != 200 || v["pending_count"].is_null() {
            eprintln!(
                "SELFTEST FAIL slice12 sync state: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/pos/email/log?limit=5", Some(&token)).expect("email");
        if status != 200 || !v.is_array() {
            eprintln!(
                "SELFTEST FAIL slice12 email log: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        // MCP GUI config save/load round-trip on a temp config file,
        // preserving unrelated lines.
        let cfg = dir.join("slice12-config.toml");
        std::fs::write(&cfg, "nav = \"left\"\ntheme = \"Clean\"\n").expect("seed config");
        config_set_at(&cfg, "colorx_mcp", Some("/opt/demo/colorx-mcp")).expect("save colorx mcp");
        config_set_at(&cfg, "sansin_mcp", Some("/opt/demo/tint-mcp --stdio"))
            .expect("save sansin mcp");
        if config_get_at(&cfg, "colorx_mcp").as_deref() != Some("/opt/demo/colorx-mcp")
            || config_get_at(&cfg, "sansin_mcp").as_deref() != Some("/opt/demo/tint-mcp --stdio")
            || config_get_at(&cfg, "nav").as_deref() != Some("left")
            || config_get_at(&cfg, "theme").as_deref() != Some("Clean")
        {
            eprintln!("SELFTEST FAIL slice12 MCP config round-trip");
            return 1;
        }
        config_set_at(&cfg, "colorx_mcp", None).expect("clear colorx mcp");
        if config_get_at(&cfg, "colorx_mcp").is_some()
            || config_get_at(&cfg, "sansin_mcp").is_none()
        {
            eprintln!("SELFTEST FAIL slice12 MCP config clear");
            return 1;
        }
        eprintln!(
            "SELFTEST slice12 settings(users/hardware/pricing/backups/audit/sync/email)+mcp-config+firstrun(fresh setup, 409 second, staged restore) ok"
        );
    }
    // Slice 13: report table/CSV helpers + till closeout X/Z on
    // the disposable DB (open, X, cash-on-hand, close counted =
    // float since earlier sales predate the till, Z CSV, deposit,
    // closeouts list). Day-end/GL remain blocked on screenshots.
    {
        let v = serde_json::json!({"rows":[
            {"vendor":"Benjamin Moore","gross":{"amount":"8120.50","currency":"Cad"}},
            {"vendor":"Sansin, Inc.","gross":{"amount":"2210.00","currency":"Cad"}}]});
        let (headers, rows) = report_table(&v).expect("report table parse");
        let csv = table_to_csv(&headers, &rows);
        // serde_json objects iterate keys alphabetically.
        if headers != vec!["gross".to_string(), "vendor".to_string()]
            || rows[0][0] != "8120.50"
            || !csv.contains("2210.00,\"Sansin, Inc.\"")
        {
            eprintln!("SELFTEST FAIL slice13 report table/csv: {csv}");
            return 1;
        }
        if report_table(&serde_json::json!({"total": 3})).is_some() {
            eprintln!("SELFTEST FAIL slice13 non-table detected as table");
            return 1;
        }
        let (status, v) = http_get(&base, "/pos/tills/current", Some(&token)).expect("current");
        if status != 200 {
            eprintln!(
                "SELFTEST FAIL slice13 current till: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/pos/tills/open",
            &serde_json::json!({"cashier_id":"00000000-0000-0000-0000-000000000000",
                "opening_float":{"amount":"150.00","currency":"Cad"}}),
            Some(&token),
        )
        .expect("open till");
        let till_id = v["id"].as_str().unwrap_or("").to_string();
        if (status != 200 && status != 201) || till_id.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice13 open till: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/pos/tills/{till_id}/x-report"),
            Some(&token),
        )
        .expect("x report");
        if status != 200 || v.is_null() {
            eprintln!("SELFTEST FAIL slice13 x-report: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/pos/tills/{till_id}/x-report?format=csv"),
            Some(&token),
        )
        .expect("x csv");
        if status != 200 || !v["raw"].as_str().unwrap_or("").contains(',') {
            eprintln!("SELFTEST FAIL slice13 x csv: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_post(
            &base,
            &format!("/pos/tills/{till_id}/close"),
            &serde_json::json!({"counted_cash":{"amount":"150.00","currency":"Cad"},
                "retained_float":{"amount":"150.00","currency":"Cad"},
                "notes":"selftest close"}),
            Some(&token),
        )
        .expect("close till");
        if status != 200 || v["expected_cash"].is_null() || v["over_short"].is_null() {
            eprintln!(
                "SELFTEST FAIL slice13 close till: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/pos/tills/{till_id}/closeout?format=csv"),
            Some(&token),
        )
        .expect("z csv");
        if status != 200
            || !v["raw"]
                .as_str()
                .unwrap_or("")
                .contains("metric,expected_cash")
        {
            eprintln!("SELFTEST FAIL slice13 z csv: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/pos/tills/{till_id}/deposit-report"),
            Some(&token),
        )
        .expect("deposit");
        if status != 200 || v.is_null() {
            eprintln!("SELFTEST FAIL slice13 deposit: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) =
            http_get(&base, "/pos/tills/closeouts?limit=5", Some(&token)).expect("closeouts");
        if status != 200 || v.as_array().map(|a| a.is_empty()).unwrap_or(true) {
            eprintln!(
                "SELFTEST FAIL slice13 closeouts list: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        eprintln!("SELFTEST slice13 report-table+csv+till-open/x/z-close/deposit/closeouts ok");
    }

    // Slice 14: partial receive (backorder stays), balances,
    // reorder point save/list, history, product record.
    {
        let (status, po) = http_post(
            &base,
            "/purchasing/orders",
            &serde_json::json!({"vendor_id":"Benjamin Moore","lines":[
                {"product_id":product_id,"qty":"3","uom":"gal","unit_cost":"50.00"}]}),
            Some(&token),
        )
        .expect("po14");
        let po14 = po["id"].as_str().unwrap_or("").to_string();
        let line14 = po["lines"][0]["id"].clone();
        if (status != 200 && status != 201) || po14.is_empty() {
            eprintln!("SELFTEST FAIL slice14 po: {}", edge_error(status, &po));
            return 1;
        }
        let (status, v) = http_post(
            &base,
            &format!("/purchasing/orders/{po14}/receive"),
            &serde_json::json!({"lines":[{"line_id":line14,"product_id":product_id,"qty":"1"}]}),
            Some(&token),
        )
        .expect("partial receive");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice14 partial receive: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/purchasing/orders", Some(&token)).expect("orders14");
        let orders = v["purchase_orders"]
            .as_array()
            .cloned()
            .or_else(|| v.as_array().cloned())
            .unwrap_or_default();
        let row = orders
            .iter()
            .find(|r| r["id"].as_str() == Some(&po14))
            .cloned();
        let received = row
            .as_ref()
            .map(|r| cell_text(&r["lines"][0]["received_qty"]))
            .unwrap_or_default();
        if status != 200 || received.parse::<f64>().ok() != Some(1.0) {
            eprintln!("SELFTEST FAIL slice14 backorder received_qty={received}");
            return 1;
        }
        let (status, v) = http_post(
            &base,
            &format!("/purchasing/orders/{po14}/receive"),
            &serde_json::json!({"lines":[{"line_id":line14,"product_id":product_id,"qty":"2"}]}),
            Some(&token),
        )
        .expect("receive rest");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice14 receive rest: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/inventory/balances", Some(&token)).expect("balances");
        if status != 200
            || !v
                .as_array()
                .map(|a| {
                    a.iter()
                        .any(|r| r["product_id"].as_str() == Some(product_id.as_str()))
                })
                .unwrap_or(false)
        {
            eprintln!("SELFTEST FAIL slice14 balances: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/inventory/reorder-points",
            &serde_json::json!({"product_id":product_id,"min_qty":"2","max_qty":"12","reorder_qty":"6"}),
            Some(&token),
        )
        .expect("reorder save");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice14 reorder save: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) =
            http_get(&base, "/inventory/reorder-points", Some(&token)).expect("reorder list");
        if status != 200
            || !v
                .as_array()
                .map(|a| {
                    a.iter().any(|r| {
                        r["product_id"].as_str() == Some(product_id.as_str())
                            && cell_text(&r["min_qty"]).parse::<f64>().ok() == Some(2.0)
                    })
                })
                .unwrap_or(false)
        {
            eprintln!(
                "SELFTEST FAIL slice14 reorder list: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/inventory/history?product_id={product_id}"),
            Some(&token),
        )
        .expect("history");
        if status != 200
            || v["movements"]
                .as_array()
                .map(|a| a.is_empty())
                .unwrap_or(true)
        {
            eprintln!("SELFTEST FAIL slice14 history: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/pos/inventory/products/{product_id}"),
            Some(&token),
        )
        .expect("product get");
        if status != 200 || v["id"].as_str() != Some(product_id.as_str()) {
            eprintln!(
                "SELFTEST FAIL slice14 product get: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        eprintln!("SELFTEST slice14 partial-receive+balances+reorder+history+product ok");
    }

    // Slice 15: swatch parse, base-vendor matching (32/48 never
    // crossed), tint formula history list endpoint.
    {
        if parse_rgb_hex("#F2EFE6").is_none()
            || parse_rgb_hex("F2EFE6").is_none()
            || parse_rgb_hex("").is_some()
            || parse_rgb_hex("#XYZXYZ").is_some()
            || !base_vendor_matches("Sansin", "Sansin")
            || base_vendor_matches("Sansin", "Benjamin Moore")
            || !base_vendor_matches("Benjamin Moore · Gennex", "Benjamin Moore")
            || base_vendor_matches("Benjamin Moore · Gennex", "Sansin")
            || base_vendor_matches("Unknown", "Benjamin Moore")
        {
            eprintln!("SELFTEST FAIL slice15 swatch/base-vendor helpers");
            return 1;
        }
        let (status, v) =
            http_get(&base, "/pos/tinting/formulas?query=OC", Some(&token)).expect("formulas list");
        if status != 200 || v.as_array().is_none() {
            eprintln!(
                "SELFTEST FAIL slice15 formulas list: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        eprintln!("SELFTEST slice15 swatch+base-match(32/48)+colour-history-list ok");
    }

    // Slice 17 contractor: multi-contacts CRUD + primary demotion,
    // CRM note, statement email queue honesty, CCP charge capture query.
    {
        let (status, c1) = http_post(&base, &format!("/pos/customers/{cust_id}/contacts"),
            &serde_json::json!({"name":"Ada Estimator","role":"estimator","email":"ada@example.invalid","phone":"555-1","is_primary":true}),
            Some(&token)).expect("contact1");
        let c1_id = c1["id"].as_str().unwrap_or("").to_string();
        if (status != 200 && status != 201) || c1_id.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice17 contact create: {}",
                edge_error(status, &c1)
            );
            return 1;
        }
        let (status, c2) = http_post(&base, &format!("/pos/customers/{cust_id}/contacts"),
            &serde_json::json!({"name":"Pat Payable","role":"AP","email":"ap@example.invalid","phone":"","is_primary":true}),
            Some(&token)).expect("contact2");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice17 contact2: {}",
                edge_error(status, &c2)
            );
            return 1;
        }
        let c2_id = c2["id"].as_str().unwrap_or("").to_string();
        let (status, list) = http_get(
            &base,
            &format!("/pos/customers/{cust_id}/contacts"),
            Some(&token),
        )
        .expect("contacts list");
        let rows = list.as_array().cloned().unwrap_or_default();
        let primaries = rows
            .iter()
            .filter(|r| r["is_primary"].as_bool() == Some(true))
            .count();
        if status != 200
            || rows.len() != 2
            || primaries != 1
            || rows[0]["id"].as_str() != Some(c2_id.as_str())
        {
            eprintln!("SELFTEST FAIL slice17 contacts list/primary: {list}");
            return 1;
        }
        let (status, bad) = http_post(
            &base,
            &format!("/pos/customers/{cust_id}/contacts"),
            &serde_json::json!({"name":"Bad","email":"no-at"}),
            Some(&token),
        )
        .expect("contact bad");
        if status == 200 || status == 201 {
            eprintln!("SELFTEST FAIL slice17 bad email accepted: {bad}");
            return 1;
        }
        let (status, upd) = http_post(&base, &format!("/pos/customers/contacts/{c1_id}/update"),
            &serde_json::json!({"name":"Ada Estimator","role":"lead estimator","email":"ada@example.invalid","phone":"555-2","is_primary":false}),
            Some(&token)).expect("contact update");
        if (status != 200 && status != 201) || upd["role"].as_str() != Some("lead estimator") {
            eprintln!(
                "SELFTEST FAIL slice17 contact update: {}",
                edge_error(status, &upd)
            );
            return 1;
        }
        let (status, note) = http_post(&base, "/crm/activities",
            &serde_json::json!({"customer_id":cust_id,"activity_type":"note","subject":"Sale note","notes":"Cloud White eggshell","created_by":null,"due_at":null}),
            Some(&token)).expect("crm note");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice17 crm note: {}",
                edge_error(status, &note)
            );
            return 1;
        }
        // Statement email: refused before batch (honest), then
        // charge-enable + run batch + queues (no SMTP in selftest).
        let (status, mail) = http_post(&base, "/pos/email/queue",
            &serde_json::json!({"recipient":"ap@example.invalid","subject":"Statement 2026-12","body":"attached",
                "customer_id":cust_id,"transaction_id":null,"attachment_type":"statement","attachment_ref":"2026-12"}),
            Some(&token)).expect("statement email pre-batch");
        if status == 200 || status == 201 {
            eprintln!("SELFTEST FAIL slice17 statement email pre-batch accepted: {mail}");
            return 1;
        }
        let (status, upd) = http_post(&base, &format!("/pos/customers/{cust_id}"),
            &serde_json::json!({"company_name":"Selftest Painters","customer_type":"contractor",
                "email":"crew@example.invalid","payment_terms":"NET30","charge_enabled":true,"credit_limit":"5000"}),
            Some(&token)).expect("charge enable");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice17 charge enable: {}",
                edge_error(status, &upd)
            );
            return 1;
        }
        let (status, run) = http_post(
            &base,
            "/ar/statements/run",
            &serde_json::json!({"period":"2026-12"}),
            Some(&token),
        )
        .expect("statement run");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice17 statement run: {}",
                edge_error(status, &run)
            );
            return 1;
        }
        let (status, mail) = http_post(&base, "/pos/email/queue",
            &serde_json::json!({"recipient":"ap@example.invalid","subject":"Statement 2026-12","body":"attached",
                "customer_id":cust_id,"transaction_id":null,"attachment_type":"statement","attachment_ref":"2026-12"}),
            Some(&token)).expect("statement email");
        if (status != 200 && status != 201) || mail["status"].as_str() == Some("sent") {
            eprintln!(
                "SELFTEST FAIL slice17 statement email honesty: {}",
                edge_error(status, &mail)
            );
            return 1;
        }
        // CCP capture query shape: seed a charge payment on the sale
        // in the disposable DB, count it the way ccp_capture does.
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db ccp");
            conn.execute("INSERT INTO payments (id,transaction_id,tender,amount,reference,created_at) VALUES (?1,?2,'charge_account','112.00','selftest',datetime('now'))",
                rusqlite::params![uuid::Uuid::now_v7().to_string(), tx_id]).expect("seed charge payment");
            let n: i64 = conn.query_row(
                "SELECT COUNT(*) FROM payments p JOIN transactions t ON t.id=p.transaction_id WHERE p.tender='charge_account'",
                [], |r| r.get(0)).expect("ccp count");
            if n != 1 {
                eprintln!("SELFTEST FAIL slice17 ccp capture count {n}");
                return 1;
            }
        }
        let (status, del) = http_post(
            &base,
            &format!("/pos/customers/contacts/{c2_id}/delete"),
            &serde_json::json!({}),
            Some(&token),
        )
        .expect("contact delete");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice17 contact delete: {}",
                edge_error(status, &del)
            );
            return 1;
        }
        eprintln!(
            "SELFTEST slice17 contacts+primary+crm-note+statement-email-queued+ccp-capture ok"
        );
    }

    // Slice 18: suggested orders, min/max, vendors, cycle count.
    {
        let (status, v) = http_post(&base, "/inventory/reorder-points",
            &serde_json::json!({"product_id":product_id,"min_qty":"9999","max_qty":"10000","reorder_qty":"5"}),
            Some(&token)).expect("reorder18");
        if status != 200 && status != 201 {
            eprintln!("SELFTEST FAIL slice18 reorder: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/purchasing/replenishment/suggest",
            &serde_json::json!({"days":30,"lead_time_days":7}),
            Some(&token),
        )
        .expect("suggest18");
        let found = v
            .as_array()
            .map(|gs| {
                gs.iter().any(|g| {
                    g["lines"]
                        .as_array()
                        .map(|ls| {
                            ls.iter()
                                .any(|l| l["product_id"].as_str() == Some(product_id.as_str()))
                        })
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if status != 200 || !found {
            eprintln!("SELFTEST FAIL slice18 suggest: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) =
            http_get(&base, "/inventory/min-max-levels", Some(&token)).expect("minmax18");
        if status != 200
            || !v
                .as_array()
                .map(|a| a.iter().any(|r| r["needs_reorder"].as_bool() == Some(true)))
                .unwrap_or(false)
        {
            eprintln!("SELFTEST FAIL slice18 minmax: {}", edge_error(status, &v));
            return 1;
        }
        // Restore sane reorder point.
        let _ = http_post(
            &base,
            "/inventory/reorder-points",
            &serde_json::json!({"product_id":product_id,"min_qty":"2","max_qty":"12","reorder_qty":"6"}),
            Some(&token),
        );
        let (status, v) = http_post(&base, "/vendors",
            &serde_json::json!({"name":"Selftest Vendor 18","display_name":null,"contact_name":"Sam","email":"sam@example.invalid","phone":"555-0100","edi_enabled":null}),
            Some(&token)).expect("vendor18 create");
        let vendor_id = v["id"].as_str().unwrap_or("").to_string();
        if (status != 200 && status != 201) || vendor_id.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice18 vendor create: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(&base, &format!("/vendors/{vendor_id}"),
            &serde_json::json!({"display_name":null,"contact_name":"Sam Updated","email":null,"phone":null,"edi_enabled":null}),
            Some(&token)).expect("vendor18 update");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice18 vendor update: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(&base, "/vendors", Some(&token)).expect("vendors18");
        if status != 200
            || !v
                .as_array()
                .map(|a| {
                    a.iter()
                        .any(|r| r["name"].as_str() == Some("Selftest Vendor 18"))
                })
                .unwrap_or(false)
        {
            eprintln!(
                "SELFTEST FAIL slice18 vendor list: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_post(
            &base,
            "/inventory/counts",
            &serde_json::json!({"name":"Selftest cycle count"}),
            Some(&token),
        )
        .expect("count18 start");
        let count_id = v["id"].as_str().unwrap_or("").to_string();
        if (status != 200 && status != 201) || count_id.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice18 count start: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let snapshot = v["snapshot_lines"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|l| l["product_id"].as_str() == Some(product_id.as_str()))
            })
            .map(|l| cell_text(&l["snapshot_qty"]))
            .unwrap_or_else(|| "0".into());
        let (status, v) = http_post(
            &base,
            &format!("/inventory/counts/{count_id}/scan"),
            &serde_json::json!({"product_id":product_id,"counted_qty":snapshot}),
            Some(&token),
        )
        .expect("count18 scan");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice18 count scan: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, v) = http_get(
            &base,
            &format!("/inventory/counts/{count_id}/variance"),
            Some(&token),
        )
        .expect("count18 variance");
        if status != 200 || v["summary"]["counted_lines"].as_i64().unwrap_or(0) < 1 {
            eprintln!("SELFTEST FAIL slice18 variance: {}", edge_error(status, &v));
            return 1;
        }
        let (status, v) = http_post(
            &base,
            &format!("/inventory/counts/{count_id}/reconcile"),
            &serde_json::json!({}),
            Some(&token),
        )
        .expect("count18 reconcile");
        if (status != 200 && status != 201) || v["status"].as_str() != Some("reconciled") {
            eprintln!(
                "SELFTEST FAIL slice18 reconcile: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        eprintln!("SELFTEST slice18 suggested+minmax+vendors+cycle-count ok");
    }

    // Slice 19: price import + labels + EDI. Pure checks first,
    // then a disposable-DB edge round-trip (import repricing with
    // avg_cost preserved, 850 stage local-only, CSV 810 intake,
    // documents/three-way/transport, catalog parse).
    {
        use crate::screens::price_ops::{
            build_import_preview, expand_home_path, label_queue_zpl, parse_csv_text,
            parse_price_cents, url_encode, LabelQueueRow,
        };
        let csv = parse_csv_text("a,\"b, c\",\"d\"\"e\"\r\n1,2,3\n").expect("csv19");
        if csv.len() != 2 || csv[0][1] != "b, c" || csv[0][2] != "d\"e" {
            eprintln!("SELFTEST FAIL slice19 csv parse: {csv:?}");
            return 1;
        }
        if parse_price_cents("$1,234.565") != Ok(Some(123457))
            || parse_price_cents("") != Ok(None)
            || !parse_price_cents("-1").is_err()
            || !parse_price_cents("K7931X-001").is_err()
        {
            eprintln!("SELFTEST FAIL slice19 price parse");
            return 1;
        }
        if expand_home_path("~/x.csv", "/home/demo") != "/home/demo/x.csv"
            || url_encode("Benjamin Moore") != "Benjamin%20Moore"
        {
            eprintln!("SELFTEST FAIL slice19 path/url helpers");
            return 1;
        }
        let catalog = vec![
            ("A-1".to_string(), "Alpha".to_string(), 1000, 500),
            ("B-1".to_string(), "Beta".to_string(), 2000, 900),
        ];
        let preview = build_import_preview(
            "SKU,Product Name,List Price,Dealer,UPC\n\
             A-1,Alpha,11.00,5.50,111\n\
             B-1,Beta,20.00,9.00,222\n\
             C-1,Gamma,3.00,1.00,\n\
             C-1,Gamma again,3.00,1.00,\n\
             D-1,,x,1.00,\n",
            &catalog,
        )
        .expect("preview19");
        let statuses: Vec<&str> = preview.iter().map(|r| r.status.as_str()).collect();
        if statuses != ["update", "unchanged", "new", "duplicate", "error"]
            || preview[0].old_list_cents != Some(1000)
            || preview[0].new_list_cents != Some(1100)
            || preview[0].new_cost_cents != Some(550)
        {
            eprintln!("SELFTEST FAIL slice19 preview classify: {statuses:?}");
            return 1;
        }
        let queue = vec![
            LabelQueueRow {
                sku: "A-1".into(),
                name: "Bad ^XA Name ~x".into(),
                upc: "012345678905".into(),
                list_cents: 10499,
                copies: "2".into(),
            },
            LabelQueueRow {
                sku: "B-1".into(),
                name: "Beta".into(),
                upc: String::new(),
                list_cents: 2000,
                copies: "1".into(),
            },
        ];
        let zpl = label_queue_zpl(&queue).expect("zpl19");
        // Framing: exactly one ^XA..^XZ per tag; user ^/~ stripped
        // so the hostile name cannot inject a fourth label.
        if zpl.matches("^XA").count() != 3
            || zpl.matches("^XZ").count() != 3
            || !zpl.contains("$104.99")
            || !zpl.contains("^FD012345678905^FS")
            || !zpl.contains("^FDB-1^FS")
            || zpl.contains("Bad ^XA")
        {
            eprintln!("SELFTEST FAIL slice19 zpl framing/strip:\n{zpl}");
            return 1;
        }
        if queue[1].barcode().1 != "SKU (no UPC on item)" {
            eprintln!("SELFTEST FAIL slice19 barcode source label");
            return 1;
        }

        // Edge round-trip on the disposable DB.
        let (status, v) = http_post(
            &base,
            "/pos/inventory/import",
            &serde_json::json!({"refresh_type_uom": false, "rows": [
                {"row": 2, "sku": "SELFTEST-1", "name": "Selftest Gallon",
                 "list_price": "110.00", "net_price": "55.00"},
                {"row": 3, "sku": "SELFTEST-2", "name": "Selftest Quart",
                 "list_price": "40.00", "net_price": "18.00", "size": "004"},
                {"row": 4, "sku": "SELFTEST-2", "name": "dup",
                 "list_price": "40.00", "net_price": "18.00"}
            ]}),
            Some(&token),
        )
        .expect("import19");
        if status != 200
            || v["created"].as_u64() != Some(1)
            || v["updated"].as_u64() != Some(1)
            || v["failed"].as_u64() != Some(1)
        {
            eprintln!("SELFTEST FAIL slice19 import: {}", edge_error(status, &v));
            return 1;
        }
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db 19");
            let (list, std_cost, avg): (String, String, String) = conn
                .query_row(
                    "SELECT list_price, standard_cost, avg_cost FROM products WHERE sku='SELFTEST-1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .expect("read repriced");
            // avg_cost preserved at the seeded 50, NOT moved to 55.
            if parse_cents(&list) != 11000
                || parse_cents(&std_cost) != 5500
                || parse_cents(&avg) != 5000
            {
                eprintln!(
                    "SELFTEST FAIL slice19 avg preserved: list={list} std={std_cost} avg={avg}"
                );
                return 1;
            }
            let avg2: String = conn
                .query_row(
                    "SELECT avg_cost FROM products WHERE sku='SELFTEST-2'",
                    [],
                    |r| r.get(0),
                )
                .expect("read created");
            if parse_cents(&avg2) != 1800 {
                eprintln!("SELFTEST FAIL slice19 create seeds avg=net: {avg2}");
                return 1;
            }
        }
        let (status, po) = http_post(
            &base,
            "/purchasing/orders",
            &serde_json::json!({"vendor_id": "Selftest Vendor 19", "lines": [
                {"product_id": product_id, "qty": "2", "uom": "gal", "unit_cost": "55.00"}
            ]}),
            Some(&token),
        )
        .expect("po19");
        let po_id = po["id"].as_str().unwrap_or("").to_string();
        let po_number = po["po_number"].as_str().unwrap_or("").to_string();
        if (status != 200 && status != 201) || po_id.is_empty() || po_number.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice19 PO create: {}",
                edge_error(status, &po)
            );
            return 1;
        }
        let (status, sent) = http_post(
            &base,
            &format!("/edi/purchase-orders/{po_id}/send"),
            &serde_json::json!({"out_dir": null}),
            Some(&token),
        )
        .expect("edi send19");
        if status != 200
            || !sent["written_to"].is_null()
            || !sent["x12_850"].as_str().unwrap_or("").contains(&po_number)
        {
            eprintln!(
                "SELFTEST FAIL slice19 850 stage: {}",
                edge_error(status, &sent)
            );
            return 1;
        }
        let intake_csv = format!(
            "doc_type,doc_number,po_number,date,line_no,vendor_sku,qty,uom,unit_price\n\
             810,INV-19,{po_number},2026-12-25,1,SELFTEST-1,2,GAL,55.00\n"
        );
        let (status, intake) = http_post(
            &base,
            "/edi/intake",
            &serde_json::json!({"doc_type": "csv", "raw_text": intake_csv,
                "vendor_id": "Selftest Vendor 19", "related_po_id": po_id}),
            Some(&token),
        )
        .expect("edi intake19");
        if status != 200 || intake["parsed"].as_bool() != Some(true) {
            eprintln!(
                "SELFTEST FAIL slice19 intake: {}",
                edge_error(status, &intake)
            );
            return 1;
        }
        let (status, docs) = http_get(
            &base,
            &format!("/edi/documents?po_id={po_id}"),
            Some(&token),
        )
        .expect("edi docs19");
        if status != 200 || docs.as_array().map(|a| a.len()).unwrap_or(0) < 2 {
            eprintln!(
                "SELFTEST FAIL slice19 documents: {}",
                edge_error(status, &docs)
            );
            return 1;
        }
        let (status, match_report) = http_get(
            &base,
            &format!("/edi/three-way-match?po_id={po_id}"),
            Some(&token),
        )
        .expect("edi match19");
        if status != 200 {
            eprintln!(
                "SELFTEST FAIL slice19 three-way: {}",
                edge_error(status, &match_report)
            );
            return 1;
        }
        let (status, transport) = http_get(
            &base,
            &format!(
                "/edi/transport?vendor_id={}",
                url_encode("Selftest Vendor 19")
            ),
            Some(&token),
        )
        .expect("edi transport19");
        if status != 200 || !transport.is_array() {
            eprintln!(
                "SELFTEST FAIL slice19 transport: {}",
                edge_error(status, &transport)
            );
            return 1;
        }
        let (status, catalog) = http_post(
            &base,
            "/edi/catalog/import",
            &serde_json::json!({"vendor_id": "Selftest Vendor 19",
                "csv_text": "vendor_sku,description,cost,list_price,uom,barcode\nSELFTEST-1,Selftest Gallon,55.00,110.00,GAL,\nBAD,,x,1.00,EA,\n"}),
            Some(&token),
        )
        .expect("edi catalog19");
        if status != 200 || catalog["imported"].as_u64() != Some(1) {
            eprintln!(
                "SELFTEST FAIL slice19 catalog: {}",
                edge_error(status, &catalog)
            );
            return 1;
        }
        eprintln!("SELFTEST slice19 price-import+labels+edi ok");
    }

    // Slice 20: F3 Misc line sale, salesperson_id in body,
    // order-type routing, AR balance/overdue on seed data,
    // cash denominations.
    {
        // Pure helpers first.
        if till_primary_action(0, false) != "sale"
            || till_primary_action(1, false) != "quote"
            || till_primary_action(2, false) != "hold"
            || till_primary_action(1, true) != "return"
            || ORDER_TYPES != ["Sale", "Quote", "Hold"]
            || misc_entry(" Delivery ", "2", "25.00") != Ok(("Delivery".to_string(), 2, 2500))
            || misc_entry("", "1", "5.00").is_ok()
            || misc_entry("x", "0", "5.00").is_ok()
            || misc_entry("x", "1", "0").is_ok()
            || misc_entry("x", "1.5", "5.00").is_ok()
            || date_days("1970-01-01") != Some(0)
            || date_days("2026-12-25").map(|d| d - date_days("2026-11-24").unwrap()) != Some(31)
        {
            eprintln!("SELFTEST FAIL slice20 pure helpers");
            return 1;
        }
        // Seed MISC item + salesperson + AR + addresses in the
        // disposable DB (never a real store DB).
        let misc_id = uuid::Uuid::now_v7().to_string();
        let rep_id = uuid::Uuid::now_v7().to_string();
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db 20");
            conn.execute(
                "INSERT INTO products (id, org_id, sku, name, department_id, product_type, \
                 base_uom, list_price, standard_cost, avg_cost, tax_class_id, is_active) \
                 VALUES (?1, ?2, 'MISC', 'Miscellaneous', ?3, 'service', 'Each', \
                 '0.0000', '0.0000', '0.0000', ?4, 1)",
                rusqlite::params![
                    misc_id,
                    org_id,
                    uuid::Uuid::now_v7().to_string(),
                    uuid::Uuid::now_v7().to_string()
                ],
            )
            .expect("seed MISC");
            conn.execute(
                "INSERT INTO salespeople (id, org_id, display_name, commission_rate_pct, active, created_at) \
                 VALUES (?1, ?2, 'Selftest Rep', '5', 1, '2026-12-25T00:00:00Z')",
                rusqlite::params![rep_id, org_id],
            )
            .expect("seed salesperson");
            // AR: old charge $200 (due 2026-01-01, overdue),
            // recent charge $50 (due 2099), payment -$80 allocated
            // to the old charge, credit memo -$20 (FIFO oldest).
            // Balance $150, overdue open $100, 2 open charges.
            let old_charge = uuid::Uuid::now_v7().to_string();
            let pay_id = uuid::Uuid::now_v7().to_string();
            for (id, kind, amount, due) in [
                (old_charge.clone(), "charge", "200.0000", Some("2026-01-01")),
                (
                    uuid::Uuid::now_v7().to_string(),
                    "charge",
                    "50.0000",
                    Some("2099-01-01"),
                ),
                (pay_id.clone(), "payment", "-80.0000", None),
                (
                    uuid::Uuid::now_v7().to_string(),
                    "credit_memo",
                    "-20.0000",
                    None,
                ),
            ] {
                conn.execute(
                    "INSERT INTO ar_ledger (id, org_id, store_id, customer_id, entry_type, \
                     reference_type, reference_id, amount, due_date, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, 'selftest', ?1, ?6, ?7, '2026-12-25T00:00:00Z')",
                    rusqlite::params![id, org_id, store_id, cust_id, kind, amount, due],
                )
                .expect("seed ar");
            }
            conn.execute(
                "INSERT INTO ar_allocations (id, payment_entry_id, charge_entry_id, allocated_amount, created_at) \
                 VALUES (?1, ?2, ?3, '80.0000', '2026-12-25T00:00:00Z')",
                rusqlite::params![uuid::Uuid::now_v7().to_string(), pay_id, old_charge],
            )
            .expect("seed allocation");
            conn.execute(
                "UPDATE customers SET address_line1='1 Main St', city='Vancouver', \
                 province='BC', postal_code='V6B 1A1', ship_to_name='Site Gate', \
                 ship_to_address_line1='9 Dock Way', ship_to_city='Burnaby', \
                 ship_to_province='BC', ship_to_postal_code='V5A 1A1' WHERE id=?1",
                rusqlite::params![cust_id],
            )
            .expect("seed addresses");
            conn.execute(
                "UPDATE customer_jobs SET site_address_json=?1 WHERE customer_id=?2",
                rusqlite::params![
                    r#"{"address_line1":"12 Site Rd","city":"Vancouver","province":"BC","postal_code":"V6B 1A1"}"#,
                    cust_id
                ],
            )
            .expect("seed job address");
        }
        // Loaders against the seed DB (read-only paths the GUI uses).
        let db_str = db.to_string_lossy().to_string();
        let reps = load_salespeople(&db_str);
        if reps.len() != 1 || reps[0].0 != rep_id || reps[0].1 != "Selftest Rep" {
            eprintln!("SELFTEST FAIL slice20 salespeople load: {reps:?}");
            return 1;
        }
        match load_customer_ar(&db_str, &cust_id) {
            Some((15000, 10000, 2)) => {}
            other => {
                eprintln!("SELFTEST FAIL slice20 AR balance/overdue: {other:?}");
                return 1;
            }
        }
        let (products20, customers20, ..) = load_db(&db_str);
        if misc_product_index(&products20).map(|i| products20[i].sku.as_str()) != Some("MISC")
            || customers20.iter().find(|c| c.id == cust_id).map(|c| {
                (
                    c.address.as_str(),
                    c.ship_address.as_str(),
                    c.ship_city.as_str(),
                )
            }) != Some(("1 Main St", "9 Dock Way", "Burnaby"))
        {
            eprintln!("SELFTEST FAIL slice20 MISC/ship-to load");
            return 1;
        }
        // Misc line sale with salesperson: 2 x $25 misc, cash
        // $60. Retail level, BC tax 12% on $50 = $6, grand $56,
        // change $4. Body shape is sale_body's (entered price as
        // list, description entered, salesperson_id set).
        let misc_body = serde_json::json!({
            "customer_id": cust_id,
            "job_id": null,
            "price_level_id": null,
            "job_name": null,
            "salesperson_id": rep_id,
            "lines": [{
                "product_id": misc_id,
                "sku": "MISC",
                "description": "Delivery charge (selftest)",
                "qty": "2",
                "uom": "Each",
                "unit_price": {"amount": "25.00", "currency": "Cad"},
                "unit_cost": {"amount": "0.00", "currency": "Cad"},
                "list_unit_price": null,
                "manual_discount_pct": null,
                "prompt_answers": []
            }],
            "tenders": [{
                "kind": "Cash",
                "amount": {"amount": "60.00", "currency": "Cad"},
                "reference": null
            }],
            "po_number": null,
            "signature": null,
            "fulfilment_mode": null,
            "required_by": null,
            "ship_to": null,
            "discount_card_number": null
        });
        if misc_body["salesperson_id"].as_str() != Some(rep_id.as_str()) {
            eprintln!("SELFTEST FAIL slice20 salesperson_id in body");
            return 1;
        }
        let (status, prev) = http_post(&base, "/pos/carts/price-preview", &misc_body, Some(&token))
            .expect("misc preview");
        if status != 200
            || money_cents(&prev["subtotal"]) != 5000
            || money_cents(&prev["tax_total"]) != 600
            || money_cents(&prev["grand_total"]) != 5600
        {
            eprintln!(
                "SELFTEST FAIL slice20 misc preview sub={} tax={} grand={} {}",
                prev["subtotal"],
                prev["tax_total"],
                prev["grand_total"],
                edge_error(status, &prev)
            );
            return 1;
        }
        let (status, sale20) =
            http_post(&base, "/pos/transactions", &misc_body, Some(&token)).expect("misc sale");
        if status != 200 && status != 201 {
            eprintln!(
                "SELFTEST FAIL slice20 misc sale: {}",
                edge_error(status, &sale20)
            );
            return 1;
        }
        if money_cents(&sale20["grand_total"]) != 5600 || money_cents(&sale20["change_due"]) != 400
        {
            eprintln!(
                "SELFTEST FAIL slice20 misc totals grand={} change={}",
                sale20["grand_total"], sale20["change_due"]
            );
            return 1;
        }
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db 20 verify");
            let (rep_on_tx, desc, tax): (Option<String>, String, String) = conn
                .query_row(
                    "SELECT t.salesperson_id, tl.description, tl.tax_amount \
                     FROM transactions t JOIN transaction_lines tl ON tl.transaction_id = t.id \
                     WHERE t.id = ?1",
                    rusqlite::params![sale20["transaction_id"].as_str().unwrap_or("")],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .expect("read misc tx");
            if rep_on_tx.as_deref() != Some(rep_id.as_str())
                || desc != "Delivery charge (selftest)"
                || parse_cents(&tax) != 600
            {
                eprintln!("SELFTEST FAIL slice20 misc tx rep={rep_on_tx:?} desc={desc} tax={tax}");
                return 1;
            }
        }
        // Order-type routing endpoints with the same body shape:
        // Quote and Hold both accept salesperson + misc line.
        let mut no_tender = misc_body.clone();
        no_tender["tenders"] = serde_json::json!([]);
        let (status, quote20) =
            http_post(&base, "/pos/quotes", &no_tender, Some(&token)).expect("misc quote");
        if (status != 200 && status != 201) || quote20["transaction_id"].as_str().is_none() {
            eprintln!(
                "SELFTEST FAIL slice20 quote route: {}",
                edge_error(status, &quote20)
            );
            return 1;
        }
        let (status, hold20) =
            http_post(&base, "/pos/holds", &no_tender, Some(&token)).expect("misc hold");
        if (status != 200 && status != 201) || hold20["hold_id"].as_str().is_none() {
            eprintln!(
                "SELFTEST FAIL slice20 hold route: {}",
                edge_error(status, &hold20)
            );
            return 1;
        }
        // Draft round-trip keeps misc + salesperson + order type.
        let draft20 = DraftTicket {
            version: 1,
            saved_unix: 2,
            lines: vec![DraftLine {
                product_id: misc_id.clone(),
                sku: "MISC".into(),
                qty: 2,
                note: Some("Miscellaneous".into()),
                misc_desc: Some("Delivery charge (selftest)".into()),
                misc_unit_cents: Some(2500),
                disc_unit_cents: None,
                disc_pct_x100: None,
                disc_reason: None,
                uom: None,
            }],
            customer_id: Some(cust_id.clone()),
            customer_label: "Selftest Painters".into(),
            price_level: 0,
            job_name: String::new(),
            po_number: String::new(),
            tender_kind: 0,
            cash_text: "60.00".into(),
            tender2_kind: 1,
            tender2_text: String::new(),
            salesperson_id: Some(rep_id.clone()),
            order_type: 1,
            job_id: None,
        };
        let draft20_file = dir.join("ticket-draft-selftest20.json");
        save_draft_to(&draft20_file, &draft20).expect("save draft20");
        let back20 = load_draft_from(&draft20_file).expect("load draft20");
        if back20.lines[0].misc_desc.as_deref() != Some("Delivery charge (selftest)")
            || back20.lines[0].misc_unit_cents != Some(2500)
            || back20.salesperson_id.as_deref() != Some(rep_id.as_str())
            || back20.order_type != 1
        {
            eprintln!("SELFTEST FAIL slice20 draft round-trip");
            return 1;
        }
        eprintln!("SELFTEST slice20 misc+salesperson+order-type+AR+map ok");
    }

    // Slice 21: per-line discount/override (manual price is
    // final, reason + approver recorded), below-cost PIN gate,
    // contract + job pricing at preview, draft keeps discount.
    {
        // Pure helpers: exact integer percent math.
        if parse_pct_x100("10") != Some(1000)
            || parse_pct_x100("12.5") != Some(1250)
            || parse_pct_x100("12.555") != Some(1256)
            || parse_pct_x100("abc").is_some()
            || discounted_unit_cents(10000, 1000) != 9000
            || discounted_unit_cents(9999, 1250) != 8749
            || pct_x100_from_prices(10000, 9000) != 1000
            || discount_entry(0, "10", "", "damaged can", 10000)
                != Ok(LineDiscount {
                    unit_cents: 9000,
                    pct_x100: 1000,
                    reason: "damaged can".into(),
                })
            || discount_entry(1, "", "85.00", "goodwill", 10000).map(|d| (d.unit_cents, d.pct_x100))
                != Ok((8500, 1500))
            || discount_entry(0, "10", "", "  ", 10000).is_ok()
            || discount_entry(0, "0", "", "x", 10000).is_ok()
            || discount_entry(1, "", "100.00", "x", 10000).is_ok()
        {
            eprintln!("SELFTEST FAIL slice21 discount helpers");
            return 1;
        }
        let line21 = |manual: &str, pct: &str, reason: &str| {
            serde_json::json!({
                "product_id": product_id,
                "sku": "SELFTEST-1",
                "description": "Selftest Gallon",
                "qty": "1",
                "uom": "gal",
                "unit_price": {"amount": "100.00", "currency": "Cad"},
                "unit_cost": {"amount": "50.00", "currency": "Cad"},
                "list_unit_price": {"amount": "100.00", "currency": "Cad"},
                "manual_discount_pct": pct,
                "manual_discount_reason": reason,
                "manual_unit_price": {"amount": manual, "currency": "Cad"},
                "prompt_answers": []
            })
        };
        let sale21 = |line: serde_json::Value, approver: Option<&str>| {
            serde_json::json!({
                "customer_id": cust_id,
                "job_id": null,
                "price_level_id": null,
                "job_name": null,
                "salesperson_id": null,
                "lines": [line],
                "tenders": [{
                    "kind": "Cash",
                    "amount": {"amount": "120.00", "currency": "Cad"},
                    "reference": null
                }],
                "po_number": null,
                "signature": null,
                "fulfilment_mode": null,
                "required_by": null,
                "ship_to": null,
                "discount_card_number": null,
                "price_override_approver_id": approver
            })
        };
        // Contract price at preview: customer+product rule
        // (fixed $88, seeded slice 5) wins and names its rule.
        let mut contract = sale21(line21("90.00", "10", "x"), None);
        contract["lines"][0]["manual_unit_price"] = serde_json::Value::Null;
        contract["lines"][0]["manual_discount_pct"] = serde_json::Value::Null;
        contract["lines"][0]["list_unit_price"] = serde_json::Value::Null;
        let (status, prev) = http_post(&base, "/pos/carts/price-preview", &contract, Some(&token))
            .expect("contract preview");
        if status != 200
            || money_cents(&prev["lines"][0]["unit_price"]) != 8800
            || prev["lines"][0]["rule_id"].is_null()
            || prev["lines"][0]["manual_price_applied"].as_bool() != Some(false)
        {
            eprintln!(
                "SELFTEST FAIL slice21 contract preview: {}",
                edge_error(status, &prev)
            );
            return 1;
        }
        // Job contract pricing: job+product fixed $77 rule
        // (priority 0) beats the customer rule when job_id rides.
        let jobs21 = load_customer_jobs(&db.to_string_lossy(), &cust_id);
        if jobs21.len() != 1 {
            eprintln!("SELFTEST FAIL slice21 job load: {jobs21:?}");
            return 1;
        }
        let job21_id = jobs21[0].0.clone();
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db 21");
            conn.execute(
                "INSERT INTO pricing_rules (id, org_id, priority, job_id, product_id, \
                 min_qty, calc_method, calc_value) VALUES (?1, ?2, 0, ?3, ?4, '1', 'fixed', '77.00')",
                rusqlite::params![
                    uuid::Uuid::now_v7().to_string(),
                    org_id,
                    job21_id,
                    product_id
                ],
            )
            .expect("seed job pricing rule");
        }
        let mut job_contract = contract.clone();
        job_contract["job_id"] = serde_json::json!(job21_id);
        let (status, prev) = http_post(
            &base,
            "/pos/carts/price-preview",
            &job_contract,
            Some(&token),
        )
        .expect("job contract preview");
        if status != 200 || money_cents(&prev["lines"][0]["unit_price"]) != 7700 {
            eprintln!(
                "SELFTEST FAIL slice21 job contract preview: {}",
                edge_error(status, &prev)
            );
            return 1;
        }
        // Manual price replaces contract: $90 manual beats the
        // $88 contract rule, preview flags it manual, no rule.
        let manual_body = sale21(line21("90.00", "10", "damaged can (selftest)"), None);
        let (status, prev) = http_post(
            &base,
            "/pos/carts/price-preview",
            &manual_body,
            Some(&token),
        )
        .expect("manual preview");
        if status != 200
            || money_cents(&prev["lines"][0]["unit_price"]) != 9000
            || prev["lines"][0]["manual_price_applied"].as_bool() != Some(true)
            || !prev["lines"][0]["rule_id"].is_null()
            || money_cents(&prev["grand_total"]) != 10080
        {
            eprintln!(
                "SELFTEST FAIL slice21 manual preview: {}",
                edge_error(status, &prev)
            );
            return 1;
        }
        let (status, sale) =
            http_post(&base, "/pos/transactions", &manual_body, Some(&token)).expect("manual sale");
        if (status != 200 && status != 201) || money_cents(&sale["grand_total"]) != 10080 {
            eprintln!(
                "SELFTEST FAIL slice21 manual sale: {}",
                edge_error(status, &sale)
            );
            return 1;
        }
        // Price exception records original/edited/final/reason.
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db 21b");
            let row: (String, String, String, String, Option<String>) = conn
                .query_row(
                    "SELECT original_unit_price, edited_unit_price, final_unit_price, \
                     discount_pct, reason FROM price_exceptions \
                     WHERE reason = 'damaged can (selftest)'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .expect("price exception row");
            if !row.0.starts_with("100")
                || !row.1.starts_with("90")
                || !row.2.starts_with("90")
                || !row.3.starts_with("10")
            {
                eprintln!("SELFTEST FAIL slice21 exception row: {row:?}");
                return 1;
            }
        }
        // Below cost: a Cashier cashier is refused, a forged
        // approver (the cashier themself) is refused, then the
        // manager PIN flow approves and stamps the approver.
        let (status, v) = http_post(
            &base,
            "/admin/users",
            &serde_json::json!({"email":"cashier21@example.invalid","display_name":"Cashier 21",
                "role":"Cashier","password":"cashier21-throwaway","active":true}),
            Some(&token),
        )
        .expect("create cashier21");
        let cashier21_id = v["id"].as_str().unwrap_or("").to_string();
        if status != 201 || cashier21_id.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice21 create cashier: {}",
                edge_error(status, &v)
            );
            return 1;
        }
        let (status, login) = http_post(
            &base,
            "/pos/auth/login",
            &serde_json::json!({"email":"cashier21@example.invalid",
                "password":"cashier21-throwaway"}),
            None,
        )
        .expect("cashier21 login");
        let cashier_token = login["token"].as_str().unwrap_or("").to_string();
        if status != 200 || cashier_token.is_empty() {
            eprintln!(
                "SELFTEST FAIL slice21 cashier login: {}",
                edge_error(status, &login)
            );
            return 1;
        }
        let below = sale21(line21("40.00", "60", "below cost (selftest)"), None);
        let (status, refused) = http_post(&base, "/pos/transactions", &below, Some(&cashier_token))
            .expect("below-cost sale");
        if status == 200 || status == 201 {
            eprintln!("SELFTEST FAIL slice21 below-cost sale not refused");
            return 1;
        }
        let forged = sale21(
            line21("40.00", "60", "below cost (selftest)"),
            Some(&cashier21_id),
        );
        let (status, _) = http_post(&base, "/pos/transactions", &forged, Some(&cashier_token))
            .expect("forged approver sale");
        if status == 200 || status == 201 {
            eprintln!("SELFTEST FAIL slice21 forged approver not refused: {refused}");
            return 1;
        }
        // Manager PIN verify (admin PIN set in slice 10), then
        // the same sale naming that approver completes.
        let admin21_id: String = {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db 21c");
            conn.query_row(
                "SELECT id FROM users WHERE email = 'selftest@example.invalid'",
                [],
                |r| r.get(0),
            )
            .expect("admin id 21")
        };
        let (status, ok) = http_post(
            &base,
            "/pos/auth/override-verify",
            &serde_json::json!({"user_id": admin21_id, "pin": "4821",
                "reason_code": "Below-cost line discount: SELFTEST-1"}),
            Some(&cashier_token),
        )
        .expect("override verify 21");
        if status != 200 {
            eprintln!(
                "SELFTEST FAIL slice21 override verify: {}",
                edge_error(status, &ok)
            );
            return 1;
        }
        let mut approved = sale21(
            line21("40.00", "60", "below cost (selftest)"),
            Some(&admin21_id),
        );
        // Audit S2: naming the approver is not enough — present the
        // single-use token minted for this cashier session.
        approved["price_override_token"] = ok["override_token"].clone();
        if approved["price_override_token"].as_str().is_none() {
            eprintln!("SELFTEST FAIL slice21 override token missing: {ok}");
            return 1;
        }
        let (status, sale) = http_post(&base, "/pos/transactions", &approved, Some(&cashier_token))
            .expect("approved below-cost sale");
        if (status != 200 && status != 201) || money_cents(&sale["grand_total"]) != 4480 {
            eprintln!(
                "SELFTEST FAIL slice21 approved below-cost sale: {}",
                edge_error(status, &sale)
            );
            return 1;
        }
        // Single-use: replaying the same token refuses.
        let (status, _) = http_post(&base, "/pos/transactions", &approved, Some(&cashier_token))
            .expect("replayed override token sale");
        if status == 200 || status == 201 {
            eprintln!("SELFTEST FAIL audit S2 override token replay accepted");
            return 1;
        }
        {
            let conn = rusqlite::Connection::open(&db).expect("open selftest db 21d");
            let approver: Option<String> = conn
                .query_row(
                    "SELECT approved_by_user_id FROM price_exceptions \
                     WHERE reason = 'below cost (selftest)'",
                    [],
                    |r| r.get(0),
                )
                .expect("approved exception row");
            if approver.as_deref() != Some(admin21_id.as_str()) {
                eprintln!("SELFTEST FAIL slice21 approver stamp: {approver:?}");
                return 1;
            }
        }
        // Draft round-trip keeps discount + job.
        let draft21 = DraftTicket {
            version: 1,
            saved_unix: 3,
            lines: vec![DraftLine {
                product_id: product_id.clone(),
                sku: "SELFTEST-1".into(),
                qty: 1,
                note: None,
                misc_desc: None,
                misc_unit_cents: None,
                disc_unit_cents: Some(9000),
                disc_pct_x100: Some(1000),
                disc_reason: Some("damaged can".into()),
                uom: None,
            }],
            customer_id: Some(cust_id.clone()),
            customer_label: "Selftest Painters".into(),
            price_level: 0,
            job_name: jobs21[0].1.clone(),
            po_number: String::new(),
            tender_kind: 0,
            cash_text: "100.00".into(),
            tender2_kind: 1,
            tender2_text: String::new(),
            salesperson_id: None,
            order_type: 0,
            job_id: Some(job21_id.clone()),
        };
        let draft21_file = dir.join("ticket-draft-selftest21.json");
        save_draft_to(&draft21_file, &draft21).expect("save draft21");
        let back21 = load_draft_from(&draft21_file).expect("load draft21");
        if back21.lines[0].disc_unit_cents != Some(9000)
            || back21.lines[0].disc_reason.as_deref() != Some("damaged can")
            || back21.job_id.as_deref() != Some(job21_id.as_str())
        {
            eprintln!("SELFTEST FAIL slice21 draft round-trip");
            return 1;
        }
        eprintln!("SELFTEST slice21 discount+below-cost-pin+contract/job ok");
    }

    // Slice 24: tender modal payment kinds + letter keys + split
    // check with new kinds + draft v1 migration. Pure assertions.
    {
        if PAYMENT_KINDS
            != [
                ("Cash", 'C'),
                ("Visa", 'V'),
                ("Mastercard", 'M'),
                ("Amex", 'A'),
                ("Debit", 'D'),
                ("E-Transfer", 'E'),
                ("On Account", 'O'),
            ]
            || PAYMENT_KINDS.iter().any(|(label, _)| *label == "Charge")
        {
            eprintln!("SELFTEST FAIL slice24 PAYMENT_KINDS");
            return 1;
        }
        for (i, (_, letter)) in PAYMENT_KINDS.iter().enumerate() {
            if payment_kind_for_letter(*letter) != Some(i)
                || payment_kind_for_letter(letter.to_ascii_lowercase()) != Some(i)
            {
                eprintln!("SELFTEST FAIL slice24 letter mapping {letter} -> {i}");
                return 1;
            }
        }
        if payment_kind_for_letter('X').is_some() || payment_kind_for_letter('9').is_some() {
            eprintln!("SELFTEST FAIL slice24 unknown letter mapping");
            return 1;
        }
        let expected_kinds = [
            rp_edge::TenderKind::Cash,
            rp_edge::TenderKind::Visa,
            rp_edge::TenderKind::Mastercard,
            rp_edge::TenderKind::Amex,
            rp_edge::TenderKind::Debit,
            rp_edge::TenderKind::ETransfer,
            rp_edge::TenderKind::ChargeAccount,
        ];
        for (i, want) in expected_kinds.iter().enumerate() {
            if payment_tender_kind(i) != *want {
                eprintln!("SELFTEST FAIL slice24 payment_tender_kind {i}");
                return 1;
            }
        }
        if cash_tendered_cents("", 11200) != 11200
            || cash_tendered_cents("120.00", 11200) != 12000
            || cash_tendered_cents("100.00", 11200) != 10000
        {
            eprintln!("SELFTEST FAIL slice24 cash_tendered_cents");
            return 1;
        }
        let visa_over = split_tender_check(&[(1, 12000)], 11200)
            .err()
            .unwrap_or_default();
        if split_tender_check(&[(0, 12000)], 11200) != Ok((12000, 800))
            || split_tender_check(&[(1, 12000)], 11200).is_ok()
            || split_tender_check(&[(0, 5000)], 11200).is_ok()
            || split_tender_check(&[(0, 6000), (1, 5200)], 11200) != Ok((11200, 0))
            || split_tender_check(&[(6, 11200)], 11200) != Ok((11200, 0))
            || split_tender_check(&[(0, 2000), (5, 2000), (6, 7200)], 11200) != Ok((11200, 0))
            || !visa_over.contains("Non-cash")
        {
            eprintln!("SELFTEST FAIL slice24 split_tender_check: {visa_over}");
            return 1;
        }
        if DRAFT_VERSION != 2
            || map_draft_tender_kind(1, 0) != 0
            || map_draft_tender_kind(1, 1) != 1
            || map_draft_tender_kind(1, 2) != 6
            || map_draft_tender_kind(1, 9) != 0
            || map_draft_tender_kind(2, 0) != 0
            || map_draft_tender_kind(2, 5) != 5
            || map_draft_tender_kind(2, 6) != 6
            || map_draft_tender_kind(2, 99) != 6
        {
            eprintln!("SELFTEST FAIL slice24 draft tender mapping");
            return 1;
        }
        let draft_v1 = DraftTicket {
            version: 1,
            saved_unix: 4,
            lines: vec![DraftLine {
                product_id: product_id.clone(),
                sku: "SELFTEST-1".into(),
                qty: 1,
                note: None,
                misc_desc: None,
                misc_unit_cents: None,
                disc_unit_cents: None,
                disc_pct_x100: None,
                disc_reason: None,
                uom: None,
            }],
            customer_id: None,
            customer_label: "Walk-in".into(),
            price_level: 0,
            job_name: String::new(),
            po_number: String::new(),
            tender_kind: 2,
            cash_text: String::new(),
            tender2_kind: 1,
            tender2_text: String::new(),
            salesperson_id: None,
            order_type: 0,
            job_id: None,
        };
        let draft_v1_file = dir.join("ticket-draft-selftest24-v1.json");
        save_draft_to(&draft_v1_file, &draft_v1).expect("save draft24 v1");
        let back_v1 = load_draft_from(&draft_v1_file).expect("load draft24 v1");
        if back_v1.version != 1 || map_draft_tender_kind(back_v1.version, back_v1.tender_kind) != 6
        {
            eprintln!("SELFTEST FAIL slice24 draft v1 migration");
            return 1;
        }
        let mut draft_v2 = draft_v1;
        draft_v2.version = DRAFT_VERSION;
        draft_v2.tender_kind = 5;
        let draft_v2_file = dir.join("ticket-draft-selftest24-v2.json");
        save_draft_to(&draft_v2_file, &draft_v2).expect("save draft24 v2");
        let back_v2 = load_draft_from(&draft_v2_file).expect("load draft24 v2");
        if back_v2.version != 2 || map_draft_tender_kind(back_v2.version, back_v2.tender_kind) != 5
        {
            eprintln!("SELFTEST FAIL slice24 draft v2 load");
            return 1;
        }
        eprintln!("SELFTEST slice24 tender kinds+letters+split+guardrail+draft-v1 ok");
    }

    // Slice 26: tax/eco + SMTP editor pure assertions (live
    // endpoint checks land with the backend contract; no real
    // DB, password never printed).
    {
        use crate::screens::settings::{
            parse_tax_eco_response, rate_percent_label, smtp_post_body, tax_eco_changes,
            valid_decimal_text,
        };
        if valid_decimal_text("0.09975", 1).as_deref() != Some("0.09975")
            || valid_decimal_text("5%", 1).is_some()
            || valid_decimal_text("-1", 1000).is_some()
            || rate_percent_label("0.05").as_deref() != Some("5%")
        {
            eprintln!("SELFTEST FAIL slice26 decimal validation");
            return 1;
        }
        let v = serde_json::json!({
            "tax_rates": [{"id": "t1", "kind": "GST", "rate": "0.05"}],
            "eco_fee_rates": [{"id": "e1", "category": "stain",
                           "min_volume_ml": 101, "max_volume_ml": 1000, "fee": "0.75"}],
            "preset_rates_unverified": true,
            "unverified_note": "UNVERIFIED: BC EHF sample table"
        });
        let (tax, eco, label) = parse_tax_eco_response(&v);
        if tax.len() != 1
            || eco.len() != 1
            || !label.contains("UNVERIFIED")
            || tax_eco_changes(&tax, &eco)
                .map(|c| !c.is_empty())
                .unwrap_or(true)
        {
            eprintln!("SELFTEST FAIL slice26 tax-eco parse/body");
            return 1;
        }
        let body = smtp_post_body(
            "mail.example.com",
            "587",
            "starttls",
            "store@example.com",
            "",
            "store@example.com",
            true,
        );
        match body {
            Ok(b) if b["password"] == "" && b["tls"] == "starttls" => {}
            _ => {
                eprintln!("SELFTEST FAIL slice26 smtp blank-password body");
                return 1;
            }
        }
        if smtp_post_body("mail.example.com", "0", "tls", "", "", "a@b.co", false).is_ok() {
            eprintln!("SELFTEST FAIL slice26 smtp bad port accepted");
            return 1;
        }
        eprintln!("SELFTEST slice26 tax-eco+smtp validation ok");
    }

    // Slice 27: two parallel tender columns, alternate-UOM
    // GUI math, draft UOM/tender2 round-trip, Job/PO guardrail.
    {
        // Single exact (both blank = column 1 exact).
        if resolve_two_tenders(1, "", 2, "", 11200) != Ok((vec![(1, 11200)], 0)) {
            eprintln!("SELFTEST FAIL slice27 single exact tender");
            return 1;
        }
        // Cash overpay change exact cents.
        if resolve_two_tenders(0, "120.00", 1, "", 11200) != Ok((vec![(0, 12000)], 800)) {
            eprintln!("SELFTEST FAIL slice27 cash overpay");
            return 1;
        }
        // Mastercard $50 + Visa remainder (blank column 2).
        if resolve_two_tenders(2, "50.00", 1, "", 11200) != Ok((vec![(2, 5000), (1, 6200)], 0)) {
            eprintln!("SELFTEST FAIL slice27 mastercard+visa remainder");
            return 1;
        }
        // Blank column 1 = remainder after column 2.
        if resolve_two_tenders(0, "", 1, "62.00", 11200) != Ok((vec![(0, 5000), (1, 6200)], 0)) {
            eprintln!("SELFTEST FAIL slice27 column1 remainder");
            return 1;
        }
        // Still due + non-cash overpay refused.
        if resolve_two_tenders(1, "50.00", 2, "50.00", 11200).is_ok()
            || resolve_two_tenders(1, "120.00", 2, "", 11200).is_ok()
            || resolve_two_tenders(0, "-5", 1, "", 11200).is_ok()
        {
            eprintln!("SELFTEST FAIL slice27 tender refusals");
            return 1;
        }
        // Alternate UOM: ea $10.00 case=12 derived $120.00,
        // override $110.00, exact Decimal strings.
        let twelve = rust_decimal::Decimal::from(12);
        if alt_list_decimal(1000, twelve, None).to_string() != "120.0000"
            || alt_list_decimal(1000, twelve, Some(rust_decimal::Decimal::from(110))).to_string()
                != "110.0000"
            || validate_alt_uom("case", "12", "", "ea").is_err()
            || validate_alt_uom("ea", "12", "", "ea").is_ok()
            || validate_alt_uom("case", "0", "", "ea").is_ok()
        {
            eprintln!("SELFTEST FAIL slice27 alt uom math/validation");
            return 1;
        }
        // Draft round-trip keeps line UOM + second tender.
        let mut draft = load_draft_from(&dir.join("ticket-draft-selftest24-v2.json"))
            .expect("reload draft for slice27");
        if let Some(line) = draft.lines.first_mut() {
            line.uom = Some("case".into());
        }
        draft.tender2_kind = 2;
        draft.tender2_text = "50.00".into();
        draft.job_name = "Kitchen repaint".into();
        draft.po_number = "PO-1042".into();
        let draft_file = dir.join("ticket-draft-selftest27.json");
        save_draft_to(&draft_file, &draft).expect("save draft27");
        let back = load_draft_from(&draft_file).expect("load draft27");
        if back.tender2_kind != 2
            || back.tender2_text != "50.00"
            || back.job_name != "Kitchen repaint"
            || back.po_number != "PO-1042"
            || back.lines.first().and_then(|l| l.uom.as_deref()) != Some("case")
        {
            eprintln!("SELFTEST FAIL slice27 draft round-trip");
            return 1;
        }
        eprintln!("SELFTEST slice27 two-tender+alt-uom+draft ok");
    }

    println!(
        "SELFTEST OK doc={} grand_total={} change_due={} preview=112.00 \
              hold+resume ok quote ok return_doc={} refund={} db={}",
        sale["doc_number"],
        sale["grand_total"],
        sale["change_due"],
        ret["doc_number"],
        ret["grand_total"],
        db.display()
    );
    0
}
