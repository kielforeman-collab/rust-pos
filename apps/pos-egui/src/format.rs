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
    let mut digits: Vec<u8> = frac.bytes().take(3).collect();
    while digits.len() < 3 {
        digits.push(b'0');
    }
    let mut cents: i64 = whole.parse::<i64>().unwrap_or(0) * 100
        + (digits[0] - b'0') as i64 * 10
        + (digits[1] - b'0') as i64;
    if digits[2] >= b'5' {
        cents += 1; // round half up from the 3rd decimal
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
    let raw = raw.trim().trim_end_matches('0').trim_end_matches('.');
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
    let a = cents.abs();
    format!("{}${}.{:02}", sign, a / 100, a % 100)
}

pub(crate) fn qty_str(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

pub(crate) fn money_cents(v: &serde_json::Value) -> i64 {
    // Money serializes as {amount, currency}; Decimal may be string.
    if let Some(a) = v.get("amount") {
        if let Some(t) = a.as_str() {
            return parse_cents(t);
        }
        if let Some(n) = a.as_f64() {
            return (n * 100.0).round() as i64;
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
    walk(v, "", &mut out, cap);
    if out.len() >= cap {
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
