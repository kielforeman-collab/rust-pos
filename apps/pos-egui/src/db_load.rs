//! Read-only rusqlite loaders (catalog, colours, Daily
//! Work queues, override approvers). Slice 16 modular
//! split step 6: moved verbatim from main.rs.
use crate::*;

/// Users in the DB, read-only; `None` when unreadable/no table.
/// First-run banner logic only — the edge setup-status is truth.
pub(crate) fn db_user_count(path: &str) -> Option<i64> {
    let conn = open_ro(path)?;
    conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
        .ok()
}

/// Manager/Admin approvers for the override PIN modal: id +
/// display label only, read-only. Role names live in `roles`;
/// if that table shape differs, fall back to every active user
/// and let the edge refuse non-managers.
pub(crate) fn load_override_users(path: &str) -> Vec<(String, String)> {
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        format!("file:{path}?mode=ro"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    ) else {
        return Vec::new();
    };
    let queries = [
        "SELECT u.id, COALESCE(u.display_name, u.email), r.name FROM users u \
         JOIN roles r ON r.id = u.role_id \
         WHERE u.active = 1 AND lower(r.name) IN ('manager','admin','administrator') \
         ORDER BY u.display_name",
        "SELECT id, COALESCE(display_name, email), '' FROM users WHERE active = 1 ORDER BY display_name",
    ];
    for q in queries {
        if let Ok(mut stmt) = conn.prepare(q) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            }) {
                let out: Vec<(String, String)> = rows
                    .filter_map(|r| r.ok())
                    .map(|(id, name, role)| {
                        if role.is_empty() {
                            (id, name)
                        } else {
                            (id, format!("{name} ({role})"))
                        }
                    })
                    .collect();
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }
    Vec::new()
}

pub(crate) type LoadedDb = (
    Vec<Product>,
    Vec<Customer>,
    Vec<String>,
    String,
    String,
    String,
    f64,
    [String; 6], // code, country, region, postal, currency, timezone
);

pub(crate) fn load_db(path: &str) -> LoadedDb {
    let t = Instant::now();
    // Slice 12 first run: a missing/empty DB path is a fresh
    // install, not a crash — empty catalog, generated store/org
    // ids the embedded edge then persists via ensure-store.
    let fresh = |name: &str| {
        (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            name.to_string(),
            uuid::Uuid::now_v7().to_string(),
            uuid::Uuid::now_v7().to_string(),
            t.elapsed().as_secs_f64() * 1000.0,
            [
                "MAIN".to_string(),
                "CA".to_string(),
                "BC".to_string(),
                String::new(),
                "CAD".to_string(),
                "America/Vancouver".to_string(),
            ],
        )
    };
    let conn = match rusqlite::Connection::open_with_flags(
        format!("file:{}?mode=ro", path),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    ) {
        Ok(c) => c,
        Err(_) => return fresh("New store"),
    };
    let (store_id, org_id, store_name, store_fields) = conn
        .query_row(
            "SELECT id, org_id, name, COALESCE(code,''), COALESCE(country_code,''), \
             COALESCE(region_code,''), COALESCE(postal_code,''), \
             COALESCE(currency,''), COALESCE(timezone,'') FROM stores LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    [
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                    ],
                ))
            },
        )
        .unwrap_or_else(|_| {
            (
                uuid::Uuid::now_v7().to_string(),
                uuid::Uuid::now_v7().to_string(),
                "New store".into(),
                [
                    "MAIN".to_string(),
                    "CA".to_string(),
                    "BC".to_string(),
                    String::new(),
                    "CAD".to_string(),
                    "America/Vancouver".to_string(),
                ],
            )
        });
    let mut stmt = match conn.prepare(
        "SELECT id, sku, name, COALESCE(json_extract(source_metadata_json,'$.Vendor'),''), \
             COALESCE(category,''), COALESCE(upc,''), COALESCE(list_price,'0'), \
             COALESCE(standard_cost,'0'), COALESCE(avg_cost,'0'), COALESCE(msrp,'0'), \
             COALESCE(base_uom,'Each'), COALESCE(product_type,''), COALESCE(sheen,''), \
             COALESCE(paint_base_code,''), COALESCE(color_name,''), COALESCE(size_code,''), \
             '0' \
             FROM products WHERE is_active=1 ORDER BY sku",
    ) {
        Ok(stmt) => stmt,
        // No products table yet: fresh DB, first-run setup path.
        Err(_) => {
            return (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                store_name,
                store_id,
                org_id,
                t.elapsed().as_secs_f64() * 1000.0,
                store_fields,
            )
        }
    };
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, String>(15)?,
                r.get::<_, String>(16)?,
            ))
        })
        .expect("query products");
    let mut products = Vec::new();
    let mut vendors: Vec<String> = Vec::new();
    for row in rows {
        let (
            id,
            sku,
            name,
            vendor,
            category,
            upc,
            list,
            cost,
            avg_cost,
            msrp,
            uom,
            product_type,
            sheen,
            paint_base,
            color_name,
            size_code,
            on_hand,
        ) = row.expect("product row");
        if !vendor.is_empty() && !vendors.contains(&vendor) {
            vendors.push(vendor.clone());
        }
        let search_text =
            format!("{} {} {} {} {}", sku, name, vendor, category, upc).to_lowercase();
        products.push(Product {
            id,
            sku,
            name,
            vendor,
            category,
            upc,
            list_cents: parse_cents(&list),
            cost_cents: parse_cents(&cost),
            avg_cost_cents: parse_cents(&avg_cost),
            msrp_cents: parse_cents(&msrp),
            uom,
            product_type,
            sheen,
            paint_base,
            color_name,
            size_code,
            on_hand: qty_str(parse_decimal(&on_hand).unwrap_or_default()),
            allocated: "0".into(),
            on_order: "0".into(),
            available: qty_str(parse_decimal(&on_hand).unwrap_or_default()),
            search_text,
            alt_uoms: Vec::new(),
        });
    }
    vendors.sort();
    // Real stock states, exact Decimal (slice 27: ledger
    // deltas are decimal strings in BASE units; summing them
    // through binary float could drift on-hand, so rows are
    // summed in Rust as Decimal). Each aggregate is
    // best-effort: a DB predating a table yields zeros.
    {
        use std::collections::HashMap;
        let agg = |sql: &str| -> HashMap<String, rust_decimal::Decimal> {
            let mut map: HashMap<String, rust_decimal::Decimal> = HashMap::new();
            if let Ok(mut stmt) = conn.prepare(sql) {
                if let Ok(rows) =
                    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                {
                    for row in rows.flatten() {
                        if let Some(v) = parse_decimal(&row.1) {
                            *map.entry(row.0).or_default() += v;
                        }
                    }
                }
            }
            map
        };
        let on_hand_map = agg("SELECT product_id, delta_on_hand FROM inventory_ledger");
        // Allocated: ledger committed (portal/BOPIS reservations)
        // + open layaway lines in BASE units (layaway posts no
        // ledger entry; line qty counts its sold UOM, so an
        // alternate-UOM line allocates qty x factor).
        let committed = agg("SELECT product_id, delta_committed FROM inventory_ledger");
        let layaway_base = {
            let mut map: HashMap<String, rust_decimal::Decimal> = HashMap::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT tl.product_id, tl.qty, COALESCE(pu.to_base_factor, '1') \
                 FROM transaction_lines tl \
                 JOIN transactions t ON t.id = tl.transaction_id \
                 LEFT JOIN product_uoms pu ON pu.product_id = tl.product_id \
                   AND lower(pu.uom_code) = lower(tl.uom_code) \
                 WHERE t.doc_type = 'layaway' AND t.status = 'open'",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                }) {
                    for row in rows.flatten() {
                        if let (Some(q), Some(f)) = (parse_decimal(&row.1), parse_decimal(&row.2)) {
                            *map.entry(row.0).or_default() += q * f;
                        }
                    }
                }
            }
            map
        };
        // On order: ledger on-order + open PO remaining. Received
        // qty is ledger-derived (po_receive), matching rp-db
        // po_received_by_product, so the two can never disagree.
        let ledger_on_order = agg("SELECT product_id, delta_on_order FROM inventory_ledger");
        let po_ordered = agg(
            "SELECT pol.product_id, pol.qty FROM purchase_order_lines pol \
             JOIN purchase_orders po ON po.id = pol.po_id \
             WHERE po.status NOT IN ('received', 'cancelled')",
        );
        let po_received = agg(
            "SELECT l.product_id, l.delta_on_hand FROM inventory_ledger l \
             JOIN purchase_orders po ON po.id = l.reference_id \
             WHERE l.reason_type = 'po_receive' \
               AND po.status NOT IN ('received', 'cancelled')",
        );
        for pr in products.iter_mut() {
            let on_hand = on_hand_map.get(&pr.id).copied().unwrap_or_default();
            let allocated = committed.get(&pr.id).copied().unwrap_or_default()
                + layaway_base.get(&pr.id).copied().unwrap_or_default();
            let on_order = ledger_on_order.get(&pr.id).copied().unwrap_or_default()
                + po_ordered.get(&pr.id).copied().unwrap_or_default()
                - po_received.get(&pr.id).copied().unwrap_or_default();
            pr.on_hand = qty_str(on_hand);
            pr.allocated = qty_str(allocated);
            pr.on_order = qty_str(on_order);
            pr.available = qty_str(on_hand - allocated);
        }
    }
    // Slice 27 alternate UOMs per product (best-effort: a
    // pre-0049 DB has no list_price column, so fall back to
    // factor-only rows; no table at all = base UOM only).
    {
        use std::collections::HashMap;
        let mut by_product: HashMap<String, Vec<AltUom>> = HashMap::new();
        let queries = [
            "SELECT id, product_id, uom_code, to_base_factor, list_price, \
             is_sellable, is_purchasable FROM product_uoms ORDER BY uom_code",
            "SELECT id, product_id, uom_code, to_base_factor, NULL, \
             is_sellable, is_purchasable FROM product_uoms ORDER BY uom_code",
        ];
        for q in queries {
            let Ok(mut stmt) = conn.prepare(q) else {
                continue;
            };
            let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            }) else {
                continue;
            };
            for row in rows.flatten() {
                let Some(factor) = parse_decimal(&row.3) else {
                    continue;
                };
                if factor <= rust_decimal::Decimal::ZERO {
                    continue;
                }
                by_product.entry(row.1).or_default().push(AltUom {
                    id: row.0,
                    code: row.2,
                    factor,
                    list_price: row.4.as_deref().and_then(parse_decimal),
                    sellable: row.5 != 0,
                    purchasable: row.6 != 0,
                });
            }
            break;
        }
        for pr in products.iter_mut() {
            if let Some(uoms) = by_product.remove(&pr.id) {
                pr.alt_uoms = uoms;
            }
        }
    }
    // Customers (read-only). Real DB may legitimately have none.
    let mut customers = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT c.id, c.account_number, COALESCE(c.customer_type,''), \
         COALESCE(c.company_name,''), COALESCE(c.first_name,''), COALESCE(c.last_name,''), \
         COALESCE(c.email,''), COALESCE(c.phone,''), COALESCE(c.address_line1,''), \
         COALESCE(c.city,''), COALESCE(c.province,''), COALESCE(c.postal_code,''), \
         COALESCE((SELECT name FROM price_levels WHERE id=c.price_level_id),''), \
         COALESCE(c.price_level_id,''), \
         COALESCE(c.credit_limit,'0'), c.charge_enabled, c.credit_hold, \
         COALESCE(c.payment_terms,''), c.require_po_number, c.require_job_name, \
         COALESCE(c.notes,'') FROM customers c \
         WHERE c.merged_into IS NULL ORDER BY c.account_number",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, i64>(15)?,
                r.get::<_, i64>(16)?,
                r.get::<_, String>(17)?,
                r.get::<_, i64>(18)?,
                r.get::<_, i64>(19)?,
                r.get::<_, String>(20)?,
            ))
        }) {
            for row in rows.flatten() {
                let (
                    id,
                    account,
                    cust_type,
                    company,
                    first,
                    last,
                    email,
                    phone,
                    address,
                    city,
                    province,
                    postal,
                    price_level,
                    price_level_id,
                    credit,
                    charge,
                    hold,
                    terms,
                    req_po,
                    req_job,
                    notes,
                ) = row;
                let contact = format!("{first} {last}").trim().to_string();
                let name = if !company.is_empty() {
                    company
                } else {
                    contact.clone()
                };
                let search_text =
                    format!("{account} {name} {contact} {email} {phone} {city}").to_lowercase();
                customers.push(Customer {
                    id,
                    account,
                    cust_type,
                    name,
                    contact,
                    email,
                    phone,
                    address,
                    city,
                    province,
                    postal,
                    price_level,
                    price_level_id,
                    credit_limit_cents: parse_cents(&credit),
                    charge_enabled: charge != 0,
                    credit_hold: hold != 0,
                    terms,
                    require_po: req_po != 0,
                    require_job: req_job != 0,
                    notes,
                    search_text,
                    address2: String::new(),
                    ship_name: String::new(),
                    ship_address: String::new(),
                    ship_address2: String::new(),
                    ship_city: String::new(),
                    ship_province: String::new(),
                    ship_postal: String::new(),
                    ship_phone: String::new(),
                    ship_instructions: String::new(),
                });
            }
        }
    }
    // Saved ship-to (migration 0035): address_line2 + ship-to
    // (migration 0035), best-effort merge by customer id — a DB
    // predating those columns leaves them empty, never fails
    // the customer load.
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, COALESCE(address_line2,''), COALESCE(ship_to_name,''), \
         COALESCE(ship_to_address_line1,''), COALESCE(ship_to_address_line2,''), \
         COALESCE(ship_to_city,''), COALESCE(ship_to_province,''), \
         COALESCE(ship_to_postal_code,''), COALESCE(ship_to_phone,''), \
         COALESCE(ship_to_instructions,'') FROM customers",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
            ))
        }) {
            for row in rows.flatten() {
                if let Some(c) = customers.iter_mut().find(|c| c.id == row.0) {
                    c.address2 = row.1;
                    c.ship_name = row.2;
                    c.ship_address = row.3;
                    c.ship_address2 = row.4;
                    c.ship_city = row.5;
                    c.ship_province = row.6;
                    c.ship_postal = row.7;
                    c.ship_phone = row.8;
                    c.ship_instructions = row.9;
                }
            }
        }
    }
    (
        products,
        customers,
        vendors,
        store_name,
        store_id,
        org_id,
        t.elapsed().as_secs_f64() * 1000.0,
        store_fields,
    )
}

pub(crate) fn open_ro(path: &str) -> Option<rusqlite::Connection> {
    rusqlite::Connection::open_with_flags(
        format!("file:{path}?mode=ro"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .ok()
}

/// Unified colour index (slice 5 stub): color_catalog rows +
/// distinct tint_formulas snapshots, deduped by (system, code).
/// The production index merges ColorX MCP (BM/Gennex 32) and Open
/// Sansin Tint (48) at rp-edge startup; this local index is the
/// GUI stub that proves the one-field search + ranking + timing.
pub(crate) fn load_colours(path: &str) -> Vec<Colour> {
    let mut out: Vec<Colour> = Vec::new();
    let Some(conn) = open_ro(path) else {
        return out;
    };
    let push = |c: Colour, out: &mut Vec<Colour>| {
        let key = (c.system.to_lowercase(), c.code.to_lowercase());
        if !out
            .iter()
            .any(|x| (x.system.to_lowercase(), x.code.to_lowercase()) == key)
        {
            out.push(c);
        }
    };
    if let Ok(mut stmt) = conn.prepare(
        "SELECT manufacturer, color_code, color_name, COALESCE(collection,''),          COALESCE(rgb_hex,''), COALESCE(recommended_base,'') FROM color_catalog          ORDER BY manufacturer, color_code",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) {
            for (mfr, code, name, collection, rgb, base) in rows.flatten() {
                let lower = mfr.to_lowercase();
                let (system, shots) = if lower.contains("sansin") {
                    ("Sansin".to_string(), 48)
                } else if lower.contains("benjamin")
                    || lower.contains("moore")
                    || lower.contains("gennex")
                {
                    ("Benjamin Moore · Gennex".to_string(), 32)
                } else {
                    (mfr.clone(), 0)
                };
                let search_text =
                    format!("{code} {name} {system} {collection}").to_lowercase();
                push(
                    Colour {
                        system,
                        code,
                        name,
                        collection,
                        rgb_hex: rgb,
                        base,
                        shots_per_fl_oz: shots,
                        search_text,
                        sansin: None,
                    },
                    &mut out,
                );
            }
        }
    }
    // Formula history snapshots carry their own system + shots
    // (migration 0043); older DBs without the columns just skip.
    if let Ok(mut stmt) = conn.prepare(
        "SELECT DISTINCT color_code_snapshot, color_name_snapshot,          tint_system, shots_per_fl_oz FROM tint_formulas          ORDER BY color_code_snapshot",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        }) {
            for (code, name, system, shots) in rows.flatten() {
                let search_text = format!("{code} {name} {system}").to_lowercase();
                push(
                    Colour {
                        system,
                        code,
                        name,
                        collection: "formula history".into(),
                        rgb_hex: String::new(),
                        base: String::new(),
                        shots_per_fl_oz: shots,
                        search_text,
                        sansin: None,
                    },
                    &mut out,
                );
            }
        }
    }
    out
}

/// Daily Work queues (slice 5; slice 11 adds row ids, layaway
/// balances, and the will-call/deliveries split), read-only.
/// Every queue is a real table: pos_holds, open quote/layaway
/// transactions, open will-call/pickup and delivery fulfilment,
/// open purchase orders.
pub(crate) fn load_daily_work(path: &str) -> DailyWork {
    let mut dw = DailyWork::default();
    let Some(conn) = open_ro(path) else {
        return dw;
    };
    let cust_name = "COALESCE(NULLIF(c.company_name,''), NULLIF(TRIM(COALESCE(c.first_name,'') || ' ' || COALESCE(c.last_name,'')),''), 'Walk-in')";
    // Holds: payload_json is the parked SaleInput cart.
    if let Ok(mut stmt) =
        conn.prepare("SELECT id, payload_json, created_at FROM pos_holds ORDER BY created_at")
    {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for (id, payload, created) in rows.flatten() {
                let v: serde_json::Value =
                    serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null);
                let lines = v["lines"].as_array().map(|a| a.len()).unwrap_or(0);
                dw.holds.push(QueueRow {
                    doc: format!("Hold {}…", &id[..id.len().min(8)]),
                    detail: format!("{lines} lines parked"),
                    amount_cents: 0,
                    when: created.chars().take(16).collect(),
                    balance_cents: 0,
                    id,
                });
            }
        }
    }
    // Quotes + layaways share the shape; layaways also carry the
    // balance owing (grand - deposit_paid - pos_fee_total: the
    // deposit column excludes card surcharge, grand includes it).
    let tx_queue = |doc_type: &str| -> Vec<QueueRow> {
        let sql = format!(
            "SELECT t.id, t.doc_number, {cust_name}, COALESCE(t.job_name,''),              t.grand_total, t.deposit_paid, t.pos_fee_total, t.created_at              FROM transactions t              LEFT JOIN customers c ON c.id = t.customer_id              WHERE t.doc_type = '{doc_type}' AND t.status = 'open'              ORDER BY t.created_at"
        );
        let mut rows_out = Vec::new();
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            }) {
                for (id, doc, who, job, total, deposit, fees, created) in rows.flatten() {
                    let amount_cents = parse_cents(&total);
                    rows_out.push(QueueRow {
                        id,
                        doc,
                        detail: if job.is_empty() {
                            who
                        } else {
                            format!("{who} · {job}")
                        },
                        amount_cents,
                        when: created.chars().take(10).collect(),
                        balance_cents: amount_cents - parse_cents(&deposit) - parse_cents(&fees),
                    });
                }
            }
        }
        rows_out
    };
    dw.quotes = tx_queue("quote");
    dw.layaways = tx_queue("layaway");
    // Fulfilment, split by mode (slice 11): deliveries out the
    // door vs will-call/pickup at the counter. Dated orders
    // first (required_by), undated after.
    {
        let sql = format!(
            "SELECT t.id, t.doc_number, {cust_name}, t.fulfillment_mode,              COALESCE(t.required_by,''), t.grand_total FROM transactions t              LEFT JOIN customers c ON c.id = t.customer_id              WHERE t.fulfilment_state = 'open'                AND t.fulfillment_mode IN ('will_call','delivery','pickup')                AND t.doc_type IN ('sale','order') AND t.status != 'voided'              ORDER BY (t.required_by IS NULL), t.required_by, t.created_at"
        );
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            }) {
                for (id, doc, who, mode, required_by, total) in rows.flatten() {
                    let row = QueueRow {
                        id,
                        doc,
                        detail: format!("{who} · {}", mode.replace('_', "-")),
                        amount_cents: parse_cents(&total),
                        when: if required_by.is_empty() {
                            "no date".into()
                        } else {
                            format!("by {required_by}")
                        },
                        balance_cents: 0,
                    };
                    if mode == "delivery" {
                        dw.deliveries.push(row);
                    } else {
                        dw.will_call.push(row);
                    }
                }
            }
        }
    }
    if let Ok(mut stmt) = conn.prepare(
        "SELECT po.id, po.po_number, COALESCE(v.name, po.vendor_id), po.status,          po.total, po.created_at FROM purchase_orders po          LEFT JOIN vendors v ON v.id = po.vendor_id          WHERE po.status NOT IN ('received','cancelled')          ORDER BY po.created_at",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) {
            for (id, doc, vendor, status, total, created) in rows.flatten() {
                dw.purchase_orders.push(QueueRow {
                    id,
                    doc,
                    detail: format!("{vendor} · {}", status.replace('_', " ")),
                    amount_cents: parse_cents(&total),
                    when: created.chars().take(10).collect(),
                    balance_cents: 0,
                });
            }
        }
    }
    dw
}

/// Parse "#RRGGBB" / "RRGGBB" swatch hex; None when absent/bad.
pub(crate) fn parse_rgb_hex(hex: &str) -> Option<egui::Color32> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(egui::Color32::from_rgb(
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
    ))
}

/// Does a vendor's base fit a tint system? Sansin colours take
/// Sansin bases (48 shots/fl oz); Gennex colours take Benjamin
/// Moore bases (32). Unknown systems match nothing — never guess.
pub(crate) fn base_vendor_matches(system: &str, vendor: &str) -> bool {
    let sys = system.to_lowercase();
    let ven = vendor.to_lowercase();
    if sys.contains("sansin") {
        ven.contains("sansin")
    } else if sys.contains("gennex") || sys.contains("benjamin") || sys.contains("moore") {
        ven.contains("benjamin") || ven.contains("moore")
    } else {
        false
    }
}

/// Slice 20 salesperson picker: active reps from the real
/// `salespeople` table (migration 0026), read-only, id + label
/// only. Deliberately NOT the users table: the edge
/// `resolve_salesperson` validates the pick against
/// `salespeople`, so a user id would be refused at checkout.
/// No table / no reps = empty picker; the Till then labels the
/// cashier fallback (cashier's linked rep, else none).
pub(crate) fn load_salespeople(path: &str) -> Vec<(String, String)> {
    let Some(conn) = open_ro(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn
        .prepare("SELECT id, display_name FROM salespeople WHERE active = 1 ORDER BY display_name")
    {
        if let Ok(rows) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        {
            out = rows.flatten().collect();
        }
    }
    out
}

/// Days since 1970-01-01 for a YYYY-MM-DD date (civil algorithm,
/// no float, no chrono dependency in the GUI crate).
pub(crate) fn date_days(s: &str) -> Option<i64> {
    let mut it = s.trim().split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.get(..2)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

pub(crate) fn today_days() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86400) as i64)
        .unwrap_or(0)
}

/// Slice 20 customer AR callout, allocation-aware like rp-ar
/// `open_charges`: balance = sum of every ar_ledger amount
/// (the edge `ar_customer_summary` definition); overdue = open
/// charge/finance-charge remainder (after ar_allocations and
/// credit memos applied oldest-first) whose due_date is more
/// than 30 days past (rp-domain aging Current bucket boundary).
/// Charges with no due date never count as overdue. Returns
/// (balance_cents, overdue_cents, open_charge_count), or None
/// when the AR tables are not readable — the Till labels that
/// unavailable instead of inventing a number. Pure row math is
/// split out for selftest.
pub(crate) fn ar_summary_from_rows(
    entries: &[(String, String, i64, Option<String>)], // id, entry_type, amount_cents, due_date
    allocations: &[(String, i64)],                     // charge_entry_id, allocated_cents
    today: i64,
) -> (i64, i64, i64) {
    let balance: i64 = entries.iter().map(|e| e.2).sum();
    // Open charges oldest-due first (no due date sorts last,
    // matching "never overdue" for credit-memo application).
    let mut open: Vec<(String, i64, Option<i64>)> = entries
        .iter()
        .filter(|e| e.1 == "charge" || e.1 == "finance_charge")
        .map(|e| (e.0.clone(), e.2, e.3.as_deref().and_then(date_days)))
        .collect();
    open.sort_by_key(|c| c.2.unwrap_or(i64::MAX));
    for (charge_id, cents) in allocations {
        if let Some(c) = open.iter_mut().find(|c| &c.0 == charge_id) {
            c.1 = (c.1 - cents).max(0);
        }
    }
    // Credit memos (negative, no allocation rows) oldest-first;
    // entries arrive in created_at order from the query.
    for e in entries.iter().filter(|e| e.1 == "credit_memo") {
        let mut remaining = -e.2;
        if remaining <= 0 {
            continue;
        }
        for c in open.iter_mut() {
            if remaining <= 0 {
                break;
            }
            let applied = remaining.min(c.1);
            c.1 -= applied;
            remaining -= applied;
        }
    }
    let mut overdue = 0i64;
    let mut count = 0i64;
    for (_, cents, due) in &open {
        if *cents > 0 {
            count += 1;
            if let Some(due) = due {
                if today - due > 30 {
                    overdue += cents;
                }
            }
        }
    }
    (balance, overdue, count)
}

pub(crate) fn load_customer_ar(path: &str, customer_id: &str) -> Option<(i64, i64, i64)> {
    let conn = open_ro(path)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, entry_type, amount, due_date FROM ar_ledger \
             WHERE customer_id = ?1 ORDER BY created_at",
        )
        .ok()?;
    let entries: Vec<(String, String, i64, Option<String>)> = stmt
        .query_map([customer_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                parse_cents(&r.get::<_, String>(2)?),
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .ok()?
        .flatten()
        .collect();
    // Allocations are best-effort: a DB without the table still
    // yields a true ledger balance (overdue may overstate, so
    // only trust overdue when allocations loaded — encode that
    // by returning None only when ar_ledger itself is absent).
    let mut allocations: Vec<(String, i64)> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT a.charge_entry_id, a.allocated_amount FROM ar_allocations a \
         JOIN ar_ledger c ON c.id = a.charge_entry_id WHERE c.customer_id = ?1",
    ) {
        if let Ok(rows) = stmt.query_map([customer_id], |r| {
            Ok((r.get::<_, String>(0)?, parse_cents(&r.get::<_, String>(1)?)))
        }) {
            allocations = rows.flatten().collect();
        }
    }
    Some(ar_summary_from_rows(&entries, &allocations, today_days()))
}

/// Slice 21: a customer's active jobs (id, "CODE — Name") for
/// the Till job picker — picking one sends job_id so job
/// contract pricing rules apply. Read-only; empty when none.
pub(crate) fn load_customer_jobs(path: &str, customer_id: &str) -> Vec<(String, String)> {
    let Some(conn) = open_ro(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, job_code, job_name FROM customer_jobs \
         WHERE customer_id = ?1 AND is_active = 1 ORDER BY job_code",
    ) {
        if let Ok(rows) = stmt.query_map([customer_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for (id, code, name) in rows.flatten() {
                out.push((id, format!("{code} — {name}")));
            }
        }
    }
    out
}
