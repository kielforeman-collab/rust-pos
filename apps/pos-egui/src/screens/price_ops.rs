//! Slice 19 v0.21.0: price import + shelf labels + EDI — GUI
//! over existing backend only (POST /pos/inventory/import,
//! rp-hw label ZPL, /edi/* edge routes). Nothing is rebuilt and
//! nothing is oversold:
//! * import upserts by SKU; pricing rules / customer special
//!   pricing are untouched, blank optional fields never clear
//!   stored values, avg_cost is preserved on re-import (only
//!   creation seeds avg = NET), type/UOM refresh is opt-in.
//! * labels are shelf tags; barcode is UPC when present, else
//!   the SKU (labelled as such). Sending ZPL only proves bytes
//!   were accepted by the host — never that a tag printed.
//! * EDI transport is the LocalSftpStandIn file drop ONLY: no
//!   vendor delivery, no SSH, no confirmation. 832
//!   mark-applied records a review and reprices NOTHING. The
//!   Benjamin Moore Retailer Gateway is portal-only (no EDI
//!   feed here); the EDI shape is 850 out / 810 back, no 846.

use crate::*;

/// One price-import preview row (parsed CSV + classification
/// against the loaded catalog).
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

/// One queued shelf label.
#[derive(Clone)]
pub(crate) struct LabelQueueRow {
    pub(crate) sku: String,
    pub(crate) name: String,
    pub(crate) upc: String,
    pub(crate) list_cents: i64,
    pub(crate) copies: String,
}

impl LabelQueueRow {
    /// Barcode printed on the tag + where it came from. UPC when
    /// the item has one; otherwise the SKU, said plainly so a
    /// scan failure at the till is not a mystery.
    pub(crate) fn barcode(&self) -> (String, &'static str) {
        if self.upc.trim().is_empty() {
            (self.sku.clone(), "SKU (no UPC on item)")
        } else {
            (self.upc.trim().to_string(), "UPC")
        }
    }
    pub(crate) fn copies_n(&self) -> Option<usize> {
        match self.copies.trim().parse::<usize>() {
            Ok(n) if (1..=999).contains(&n) => Some(n),
            _ => None,
        }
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

fn home_dir() -> String {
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

/// ZPL for the whole queue (shelf tags, copies expanded).
/// Money::from_minor_units is scale-4 (amount × 10000), so
/// cents are multiplied by 100 — passing cents raw would print
/// a price 100× too small.
pub(crate) fn label_queue_zpl(queue: &[LabelQueueRow]) -> Result<String, String> {
    if queue.is_empty() {
        return Err("Label queue is empty — search and add items first.".into());
    }
    let mut out = String::new();
    for row in queue {
        let copies = row
            .copies_n()
            .ok_or_else(|| format!("{}: copies must be 1–999.", row.sku))?;
        let (barcode, _) = row.barcode();
        let zpl = rp_hw::label::shelf_label_zpl(
            &row.sku,
            &row.name,
            rp_domain::Money::from_minor_units(row.list_cents * 100, rp_domain::Currency::Cad),
            &barcode,
        );
        for _ in 0..copies {
            out.push_str(&zpl);
        }
    }
    Ok(out)
}

impl App {
    fn price_ops_status(&mut self, ui: &mut egui::Ui) {
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                egui::Color32::from_rgb(0xb0, 0x23, 0x2a)
            } else {
                self.theme.accent_dark
            }));
        }
    }

    // ---------- Price import ----------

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
}

impl App {
    // ---------- Labels ----------

    pub(crate) fn labels_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.label_host.is_empty() && !self.hw_zpl_host.trim().is_empty() {
            self.label_host = self.hw_zpl_host.trim().to_string();
            if self.label_port.is_empty() {
                self.label_port = self.hw_zpl_port.trim().to_string();
            }
        }
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Find item").strong());
                ui.add_sized(
                    [360.0, 38.0],
                    egui::TextEdit::singleline(&mut self.label_search)
                        .hint_text("SKU or name — click result to queue a shelf tag"),
                );
                if ui.button("Queue changed price-import rows").clicked() {
                    self.labels_queue_from_import();
                }
                if ui.button("Clear queue").clicked() {
                    self.label_queue.clear();
                    self.status_msg = Some((false, "Label queue cleared.".into()));
                }
            });
            let q = self.label_search.trim().to_lowercase();
            if !q.is_empty() {
                let hits: Vec<usize> = self
                    .products
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.search_text.contains(&q))
                    .take(6)
                    .map(|(i, _)| i)
                    .collect();
                for i in hits {
                    let p = self.products[i].clone();
                    if ui
                        .button(format!(
                            "{}  {}  {}  {}",
                            p.sku,
                            p.name,
                            money(p.list_cents),
                            if p.upc.trim().is_empty() {
                                "barcode: SKU (no UPC)"
                            } else {
                                "barcode: UPC"
                            }
                        ))
                        .clicked()
                    {
                        self.labels_add(LabelQueueRow {
                            sku: p.sku.clone(),
                            name: p.name.clone(),
                            upc: p.upc.clone(),
                            list_cents: p.list_cents,
                            copies: "1".into(),
                        });
                        self.label_search.clear();
                    }
                }
            }
            ui.label(
                egui::RichText::new(
                    "Shelf tags (ZPL): name, SKU, list price, Code 128 barcode — UPC when the item has one, otherwise the SKU (labelled in the queue).",
                )
                .size(15.0)
                .color(theme.muted),
            );
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            let total: usize = self
                .label_queue
                .iter()
                .map(|r| r.copies_n().unwrap_or(0))
                .sum();
            ui.label(
                egui::RichText::new(format!(
                    "Queue: {} item(s), {total} tag(s)",
                    self.label_queue.len()
                ))
                .strong()
                .color(theme.accent),
            );
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 170.0).max(110.0))
                .show(ui, |ui| {
                    if self.label_queue.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                "Queue is empty — search above, or queue changed rows from a price-import preview.",
                            )
                            .color(theme.muted),
                        );
                    }
                    let mut remove: Option<usize> = None;
                    for (i, row) in self.label_queue.iter_mut().enumerate() {
                        let (barcode, source) = row.barcode();
                        ui.horizontal(|ui| {
                            ui.add_sized([150.0, 30.0], egui::Label::new(&row.sku));
                            ui.add_sized([360.0, 30.0], egui::Label::new(&row.name));
                            ui.add_sized(
                                [90.0, 30.0],
                                egui::Label::new(money(row.list_cents)),
                            );
                            ui.add_sized(
                                [250.0, 30.0],
                                egui::Label::new(format!("{barcode} · {source}")),
                            );
                            ui.label("Copies");
                            ui.add_sized(
                                [56.0, 32.0],
                                egui::TextEdit::singleline(&mut row.copies),
                            );
                            if ui.button("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        self.label_queue.remove(i);
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.label_queue.is_empty(),
                        egui::Button::new("Save ZPL to Downloads"),
                    )
                    .clicked()
                {
                    self.labels_save_zpl();
                }
                ui.label("ZPL host");
                ui.add_sized(
                    [180.0, 36.0],
                    egui::TextEdit::singleline(&mut self.label_host).hint_text("printer IP/host"),
                );
                ui.label("Port");
                ui.add_sized(
                    [80.0, 36.0],
                    egui::TextEdit::singleline(&mut self.label_port).hint_text("9100"),
                );
                if ui
                    .add_enabled(
                        !self.label_queue.is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Send ZPL to printer").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.labels_send_zpl();
                }
            });
            if self.label_host.trim().is_empty() {
                ui.label(
                    egui::RichText::new(
                        "No ZPL printer configured (Settings -> Hardware, or type host/port here). Saving the ZPL file to Downloads still works.",
                    )
                    .size(15.0)
                    .color(theme.amber_text),
                );
            }
        });
        self.price_ops_status(ui);
    }

    pub(crate) fn labels_add(&mut self, row: LabelQueueRow) {
        if let Some(existing) = self
            .label_queue
            .iter_mut()
            .find(|r| r.sku.eq_ignore_ascii_case(&row.sku))
        {
            let n = existing.copies_n().unwrap_or(1) + 1;
            existing.copies = n.to_string();
            existing.list_cents = row.list_cents;
            if existing.upc.trim().is_empty() {
                existing.upc = row.upc;
            }
        } else {
            self.label_queue.push(row);
        }
    }

    pub(crate) fn labels_queue_from_import(&mut self) {
        let changed: Vec<ImportPreviewRow> = self
            .imp_rows
            .iter()
            .filter(|r| r.applies())
            .cloned()
            .collect();
        if changed.is_empty() {
            self.status_msg = Some((
                true,
                "No changed rows in the price-import preview — load a CSV on Price import first."
                    .into(),
            ));
            return;
        }
        let n = changed.len();
        for r in changed {
            // New list price goes on the tag; UPC from the file,
            // else the catalog row.
            let upc = if r.upc.trim().is_empty() {
                self.products
                    .iter()
                    .find(|p| p.sku.eq_ignore_ascii_case(&r.sku))
                    .map(|p| p.upc.clone())
                    .unwrap_or_default()
            } else {
                r.upc.clone()
            };
            self.labels_add(LabelQueueRow {
                sku: r.sku,
                name: r.name,
                upc,
                list_cents: r.new_list_cents.unwrap_or(0),
                copies: "1".into(),
            });
        }
        self.status_msg = Some((
            false,
            format!("{n} changed price-import row(s) queued for shelf labels (new list price)."),
        ));
    }

    pub(crate) fn labels_save_zpl(&mut self) {
        let zpl = match label_queue_zpl(&self.label_queue) {
            Ok(z) => z,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        let dir = std::path::PathBuf::from(home_dir()).join("Downloads");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.status_msg = Some((true, format!("Could not create {}: {e}", dir.display())));
            return;
        }
        let path = dir.join("shelf-labels.zpl");
        match std::fs::write(&path, &zpl) {
            Ok(()) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Saved {} bytes of ZPL to {} (overwrites previous shelf-labels.zpl).",
                        zpl.len(),
                        path.display()
                    ),
                ))
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Could not write {}: {e}", path.display())))
            }
        }
    }

    pub(crate) fn labels_send_zpl(&mut self) {
        use std::io::Write;
        use std::net::ToSocketAddrs;
        let host = self.label_host.trim().to_string();
        if host.is_empty() {
            self.status_msg = Some((
                true,
                "No ZPL printer configured — set host/port here or in Settings -> Hardware. The ZPL file can still be saved to Downloads."
                    .into(),
            ));
            return;
        }
        let port: u16 = match self.label_port.trim().parse() {
            Ok(p) if p > 0 => p,
            _ if self.label_port.trim().is_empty() => 9100,
            _ => {
                self.status_msg = Some((true, "ZPL port must be a number (usually 9100).".into()));
                return;
            }
        };
        let zpl = match label_queue_zpl(&self.label_queue) {
            Ok(z) => z,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        let addr = match format!("{host}:{port}").to_socket_addrs() {
            Ok(mut it) => match it.next() {
                Some(a) => a,
                None => {
                    self.status_msg = Some((true, format!("{host}:{port} did not resolve.")));
                    return;
                }
            },
            Err(e) => {
                self.status_msg = Some((true, format!("{host}:{port}: {e}")));
                return;
            }
        };
        let timeout = std::time::Duration::from_secs(5);
        match std::net::TcpStream::connect_timeout(&addr, timeout) {
            Ok(mut stream) => {
                let _ = stream.set_write_timeout(Some(timeout));
                match stream.write_all(zpl.as_bytes()) {
                    Ok(()) => {
                        let _ = stream.shutdown(std::net::Shutdown::Write);
                        self.status_msg = Some((
                            false,
                            format!(
                                "{} bytes accepted by {host}:{port} — check the tag printed and scans. (Accepted bytes are not proof of print.)",
                                zpl.len()
                            ),
                        ));
                    }
                    Err(e) => {
                        self.status_msg =
                            Some((true, format!("Writing to {host}:{port} failed: {e}")))
                    }
                }
            }
            Err(e) => {
                self.status_msg = Some((
                    true,
                    format!("Could not connect to ZPL printer {host}:{port}: {e}"),
                ))
            }
        }
    }
}

/// Intake doc types: (label, wire value).
pub(crate) const EDI_DOC_TYPES: [(&str, &str); 5] = [
    ("856 ASN (shipment)", "856"),
    ("810 invoice", "810"),
    ("855 PO acknowledgment", "855"),
    ("832 price catalog", "832"),
    ("CSV (ASN/invoice rows)", "csv"),
];

impl App {
    // ---------- EDI ----------

    pub(crate) fn edi_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.edi_vendor.trim().is_empty() && !self.po_vendor.trim().is_empty() {
            self.edi_vendor = self.po_vendor.clone();
        }
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(
                    "Honest limits: transport is a LOCAL file drop only (LocalSftpStandIn) — staging an 850 here does NOT deliver anything to a vendor, there is no SSH/confirmation, and nothing is ever \"submitted\". Benjamin Moore Retailer Gateway is portal-only (no EDI feed in this app). EDI shape: 850 out, 810 back — no 846 inventory feed. 832 mark-applied records a review only and reprices NOTHING (use Price import to actually reprice).",
                )
                .size(15.0)
                .color(theme.amber_text),
            );
            ui.horizontal(|ui| {
                if ui.button("Refresh POs").clicked() {
                    self.po_refresh();
                }
                ui.label(egui::RichText::new("Vendor").strong());
                ui.add_sized(
                    [220.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_vendor),
                );
                ui.label("850 drop folder (blank = store only)");
                ui.add_sized(
                    [300.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_out_dir).hint_text("~/edi-drop"),
                );
            });
            if self.po_list.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "Refresh POs in COPY/live mode + sign-in to pick a purchase order.",
                    )
                    .color(theme.muted),
                );
            }
            for (i, (_, num, vs, tot)) in self.po_list.clone().iter().enumerate() {
                ui.radio_value(&mut self.po_pick, i, format!("{num}  {vs}  {tot}"));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.po_list.is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Stage 850 (local only)").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.edi_send_850();
                }
                if ui
                    .add_enabled(!self.po_list.is_empty(), egui::Button::new("Documents"))
                    .clicked()
                {
                    self.edi_documents();
                }
                if ui
                    .add_enabled(
                        !self.po_list.is_empty(),
                        egui::Button::new("Three-way match"),
                    )
                    .clicked()
                {
                    self.edi_three_way();
                }
                if ui.button("Transport records").clicked() {
                    self.edi_transport();
                }
            });
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Intake").strong().color(theme.accent));
                egui::ComboBox::from_id_salt("edi_doc_type")
                    .width(220.0)
                    .selected_text(EDI_DOC_TYPES[self.edi_doc_type.min(4)].0)
                    .show_ui(ui, |ui| {
                        for (i, (label, _)) in EDI_DOC_TYPES.iter().enumerate() {
                            ui.selectable_value(&mut self.edi_doc_type, i, *label);
                        }
                    });
                ui.label("or file");
                ui.add_sized(
                    [300.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_intake_path)
                        .hint_text("~/Downloads/vendor-doc.x12 (blank = paste below)"),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Intake document").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.edi_intake();
                }
            });
            ui.add_sized(
                [ui.available_width(), 74.0],
                egui::TextEdit::multiline(&mut self.edi_intake_text)
                    .hint_text("Paste X12 (856/810/855/832) or CSV intake rows here…")
                    .font(egui::FontId::new(14.0, egui::FontFamily::Monospace)),
            );
            ui.horizontal(|ui| {
                ui.label("832 price-application id");
                ui.add_sized(
                    [320.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_price_app_id),
                );
                if ui.button("View report").clicked() {
                    self.edi_price_app_view();
                }
                ui.label("Reviewed by");
                ui.add_sized(
                    [160.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_reviewed_by),
                );
                if ui.button("Mark reviewed/applied*").clicked() {
                    self.edi_price_app_mark();
                }
            });
            ui.label(
                egui::RichText::new(
                    "* Records the review decision only — reprices nothing. Apply real prices via Price import.",
                )
                .size(14.0)
                .color(theme.muted),
            );
            ui.horizontal(|ui| {
                ui.label("Vendor catalog CSV");
                ui.add_sized(
                    [360.0, 36.0],
                    egui::TextEdit::singleline(&mut self.edi_catalog_path)
                        .hint_text("~/Downloads/vendor-catalog.csv"),
                );
                if ui.button("Import catalog CSV").clicked() {
                    self.edi_catalog_import();
                }
                ui.label(
                    egui::RichText::new(
                        "vendor_sku,description,cost,list_price,uom,barcode (parse only)",
                    )
                    .size(14.0)
                    .color(theme.muted),
                );
            });
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 60.0).max(90.0))
                .show(ui, |ui| {
                    if self.edi_lines.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                "EDI results show here as readable lines. Errors are shown plainly — nothing is faked as sent.",
                            )
                            .color(theme.muted),
                        );
                    }
                    for line in &self.edi_lines {
                        ui.label(egui::RichText::new(line).size(15.0));
                    }
                });
        });
        self.price_ops_status(ui);
    }

    fn edi_picked_po(&mut self) -> Option<(String, String)> {
        match self.po_list.get(self.po_pick) {
            Some((id, num, _, _)) if uuid::Uuid::parse_str(id).is_ok() => {
                Some((id.clone(), num.clone()))
            }
            Some((_, num, _, _)) => {
                self.status_msg = Some((
                    true,
                    format!("{num} has no real PO id (demo row?) — Refresh POs first."),
                ));
                None
            }
            None => {
                self.status_msg = Some((true, "Pick a purchase order first.".into()));
                None
            }
        }
    }

    fn edi_show(&mut self, title: &str, v: &serde_json::Value) {
        let mut lines = vec![title.to_string()];
        lines.extend(flatten_json(v, 90));
        self.edi_lines = lines;
    }

    pub(crate) fn edi_send_850(&mut self) {
        let Some((po_id, num)) = self.edi_picked_po() else {
            return;
        };
        let Some((base, tok)) = self.edge_auth("Staging an 850") else {
            return;
        };
        let out_dir = expand_home_path(&self.edi_out_dir, &home_dir());
        let body = serde_json::json!({
            "out_dir": if out_dir.is_empty() { serde_json::Value::Null } else { serde_json::json!(out_dir) }
        });
        match http_post(
            &base,
            &format!("/edi/purchase-orders/{po_id}/send"),
            &body,
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                let written = v["written_to"].as_str().map(str::to_string);
                let mut lines = vec![
                    format!(
                        "{num}: 850 built and stored locally (doc {}). NOT delivered to any vendor — local file drop only.",
                        v["doc_id"].as_str().unwrap_or("?")
                    ),
                    match &written {
                        Some(path) => format!("Staged at {path} (outbox/ under your drop folder)."),
                        None => "No drop folder given — stored only, no file staged.".into(),
                    },
                    "X12 preview (first segments):".into(),
                ];
                let x12 = v["x12_850"].as_str().unwrap_or("");
                lines.extend(
                    x12.split('~')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .take(14),
                );
                self.edi_lines = lines;
                self.status_msg = Some((
                    false,
                    format!("{num}: 850 staged locally — not sent to the vendor."),
                ));
                self.po_refresh();
            }
            Ok((st, v)) => {
                self.edi_lines = vec![format!("{num}: 850 refused — {}", plain_edge_error(st, &v))];
                self.status_msg = Some((true, edge_error(st, &v)));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_intake(&mut self) {
        let vendor = self.edi_vendor.trim().to_string();
        if vendor.is_empty() {
            self.status_msg = Some((true, "Vendor is required for intake.".into()));
            return;
        }
        let path = expand_home_path(&self.edi_intake_path, &home_dir());
        let raw = if path.is_empty() {
            self.edi_intake_text.clone()
        } else {
            match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    self.status_msg = Some((true, format!("Could not read {path}: {e}")));
                    return;
                }
            }
        };
        if raw.trim().is_empty() {
            self.status_msg = Some((true, "Paste the document or give a file path.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("EDI intake") else {
            return;
        };
        let related = self
            .po_list
            .get(self.po_pick)
            .and_then(|(id, ..)| uuid::Uuid::parse_str(id).ok())
            .map(|u| serde_json::json!(u.to_string()))
            .unwrap_or(serde_json::Value::Null);
        let body = serde_json::json!({
            "doc_type": EDI_DOC_TYPES[self.edi_doc_type.min(4)].1,
            "raw_text": raw,
            "vendor_id": vendor,
            "related_po_id": related,
        });
        match http_post(&base, "/edi/intake", &body, Some(&tok)) {
            Ok((200 | 201, v)) => {
                if let Some(id) = v["price_application_id"].as_str() {
                    self.edi_price_app_id = id.to_string();
                }
                let mut lines = vec![
                    format!(
                        "Intake stored: {} doc {} · parsed {} · linked PO {}",
                        v["doc_type"].as_str().unwrap_or("?"),
                        v["doc_id"].as_str().unwrap_or("?"),
                        v["parsed"].as_bool().unwrap_or(false),
                        v["related_po_id"].as_str().unwrap_or("(none)")
                    ),
                    v["note"].as_str().unwrap_or("").to_string(),
                ];
                if let Some(id) = v["price_application_id"].as_str() {
                    lines.push(format!(
                        "832 price-apply report {id} is pending review — marking it applied reprices nothing."
                    ));
                }
                if !v["ack_application"].is_null() {
                    lines.push("855 ack application (report only, PO not mutated):".into());
                    lines.extend(flatten_json(&v["ack_application"], 40));
                }
                lines.push("Parsed document:".into());
                lines.extend(flatten_json(&v["parsed_json"], 60));
                self.edi_lines = lines;
                self.status_msg = Some((false, "EDI document intaken and stored.".into()));
            }
            Ok((st, v)) => {
                self.edi_lines = vec![format!("Intake refused — {}", plain_edge_error(st, &v))];
                self.status_msg = Some((true, edge_error(st, &v)));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_documents(&mut self) {
        let Some((po_id, num)) = self.edi_picked_po() else {
            return;
        };
        let Some((base, tok)) = self.edge_auth("Listing EDI documents") else {
            return;
        };
        match http_get(&base, &format!("/edi/documents?po_id={po_id}"), Some(&tok)) {
            Ok((200, v)) => {
                let n = v.as_array().map(|a| a.len()).unwrap_or(0);
                self.edi_show(&format!("{num}: {n} EDI document(s)"), &v);
                self.status_msg = Some((false, format!("{n} EDI document(s) for {num}.")));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_three_way(&mut self) {
        let Some((po_id, num)) = self.edi_picked_po() else {
            return;
        };
        let Some((base, tok)) = self.edge_auth("Three-way match") else {
            return;
        };
        match http_get(
            &base,
            &format!("/edi/three-way-match?po_id={po_id}"),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                self.edi_show(
                    &format!("{num}: three-way match (ordered vs shipped vs billed)"),
                    &v,
                );
                self.status_msg = Some((false, format!("Three-way match loaded for {num}.")));
            }
            Ok((st, v)) => {
                self.edi_lines = vec![format!(
                    "{num}: three-way match unavailable — {}",
                    plain_edge_error(st, &v)
                )];
                self.status_msg = Some((true, edge_error(st, &v)));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_price_app_view(&mut self) {
        let id = self.edi_price_app_id.trim().to_string();
        if uuid::Uuid::parse_str(&id).is_err() {
            self.status_msg = Some((
                true,
                "Enter a valid 832 price-application id (filled in automatically after an 832 intake)."
                    .into(),
            ));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Viewing price-application report") else {
            return;
        };
        match http_get(&base, &format!("/edi/price-applications/{id}"), Some(&tok)) {
            Ok((200, v)) => {
                self.edi_show(
                    "832 price-apply report (review record — reprices nothing)",
                    &v,
                );
                self.status_msg = Some((false, "Price-application report loaded.".into()));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_price_app_mark(&mut self) {
        let id = self.edi_price_app_id.trim().to_string();
        if uuid::Uuid::parse_str(&id).is_err() {
            self.status_msg = Some((true, "Enter a valid 832 price-application id first.".into()));
            return;
        }
        let reviewed_by = if self.edi_reviewed_by.trim().is_empty() {
            self.session
                .as_ref()
                .map(|(_, name)| name.clone())
                .unwrap_or_default()
        } else {
            self.edi_reviewed_by.trim().to_string()
        };
        if reviewed_by.is_empty() {
            self.status_msg = Some((true, "Reviewed by is required.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Marking price application reviewed") else {
            return;
        };
        match http_post(
            &base,
            &format!("/edi/price-applications/{id}/mark-applied"),
            &serde_json::json!({"reviewed_by": reviewed_by}),
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                self.edi_show(
                    "Marked reviewed/applied — review record only, NO prices were changed. Use Price import to reprice.",
                    &v,
                );
                self.status_msg = Some((
                    false,
                    "Review recorded. Nothing was repriced by this step.".into(),
                ));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_catalog_import(&mut self) {
        let vendor = self.edi_vendor.trim().to_string();
        if vendor.is_empty() {
            self.status_msg = Some((true, "Vendor is required for catalog import.".into()));
            return;
        }
        let path = expand_home_path(&self.edi_catalog_path, &home_dir());
        if path.is_empty() {
            self.status_msg = Some((true, "Enter the vendor catalog CSV path.".into()));
            return;
        }
        let csv_text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.status_msg = Some((true, format!("Could not read {path}: {e}")));
                return;
            }
        };
        let Some((base, tok)) = self.edge_auth("Importing vendor catalog") else {
            return;
        };
        match http_post(
            &base,
            "/edi/catalog/import",
            &serde_json::json!({"csv_text": csv_text, "vendor_id": vendor}),
            Some(&tok),
        ) {
            Ok((200 | 201, v)) => {
                let imported = v["imported"].as_u64().unwrap_or(0);
                let mut lines = vec![format!(
                    "Catalog CSV parsed for {vendor}: {imported} valid item(s). Parse/report only — no products created or repriced."
                )];
                if let Some(items) = v["items"].as_array() {
                    lines.extend(items.iter().take(30).map(|it| {
                        format!(
                            "{} {} · cost {} · list {} · {}",
                            it["vendor_sku"].as_str().unwrap_or(""),
                            it["description"].as_str().unwrap_or(""),
                            cell_text(&it["cost"]),
                            cell_text(&it["list_price"]),
                            it["uom"].as_str().unwrap_or("")
                        )
                    }));
                }
                if let Some(errors) = v["errors"].as_array() {
                    lines.extend(errors.iter().map(|e| {
                        format!(
                            "ERROR row {}: {}",
                            cell_text(&e["row"]),
                            e["message"].as_str().unwrap_or("")
                        )
                    }));
                }
                self.edi_lines = lines;
                self.status_msg = Some((false, format!("Catalog parsed: {imported} item(s).")));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn edi_transport(&mut self) {
        let vendor = self.edi_vendor.trim().to_string();
        if vendor.is_empty() {
            self.status_msg = Some((true, "Vendor is required for transport records.".into()));
            return;
        }
        let Some((base, tok)) = self.edge_auth("Listing transport records") else {
            return;
        };
        match http_get(
            &base,
            &format!("/edi/transport?vendor_id={}", url_encode(&vendor)),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                let n = v.as_array().map(|a| a.len()).unwrap_or(0);
                self.edi_show(
                    &format!(
                        "Transport records for {vendor}: {n} (local file-drop audit only — \"sent\" here means staged locally, never delivered)"
                    ),
                    &v,
                );
                self.status_msg = Some((false, format!("{n} transport record(s).")));
            }
            Ok((st, v)) => self.status_msg = Some((true, edge_error(st, &v))),
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    // ---------- Demo rows (labelled, layout preview) ----------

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

    pub(crate) fn demo_labels_rows(&mut self) {
        self.screen = Screen::Purchasing;
        self.po_tab = 4;
        self.label_queue = vec![
            LabelQueueRow {
                sku: "F4031X-001".into(),
                name: "Regal Select Eggshell Gallon (DEMO)".into(),
                upc: "023906119027".into(),
                list_cents: 10499,
                copies: "2".into(),
            },
            LabelQueueRow {
                sku: "8110-001".into(),
                name: "Sansin SDF Gallon (DEMO)".into(),
                upc: String::new(),
                list_cents: 8499,
                copies: "1".into(),
            },
        ];
        self.status_msg = Some((
            false,
            "DEMO label queue (seed rows) — search queues real catalog items.".into(),
        ));
    }

    pub(crate) fn demo_edi_rows(&mut self) {
        self.screen = Screen::Purchasing;
        self.po_tab = 5;
        self.edi_vendor = "Benjamin Moore".into();
        self.po_list = vec![(
            "demo-po".into(),
            "PO-DEMO-0001".into(),
            "Benjamin Moore · draft (DEMO)".into(),
            money(15000),
        )];
        self.po_pick = 0;
        self.edi_lines = vec![
            "DEMO rows (seed data) — Refresh POs pulls real orders.".into(),
            "PO-DEMO-0001: 850 would stage locally only — NOT delivered to any vendor.".into(),
            "832 mark-applied records a review and reprices nothing.".into(),
        ];
        self.status_msg = Some((
            false,
            "DEMO EDI rows (seed data) — local file drop only, never vendor delivery.".into(),
        ));
    }
}
