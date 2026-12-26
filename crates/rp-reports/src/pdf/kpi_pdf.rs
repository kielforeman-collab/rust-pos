//! KPI dashboard Typst markup and PDF rendering.

use std::fmt::Write as _;
use std::path::Path;

use super::typst::{compile_typst_pdf, escape_typst};
use crate::error::ReportError;
use crate::kpi::KpiDashboard;
use crate::statement::format_money;

/// Render the Typst source for a KPI dashboard: header, sales,
/// margin, inventory, AR aging and formula-usage tables.
pub fn render_kpi_dashboard_typst(
    dashboard: &KpiDashboard,
    org_name: &str,
    store_name: &str,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "#set page(paper: \"us-letter\", margin: (x: 2cm, y: 2cm))"
    );
    let _ = writeln!(out, "#set text(size: 10pt)");
    let _ = writeln!(out, "#set table(stroke: 0.5pt + gray)");
    let _ = writeln!(
        out,
        "= KPI Dashboard — {} to {}",
        dashboard.start, dashboard.end
    );
    let _ = writeln!(
        out,
        "{}  ·  {}",
        escape_typst(org_name),
        escape_typst(store_name)
    );
    let _ = writeln!(out, "AR aging as of {}", dashboard.as_of);
    let _ = writeln!(out);
    let _ = writeln!(out, "== Sales");
    let sales = &dashboard.sales;
    let _ = writeln!(
        out,
        "#table(columns: 2, [Sales], [{}], [Returns], [{}], [Net sales], [{}], [Tax], [{}], [Eco fees], [{}], [Grand total], [{}])",
        escape_typst(&format_money(sales.gross_sales)),
        escape_typst(&format_money(sales.returns)),
        escape_typst(&format_money(sales.net_sales)),
        escape_typst(&format_money(sales.tax_total)),
        escape_typst(&format_money(sales.eco_fee_total)),
        escape_typst(&format_money(sales.grand_total)),
    );
    if let Some(avg) = &sales.avg_ticket {
        let _ = writeln!(out, "Average ticket: {}", escape_typst(&format_money(*avg)));
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "== Margin");
    let margin = &dashboard.margin;
    let _ = writeln!(
        out,
        "#table(columns: 2, [Revenue], [{}], [COGS], [{}], [Gross profit], [{}])",
        escape_typst(&format_money(margin.revenue)),
        escape_typst(&format_money(margin.cogs)),
        escape_typst(&format_money(margin.gross_profit)),
    );
    match margin.margin_pct {
        Some(pct) => {
            let _ = writeln!(out, "Margin: {pct}%");
        }
        None => {
            let _ = writeln!(out, "Margin: — (no revenue)");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "== Inventory");
    let inventory = &dashboard.inventory;
    let _ = writeln!(
        out,
        "#table(columns: 2, [On-hand value], [{}], [Average value], [{}])",
        escape_typst(&format_money(inventory.on_hand_value)),
        escape_typst(&format_money(inventory.avg_inventory_value)),
    );
    match inventory.turns {
        Some(turns) => {
            let _ = writeln!(out, "Inventory turns: {turns}x");
        }
        None => {
            let _ = writeln!(out, "Inventory turns: — (no average value)");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "== AR Aging");
    let aging = &dashboard.ar_aging;
    let _ = writeln!(
        out,
        "#table(columns: 2, [Current], [{}], [31–60 days], [{}], [61–90 days], [{}], [91–120 days], [{}], [120+ days], [{}], [Total open], [{}])",
        escape_typst(&format_money(aging.current)),
        escape_typst(&format_money(aging.days_31_60)),
        escape_typst(&format_money(aging.days_61_90)),
        escape_typst(&format_money(aging.days_91_120)),
        escape_typst(&format_money(aging.over_120)),
        escape_typst(&format_money(dashboard.total_open_ar)),
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "== Formula Usage (tracking only)");
    let _ = writeln!(
        out,
        "Formulas created: {} — total tint cost {}",
        dashboard.formulas.formulas_created,
        escape_typst(&format_money(dashboard.formulas.total_tint_cost))
    );
    for color in &dashboard.formulas.per_color {
        let _ = writeln!(
            out,
            "- {} ({}): {} formula(s)",
            escape_typst(&color.color_code),
            escape_typst(&color.color_name),
            color.formulas
        );
    }
    out
}

/// Render a KPI dashboard to real PDF bytes via Typst. Fails with
/// [`ReportError::Typst`] when no Typst binary is resolvable or
/// `typst compile` fails — never a fake PDF.
pub fn render_kpi_dashboard_pdf(
    dashboard: &KpiDashboard,
    org_name: &str,
    store_name: &str,
    typst_bin: Option<&Path>,
) -> Result<Vec<u8>, ReportError> {
    let source = render_kpi_dashboard_typst(dashboard, org_name, store_name);
    compile_typst_pdf("rp-kpi", "kpi", &source, typst_bin)
}

/// [`render_kpi_dashboard_pdf`] on the blocking pool (audit P3).
pub async fn render_kpi_dashboard_pdf_async(
    dashboard: KpiDashboard,
    org_name: String,
    store_name: String,
    typst_bin: Option<std::path::PathBuf>,
) -> Result<Vec<u8>, ReportError> {
    tokio::task::spawn_blocking(move || {
        render_kpi_dashboard_pdf(&dashboard, &org_name, &store_name, typst_bin.as_deref())
    })
    .await
    .map_err(|err| ReportError::Typst(format!("typst worker failed: {err}")))?
}
