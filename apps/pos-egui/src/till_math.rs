//! Pure pricing, tender, guardrail, and modal-key helpers (Phase 3C, moved verbatim from main.rs).

use crate::*;

/// (label, % off list, fixed price_levels.id seeded by
/// rp-db::ensure_price_levels — deterministic UUIDv7s, see
/// crates/rp-db/src/repos.rs PRICE_LEVEL_*_ID).
pub(crate) const PRICE_LEVELS: [(&str, i64, &str); 4] = [
    ("Retail", 0, "01a21a4d-4000-7000-8000-000000000001"),
    ("Gold −20%", 20, "01a21a4d-4000-7000-8000-000000000002"),
    ("WS −25%", 25, "01a21a4d-4000-7000-8000-000000000003"),
    ("Platinum −30%", 30, "01a21a4d-4000-7000-8000-000000000004"),
];

pub(crate) fn price_level_uuid(idx: usize) -> Option<uuid::Uuid> {
    PRICE_LEVELS.get(idx).and_then(|(_, _, id)| id.parse().ok())
}

/// The Till selector index for a customer's stored level: by id
/// first (exact), then by name, else Retail.
pub(crate) fn level_index_for_customer(c: &Customer) -> usize {
    if let Some(i) = PRICE_LEVELS
        .iter()
        .position(|(_, _, id)| !c.price_level_id.is_empty() && *id == c.price_level_id)
    {
        return i;
    }
    let name = c.price_level.trim().to_lowercase();
    PRICE_LEVELS
        .iter()
        .position(|(label, _, _)| label.to_lowercase().starts_with(&name) && !name.is_empty())
        .unwrap_or(0)
}

/// Slice 24 payment kinds: label + single-letter keyboard shortcut,
/// in index order used everywhere (`tender_kind`, split rows, draft).
/// "On Account" is never labelled "Charge" in the UI.
pub(crate) const PAYMENT_KINDS: [(&str, char); 7] = [
    ("Cash", 'C'),
    ("Visa", 'V'),
    ("Mastercard", 'M'),
    ("Amex", 'A'),
    ("Debit", 'D'),
    ("E-Transfer", 'E'),
    ("On Account", 'O'),
];

/// Case-insensitive letter shortcut -> payment kind index. Pure for
/// selftest and the tender modal focus model.
pub(crate) fn payment_kind_for_letter(c: char) -> Option<usize> {
    let upper = c.to_ascii_uppercase();
    PAYMENT_KINDS.iter().position(|(_, key)| *key == upper)
}

/// Payment kind index -> the edge's TenderKind (branded cards, not
/// generic Card; On Account maps to ChargeAccount backend kind).
pub(crate) fn payment_tender_kind(kind: usize) -> rp_edge::TenderKind {
    match kind {
        0 => rp_edge::TenderKind::Cash,
        1 => rp_edge::TenderKind::Visa,
        2 => rp_edge::TenderKind::Mastercard,
        3 => rp_edge::TenderKind::Amex,
        4 => rp_edge::TenderKind::Debit,
        5 => rp_edge::TenderKind::ETransfer,
        6 => rp_edge::TenderKind::ChargeAccount,
        _ => rp_edge::TenderKind::Cash,
    }
}

/// Cash tendered for the sale body: empty (or unparseable/zero)
/// means exact total; otherwise the parsed amount (cash may overpay
/// for change, underpay is refused by the modal / edge).
#[cfg(feature = "selftest")]
pub(crate) fn cash_tendered_cents(cash_text: &str, total: i64) -> i64 {
    if cash_text.trim().is_empty() {
        total
    } else {
        let c = parse_cents(cash_text);
        if c <= 0 {
            total
        } else {
            c
        }
    }
}

/// Slice 27 Decor Express two-column tender resolution,
/// pure for selftest. Column 1 is the primary payment,
/// column 2 the optional parallel payment (blank/zero =
/// single payment, preserving single-payment simplicity).
/// Amount rules, exact cents:
/// * both amounts blank: column 1 pays the exact total;
/// * column 1 blank, column 2 set: column 1 pays the
///   remainder (total - column 2, must be over $0);
/// * column 2 blank, column 1 set under the total: column
///   2 pays the remainder (Decor Express split flow);
///   column 1 at/over the total: single payment (cash may
///   overpay for change; non-cash must equal the total);
/// * both set: split rules (cash may overpay, non-cash
///   total may not exceed the sale total).
///
/// Returns the resolved (kind, cents) tenders in column
/// order plus change due, or a plain-language refusal.
pub(crate) fn resolve_two_tenders(
    kind1: usize,
    amount1_text: &str,
    kind2: usize,
    amount2_text: &str,
    total: i64,
) -> Result<(Vec<(usize, i64)>, i64), String> {
    let parse = |text: &str| -> Result<Option<i64>, String> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        let cents = parse_cents(text);
        if cents < 0 {
            return Err("Tender amounts cannot be negative.".into());
        }
        Ok(Some(cents))
    };
    let a1 = parse(amount1_text)?;
    let a2 = parse(amount2_text)?.filter(|c| *c > 0);
    match (a1, a2) {
        (None, None) => Ok((vec![(kind1, total)], 0)),
        (None, Some(c2)) => {
            let rest = total - c2;
            if rest <= 0 {
                return Err(format!(
                    "Second tender {} already covers the total {} — clear it or enter the first amount.",
                    money(c2),
                    money(total)
                ));
            }
            let rows = vec![(kind1, rest), (kind2, c2)];
            let (_, change) = split_tender_check(&rows, total)?;
            Ok((rows, change))
        }
        (Some(c1), None) => {
            if c1 <= 0 {
                return Err("Enter the amount tendered, or leave it blank for exact.".into());
            }
            if c1 < total {
                // Split flow: second column takes the remainder.
                let rows = vec![(kind1, c1), (kind2, total - c1)];
                let (_, change) = split_tender_check(&rows, total)?;
                return Ok((rows, change));
            }
            let rows = vec![(kind1, c1)];
            let (_, change) = split_tender_check(&rows, total)?;
            Ok((rows, change))
        }
        (Some(c1), Some(c2)) => {
            if c1 <= 0 {
                return Err(
                    "First tender amount must be over $0, or blank for the remainder.".into(),
                );
            }
            let rows = vec![(kind1, c1), (kind2, c2)];
            let (_, change) = split_tender_check(&rows, total)?;
            Ok((rows, change))
        }
    }
}

/// Split-tender validation, pure for selftest. Returns
/// (paid_cents, change_cents) or a plain-language refusal.
/// Cash may overpay (change); card/charge rows may not push the
/// non-cash total past the sale total (edge enforces too).
pub(crate) fn split_tender_check(rows: &[(usize, i64)], total: i64) -> Result<(i64, i64), String> {
    if rows.is_empty() {
        return Err("Add at least one tender.".into());
    }
    let mut paid = 0i64;
    let mut non_cash = 0i64;
    for (kind, cents) in rows {
        if *cents <= 0 {
            return Err("Every tender amount must be over $0.".into());
        }
        paid += cents;
        if *kind != 0 {
            non_cash += cents;
        }
    }
    if non_cash > total {
        return Err(format!(
            "Non-cash tenders ({}) exceed the total ({}) — only cash can overpay for change.",
            money(non_cash),
            money(total)
        ));
    }
    if paid < total {
        return Err(format!(
            "Tenders {} are short of the total {} — {} still due.",
            money(paid),
            money(total),
            money(total - paid)
        ));
    }
    Ok((paid, paid - total))
}

/// Customer guardrails enforced at Complete (slice 9). Pure so the
/// selftest can assert every refusal. Charge-only rules (credit
/// hold / charge not enabled / sale alone over the credit limit)
/// do not block cash/card — a held account can still pay cash.
/// Balance/overdue is shown on the Till (slice 20, AR ledger)
/// but does not block here — only the provable checks run; the
/// edge charge-credit check remains authoritative.
pub(crate) fn guardrail_blocker(
    c: &Customer,
    po_number: &str,
    job_name: &str,
    tender_kind: usize, // slice 24: 0 Cash..6 On Account (6 = On Account)
    total_cents: i64,
) -> Option<String> {
    if c.require_po && po_number.trim().is_empty() {
        return Some(format!(
            "{} requires a PO number — enter it in Customer PO before completing.",
            c.name
        ));
    }
    if c.require_job && job_name.trim().is_empty() {
        return Some(format!(
            "{} requires a job name — enter it in Job Name before completing.",
            c.name
        ));
    }
    if tender_kind == 6 {
        if c.credit_hold {
            return Some(format!(
                "{} is on CREDIT HOLD — On Account is blocked. Take cash/card, or have the hold released on the customer record.",
                c.name
            ));
        }
        if !c.charge_enabled {
            return Some(format!(
                "On Account is not enabled for {} — take cash/card, or enable On Account on the customer record.",
                c.name
            ));
        }
        if c.credit_limit_cents > 0 && total_cents > c.credit_limit_cents {
            return Some(format!(
                "This sale ({}) alone exceeds {}'s credit limit ({}) — On Account blocked.",
                money(total_cents),
                c.name,
                money(c.credit_limit_cents)
            ));
        }
    }
    None
}

/// Slice 20 Order Type labels, in selector order.
pub(crate) const ORDER_TYPES: [&str; 3] = ["Sale", "Quote", "Hold"];

/// Where the Till primary action (Complete button / F4) routes.
/// A loaded return always wins over the order type. Pure for
/// selftest.
pub(crate) fn till_primary_action(order_type: usize, returning: bool) -> &'static str {
    if returning {
        "return"
    } else {
        match order_type {
            1 => "quote",
            2 => "hold",
            _ => "sale",
        }
    }
}

/// Keyboard gates (slice 25): global F-keys never fire behind a modal
/// or while typing in a text field.
pub(crate) fn fkey_shortcuts_allowed(any_modal_open: bool, text_edit_focused: bool) -> bool {
    !any_modal_open && !text_edit_focused
}

/// Esc closes a modal window when no dropdown/popup is open (a popup
/// owns Esc first to dismiss itself).
pub(crate) fn modal_escape_pressed(ctx: &egui::Context) -> bool {
    !ctx.any_popup_open()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// Enter submits a dialog/screen primary action only when it cannot
/// steal activation from a focused button (egui activates focused
/// buttons with Enter itself). Text fields and "nothing focused" are
/// the safe submit cases.
pub(crate) fn enter_primary_pressed(ctx: &egui::Context) -> bool {
    let has_focus = ctx.memory(|m| m.focused()).is_some();
    (!has_focus || ctx.text_edit_focused())
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
}

/// Enter for modals: same rule as `enter_primary_pressed`, but ignore
/// Enter while a combo popup owns the keyboard.
pub(crate) fn modal_enter_pressed(ctx: &egui::Context) -> bool {
    !ctx.any_popup_open() && enter_primary_pressed(ctx)
}

/// Limit egui focus/interaction to a shown modal window's layer so Tab
/// cannot walk behind it (takes effect on the next frame).
pub(crate) fn lock_modal_layer<R>(
    ctx: &egui::Context,
    response: Option<egui::InnerResponse<Option<R>>>,
) {
    if let Some(inner) = response {
        ctx.memory_mut(|m| m.set_modal_layer(inner.response.layer_id));
    }
}

/// Index of the catalog MISC item (exact SKU, case-insensitive),
/// or None. Pure over the loaded catalog for selftest.
pub(crate) fn misc_product_index(products: &[Product]) -> Option<usize> {
    products
        .iter()
        .position(|p| p.sku.trim().eq_ignore_ascii_case("MISC"))
}

/// Validate an F3 Misc entry. Returns (description, qty,
/// unit_cents) or a plain-language refusal. Pure for selftest.
pub(crate) fn misc_entry(
    desc: &str,
    qty_text: &str,
    price_text: &str,
) -> Result<(String, i64, i64), String> {
    let desc = desc.trim().to_string();
    if desc.is_empty() {
        return Err("Misc line needs a description — it prints on the invoice.".into());
    }
    let qty: i64 = qty_text
        .trim()
        .parse()
        .map_err(|_| "Misc quantity must be a whole number.".to_string())?;
    if qty <= 0 {
        return Err("Misc quantity must be at least 1.".into());
    }
    let cents = parse_cents(price_text);
    if cents <= 0 {
        return Err("Misc unit price must be over $0.00.".into());
    }
    Ok((desc, qty, cents))
}

/// Parse a percent like "10" / "12.5" into hundredths of a
/// percent (10% = 1000), exact integer math, no float. Slice 21.
pub(crate) fn parse_pct_x100(s: &str) -> Option<i64> {
    let s = s.trim().trim_end_matches('%').trim();
    if s.is_empty() {
        return None;
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w, f),
        None => (s, ""),
    };
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if !whole.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let frac2 = format!("{frac:0<2}");
    let frac: i64 = frac2[..2].parse().ok()?;
    // Third decimal rounds half-up into hundredths.
    let round = if frac2.len() > 2 && frac2.as_bytes()[2] >= b'5' {
        1
    } else {
        0
    };
    Some(whole * 100 + frac + round)
}

/// Unit cents after `pct_x100` percent off `list_cents`,
/// rounded half-up to the cent. Slice 21.
pub(crate) fn discounted_unit_cents(list_cents: i64, pct_x100: i64) -> i64 {
    let num = list_cents as i128 * (10_000 - pct_x100) as i128;
    ((num + 5_000) / 10_000) as i64
}

/// Percent off (hundredths) implied by list -> unit, half-up.
pub(crate) fn pct_x100_from_prices(list_cents: i64, unit_cents: i64) -> i64 {
    if list_cents <= 0 {
        return 0;
    }
    let num = (list_cents - unit_cents) as i128 * 10_000;
    ((num + (list_cents as i128) / 2) / list_cents as i128) as i64
}

/// Validate a slice 21 discount entry. Mode 0: percent off
/// list; mode 1: set unit price. Reason is required — it is
/// recorded on the price exception. Returns the LineDiscount.
pub(crate) fn discount_entry(
    mode: usize,
    pct_text: &str,
    price_text: &str,
    reason: &str,
    list_cents: i64,
) -> Result<LineDiscount, String> {
    let reason = reason.trim().to_string();
    if reason.is_empty() {
        return Err("Discount needs a reason — it is recorded with the sale.".into());
    }
    if reason.chars().count() > 200 {
        return Err("Discount reason must be 200 characters or fewer.".into());
    }
    if list_cents <= 0 {
        return Err("This line has no list price to discount.".into());
    }
    let (unit_cents, pct_x100) = if mode == 1 {
        let unit = parse_cents(price_text);
        if unit < 0 {
            return Err("Unit price cannot be below $0.00.".into());
        }
        if unit >= list_cents {
            return Err(format!(
                "Unit price {} is not below list {} — no discount to record.",
                money(unit),
                money(list_cents)
            ));
        }
        (unit, pct_x100_from_prices(list_cents, unit))
    } else {
        let pct = parse_pct_x100(pct_text)
            .ok_or_else(|| "Discount percent must be a number like 10 or 12.5.".to_string())?;
        if pct <= 0 || pct > 10_000 {
            return Err("Discount percent must be over 0 and at most 100.".into());
        }
        (discounted_unit_cents(list_cents, pct), pct)
    };
    Ok(LineDiscount {
        unit_cents,
        pct_x100,
        reason,
    })
}
