//! Price import screen, CSV parser, and preview builder.

use crate::*;

#[derive(Clone)]
pub(crate) struct ImportPreviewRow {
    pub(crate) row: usize, // 1-based spreadsheet row (header = 1)
    pub(crate) sku: String,
    pub(crate) name: String,
    pub(crate) category: String,
    pub(crate) line: String,
    pub(crate) color: String,
    pub(crate) size: String,
    pub(crate) upc: String,
    pub(crate) msrp: String,
    pub(crate) map: String,
    pub(crate) net_price: String,
    pub(crate) list_price: String,
    pub(crate) brand_code: String,
    /// new | update | unchanged | duplicate | error
    pub(crate) status: String,
    pub(crate) detail: String,
    pub(crate) old_list_cents: Option<i64>,
    pub(crate) new_list_cents: Option<i64>,
    pub(crate) old_cost_cents: Option<i64>,
    pub(crate) new_cost_cents: Option<i64>,
}

impl ImportPreviewRow {
    /// Rows Apply posts: valid and actually changing something.
    /// Unchanged rows are valid but skipped (posting them would
    /// inflate the updated count without changing anything).
    pub(crate) fn applies(&self) -> bool {
        self.status == "new" || self.status == "update"
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "row": self.row, "sku": self.sku, "name": self.name,
            "category": self.category, "line": self.line,
            "color": self.color, "size": self.size, "upc": self.upc,
            "msrp": self.msrp, "map": self.map,
            "net_price": self.net_price, "list_price": self.list_price,
            "brand_code": self.brand_code,
        })
    }
}

/// Expand a leading `~/` (or bare `~`) against $HOME. Pure.
pub(crate) fn expand_home_path(path: &str, home: &str) -> String {
    let p = path.trim();
    if p == "~" {
        home.to_string()
    } else if let Some(rest) = p.strip_prefix("~/") {
        format!("{}/{}", home.trim_end_matches('/'), rest)
    } else {
        p.to_string()
    }
}

pub(super) fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// Percent-encode a query value (vendor names carry spaces).
pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Quoted-CSV parser: `""` escapes, commas/newlines inside
/// quotes, CRLF. Pure for selftest.
pub(crate) fn parse_csv_text(text: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    let mut field_started = false;
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() && !field_started {
            in_quotes = true;
            field_started = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut field));
            field_started = false;
        } else if c == '\r' {
            // swallow; \n ends the row
        } else if c == '\n' {
            row.push(std::mem::take(&mut field));
            field_started = false;
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(c);
            field_started = true;
        }
    }
    if in_quotes {
        return Err("CSV has an unterminated quoted field.".into());
    }
    if field_started || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    // Drop fully blank trailing/leading rows.
    rows.retain(|r| r.iter().any(|f| !f.trim().is_empty()));
    Ok(rows)
}

/// Header key: lowercase alphanumerics only, so "List Price",
/// "list_price" and "LISTPRICE" all match.
fn header_key(h: &str) -> String {
    h.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Map a header to an ImportProductRow field name, flexible
/// about vendor wording. None = unmapped column (ignored).
fn header_field(key: &str) -> Option<&'static str> {
    Some(match key {
        "sku" | "itemsku" | "item" | "itemnumber" | "partnumber" | "productsku" | "vendorsku" => {
            "sku"
        }
        "name" | "productname" | "description" | "product" | "productdescription" => "name",
        "listprice" | "list" | "retailprice" | "retail" => "list_price",
        "netprice" | "net" | "dealerprice" | "dealer" | "cost" | "standardcost" | "unitcost"
        | "wholesaleprice" | "wholesale" => "net_price",
        "msrp" => "msrp",
        "map" | "mapprice" => "map",
        "upc" | "productupc" | "barcode" | "ean" => "upc",
        "category" => "category",
        "line" | "linecode" => "line",
        "color" | "colour" | "colorname" | "colourname" => "color",
        "size" | "sizecode" => "size",
        "brand" | "brandcode" | "manufacturer" | "manufacturercode" => "brand_code",
        _ => return None,
    })
}

/// Strict price -> cents. Blank = Ok(None); `$`/commas allowed;
/// negative or non-numeric = Err. String math, never float.
pub(crate) fn parse_price_cents(s: &str) -> Result<Option<i64>, String> {
    let cleaned: String = s
        .trim()
        .chars()
        .filter(|c| *c != '$' && *c != ',')
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if cleaned.starts_with('-') {
        return Err(format!("{s:?} must not be negative"));
    }
    let (whole, frac) = cleaned.split_once('.').unwrap_or((cleaned, ""));
    if whole.is_empty() && frac.is_empty()
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
    {
        return Err(format!("{s:?} is not a valid price"));
    }
    let dollars: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| format!("{s:?} is too large"))?
    };
    let mut cents = dollars.checked_mul(100).ok_or("price too large")?;
    let mut digits = frac.chars();
    cents += digits.next().and_then(|c| c.to_digit(10)).unwrap_or(0) as i64 * 10;
    cents += digits.next().and_then(|c| c.to_digit(10)).unwrap_or(0) as i64;
    // Round half up on a third decimal, like the money formatter.
    if digits.next().and_then(|c| c.to_digit(10)).unwrap_or(0) >= 5 {
        cents += 1;
    }
    Ok(Some(cents))
}

/// Build the preview: parse CSV, map headers, classify each row
/// against the catalog snapshot `(sku, name, list_cents,
/// cost_cents)`. Pure for selftest.
pub(crate) fn build_import_preview(
    text: &str,
    catalog: &[(String, String, i64, i64)],
) -> Result<Vec<ImportPreviewRow>, String> {
    let rows = parse_csv_text(text)?;
    let Some(header) = rows.first() else {
        return Err("CSV is empty — no header row.".into());
    };
    let fields: Vec<Option<&'static str>> = header
        .iter()
        .map(|h| header_field(&header_key(h)))
        .collect();
    for required in ["sku", "name", "list_price", "net_price"] {
        if !fields.contains(&Some(required)) {
            return Err(format!(
                "CSV header is missing a {required} column (looked for sku / name or product name / list price / net, dealer or cost). Header seen: {}",
                header.join(", ")
            ));
        }
    }
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (i, cells) in rows.iter().skip(1).enumerate() {
        let get = |field: &str| -> String {
            fields
                .iter()
                .position(|f| *f == Some(field))
                .and_then(|idx| cells.get(idx))
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        };
        let mut r = ImportPreviewRow {
            row: i + 2,
            sku: get("sku"),
            name: get("name"),
            category: get("category"),
            line: get("line"),
            color: get("color"),
            size: get("size"),
            upc: get("upc"),
            msrp: get("msrp"),
            map: get("map"),
            net_price: get("net_price"),
            list_price: get("list_price"),
            brand_code: get("brand_code"),
            status: String::new(),
            detail: String::new(),
            old_list_cents: None,
            new_list_cents: None,
            old_cost_cents: None,
            new_cost_cents: None,
        };
        // Validate like the backend (validate_import_row): SKU,
        // name, list and NET required; MSRP/MAP parse if present.
        let mut errors: Vec<String> = Vec::new();
        if r.sku.is_empty() {
            errors.push("SKU is empty".into());
        }
        if r.name.is_empty() {
            errors.push("product name is empty".into());
        }
        match parse_price_cents(&r.list_price) {
            Ok(Some(v)) => r.new_list_cents = Some(v),
            Ok(None) => errors.push("list price is missing".into()),
            Err(e) => errors.push(format!("list price {e}")),
        }
        match parse_price_cents(&r.net_price) {
            Ok(Some(v)) => r.new_cost_cents = Some(v),
            Ok(None) => errors.push("net/dealer cost is missing".into()),
            Err(e) => errors.push(format!("net cost {e}")),
        }
        for (label, value) in [("MSRP", &r.msrp), ("MAP", &r.map)] {
            if let Err(e) = parse_price_cents(value) {
                errors.push(format!("{label} {e}"));
            }
        }
        let key = r.sku.to_uppercase();
        if !errors.is_empty() {
            r.status = "error".into();
            r.detail = errors.join("; ");
        } else if seen.contains(&key) {
            r.status = "duplicate".into();
            r.detail = "same SKU earlier in this file — backend fails the second row".into();
        } else {
            seen.push(key);
            match catalog
                .iter()
                .find(|(sku, ..)| sku.eq_ignore_ascii_case(&r.sku))
            {
                None => {
                    r.status = "new".into();
                    r.detail = "not in catalog — will be created (avg cost seeds at NET)".into();
                }
                Some((_, old_name, old_list, old_cost)) => {
                    r.old_list_cents = Some(*old_list);
                    r.old_cost_cents = Some(*old_cost);
                    if r.new_list_cents == Some(*old_list)
                        && r.new_cost_cents == Some(*old_cost)
                        && r.name == *old_name
                    {
                        r.status = "unchanged".into();
                        r.detail = "list/cost/name already match — skipped on Apply".into();
                    } else {
                        r.status = "update".into();
                        r.detail = "reprices existing item; avg cost + overrides preserved".into();
                    }
                }
            }
        }
        out.push(r);
    }
    Ok(out)
}

impl App {
    pub(crate) fn price_import_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Price-list CSV").strong());
                ui.add_sized(
                    [520.0, 38.0],
                    egui::TextEdit::singleline(&mut self.imp_path)
                        .hint_text("~/Downloads/price-list.csv"),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Load + preview").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.imp_load_preview();
                }
                ui.checkbox(
                    &mut self.imp_refresh_type_uom,
                    "Also refresh type/UOM from Size (opt-in)",
                );
            });
            ui.label(
                egui::RichText::new(
                    "Headers matched flexibly: sku, name/product name, list price, net/dealer/cost, msrp, map, upc, category, line, color, size, brand. Preview compares against the loaded catalog — nothing is written until Apply.",
                )
                .size(15.0)
                .color(theme.muted),
            );
            ui.label(
                egui::RichText::new(
                    "Preserved on re-import: pricing rules and customer special pricing are untouched, blank optional fields do not clear stored values, and avg cost is NOT overwritten (only new items seed avg = NET). Type/UOM refresh stays off unless ticked.",
                )
                .size(15.0)
                .color(theme.muted),
            );
        });
        ui.add_space(10.0);
        let (n_new, n_update, n_unchanged, n_dup, n_err) = (
            self.imp_rows.iter().filter(|r| r.status == "new").count(),
            self.imp_rows
                .iter()
                .filter(|r| r.status == "update")
                .count(),
            self.imp_rows
                .iter()
                .filter(|r| r.status == "unchanged")
                .count(),
            self.imp_rows
                .iter()
                .filter(|r| r.status == "duplicate")
                .count(),
            self.imp_rows.iter().filter(|r| r.status == "error").count(),
        );
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Preview: {} rows · {} new · {} update · {} unchanged · {} duplicate · {} error",
                        self.imp_rows.len(),
                        n_new, n_update, n_unchanged, n_dup, n_err
                    ))
                    .strong()
                    .color(theme.accent),
                );
                let applies = self.imp_rows.iter().filter(|r| r.applies()).count();
                if ui
                    .add_enabled(
                        applies > 0,
                        egui::Button::new(
                            egui::RichText::new(format!("Apply {applies} new/changed rows"))
                                .color(theme.on_accent),
                        )
                        .fill(theme.success),
                    )
                    .clicked()
                {
                    self.imp_apply();
                }
                if ui
                    .add_enabled(
                        n_update + n_new > 0,
                        egui::Button::new("Queue changed rows for labels"),
                    )
                    .clicked()
                {
                    self.labels_queue_from_import();
                    self.po_tab = 4;
                }
            });
            if self.edge_base.is_none() || self.session.is_none() {
                ui.label(
                    egui::RichText::new(
                        "Read-only / not signed in: preview works, Apply needs live or COPY mode + sign-in on Till. Nothing will be written until then.",
                    )
                    .size(15.0)
                    .color(theme.amber_text),
                );
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 90.0).max(120.0))
                .show(ui, |ui| {
                    if self.imp_rows.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                "Load a CSV to preview old -> new list/cost per SKU.",
                            )
                            .color(theme.muted),
                        );
                    }
                    for r in self.imp_rows.iter().take(400) {
                        let old_new = |old: Option<i64>, new: Option<i64>| match (old, new) {
                            (Some(o), Some(n)) if o != n => {
                                format!("{} -> {}", money(o), money(n))
                            }
                            (Some(o), Some(_)) => money(o),
                            (None, Some(n)) => format!("— -> {}", money(n)),
                            _ => "—".into(),
                        };
                        ui.horizontal(|ui| {
                            ui.add_sized([86.0, 28.0], egui::Label::new(format!("#{}", r.row)));
                            ui.add_sized([150.0, 28.0], egui::Label::new(&r.sku));
                            ui.add_sized([330.0, 28.0], egui::Label::new(&r.name));
                            ui.add_sized(
                                [110.0, 28.0],
                                egui::Label::new(egui::RichText::new(&r.status).strong().color(
                                    match r.status.as_str() {
                                        "new" => theme.success,
                                        "update" => theme.accent,
                                        "error" | "duplicate" => {
                                            egui::Color32::from_rgb(0xb0, 0x23, 0x2a)
                                        }
                                        _ => theme.muted,
                                    },
                                )),
                            );
                            ui.add_sized(
                                [300.0, 28.0],
                                egui::Label::new(format!(
                                    "list {} · cost {}",
                                    old_new(r.old_list_cents, r.new_list_cents),
                                    old_new(r.old_cost_cents, r.new_cost_cents)
                                )),
                            );
                        });
                        if r.status == "error" || r.status == "duplicate" {
                            ui.label(
                                egui::RichText::new(format!("    {}", r.detail))
                                    .size(14.0)
                                    .color(egui::Color32::from_rgb(0xb0, 0x23, 0x2a)),
                            );
                        }
                    }
                    if self.imp_rows.len() > 400 {
                        ui.label(
                            egui::RichText::new(format!(
                                "… {} more rows not shown (Apply still posts all valid rows)",
                                self.imp_rows.len() - 400
                            ))
                            .color(theme.muted),
                        );
                    }
                    for line in &self.imp_result_lines {
                        ui.label(egui::RichText::new(line).size(15.0));
                    }
                });
        });
        self.price_ops_status(ui);
    }

    pub(crate) fn imp_load_preview(&mut self) {
        let path = expand_home_path(&self.imp_path, &home_dir());
        if path.is_empty() {
            self.status_msg = Some((true, "Enter the CSV path first (~/… works).".into()));
            return;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.status_msg = Some((true, format!("Could not read {path}: {e}")));
                return;
            }
        };
        self.imp_preview_from_text(&text, &path);
    }

    pub(crate) fn imp_preview_from_text(&mut self, text: &str, source: &str) {
        let catalog: Vec<(String, String, i64, i64)> = self
            .products
            .iter()
            .map(|p| (p.sku.clone(), p.name.clone(), p.list_cents, p.cost_cents))
            .collect();
        match build_import_preview(text, &catalog) {
            Ok(rows) => {
                let applies = rows.iter().filter(|r| r.applies()).count();
                self.status_msg = Some((
                    false,
                    format!(
                        "{source}: {} rows previewed, {applies} new/changed. Nothing written yet.",
                        rows.len()
                    ),
                ));
                self.imp_rows = rows;
                self.imp_result_lines.clear();
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn imp_apply(&mut self) {
        let valid: Vec<ImportPreviewRow> = self
            .imp_rows
            .iter()
            .filter(|r| r.applies())
            .cloned()
            .collect();
        if valid.is_empty() {
            self.status_msg = Some((true, "No new/changed valid rows to apply.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Applying price import") else {
            return;
        };
        let (mut created, mut updated, mut failed) = (0usize, 0usize, 0usize);
        let mut lines: Vec<String> = Vec::new();
        for chunk in valid.chunks(1000) {
            let body = serde_json::json!({
                "rows": chunk.iter().map(|r| r.to_json()).collect::<Vec<_>>(),
                "refresh_type_uom": self.imp_refresh_type_uom,
            });
            match http_post(&base, "/pos/inventory/import", &body, Some(&tok)) {
                Ok((200 | 201, v)) => {
                    created += v["created"].as_u64().unwrap_or(0) as usize;
                    updated += v["updated"].as_u64().unwrap_or(0) as usize;
                    failed += v["failed"].as_u64().unwrap_or(0) as usize;
                    if let Some(failures) = v["failures"].as_array() {
                        for f in failures {
                            lines.push(format!(
                                "FAILED row {} {}: {}",
                                cell_text(&f["row"]),
                                f["sku"].as_str().unwrap_or(""),
                                f["reason"].as_str().unwrap_or("")
                            ));
                        }
                    }
                }
                Ok((st, v)) => {
                    self.imp_result_lines = lines;
                    self.status_msg = Some((
                        true,
                        format!(
                            "Import stopped: {} (created {created}, updated {updated} so far)",
                            edge_error(st, &v)
                        ),
                    ));
                    self.reload_catalog();
                    return;
                }
                Err(e) => {
                    self.imp_result_lines = lines;
                    self.status_msg = Some((true, format!("Import stopped: {e}")));
                    self.reload_catalog();
                    return;
                }
            }
        }
        lines.insert(
            0,
            format!(
                "Applied: {created} created, {updated} updated, {failed} failed. Pricing rules / special pricing untouched; avg cost preserved."
            ),
        );
        self.imp_result_lines = lines;
        self.status_msg = Some((
            failed > 0,
            format!("Price import done: {created} created, {updated} updated, {failed} failed."),
        ));
        self.reload_catalog();
        // Re-classify against the fresh catalog so the preview
        // stops claiming rows still need applying.
        let catalog: Vec<(String, String, i64, i64)> = self
            .products
            .iter()
            .map(|p| (p.sku.clone(), p.name.clone(), p.list_cents, p.cost_cents))
            .collect();
        for r in self.imp_rows.iter_mut() {
            if r.applies() {
                if let Some((_, _, list, cost)) = catalog
                    .iter()
                    .find(|(sku, ..)| sku.eq_ignore_ascii_case(&r.sku))
                {
                    r.old_list_cents = Some(*list);
                    r.old_cost_cents = Some(*cost);
                    r.status = "unchanged".into();
                    r.detail = "applied".into();
                }
            }
        }
    }
    pub(crate) fn demo_price_import_rows(&mut self) {
        self.screen = Screen::Purchasing;
        self.po_tab = 3;
        self.imp_path = "~/Downloads/bm-price-list.csv".into();
        let catalog: Vec<(String, String, i64, i64)> = vec![
            (
                "F4031X-001".into(),
                "Regal Select Eggshell Gallon".into(),
                9899,
                5774,
            ),
            ("8110-001".into(), "Sansin SDF Gallon".into(), 8499, 4200),
        ];
        let csv = "SKU,Product Name,List Price,NET Price,MSRP,Product UPC,Category,Size,Brand Code\n\
                   F4031X-001,\"Regal Select Eggshell Gallon\",104.99,61.25,112.99,023906119027,REGAL,001,BMC\n\
                   8110-001,Sansin SDF Gallon,84.99,42.00,,,\n\
                   NEW-100,Demo New Primer Gallon,59.99,31.50,,012345678905,PRIMER,001,DEMO\n\
                   BAD-1,,not-a-price,10.00,,,,\n";
        if let Ok(rows) = build_import_preview(csv, &catalog) {
            self.imp_rows = rows;
        }
        self.status_msg = Some((
            false,
            "DEMO price-import preview (seed rows) — Load + preview reads a real CSV.".into(),
        ));
    }
}
