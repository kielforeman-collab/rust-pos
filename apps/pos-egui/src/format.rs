//! Money/quantity formatting + report JSON flattening. Pure
//! helpers extracted verbatim from main.rs in slice 13
//! (modular split step 2, see ../MODULAR-SPLIT.md).

/// Format a Decimal-as-JSON (string or number) as $x.xx using
/// string math only — money never goes through float here.
pub(crate) fn fmt_dec_money(v: &serde_json::Value) -> String {
    let raw = v
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| v.to_string());
    let raw = raw.trim();
    let (neg, raw) = match raw.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, raw),
    };
    let (whole, frac) = raw.split_once('.').unwrap_or((raw, ""));
    // Malformed input renders as $0.00 (like "" / "abc"), never
    // a partially-parsed amount.
    if (whole.is_empty() && frac.is_empty())
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return "$0.00".into();
    }
    let mut digits: Vec<u8> = frac.bytes().take(3).collect();
    while digits.len() < 3 {
        digits.push(b'0');
    }
    let digit = |b: u8| (b - b'0') as i64;
    let mut cents: i64 = whole
        .parse::<i64>()
        .unwrap_or(0)
        .saturating_mul(100)
        .saturating_add(digit(digits[0]) * 10 + digit(digits[1]));
    if digits[2].is_ascii_digit() && digits[2] >= b'5' {
        cents = cents.saturating_add(1); // round half up from the 3rd decimal
    }
    format!(
        "{}${}.{:02}",
        if neg && cents != 0 { "-" } else { "" },
        cents / 100,
        cents % 100
    )
}

pub(crate) fn fmt_dec_qty(v: &serde_json::Value) -> String {
    let raw = v
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| v.to_string());
    let raw = raw.trim();
    // Only strip fractional zeros: "10" is ten, not "1"
    // (slice 22 catch — integer trailing zeros are significant).
    let raw = if raw.contains('.') {
        raw.trim_end_matches('0').trim_end_matches('.')
    } else {
        raw
    };
    if raw.is_empty() || raw == "-" {
        "0".into()
    } else {
        raw.to_string()
    }
}

pub(crate) fn parse_milli(s: &str) -> i64 {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (w, f) = match s.split_once('.') {
        Some((w, f)) => {
            let mut f = f.to_string();
            while f.len() < 3 {
                f.push('0');
            }
            f.truncate(3);
            (w.parse::<i64>().unwrap_or(0), f.parse::<i64>().unwrap_or(0))
        }
        None => (s.parse::<i64>().unwrap_or(0), 0),
    };
    let v = w * 1000 + f;
    if neg {
        -v
    } else {
        v
    }
}

pub(crate) fn parse_cents(s: &str) -> i64 {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (dollars, cents) = match s.split_once('.') {
        Some((d, c)) => {
            let mut c = c.to_string();
            while c.len() < 2 {
                c.push('0');
            }
            c.truncate(2);
            (d.parse::<i64>().unwrap_or(0), c.parse::<i64>().unwrap_or(0))
        }
        None => (s.parse::<i64>().unwrap_or(0), 0),
    };
    let v = dollars * 100 + cents;
    if neg {
        -v
    } else {
        v
    }
}

pub(crate) fn money(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let a = cents.unsigned_abs();
    format!("{}${}.{:02}", sign, a / 100, a % 100)
}

/// Exact quantity display: Decimal normalized (trailing
/// fractional zeros stripped), never binary float.
pub(crate) fn qty_str(v: rust_decimal::Decimal) -> String {
    v.normalize().to_string()
}

/// Parse an exact decimal string; `None` on malformed input.
pub(crate) fn parse_decimal(s: &str) -> Option<rust_decimal::Decimal> {
    use std::str::FromStr;
    rust_decimal::Decimal::from_str(s.trim()).ok()
}

/// Cents for an exact Decimal amount, round-half-away-from-
/// zero at the cent (display/estimate only — the edge
/// prices from the full scale-4 Decimal).
pub(crate) fn decimal_cents(v: rust_decimal::Decimal) -> i64 {
    use rust_decimal::prelude::ToPrimitive;
    (v * rust_decimal::Decimal::from(100))
        .round_dp_with_strategy(0, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
        .to_i64()
        .unwrap_or(0)
}

/// Slice 27 alternate-UOM list price (exact Decimal, scale
/// 4 half-away-from-zero): explicit override wins, else
/// base list x factor. Mirrors the edge rule so the GUI
/// estimate and the charged price agree.
pub(crate) fn alt_list_decimal(
    base_list_cents: i64,
    factor: rust_decimal::Decimal,
    override_price: Option<rust_decimal::Decimal>,
) -> rust_decimal::Decimal {
    let raw =
        override_price.unwrap_or_else(|| rust_decimal::Decimal::new(base_list_cents, 2) * factor);
    let mut v = raw.round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    v.rescale(4);
    v
}

/// Validate alternate-UOM editor fields. Returns
/// (code, factor, list_price) with exact decimal strings
/// preserved for the wire, or a plain-language refusal.
/// Rules mirror the edge: code required and not the base
/// UOM, factor > 0 with at most 6 decimal places, override
/// price blank (= derived) or >= 0.
pub(crate) fn validate_alt_uom(
    code: &str,
    factor: &str,
    list_price: &str,
    base_uom: &str,
) -> Result<(String, String, Option<String>), String> {
    let code = code.trim().to_ascii_lowercase();
    if code.is_empty() || code.chars().count() > 16 {
        return Err("UOM code is required (max 16 characters).".into());
    }
    if code.eq_ignore_ascii_case(base_uom.trim()) {
        return Err(format!("'{code}' is already the base UOM."));
    }
    let factor_dec = parse_decimal(factor)
        .ok_or_else(|| "Conversion factor must be an exact decimal, e.g. 12 or 2.5.".to_string())?;
    if factor_dec <= rust_decimal::Decimal::ZERO || factor_dec.scale() > 6 {
        return Err("Conversion factor must be > 0 with at most 6 decimal places.".into());
    }
    let list = list_price.trim();
    let list_price = if list.is_empty() {
        None
    } else {
        let v = parse_decimal(list)
            .ok_or_else(|| "List price must be an exact decimal or blank.".to_string())?;
        if v < rust_decimal::Decimal::ZERO || v.scale() > 4 {
            return Err("List price must be >= 0 with at most 4 decimal places.".into());
        }
        Some(v.normalize().to_string())
    };
    Ok((code, factor_dec.normalize().to_string(), list_price))
}

pub(crate) fn money_cents(v: &serde_json::Value) -> i64 {
    // Money serializes as {amount, currency}; Decimal may be string.
    if let Some(a) = v.get("amount") {
        if let Some(t) = a.as_str() {
            return parse_cents(t);
        }
        if let Some(n) = a.as_number() {
            // Exact decimal string of the JSON number — money
            // never passes through binary float.
            if let Some(d) = parse_decimal(&n.to_string()) {
                return decimal_cents(d);
            }
        }
    }
    if let Some(t) = v.as_str() {
        return parse_cents(t);
    }
    0
}

/// Flatten a report JSON value into readable lines for the Reports
/// screen (generic ReportView/dashboard shapes; capped).
pub(crate) fn flatten_json(v: &serde_json::Value, cap: usize) -> Vec<String> {
    fn walk(v: &serde_json::Value, prefix: &str, out: &mut Vec<String>, cap: usize) {
        if out.len() >= cap {
            return;
        }
        match v {
            serde_json::Value::Object(map) => {
                if map.is_empty() {
                    out.push(format!("{prefix}: {{}}"));
                }
                for (k, val) in map {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    walk(val, &key, out, cap);
                }
            }
            serde_json::Value::Array(rows) => {
                if rows.is_empty() {
                    out.push(format!("{prefix}: (none)"));
                }
                for (i, row) in rows.iter().enumerate() {
                    walk(row, &format!("{prefix}[{i}]"), out, cap);
                }
            }
            other => out.push(format!("{prefix}: {other}")),
        }
    }
    let mut out = Vec::new();
    // Collect one past the cap so an exactly-cap result is
    // not falsely labelled truncated (slice 22 catch).
    walk(v, "", &mut out, cap.saturating_add(1));
    if out.len() > cap {
        out.truncate(cap);
        out.push(format!("… truncated at {cap} lines"));
    }
    out
}

/// One report cell as display text. Money objects
/// (`{amount, currency}`) render as the amount; nested values
/// render compactly. Slice 13.
pub(crate) fn cell_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Object(map) => {
            if let Some(amount) = map.get("amount") {
                return cell_text(amount);
            }
            serde_json::Value::Object(map.clone()).to_string()
        }
        serde_json::Value::Array(a) => format!("[{} items]", a.len()),
    }
}

/// Detect a tabular report shape: a top-level array of objects,
/// or an object holding one under rows/data/items/results.
/// Returns (headers, rows) with headers in first-seen order.
pub(crate) fn report_table(v: &serde_json::Value) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let rows = match v {
        serde_json::Value::Array(a) => Some(a),
        serde_json::Value::Object(map) => ["rows", "data", "items", "results", "entries"]
            .iter()
            .find_map(|k| map.get(*k).and_then(|x| x.as_array())),
        _ => None,
    }?;
    if rows.is_empty() || !rows.iter().all(|r| r.is_object()) {
        return None;
    }
    let mut headers: Vec<String> = Vec::new();
    for r in rows {
        if let Some(map) = r.as_object() {
            for k in map.keys() {
                if !headers.contains(k) {
                    headers.push(k.clone());
                }
            }
        }
    }
    if headers.is_empty() || headers.len() > 12 {
        return None;
    }
    let body = rows
        .iter()
        .map(|r| headers.iter().map(|h| cell_text(&r[h])).collect::<Vec<_>>())
        .collect();
    Some((headers, body))
}

pub(crate) fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub(crate) fn table_to_csv(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut out = headers
        .iter()
        .map(|h| csv_field(h))
        .collect::<Vec<_>>()
        .join(",");
    out.push('\n');
    for row in rows {
        out.push_str(
            &row.iter()
                .map(|c| csv_field(c))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map, Value};

    #[test]
    fn fmt_dec_money_from_string() {
        assert_eq!(fmt_dec_money(&json!("12.34")), "$12.34");
        assert_eq!(fmt_dec_money(&json!("0.05")), "$0.05");
        assert_eq!(fmt_dec_money(&json!("12")), "$12.00");
        assert_eq!(fmt_dec_money(&json!("12.3")), "$12.30");
        assert_eq!(fmt_dec_money(&json!("  12.34  ")), "$12.34");
        assert_eq!(fmt_dec_money(&json!("1234.567")), "$1234.57");
        assert_eq!(fmt_dec_money(&json!("")), "$0.00");
        assert_eq!(fmt_dec_money(&json!("abc")), "$0.00");
    }

    #[test]
    fn fmt_dec_money_from_number() {
        assert_eq!(fmt_dec_money(&json!(12.34)), "$12.34");
        assert_eq!(fmt_dec_money(&json!(12)), "$12.00");
        assert_eq!(fmt_dec_money(&json!(0)), "$0.00");
        assert_eq!(fmt_dec_money(&json!(-12.345)), "-$12.35");
    }

    #[test]
    fn fmt_dec_money_rounds_half_up_at_third_decimal() {
        assert_eq!(fmt_dec_money(&json!("1.004")), "$1.00");
        assert_eq!(fmt_dec_money(&json!("1.005")), "$1.01");
        assert_eq!(fmt_dec_money(&json!("1.009")), "$1.01");
        assert_eq!(fmt_dec_money(&json!("0.995")), "$1.00");
        assert_eq!(fmt_dec_money(&json!("9.999")), "$10.00");
        assert_eq!(fmt_dec_money(&json!("1.2349")), "$1.23");
        assert_eq!(fmt_dec_money(&json!("1.2350")), "$1.24");
    }

    #[test]
    fn fmt_dec_money_negative_zero_and_sign_suppression() {
        assert_eq!(fmt_dec_money(&json!("-12.34")), "-$12.34");
        assert_eq!(fmt_dec_money(&json!("-12.345")), "-$12.35");
        assert_eq!(fmt_dec_money(&json!("-0.005")), "-$0.01");
        assert_eq!(fmt_dec_money(&json!("-0.99")), "-$0.99");
        assert_eq!(fmt_dec_money(&json!("-0.00")), "$0.00");
        assert_eq!(fmt_dec_money(&json!("-0")), "$0.00");
        assert_eq!(fmt_dec_money(&json!("-0.004")), "$0.00");
        assert_eq!(fmt_dec_money(&json!("0.000")), "$0.00");
    }

    #[test]
    fn fmt_dec_qty_strips_trailing_fractional_zeros() {
        assert_eq!(fmt_dec_qty(&json!("2.500")), "2.5");
        assert_eq!(fmt_dec_qty(&json!("2.50")), "2.5");
        assert_eq!(fmt_dec_qty(&json!("2.0")), "2");
        assert_eq!(fmt_dec_qty(&json!("2.000")), "2");
        assert_eq!(fmt_dec_qty(&json!("0.250")), "0.25");
        assert_eq!(fmt_dec_qty(&json!(2.500)), "2.5");
    }

    #[test]
    fn fmt_dec_qty_integer_trailing_zeros_are_significant() {
        assert_eq!(fmt_dec_qty(&json!("10")), "10");
        assert_eq!(fmt_dec_qty(&json!("100")), "100");
        assert_eq!(fmt_dec_qty(&json!("-10")), "-10");
        assert_eq!(fmt_dec_qty(&json!("20.0")), "20");
        assert_eq!(fmt_dec_qty(&json!("10.50")), "10.5");
    }

    #[test]
    fn fmt_dec_money_malformed_fraction_does_not_panic() {
        assert_eq!(fmt_dec_money(&json!("12.abc")), "$0.00");
        assert_eq!(fmt_dec_money(&json!("12.3x9")), "$0.00");
        assert_eq!(fmt_dec_money(&json!(".5")), "$0.50");
    }

    #[test]
    fn fmt_dec_qty_integers_and_signed_values() {
        assert_eq!(fmt_dec_qty(&json!("7")), "7");
        assert_eq!(fmt_dec_qty(&json!(7)), "7");
        assert_eq!(fmt_dec_qty(&json!("-3")), "-3");
        assert_eq!(fmt_dec_qty(&json!("-3.50")), "-3.5");
        assert_eq!(fmt_dec_qty(&json!("12.345")), "12.345");
    }

    #[test]
    fn fmt_dec_qty_empty_and_zero_become_zero() {
        assert_eq!(fmt_dec_qty(&json!("")), "0");
        assert_eq!(fmt_dec_qty(&json!("   ")), "0");
        assert_eq!(fmt_dec_qty(&json!("-")), "0");
        assert_eq!(fmt_dec_qty(&json!("0")), "0");
        assert_eq!(fmt_dec_qty(&json!("0.0")), "0");
        assert_eq!(fmt_dec_qty(&json!("0.000")), "0");
        assert_eq!(fmt_dec_qty(&json!(0)), "0");
    }

    #[test]
    fn parse_milli_integers_and_one_to_three_decimals() {
        assert_eq!(parse_milli("12"), 12_000);
        assert_eq!(parse_milli("0"), 0);
        assert_eq!(parse_milli("12.3"), 12_300);
        assert_eq!(parse_milli("12.34"), 12_340);
        assert_eq!(parse_milli("12.345"), 12_345);
        assert_eq!(parse_milli("0.001"), 1);
        assert_eq!(parse_milli("  7.5  "), 7_500);
    }

    #[test]
    fn parse_milli_negative_and_truncation_beyond_three() {
        assert_eq!(parse_milli("-12.345"), -12_345);
        assert_eq!(parse_milli("-12"), -12_000);
        assert_eq!(parse_milli("-0.001"), -1);
        assert_eq!(parse_milli("12.3456"), 12_345);
        assert_eq!(parse_milli("12.3999"), 12_399);
        assert_eq!(parse_milli("-1.2349"), -1_234);
        assert_eq!(parse_milli(""), 0);
        assert_eq!(parse_milli("abc"), 0);
    }

    #[test]
    fn parse_cents_integers_and_one_to_two_decimals() {
        assert_eq!(parse_cents("12"), 1_200);
        assert_eq!(parse_cents("0"), 0);
        assert_eq!(parse_cents("12.3"), 1_230);
        assert_eq!(parse_cents("12.34"), 1_234);
        assert_eq!(parse_cents("0.05"), 5);
        assert_eq!(parse_cents(" 1.2 "), 120);
    }

    #[test]
    fn parse_cents_negative_and_truncation_beyond_two() {
        assert_eq!(parse_cents("-12.34"), -1_234);
        assert_eq!(parse_cents("-12"), -1_200);
        assert_eq!(parse_cents("-0.05"), -5);
        assert_eq!(parse_cents("12.345"), 1_234);
        assert_eq!(parse_cents("-12.999"), -1_299);
        assert_eq!(parse_cents(""), 0);
        assert_eq!(parse_cents("xyz"), 0);
    }

    #[test]
    fn money_positive_negative_zero_and_large() {
        assert_eq!(money(1_234), "$12.34");
        assert_eq!(money(5), "$0.05");
        assert_eq!(money(-1_234), "-$12.34");
        assert_eq!(money(-5), "-$0.05");
        assert_eq!(money(0), "$0.00");
        assert_eq!(money(100), "$1.00");
        assert_eq!(money(123_456_789_012_345), "$1234567890123.45");
        assert_eq!(money(-123_456_789_012_345), "-$1234567890123.45");
        assert_eq!(money(i64::MAX), "$92233720368547758.07");
        assert_eq!(money(i64::MIN), "-$92233720368547758.08");
    }

    #[test]
    fn qty_str_integer_and_fractional() {
        use std::str::FromStr;
        let d = |s: &str| rust_decimal::Decimal::from_str(s).unwrap();
        assert_eq!(qty_str(d("5.0000")), "5");
        assert_eq!(qty_str(d("0")), "0");
        assert_eq!(qty_str(d("-3")), "-3");
        assert_eq!(qty_str(d("1000000")), "1000000");
        assert_eq!(qty_str(d("2.5000")), "2.5");
        assert_eq!(qty_str(d("0.25")), "0.25");
        assert_eq!(qty_str(d("-1.75")), "-1.75");
    }

    #[test]
    fn alt_uom_list_price_exact_case_of_twelve() {
        use std::str::FromStr;
        let d = |s: &str| rust_decimal::Decimal::from_str(s).unwrap();
        // ea $10.00, case = 12 each -> $120.0000 exact.
        assert_eq!(alt_list_decimal(1000, d("12"), None), d("120.0000"));
        // Explicit override wins over derivation.
        assert_eq!(
            alt_list_decimal(1000, d("12"), Some(d("110"))),
            d("110.0000")
        );
        // Fractional factor stays exact at scale 4.
        assert_eq!(alt_list_decimal(333, d("2.5"), None), d("8.3250"));
        assert_eq!(decimal_cents(d("120.0000")), 12000);
        assert_eq!(decimal_cents(d("8.3250")), 833);
    }

    #[test]
    fn alt_uom_validation_rules() {
        assert_eq!(
            validate_alt_uom(" Case ", "12", "", "ea").unwrap(),
            ("case".to_string(), "12".to_string(), None)
        );
        assert_eq!(
            validate_alt_uom("pack", "2.50", "19.9900", "ea").unwrap(),
            (
                "pack".to_string(),
                "2.5".to_string(),
                Some("19.99".to_string())
            )
        );
        assert!(validate_alt_uom("ea", "1", "", "ea").is_err());
        assert!(validate_alt_uom("case", "0", "", "ea").is_err());
        assert!(validate_alt_uom("case", "-12", "", "ea").is_err());
        assert!(validate_alt_uom("case", "1.1234567", "", "ea").is_err());
        assert!(validate_alt_uom("case", "12", "-1", "ea").is_err());
        assert!(validate_alt_uom("", "12", "", "ea").is_err());
        assert!(validate_alt_uom("case", "abc", "", "ea").is_err());
    }

    #[test]
    fn money_cents_object_with_string_amount() {
        assert_eq!(
            money_cents(&json!({"amount": "12.34", "currency": "USD"})),
            1_234
        );
        assert_eq!(money_cents(&json!({"amount": "0.05"})), 5);
        assert_eq!(money_cents(&json!({"amount": "-12.34"})), -1_234);
        assert_eq!(money_cents(&json!({"amount": "12.345"})), 1_234);
        assert_eq!(money_cents(&json!({"currency": "USD"})), 0);
    }

    #[test]
    fn money_cents_object_with_numeric_amount() {
        assert_eq!(money_cents(&json!({"amount": 12.34})), 1_234);
        assert_eq!(money_cents(&json!({"amount": -5.5})), -550);
        assert_eq!(money_cents(&json!({"amount": 0})), 0);
        assert_eq!(money_cents(&json!({"amount": 12.345})), 1_235);
        assert_eq!(money_cents(&json!({"amount": 12.344})), 1_234);
    }

    #[test]
    fn money_cents_plain_string_and_non_money_values() {
        assert_eq!(money_cents(&json!("12.34")), 1_234);
        assert_eq!(money_cents(&json!("12.3")), 1_230);
        assert_eq!(money_cents(&json!("-0.05")), -5);
        // Plain top-level numbers are not handled by money_cents.
        assert_eq!(money_cents(&json!(12.34)), 0);
        assert_eq!(money_cents(&Value::Null), 0);
        assert_eq!(money_cents(&json!([])), 0);
    }

    #[test]
    fn flatten_json_scalars_and_nested_paths() {
        assert_eq!(flatten_json(&json!(42), 10), vec![": 42"]);
        assert_eq!(flatten_json(&json!(null), 10), vec![": null"]);
        assert_eq!(flatten_json(&json!({"a": 1}), 10), vec!["a: 1"]);
        assert_eq!(
            flatten_json(&json!({"a": {"b": true}}), 10),
            vec!["a.b: true"]
        );
        assert_eq!(flatten_json(&json!([1, 2]), 10), vec!["[0]: 1", "[1]: 2"]);
        assert_eq!(
            flatten_json(&json!({"rows": [{"x": 3}]}), 10),
            vec!["rows[0].x: 3"]
        );
    }

    #[test]
    fn flatten_json_empty_containers_and_cap() {
        assert_eq!(flatten_json(&json!({}), 10), vec![": {}"]);
        assert_eq!(flatten_json(&json!([]), 10), vec![": (none)"]);
        assert_eq!(flatten_json(&json!({"a": {}}), 10), vec!["a: {}"]);
        assert_eq!(flatten_json(&json!({"b": []}), 10), vec!["b: (none)"]);
        assert_eq!(
            flatten_json(&json!({"a": 1, "b": 2, "c": 3}), 2),
            vec!["a: 1", "b: 2", "… truncated at 2 lines"]
        );
        assert_eq!(
            flatten_json(&json!({"a": 1}), 0),
            vec!["… truncated at 0 lines"]
        );
        // Exactly at cap: complete, no truncation label.
        assert_eq!(
            flatten_json(&json!({"a": 1, "b": 2}), 2),
            vec!["a: 1", "b: 2"]
        );
    }

    #[test]
    fn cell_text_scalars_objects_and_arrays() {
        assert_eq!(cell_text(&Value::Null), "");
        assert_eq!(cell_text(&json!(true)), "true");
        assert_eq!(cell_text(&json!(false)), "false");
        assert_eq!(cell_text(&json!(12.5)), "12.5");
        assert_eq!(cell_text(&json!(7)), "7");
        assert_eq!(cell_text(&json!("hello")), "hello");
        assert_eq!(
            cell_text(&json!({"amount": "12.34", "currency": "USD"})),
            "12.34"
        );
        assert_eq!(cell_text(&json!({"amount": {"sub": 1}})), "{\"sub\":1}");
        assert_eq!(cell_text(&json!({"k": 1})), "{\"k\":1}");
        assert_eq!(cell_text(&json!([1, 2, 3])), "[3 items]");
        assert_eq!(cell_text(&json!([])), "[0 items]");
    }

    #[test]
    fn report_table_headers_in_first_seen_order_and_cells() {
        let v = json!([{"a": "1"}, {"b": 2}, {"a": "3", "c": true}]);
        assert_eq!(
            report_table(&v),
            Some((
                vec!["a".to_string(), "b".to_string(), "c".to_string()],
                vec![
                    vec!["1".to_string(), String::new(), String::new()],
                    vec![String::new(), "2".to_string(), String::new()],
                    vec!["3".to_string(), String::new(), "true".to_string()],
                ]
            ))
        );
    }

    #[test]
    fn report_table_accepts_known_wrapper_keys() {
        for key in ["rows", "data", "items", "results", "entries"] {
            let mut map = Map::new();
            map.insert(key.to_string(), json!([{"sku": "A"}]));
            assert_eq!(
                report_table(&Value::Object(map)),
                Some((vec!["sku".to_string()], vec![vec!["A".to_string()]]))
            );
        }
    }

    #[test]
    fn report_table_rejects_non_tabular_shapes() {
        assert_eq!(report_table(&Value::Null), None);
        assert_eq!(report_table(&json!([])), None);
        assert_eq!(report_table(&json!({"rows": []})), None);
        assert_eq!(report_table(&json!([1, 2])), None);
        assert_eq!(report_table(&json!({"rows": [1]})), None);
        assert_eq!(report_table(&json!([{}])), None);
        assert_eq!(report_table(&json!({"other": [{"a": 1}]})), None);

        let thirteen: Vec<Value> = (0..13).map(|i| json!({format!("k{i}"): i})).collect();
        assert_eq!(report_table(&json!(thirteen)), None);
        let twelve: Vec<Value> = (0..12).map(|i| json!({format!("k{i}"): i})).collect();
        assert!(report_table(&json!(twelve)).is_some());
    }

    #[test]
    fn csv_field_quotes_and_escapes_special_characters() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field(""), "");
        assert_eq!(csv_field("a; b"), "a; b");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line1\nline2"), "\"line1\nline2\"");
        assert_eq!(csv_field("line1\rline2"), "\"line1\rline2\"");
    }

    #[test]
    fn table_to_csv_formats_headers_and_rows() {
        let headers = vec!["id".to_string(), "note".to_string()];
        let rows = vec![
            vec!["1".to_string(), "ok".to_string()],
            vec!["2".to_string(), "a,b".to_string()],
            vec!["3".to_string(), "say \"hi\"".to_string()],
        ];
        assert_eq!(
            table_to_csv(&headers, &rows),
            "id,note\n1,ok\n2,\"a,b\"\n3,\"say \"\"hi\"\"\"\n"
        );
        assert_eq!(table_to_csv(&[], &[]), "\n");
        assert_eq!(table_to_csv(&headers, &[]), "id,note\n");
    }
}
