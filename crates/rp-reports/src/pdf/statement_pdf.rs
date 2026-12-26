//! Statement Typst markup and PDF rendering.

use std::fmt::Write as _;
use std::path::Path;

use rp_ar::Statement;
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::typst::{compile_typst_pdf, escape_typst};
use crate::error::ReportError;
use crate::statement::{
    StatementHeader, format_money, frozen_statement, header_for, period_label, statement_pdf_sha256,
};

fn money_cell(money: Money) -> String {
    if money.is_zero() {
        "—".to_string()
    } else {
        escape_typst(&format_money(money))
    }
}

/// Render the Typst source for a statement: header (store/org,
/// account, period), summary box, line-item table, aging summary and
/// a remittance stub.
pub fn render_statement_typst(statement: &Statement, header: &StatementHeader) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "#set page(paper: \"us-letter\", margin: (x: 2cm, y: 2cm))"
    );
    let _ = writeln!(out, "#set text(size: 10pt)");
    let _ = writeln!(out, "#set table(stroke: 0.5pt + gray)");
    let _ = writeln!(
        out,
        "= Monthly Statement — {}",
        escape_typst(&period_label(statement))
    );
    let _ = writeln!(
        out,
        "{}  ·  {}",
        escape_typst(&header.org_name),
        escape_typst(&header.store_name)
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "== Account");
    let _ = writeln!(
        out,
        "{}  ·  Account {}",
        escape_typst(&header.customer_name),
        escape_typst(&statement.account_number)
    );
    if let Some(address) = &header.billing_address {
        let _ = writeln!(out, "{}", escape_typst(address));
    }
    let _ = writeln!(
        out,
        "Statement date: {}  ·  Amount due by {}",
        statement.period_end, header.due_date
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "== Summary");
    let _ = writeln!(
        out,
        "#table(columns: (1fr, auto), [Opening balance], [{}], [Charges], [{}], [Payments received], [({})], [Finance charges], [{}], [*Amount due*], [*{}*])",
        money_cell(statement.opening_balance),
        money_cell(statement.charges_total),
        escape_typst(&format_money(statement.payments_total)),
        money_cell(statement.finance_charge_total),
        escape_typst(&format_money(statement.closing_balance)),
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "== Activity");
    if statement.lines.is_empty() {
        let _ = writeln!(out, "No activity this period.");
    } else {
        let _ = writeln!(
            out,
            "#table(columns: (auto, 1fr, auto, auto, auto, auto), [*Date*], [*Description*], [*Reference*], [*Charges*], [*Payments*], [*Balance*],"
        );
        let mut running = statement.opening_balance;
        for line in &statement.lines {
            running = running
                .checked_add(line.amount)
                .expect("same currency, addition cannot fail");
            let (charge, payment) = if line.amount.amount() >= Decimal::ZERO {
                (line.amount, Money::zero(line.amount.currency()))
            } else {
                (
                    Money::zero(line.amount.currency()),
                    Money::new(-line.amount.amount(), line.amount.currency()),
                )
            };
            let _ = writeln!(
                out,
                "[{}], [{}], [{}], [{}], [{}], [{}],",
                line.entry_date,
                escape_typst(&line.entry_type),
                escape_typst(&line.reference),
                money_cell(charge),
                money_cell(payment),
                escape_typst(&format_money(running)),
            );
        }
        let _ = writeln!(out, ")");
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "== Aging summary (as of {})", statement.period_end);
    let aging = &statement.aging;
    let _ = writeln!(
        out,
        "#table(columns: (1fr, 1fr, 1fr, 1fr, 1fr, 1fr), [*Current*], [*31–60 days*], [*61–90 days*], [*91–120 days*], [*120+ days*], [*Total*], [{}], [{}], [{}], [{}], [{}], [*{}*])",
        escape_typst(&format_money(aging.current)),
        escape_typst(&format_money(aging.days_31_60)),
        escape_typst(&format_money(aging.days_61_90)),
        escape_typst(&format_money(aging.days_91_120)),
        escape_typst(&format_money(aging.over_120)),
        escape_typst(&format_money(
            aging
                .total()
                .unwrap_or_else(|_| Money::zero(statement.currency))
        )),
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "== Remittance stub");
    let _ = writeln!(
        out,
        "Please remit *{}* by {} for account {}. Make cheques payable to {}.",
        escape_typst(&format_money(statement.closing_balance)),
        header.due_date,
        escape_typst(&statement.account_number),
        escape_typst(&header.org_name),
    );
    let _ = writeln!(
        out,
        "Statement {}  ·  {}",
        statement.id,
        escape_typst(&period_label(statement))
    );
    out
}

/// Render a statement to real PDF bytes via Typst. Fails with
/// [`ReportError::Typst`] when no Typst binary is resolvable or
/// `typst compile` fails — never a fake PDF.
pub fn render_statement_pdf(
    statement: &Statement,
    header: &StatementHeader,
    typst_bin: Option<&Path>,
) -> Result<Vec<u8>, ReportError> {
    let source = render_statement_typst(statement, header);
    compile_typst_pdf("rp-statement", "statement", &source, typst_bin)
}

/// [`render_statement_pdf`] on the blocking pool (audit P3):
/// Typst is a subprocess; async callers must not stall a Tokio
/// worker on it. Sync/CLI callers keep the plain function.
pub async fn render_statement_pdf_async(
    statement: Statement,
    header: StatementHeader,
    typst_bin: Option<std::path::PathBuf>,
) -> Result<Vec<u8>, ReportError> {
    tokio::task::spawn_blocking(move || {
        render_statement_pdf(&statement, &header, typst_bin.as_deref())
    })
    .await
    .map_err(|err| ReportError::Typst(format!("typst worker failed: {err}")))?
}

/// Render a frozen statement to real Typst PDF bytes,
/// recording the hash on the frozen row. Returns
/// `(bytes, sha256, file_name)`. Fails — never a fake PDF —
/// when the customer is outside the org, the batch has not
/// run for the period, or no Typst binary resolves. This is
/// the one renderer behind the statement download endpoint
/// and the Wave 8 #19 statement-email attachment, so both
/// attach/download the identical document. `fallback_name`
/// names the org/store when their rows are missing.
pub async fn frozen_statement_pdf(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    customer_id: Uuid,
    period: &str,
    currency: Currency,
    fallback_name: &str,
) -> Result<(Vec<u8>, String, String), ReportError> {
    let customer = rp_db::get_customer(pool, customer_id).await?;
    if customer.org_id != org_id {
        return Err(ReportError::InvalidInput(format!(
            "customer {customer_id} is not in this organization"
        )));
    }
    let statement = frozen_statement(pool, &customer, period, currency)
        .await?
        .ok_or_else(|| {
            ReportError::InvalidInput(format!(
                "no statement for customer {customer_id} in period {period} — run the batch first"
            ))
        })?;
    let org_name = rp_db::get_organization(pool, org_id)
        .await
        .map(|org| org.name)
        .unwrap_or_else(|_| fallback_name.to_string());
    let store_name = rp_db::get_store(pool, store_id)
        .await
        .map(|store| store.name)
        .unwrap_or_else(|_| fallback_name.to_string());
    let header = header_for(&customer, &org_name, &store_name, statement.period_end);
    let pdf = render_statement_pdf_async(statement.clone(), header, None).await?;
    let sha256 = statement_pdf_sha256(&pdf);
    rp_db::set_statement_pdf_sha256(pool, statement.id, &sha256).await?;
    let safe_account: String = customer
        .account_number
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok((pdf, sha256, format!("{safe_account}-{period}.pdf")))
}
