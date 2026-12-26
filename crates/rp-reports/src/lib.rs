//! `rp-reports` — reports computed from `rp-db` data (Phase 2, v0.3; spec §7).
//!
//! * [`daily_usage_report`] — one store, one date: tracked formulas
//!   recorded (count + per-color breakdown), colorant usage (per
//!   colorant, fl oz + cost via `rp-domain` tint math) and sales
//!   totals from the completed transactions that day.
//! * [`low_stock_report`] — products below their minimum level (from
//!   the append-only inventory ledger), with purchase-order
//!   suggestions from [`rp_edi::generate_purchase_orders`].
//! * [`kpi_dashboard`] — Phase 6: one store's KPI dashboard
//!   (sales, margin, inventory turns, AR aging, formula usage
//!   tracked only) plus [`run_inquiry`] ad-hoc inquiries.
//! * [`dashboard_aggregate`] — Products / Vendors / Dashboards
//!   screens: one store's dashboard aggregate (sales, daily,
//!   by-category, tenders, top products / customers, tint, low
//!   stock), reusing the KPI sales + tint derivations.
//! * [`slow_stock_report`] — slow-moving / dead stock plus
//!   per-line inventory turns over the trailing 12 months
//!   (decompile idea #13; old app
//!   `FrmReportingSlowMovingStock` / `FrmReportingInventoryTurns`).
//! * [`credit_hold_report`] — every customer on credit hold
//!   (Wave 4 #16), ledger-sum balance plus allocation-aware
//!   overdue / aging (JSON + [`render_credit_hold_csv`]).
//! * [`inventory_history_report`] — Wave 6 #20: every
//!   `inventory_ledger` movement (receipt / sale / transfer /
//!   adjustment) with exact running on-hand balance, clerk,
//!   reason and CSV ([`render_inventory_history_csv`]).
//! * [`inventory_valuation_report`] — Wave 6 #25: stock
//!   valuation (on-hand × `avg_cost` and × list price) grouped
//!   by category/vendor, negative-stock flags, stock status
//!   and CSV with a `TOTAL` row
//!   ([`render_inventory_valuation_csv`]).
//! * [`eco_remittance_report`] — Phase 6: PaintCare/eco-fee
//!   remittance by jurisdiction (JSON + [`render_eco_csv`]).
//! * [`tax_remittance_report`] — Wave 7 #24: tax collected by
//!   jurisdiction/tax code over a period, exempt sales shown at
//!   zero tax (JSON + [`render_tax_csv`]); preset rates and the
//!   BC eco-fee preset are labelled unverified on the report.
//! * [`tax_exempt_expiry_report`] — Wave 8 #23: expired /
//!   expiring tax-exempt certificates (groups + customers,
//!   effective cert after inheritance/override) with CSV.
//! * [`same_store_report`] — Wave 8 #29: YoY same-store net
//!   sales (missing prior year is `N/A`, never zero) plus
//!   new accounts opened / prior 12 months (opened date
//!   from the `customer_create` audit row; unknown counted,
//!   never invented) with CSV.
//! * [`deliver_to_outbox`] — Phase 6: scheduled email delivery
//!   as a file-based outbox (rendered file + `manifest.json`);
//!   no live SMTP send.
//! * [`render_kpi_dashboard_pdf`] — Phase 6: the KPI dashboard
//!   as a real Typst PDF (same binary resolution as statements).
//!
//! Every report has a structured type (JSON-serializable) and a
//! plain-text rendering (`render_text`).
//! All money and volumes are `rust_decimal::Decimal` — never floats.
//!
//! No Excel output: that is Phase 6 (spec §7) — and Phase 6 has
//! no `.xlsx` writer available offline (no xlsx crate is vendored
//! in the cargo cache), so scheduled Excel delivery is a real CSV
//! (which Excel opens natively) plus a Typst PDF; see
//! [`outbox`] and the Phase 6 job in `rp-jobs`.
//!
//! Known gap, stated plainly: the schema has **no min-level table**
//! for products (spec §5 defines no `product_min_levels` table), so
//! the low-stock report takes its product thresholds from the caller
//! (`ProductThreshold`). The caller — today the edge daemon's
//! operator-configured thresholds — owns them until a back-office
//! min/max table lands in Phase 3.

pub mod credit_hold;
pub mod csv;
pub mod daily;
pub mod dashboard;
pub mod eco;
pub mod error;
pub mod inventory_history;
pub mod inventory_valuation;
pub mod kpi;
pub mod low_stock;
pub mod outbox;
#[cfg(feature = "pdf")]
pub mod pdf;
pub mod price_exceptions;
pub mod sales_reports;
pub mod same_store;
pub mod slow_stock;
pub mod standard;
pub mod statement;
pub mod tax_exempt_expiry;
pub mod tax_remittance;
pub mod tz;
pub mod voided_duplicates;

pub use credit_hold::{
    CreditHoldReport, CreditHoldRow, CreditHoldSummary, credit_hold_report, render_credit_hold_csv,
};
pub use daily::{ColorUsage, ColorantUsage, DailyUsageReport, SalesTotals, daily_usage_report};
pub use dashboard::{
    CategoryRow, DailySalesRow, DashboardAggregate, DashboardSales, DashboardTint, LowStockRow,
    TenderRow, TopCustomerRow, TopProductRow, dashboard_aggregate,
};
pub use eco::{EcoJurisdictionRow, EcoRemittanceReport, eco_remittance_report, render_eco_csv};
pub use error::ReportError;
pub use inventory_history::{
    InventoryHistoryFilter, InventoryHistoryReport, InventoryHistoryRow, InventoryHistorySummary,
    InventoryMovementType, inventory_history_report, render_inventory_history_csv,
};
pub use inventory_valuation::{
    InventoryValuationGroup, InventoryValuationReport, InventoryValuationRow,
    InventoryValuationSummary, StockStatus, inventory_valuation_report,
    render_inventory_valuation_csv,
};
pub use kpi::{
    AdHocInquiry, FormulaColorUsage, FormulaUsage, InquiryRow, KpiDashboard, KpiInventory,
    KpiMargin, KpiSales, kpi_dashboard, run_inquiry,
};
pub use low_stock::{LowStockProduct, LowStockReport, ProductThreshold, low_stock_report};
pub use outbox::{
    EmailDelivery, deliver_to_outbox, file_sha256, read_outbox_manifest, update_outbox_delivery,
};
#[cfg(feature = "pdf")]
pub use pdf::{
    frozen_statement_pdf, render_statement_pdf, render_statement_pdf_async, render_statement_typst,
    resolve_typst_binary,
};
#[cfg(feature = "pdf")]
pub use pdf::{
    render_kpi_dashboard_pdf, render_kpi_dashboard_pdf_async, render_kpi_dashboard_typst,
};
pub use price_exceptions::{
    PriceExceptionReport, PriceExceptionRow, PriceExceptionSummary, price_exception_report,
    render_price_exceptions_csv,
};
pub use sales_reports::{
    LapsedCustomerRow, SalesByHourRow, SalesByRepRow, SalesReports, TOP_CUSTOMERS_LIMIT,
    TopCustomerSalesRow, render_sales_reports_csv, sales_reports,
};
pub use same_store::{
    NewAccountRow, NewAccountsMonthRow, SameStoreReport, SameStoreRow, render_same_store_csv,
    same_store_report,
};
pub use slow_stock::{
    SlowStockReport, SlowStockRow, SlowStockStatus, SlowStockSummary, render_slow_stock_csv,
    slow_stock_report,
};
pub use standard::{
    AGE_BUCKETS, AgeBucketRow, GrossMarginReport, OpenDocumentRow, OpenDocumentsAgingReport,
    ReturnsByReasonReport, ReturnsByReasonRow, SalesBreakdownReport, SalesBreakdownRow,
    SalesDimension, ShrinkageReport, ShrinkageRow, csv_field, gross_margin_report, local_date,
    local_date_range_utc, local_hour, local_today, open_documents_aging_report, parse_timezone,
    render_gross_margin_csv, render_open_documents_csv, render_returns_by_reason_csv,
    render_sales_breakdown_csv, render_shrinkage_csv, returns_by_reason_report,
    sales_breakdown_report, shrinkage_report, store_timezone, utc_date_range,
};
pub use statement::{
    StatementHeader, build_statements, format_money, frozen_statement, header_for,
    parse_statement_period, period_label, persist_statement, statement_pdf_sha256,
    to_statement_row,
};
pub use tax_exempt_expiry::{
    DEFAULT_EXPIRY_WARNING_DAYS, TaxExemptExpiryReport, TaxExemptExpiryRow,
    render_tax_exempt_expiry_csv, tax_exempt_expiry_report,
};
pub use tax_remittance::{
    TAX_CODE_EXEMPT, TAX_CODE_NONE, TAX_CODE_UNSPECIFIED, TaxJurisdictionRow, TaxRemittanceReport,
    render_tax_csv, tax_remittance_report,
};

pub use voided_duplicates::{
    DuplicateInvoiceGroup, DuplicateInvoiceRow, DuplicateInvoicesReport, DuplicateInvoicesSummary,
    VoidedOrderRow, VoidedOrdersReport, VoidedOrdersSummary, duplicate_invoices_report,
    render_duplicate_invoices_csv, render_voided_orders_csv, voided_orders_report,
};

#[cfg(test)]
pub(crate) mod test_support {
    use rp_db::{AnyPool, Dialect};

    /// In-memory SQLite pool with all migrations applied.
    pub(crate) async fn test_pool() -> AnyPool {
        let pool = rp_db::connect("sqlite::memory:").await.unwrap();
        rp_db::migrate(&pool, Dialect::Sqlite).await.unwrap();
        pool
    }
}
