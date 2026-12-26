//! Canonical RFC 4180 CSV escaping with spreadsheet formula-injection
//! neutralization (security audit S6).

/// Escape one CSV field:
///
/// 1. Neutralizes spreadsheet formula prefixes (`=`, `+`, `-`, `@`, `\t`, `\r`)
///    by prefixing `'`, while preserving plain signed numbers (e.g. `-12.34`,
///    `+5`) so numeric columns stay numeric in Excel and LibreOffice Calc.
/// 2. Quotes the field (doubling embedded `"`) when it contains `,`, `"`,
///    `\n`, or `\r`.
pub fn csv_field(field: &str) -> String {
    let neutralized;
    let value = if needs_formula_prefix(field) {
        neutralized = format!("'{field}");
        neutralized.as_str()
    } else {
        field
    };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn needs_formula_prefix(field: &str) -> bool {
    let Some(first) = field.chars().next() else {
        return false;
    };
    if !matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r') {
        return false;
    }
    // Preserve genuine numeric values such as `-42.50` or `+1.00`.
    if matches!(first, '+' | '-') {
        let rest = &field[1..];
        if !rest.is_empty() && rest.parse::<rust_decimal::Decimal>().is_ok() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_rfc4180_special_characters() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_field("a\nb"), "\"a\nb\"");
        assert_eq!(csv_field("a\rb"), "\"a\rb\"");
    }

    #[test]
    fn neutralizes_formula_prefixes_but_keeps_signed_numbers() {
        assert_eq!(csv_field("=SUM(A1:A2)"), "'=SUM(A1:A2)");
        assert_eq!(csv_field("@cmd"), "'@cmd");
        assert_eq!(csv_field("+cmd"), "'+cmd");
        assert_eq!(csv_field("-cmd"), "'-cmd");
        assert_eq!(csv_field("\t=1+1"), "'\t=1+1");
        assert_eq!(csv_field("\r=1+1"), "\"'\r=1+1\"");
        assert_eq!(csv_field("=1,2"), "\"'=1,2\"");
        assert_eq!(csv_field("-12.34"), "-12.34");
        assert_eq!(csv_field("+5"), "+5");
        assert_eq!(csv_field(""), "");
    }
}
