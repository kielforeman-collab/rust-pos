//! Ticket autosave draft + invoice/packing text rendering.
//! Slice 16 modular split step 5: moved verbatim from
//! main.rs, pub(crate) visibility only.
use crate::*;

/// Ticket autosave draft (slice 9): cart + customer/job/PO/tender
/// persisted on every mutation so a crash/power loss never loses
/// the ticket. Local file only — never the store DB.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct DraftLine {
    pub(crate) product_id: String,
    pub(crate) sku: String,
    pub(crate) qty: i64,
    pub(crate) note: Option<String>,
    /// Slice 20 F3 Misc line: entered description + unit price.
    #[serde(default)]
    pub(crate) misc_desc: Option<String>,
    #[serde(default)]
    pub(crate) misc_unit_cents: Option<i64>,
    /// Slice 21 line discount/override (unit cents, pct x100,
    /// reason) — a recovered ticket keeps its manual price.
    #[serde(default)]
    pub(crate) disc_unit_cents: Option<i64>,
    #[serde(default)]
    pub(crate) disc_pct_x100: Option<i64>,
    #[serde(default)]
    pub(crate) disc_reason: Option<String>,
    /// Slice 27 selected alternate UOM code (`None` = base).
    /// Serde-default so pre-slice27 drafts load unchanged.
    #[serde(default)]
    pub(crate) uom: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct DraftTicket {
    pub(crate) version: u32,
    pub(crate) saved_unix: u64,
    pub(crate) lines: Vec<DraftLine>,
    pub(crate) customer_id: Option<String>,
    pub(crate) customer_label: String,
    pub(crate) price_level: usize,
    pub(crate) job_name: String,
    pub(crate) po_number: String,
    pub(crate) tender_kind: usize,
    pub(crate) cash_text: String,
    /// Slice 27 second parallel tender column.
    #[serde(default)]
    pub(crate) tender2_kind: usize,
    #[serde(default)]
    pub(crate) tender2_text: String,
    /// Slice 20: salesperson pick + order type survive a crash.
    #[serde(default)]
    pub(crate) salesperson_id: Option<String>,
    #[serde(default)]
    pub(crate) order_type: usize,
    /// Slice 21 picked customer job (contract pricing).
    #[serde(default)]
    pub(crate) job_id: Option<String>,
}

/// Current draft schema version. Slice 24 (v2) changed the tender
/// kind index order from [Cash, Card, Charge] to
/// [Cash, Visa, Mastercard, Amex, Debit, E-Transfer, On Account].
pub(crate) const DRAFT_VERSION: u32 = 2;

/// Map a stored draft's tender_kind into the current index order.
/// v1: 0 Cash -> 0, 1 Card -> 1 Visa, 2 Charge -> 6 On Account.
/// v2: clamp to the 0..6 PAYMENT_KINDS range. Pure for selftest.
pub(crate) fn map_draft_tender_kind(version: u32, kind: usize) -> usize {
    match version {
        1 => match kind {
            0 => 0,
            1 => 1,
            2 => 6,
            _ => 0,
        },
        _ => kind.min(PAYMENT_KINDS.len() - 1),
    }
}

pub(crate) fn draft_path() -> std::path::PathBuf {
    if let Ok(v) = std::env::var("RP_EGUI_DRAFT_PATH") {
        if !v.trim().is_empty() {
            return std::path::PathBuf::from(v);
        }
    }
    config_path()
        .parent()
        .map(|d| d.join("ticket-draft.json"))
        .unwrap_or_else(|| std::path::PathBuf::from("ticket-draft.json"))
}

pub(crate) fn save_draft_to(path: &std::path::Path, draft: &DraftTicket) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // Write-then-rename so a power cut mid-write cannot leave a
    // torn draft as the only copy.
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(draft).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub(crate) fn load_draft_from(path: &std::path::Path) -> Option<DraftTicket> {
    let text = std::fs::read_to_string(path).ok()?;
    let draft: DraftTicket = serde_json::from_str(&text).ok()?;
    if (draft.version == 1 || draft.version == 2) && !draft.lines.is_empty() {
        Some(draft)
    } else {
        None
    }
}

pub(crate) fn clear_draft_file() {
    let _ = std::fs::remove_file(draft_path());
}

/// Render the edge InvoiceView (GET /pos/transactions/{id}/invoice)
/// as letter-size plain text. Packing slip: same lines, NO prices,
/// totals or tenders. Tint formula rides under its line.
pub(crate) fn render_doc_text(v: &serde_json::Value, packing: bool) -> String {
    let get = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let mut out = String::new();
    out.push_str(&format!("{}\n", get("store_name")));
    out.push_str(if packing {
        "PACKING SLIP\n"
    } else {
        "INVOICE\n"
    });
    let doc = {
        let d = get("invoice_number");
        if d.is_empty() {
            get("doc_number")
        } else {
            d
        }
    };
    out.push_str(&format!("Document: {doc}\n"));
    let created = get("created_at");
    if !created.is_empty() {
        out.push_str(&format!(
            "Date: {}\n",
            created[..created.len().min(16)].replace('T', " ")
        ));
    }
    let cust = &v["customer"];
    let cname = cust["name"].as_str().unwrap_or("").trim();
    if !cname.is_empty() {
        let acct = cust["account_number"].as_str().unwrap_or("").trim();
        out.push_str(&format!(
            "Customer: {cname}{}\n",
            if acct.is_empty() {
                String::new()
            } else {
                format!(" ({acct})")
            }
        ));
    }
    if let Some(job) = v["job_name"].as_str().filter(|j| !j.trim().is_empty()) {
        out.push_str(&format!("Job: {job}\n"));
    }
    if let Some(po) = v["po_number"].as_str().filter(|j| !j.trim().is_empty()) {
        out.push_str(&format!("PO: {po}\n"));
    }
    if packing {
        if let Some(ship) = v.get("ship_to").filter(|s| !s.is_null()) {
            let parts: Vec<String> = [
                "name",
                "address_line1",
                "address_line2",
                "city",
                "province",
                "postal_code",
            ]
            .iter()
            .filter_map(|k| {
                ship[*k]
                    .as_str()
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
            })
            .collect();
            if !parts.is_empty() {
                out.push_str(&format!("Ship to: {}\n", parts.join(", ")));
            }
        }
    }
    out.push_str(&"-".repeat(72));
    out.push('\n');
    if let Some(lines) = v["lines"].as_array() {
        for l in lines {
            let sku = l["sku"].as_str().unwrap_or("");
            let desc = l["description"].as_str().unwrap_or("");
            let qty = fmt_dec_qty(&l["qty"]);
            let uom = l["uom"].as_str().unwrap_or("");
            if packing {
                out.push_str(&format!("{qty:>6} {uom:<6} {sku:<16} {desc}\n"));
            } else {
                out.push_str(&format!(
                    "{qty:>6} {uom:<6} {sku:<16} {desc}  @ {}  = {}\n",
                    fmt_dec_money(&l["unit_price"]),
                    fmt_dec_money(&l["line_total"])
                ));
            }
            if let Some(tint) = l.get("tint").filter(|t| !t.is_null()) {
                let formula: Vec<String> = tint["formula"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|f| {
                                format!(
                                    "{} {} oz",
                                    f["code"].as_str().unwrap_or("?"),
                                    fmt_dec_qty(&f["oz"])
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "         Tint: {} {}{}\n",
                    tint["color_code"].as_str().unwrap_or(""),
                    tint["color_name"].as_str().unwrap_or(""),
                    if formula.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", formula.join(" + "))
                    }
                ));
            }
            if let Some(prompts) = l["prompt_answers"].as_array() {
                for pa in prompts {
                    let answer = pa["answer"].as_str().unwrap_or("").trim();
                    if !answer.is_empty() {
                        out.push_str(&format!(
                            "         {}: {answer}\n",
                            pa["text"].as_str().unwrap_or("Note")
                        ));
                    }
                }
            }
        }
    }
    out.push_str(&"-".repeat(72));
    out.push('\n');
    if !packing {
        let t = &v["totals"];
        out.push_str(&format!("Subtotal: {}\n", fmt_dec_money(&t["subtotal"])));
        if fmt_dec_money(&t["discounts"]) != "$0.00" {
            out.push_str(&format!("Discounts: -{}\n", fmt_dec_money(&t["discounts"])));
        }
        if fmt_dec_money(&t["eco_fee_total"]) != "$0.00" {
            out.push_str(&format!(
                "Eco fees: {}\n",
                fmt_dec_money(&t["eco_fee_total"])
            ));
        }
        out.push_str(&format!("GST: {}\n", fmt_dec_money(&t["gst"])));
        out.push_str(&format!("PST: {}\n", fmt_dec_money(&t["pst"])));
        out.push_str(&format!("TOTAL: {}\n", fmt_dec_money(&t["grand_total"])));
        if let Some(tenders) = v["tenders"].as_array() {
            for td in tenders {
                out.push_str(&format!(
                    "Paid {}: {}\n",
                    td["label"].as_str().unwrap_or("tender"),
                    fmt_dec_money(&td["amount"])
                ));
            }
        }
        if fmt_dec_money(&t["change_due"]) != "$0.00" {
            out.push_str(&format!(
                "Change due: {}\n",
                fmt_dec_money(&t["change_due"])
            ));
        }
    }
    out.push_str("\nThank you.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Unique temp dir per test; removed on drop (including on panic).
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "pos-egui-draft-{}-{}-{}-{}",
                std::process::id(),
                name,
                n,
                nanos
            ));
            std::fs::create_dir_all(&dir).expect("create unique temp dir");
            Self(dir)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_raw(path: &std::path::Path, text: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dir");
        }
        std::fs::write(path, text).expect("write raw json");
    }

    fn assert_line_eq(expected: &DraftLine, actual: &DraftLine) {
        assert_eq!(actual.product_id, expected.product_id, "product_id");
        assert_eq!(actual.sku, expected.sku, "sku");
        assert_eq!(actual.qty, expected.qty, "qty");
        assert_eq!(actual.note, expected.note, "note");
        assert_eq!(actual.misc_desc, expected.misc_desc, "misc_desc");
        assert_eq!(
            actual.misc_unit_cents, expected.misc_unit_cents,
            "misc_unit_cents"
        );
        assert_eq!(
            actual.disc_unit_cents, expected.disc_unit_cents,
            "disc_unit_cents"
        );
        assert_eq!(
            actual.disc_pct_x100, expected.disc_pct_x100,
            "disc_pct_x100"
        );
        assert_eq!(actual.disc_reason, expected.disc_reason, "disc_reason");
    }

    fn assert_draft_eq(expected: &DraftTicket, actual: &DraftTicket) {
        assert_eq!(actual.version, expected.version, "version");
        assert_eq!(actual.saved_unix, expected.saved_unix, "saved_unix");
        assert_eq!(actual.customer_id, expected.customer_id, "customer_id");
        assert_eq!(
            actual.customer_label, expected.customer_label,
            "customer_label"
        );
        assert_eq!(actual.price_level, expected.price_level, "price_level");
        assert_eq!(actual.job_name, expected.job_name, "job_name");
        assert_eq!(actual.po_number, expected.po_number, "po_number");
        assert_eq!(actual.tender_kind, expected.tender_kind, "tender_kind");
        assert_eq!(actual.cash_text, expected.cash_text, "cash_text");
        assert_eq!(
            actual.salesperson_id, expected.salesperson_id,
            "salesperson_id"
        );
        assert_eq!(actual.order_type, expected.order_type, "order_type");
        assert_eq!(actual.job_id, expected.job_id, "job_id");
        assert_eq!(actual.lines.len(), expected.lines.len(), "lines.len()");
        for (e, a) in expected.lines.iter().zip(actual.lines.iter()) {
            assert_line_eq(e, a);
        }
    }

    /// Slice 24 v2 draft: tender_kind 6 is On Account (v1's Charge).
    fn sample_draft() -> DraftTicket {
        DraftTicket {
            version: DRAFT_VERSION,
            saved_unix: 1_767_089_400,
            lines: vec![
                DraftLine {
                    product_id: "prod-1001".into(),
                    sku: "PNT-101".into(),
                    qty: 7,
                    note: Some("mix with B1".into()),
                    misc_desc: None,
                    misc_unit_cents: None,
                    disc_unit_cents: Some(10_999),
                    disc_pct_x100: Some(1_250),
                    disc_reason: Some("contract pricing 12.50%".into()),
                    uom: Some("case".into()),
                },
                DraftLine {
                    product_id: "misc-custom".into(),
                    sku: "MISC-LABOR".into(),
                    qty: 3,
                    note: Some("after hours".into()),
                    misc_desc: Some("Custom color matching labor".into()),
                    misc_unit_cents: Some(4_575),
                    disc_unit_cents: Some(4_000),
                    disc_pct_x100: Some(0),
                    disc_reason: Some("loyalty adjustment".into()),
                    uom: None,
                },
            ],
            customer_id: Some("cust-42".into()),
            customer_label: "Northside Contractors (ACCT-7788)".into(),
            price_level: 3,
            job_name: "Riverside Commons".into(),
            po_number: "PO-9912".into(),
            tender_kind: 6,
            cash_text: "33.29".into(),
            tender2_kind: 1,
            tender2_text: String::new(),
            salesperson_id: Some("rep-17".into()),
            order_type: 4,
            job_id: Some("job-881".into()),
        }
    }

    fn sample_doc() -> serde_json::Value {
        json!({
            "store_name": "Kief Paint & Glass",
            "invoice_number": "INV-2026-0042",
            "created_at": "2026-12-25T10:30:00",
            "customer": {
                "name": "Northside Contractors",
                "account_number": "ACCT-7788"
            },
            "job_name": "Riverside Commons",
            "po_number": "PO-9912",
            "lines": [{
                "sku": "PNT-101",
                "description": "Interior Eggshell White",
                "qty": "2",
                "uom": "EA",
                "unit_price": "123.45",
                "line_total": "246.90",
                "tint": {
                    "color_code": "B1",
                    "color_name": "Ocean Mist",
                    "formula": [{ "code": "B1", "oz": "1.5" }]
                },
                "prompt_answers": [{ "text": "Sheen", "answer": "Eggshell" }]
            }],
            "totals": {
                "subtotal": "246.90",
                "discounts": "10.00",
                "eco_fee_total": "1.25",
                "gst": "11.90",
                "pst": "16.66",
                "grand_total": "266.71",
                "change_due": "33.29"
            },
            "tenders": [{ "label": "Cash", "amount": "300.00" }]
        })
    }

    #[test]
    fn round_trip_preserves_all_fields_and_creates_parent_dir() {
        let tmp = TempDir::new("round_trip");
        let path = tmp.path().join("nested").join("deeper").join("draft.json");
        let expected = sample_draft();
        assert!(!path.parent().unwrap().exists());

        save_draft_to(&path, &expected).expect("save draft");
        assert!(path.exists(), "draft file exists");
        assert!(
            !path.with_extension("json.tmp").exists(),
            "temp .tmp file must not remain after save"
        );

        let actual = load_draft_from(&path).expect("load draft");
        assert_draft_eq(&expected, &actual);
    }

    #[test]
    fn load_rejects_wrong_version() {
        let tmp = TempDir::new("wrong_version");
        let path = tmp.path().join("draft.json");
        let mut draft = sample_draft();
        draft.version = DRAFT_VERSION + 1;
        save_draft_to(&path, &draft).expect("save future draft");

        assert!(
            load_draft_from(&path).is_none(),
            "unknown future version must be rejected"
        );

        draft.version = 0;
        save_draft_to(&path, &draft).expect("save version 0 draft");
        assert!(
            load_draft_from(&path).is_none(),
            "version 0 must be rejected"
        );
    }

    #[test]
    fn load_rejects_empty_lines() {
        let tmp = TempDir::new("empty_lines");
        let path = tmp.path().join("draft.json");
        let mut draft = sample_draft();
        draft.lines.clear();
        save_draft_to(&path, &draft).expect("save empty-line draft");

        assert!(
            load_draft_from(&path).is_none(),
            "empty lines must be rejected"
        );
    }

    #[test]
    fn load_rejects_missing_file() {
        let tmp = TempDir::new("missing_file");
        let path = tmp.path().join("does-not-exist.json");

        assert!(
            load_draft_from(&path).is_none(),
            "missing file must be rejected"
        );
    }

    #[test]
    fn load_rejects_corrupt_json() {
        let tmp = TempDir::new("corrupt_json");
        let path = tmp.path().join("draft.json");
        write_raw(&path, "{ not json");

        assert!(
            load_draft_from(&path).is_none(),
            "corrupt json must be rejected"
        );
    }

    #[test]
    fn load_rejects_wrong_shape() {
        let tmp = TempDir::new("wrong_shape");
        let path = tmp.path().join("draft.json");
        write_raw(&path, r#"{"version":1}"#);

        assert!(
            load_draft_from(&path).is_none(),
            "wrong shape must be rejected"
        );
    }

    #[test]
    fn load_old_draft_defaults_optional_fields() {
        let tmp = TempDir::new("old_draft");
        let path = tmp.path().join("draft.json");
        write_raw(
            &path,
            r#"{
                "version": 1,
                "saved_unix": 1769089400,
                "lines": [
                    {
                        "product_id": "prod-old",
                        "sku": "OLD-SKU",
                        "qty": 4,
                        "note": "leave at door"
                    }
                ],
                "customer_id": "cust-old",
                "customer_label": "Old Customer",
                "price_level": 2,
                "job_name": "Old Job",
                "po_number": "PO-OLD",
                "tender_kind": 1,
                "cash_text": "12.00"
            }"#,
        );

        let loaded = load_draft_from(&path).expect("old draft must still load");
        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.saved_unix, 1_769_089_400);
        assert_eq!(loaded.customer_id.as_deref(), Some("cust-old"));
        assert_eq!(loaded.customer_label, "Old Customer");
        assert_eq!(loaded.price_level, 2);
        assert_eq!(loaded.job_name, "Old Job");
        assert_eq!(loaded.po_number, "PO-OLD");
        assert_eq!(loaded.tender_kind, 1);
        assert_eq!(
            map_draft_tender_kind(loaded.version, loaded.tender_kind),
            1,
            "v1 Card maps to v2 Visa"
        );
        assert_eq!(loaded.cash_text, "12.00");
        assert_eq!(loaded.salesperson_id, None);
        assert_eq!(loaded.order_type, 0);
        assert_eq!(loaded.job_id, None);
        assert_eq!(loaded.lines.len(), 1);
        let line = &loaded.lines[0];
        assert_eq!(line.product_id, "prod-old");
        assert_eq!(line.sku, "OLD-SKU");
        assert_eq!(line.qty, 4);
        assert_eq!(line.note.as_deref(), Some("leave at door"));
        assert_eq!(line.misc_desc, None);
        assert_eq!(line.misc_unit_cents, None);
        assert_eq!(line.disc_unit_cents, None);
        assert_eq!(line.disc_pct_x100, None);
        assert_eq!(line.disc_reason, None);
    }

    #[test]
    fn v1_charge_maps_to_on_account_and_v2_round_trips_all_payment_kinds() {
        // Pure v1 -> v2 index mapping.
        assert_eq!(map_draft_tender_kind(1, 0), 0, "v1 Cash -> Cash");
        assert_eq!(map_draft_tender_kind(1, 1), 1, "v1 Card -> Visa");
        assert_eq!(map_draft_tender_kind(1, 2), 6, "v1 Charge -> On Account");
        assert_eq!(map_draft_tender_kind(1, 9), 0, "v1 unknown -> Cash");

        let tmp = TempDir::new("tender_migration");
        let path = tmp.path().join("draft.json");

        // A real v1 Charge draft loaded from disk still carries index 2,
        // which recovers as On Account (index 6 in PAYMENT_KINDS).
        let mut v1 = sample_draft();
        v1.version = 1;
        v1.tender_kind = 2;
        save_draft_to(&path, &v1).expect("save v1 Charge draft");
        let back_v1 = load_draft_from(&path).expect("load v1 Charge draft");
        assert_eq!(back_v1.version, 1);
        assert_eq!(back_v1.tender_kind, 2);
        assert_eq!(
            map_draft_tender_kind(back_v1.version, back_v1.tender_kind),
            6
        );
        assert_eq!(PAYMENT_KINDS[6].0, "On Account");

        // Every current payment kind round-trips unchanged in a v2 draft.
        let mut v2 = sample_draft();
        for kind in 0..PAYMENT_KINDS.len() {
            v2.tender_kind = kind;
            save_draft_to(&path, &v2).expect("save v2 draft");
            let back = load_draft_from(&path).expect("load v2 draft");
            assert_eq!(back.version, DRAFT_VERSION);
            assert_eq!(back.tender_kind, kind);
            assert_eq!(map_draft_tender_kind(back.version, back.tender_kind), kind);
        }

        // Out-of-range v2 index is clamped to the last payment kind.
        v2.tender_kind = PAYMENT_KINDS.len() + 10;
        save_draft_to(&path, &v2).expect("save v2 out-of-range draft");
        let back = load_draft_from(&path).expect("load v2 out-of-range draft");
        assert_eq!(map_draft_tender_kind(back.version, back.tender_kind), 6);
    }

    #[test]
    fn render_invoice_contains_expected_text() {
        let out = render_doc_text(&sample_doc(), false);
        for expected in [
            "Kief Paint & Glass",
            "INVOICE",
            "INV-2026-0042",
            "2026-12-25 10:30",
            "Northside Contractors",
            "ACCT-7788",
            "Riverside Commons",
            "PO-9912",
            "PNT-101",
            "Interior Eggshell White",
            "@ $123.45",
            "= $246.90",
            "B1",
            "Ocean Mist",
            "B1 1.5 oz",
            "Sheen: Eggshell",
            "Subtotal: $246.90",
            "Discounts: -$10.00",
            "Eco fees: $1.25",
            "GST: $11.90",
            "PST: $16.66",
            "TOTAL: $266.71",
            "Paid Cash: $300.00",
            "Change due: $33.29",
            "Thank you.",
        ] {
            assert!(
                out.contains(expected),
                "invoice missing {expected:?}:\n{out}"
            );
        }
    }

    #[test]
    fn render_packing_slip_has_ship_to_and_no_prices() {
        let mut doc = sample_doc();
        doc["ship_to"] = json!({
            "name": "Northside Warehouse",
            "address_line1": "14 Dock Road",
            "city": "Portland",
            "province": "OR",
            "postal_code": "97201"
        });
        let out = render_doc_text(&doc, true);
        for expected in [
            "PACKING SLIP",
            "Ship to: Northside Warehouse, 14 Dock Road, Portland, OR, 97201",
            "PNT-101",
            "Interior Eggshell White",
            "2",
        ] {
            assert!(
                out.contains(expected),
                "packing slip missing {expected:?}:\n{out}"
            );
        }
        for leaked in [
            "$", "123.45", "246.90", "266.71", "300.00", "Subtotal", "TOTAL", "Paid", "GST",
            "INVOICE",
        ] {
            assert!(
                !out.contains(leaked),
                "packing slip leaked {leaked:?}:\n{out}"
            );
        }
    }

    #[test]
    fn render_empty_value_does_not_panic() {
        let invoice = render_doc_text(&json!({}), false);
        for expected in ["INVOICE", "Document:", "TOTAL: $0.00", "Thank you."] {
            assert!(invoice.contains(expected), "invoice missing {expected:?}");
        }

        let packing = render_doc_text(&json!({}), true);
        assert!(packing.contains("PACKING SLIP"));
        assert!(
            !packing.contains('$'),
            "packing slip leaked price:\n{packing}"
        );
    }

    #[test]
    fn render_empty_line_object_does_not_panic() {
        let doc = json!({ "lines": [{}] });
        let invoice = render_doc_text(&doc, false);
        assert!(invoice.contains("INVOICE"));
        assert!(invoice.contains("Thank you."));

        let packing = render_doc_text(&doc, true);
        assert!(packing.contains("PACKING SLIP"));
        assert!(
            !packing.contains('$'),
            "packing slip leaked price:\n{packing}"
        );
    }

    #[test]
    fn render_doc_number_fallback() {
        let out = render_doc_text(&json!({ "doc_number": "DOC-777" }), false);
        assert!(
            out.contains("Document: DOC-777"),
            "missing doc_number fallback:\n{out}"
        );
    }

    #[test]
    fn render_invoice_omits_zero_discounts_eco_and_change() {
        let mut doc = sample_doc();
        doc["totals"] = json!({
            "subtotal": "246.90",
            "discounts": "0.00",
            "eco_fee_total": "0.00",
            "gst": "11.90",
            "pst": "16.66",
            "grand_total": "258.46",
            "change_due": "0.00"
        });
        let out = render_doc_text(&doc, false);
        assert!(out.contains("Subtotal: $246.90"));
        assert!(out.contains("TOTAL: $258.46"));
        for omitted in ["Discounts:", "Eco fees:", "Change due:"] {
            assert!(
                !out.contains(omitted),
                "zero value {omitted:?} should be omitted:\n{out}"
            );
        }
    }
}
