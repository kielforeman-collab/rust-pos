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
