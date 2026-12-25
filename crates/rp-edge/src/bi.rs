//! BI on the edge (Phase 6, v1.0; spec §7).
//!
//! The Rust API the HTTP endpoints call — no HTTP here. Every
//! method delegates to `rp-reports` (the single implementation);
//! this module is wiring only (pool/config lookup + the outbox
//! directory from [`EdgeConfig`](crate::types::EdgeConfig)).
//!
//! * [`Edge::kpi_dashboard`] — one store's KPI dashboard
//!   (sales, margin, inventory turns, AR aging, formula usage
//!   tracked only).
//! * [`Edge::dashboard_aggregate`] — one store's dashboard
//!   aggregate for the Products / Vendors / Dashboards screens
//!   (sales, daily, by-category, tenders, top products /
//!   customers, tint, low stock).
//! * [`Edge::eco_remittance`] — org-wide PaintCare/eco-fee
//!   remittance by jurisdiction.
//! * [`Edge::tax_remittance`] — org-wide tax remittance by
//!   jurisdiction/tax code (Wave 7 #24).
//! * [`Edge::ad_hoc_inquiry`] — completed transactions filtered
//!   by date range + optional customer / product / doc type.
//! * [`Edge::slow_stock_report`] — slow-moving / dead stock plus
//!   per-line inventory turns over the trailing 12 months
//!   (decompile idea #13).
//! * [`Edge::credit_hold_report`] — every customer on credit
//!   hold, ledger-sum balance plus allocation-aware overdue /
//!   aging (Wave 4 #16).
//! * [`Edge::price_exception_report`] — manually discounted sale
//!   lines in a date range (Wave 5 #18).
//! * [`Edge::sales_reports`] — sales by rep / UTC hour, top 50
//!   customers, lapsed customers (Wave 5 #14).
//! * [`Edge::inventory_history_report`] — every stock movement
//!   with running on-hand balance (Wave 6 #20).
//! * [`Edge::inventory_valuation_report`] — stock valuation at
//!   cost and list, grouped by category/vendor, with
//!   negative-stock flags and stock status (Wave 6 #25).
//! * [`Edge::same_store_report`] — YoY same-store net sales
//!   plus new accounts opened / prior 12 months (Wave 8
//!   #29; missing prior year is `N/A`, never zero).
//! * [`Edge::email_outbox`] — the queued scheduled-email
//!   deliveries from `manifest.json` in the configured outbox
//!   directory. Refused (`NotFound`) when no outbox directory is
//!   configured — the edge never invents a delivery record.
//! * [`Edge::accounting_export`] — a QuickBooks / Xero journal
//!   export (CSV or IIF) for daily sales, tax collected, AR
//!   payments, or COGS (post-v1.3.0 roadmap item 2).
//! * [`Edge::send_queued_mail`] — deliver the outbox's queued
//!   entries over SMTP when configured (post-v1.3.0 roadmap item
//!   2); when SMTP is not configured it reports the queue
//!   untouched instead of erroring.

use chrono::NaiveDate;
use rp_accounting::{AccountingJournal, ExportFormat};
use rp_mail::SendQueuedSummary;
use rp_reports::{
    AdHocInquiry, CreditHoldReport, DashboardAggregate, EcoRemittanceReport, EmailDelivery,
    GrossMarginReport, InquiryRow, InventoryHistoryFilter, InventoryHistoryReport,
    InventoryValuationReport, KpiDashboard, OpenDocumentsAgingReport, PriceExceptionReport,
    ReturnsByReasonReport, SalesBreakdownReport, SalesDimension, SalesReports, SameStoreReport,
    ShrinkageReport, SlowStockReport, TaxRemittanceReport,
};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;

impl Edge {
    /// One store's KPI dashboard for `[start, end]`, AR aging as
    /// of `as_of`.
    pub async fn kpi_dashboard(
        &self,
        store_id: Uuid,
        start: NaiveDate,
        end: NaiveDate,
        as_of: NaiveDate,
    ) -> Result<KpiDashboard, EdgeError> {
        Ok(rp_reports::kpi_dashboard(
            self.pool(),
            self.config().org_id,
            store_id,
            start,
            end,
            as_of,
            self.currency(),
        )
        .await?)
    }

    /// One store's dashboard aggregate for `[start, end]`
    /// (sales, daily, by-category, tenders, top products /
    /// customers, tint, low stock).
    pub async fn dashboard_aggregate(
        &self,
        store_id: Uuid,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<DashboardAggregate, EdgeError> {
        Ok(rp_reports::dashboard_aggregate(
            self.pool(),
            self.config().org_id,
            store_id,
            start,
            end,
            self.currency(),
        )
        .await?)
    }

    /// Org-wide eco-fee remittance for `[start, end]`.
    pub async fn eco_remittance(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<EcoRemittanceReport, EdgeError> {
        Ok(rp_reports::eco_remittance_report(
            self.pool(),
            self.config().org_id,
            start,
            end,
            self.currency(),
        )
        .await?)
    }

    /// Org-wide tax remittance for `[start, end]` (Wave 7 #24):
    /// stored line tax split by jurisdiction/tax code, exempt
    /// sales at zero tax, preset rates labelled unverified.
    pub async fn tax_remittance(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<TaxRemittanceReport, EdgeError> {
        Ok(rp_reports::tax_remittance_report(
            self.pool(),
            self.config().org_id,
            start,
            end,
            self.currency(),
        )
        .await?)
    }

    /// Ad-hoc inquiry over one store's completed transactions.
    pub async fn ad_hoc_inquiry(
        &self,
        store_id: Uuid,
        inquiry: &AdHocInquiry,
    ) -> Result<Vec<InquiryRow>, EdgeError> {
        Ok(rp_reports::run_inquiry(self.pool(), store_id, inquiry, self.currency()).await?)
    }

    /// Slow-moving / dead stock plus per-line inventory turns for
    /// one store as of `as_of` (defaults 6 / 12 months).
    pub async fn slow_stock_report(
        &self,
        store_id: Uuid,
        as_of: NaiveDate,
        slow_months: u32,
        dead_months: u32,
    ) -> Result<SlowStockReport, EdgeError> {
        Ok(rp_reports::slow_stock_report(
            self.pool(),
            self.config().org_id,
            store_id,
            as_of,
            slow_months,
            dead_months,
            self.currency(),
        )
        .await?)
    }

    /// Every customer on credit hold in the org as of `as_of`
    /// (Wave 4 #16).
    pub async fn credit_hold_report(
        &self,
        as_of: NaiveDate,
    ) -> Result<CreditHoldReport, EdgeError> {
        Ok(rp_reports::credit_hold_report(
            self.pool(),
            self.config().org_id,
            as_of,
            self.currency(),
        )
        .await?)
    }

    /// Manually discounted sale lines at one store over
    /// `[from, to]` (Wave 5 #18).
    pub async fn price_exception_report(
        &self,
        store_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<PriceExceptionReport, EdgeError> {
        Ok(rp_reports::price_exception_report(
            self.pool(),
            self.config().org_id,
            Some(store_id),
            from,
            to,
            self.currency(),
        )
        .await?)
    }

    /// Sales by rep / UTC hour, top 50 customers, and lapsed
    /// customers for one store over `[from, to]`, lapsed window
    /// `months` ending at `to` (Wave 5 #14).
    pub async fn sales_reports(
        &self,
        store_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
        months: u32,
    ) -> Result<SalesReports, EdgeError> {
        Ok(rp_reports::sales_reports(
            self.pool(),
            self.config().org_id,
            store_id,
            from,
            to,
            months,
            self.currency(),
        )
        .await?)
    }

    /// Inventory transaction history for this org under
    /// `filter` (Wave 6 #20): receipt / sale / transfer /
    /// adjustment movements from the append-only ledger with
    /// exact running on-hand balances. `store_id: None` in the
    /// filter is every store; the HTTP handler passes the
    /// caller's pick through unchanged.
    pub async fn inventory_history_report(
        &self,
        filter: &InventoryHistoryFilter,
    ) -> Result<InventoryHistoryReport, EdgeError> {
        Ok(rp_reports::inventory_history_report(self.pool(), self.config().org_id, filter).await?)
    }

    /// Inventory valuation + stock status for one store
    /// (Wave 6 #25): on-hand balances valued at `avg_cost` and
    /// at list price, grouped by category/vendor, negative
    /// stock flagged. Read-only.
    pub async fn inventory_valuation_report(
        &self,
        store_id: Uuid,
    ) -> Result<InventoryValuationReport, EdgeError> {
        Ok(rp_reports::inventory_valuation_report(
            self.pool(),
            self.config().org_id,
            store_id,
            self.currency(),
        )
        .await?)
    }

    /// YoY same-store net sales for `[from, to]` against the
    /// same period twelve months earlier, plus new accounts
    /// opened / prior 12 months (Wave 8 #29). `store_id:
    /// None` is every store in the org. Missing prior-year
    /// data is `N/A` (`None`), never an invented zero.
    pub async fn same_store_report(
        &self,
        store_id: Option<Uuid>,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<SameStoreReport, EdgeError> {
        rp_reports::same_store_report(
            self.pool(),
            self.config().org_id,
            store_id,
            from,
            to,
            self.currency(),
        )
        .await
        .map_err(|err| match err {
            rp_reports::ReportError::InvalidInput(message) => EdgeError::InvalidInput(message),
            other => EdgeError::Report(other),
        })
    }

    /// Sales by department / vendor / clerk / price-list
    /// category for one store over `[from, to]` (store-local
    /// days), net of returns.
    pub async fn sales_breakdown_report(
        &self,
        store_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
        dimension: SalesDimension,
    ) -> Result<SalesBreakdownReport, EdgeError> {
        Ok(rp_reports::sales_breakdown_report(
            self.pool(),
            self.config().org_id,
            store_id,
            from,
            to,
            dimension,
            self.currency(),
        )
        .await?)
    }

    /// Gross margin by category or vendor (revenue / COGS /
    /// margin / percent), net of returns.
    pub async fn gross_margin_report(
        &self,
        store_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
        dimension: SalesDimension,
    ) -> Result<GrossMarginReport, EdgeError> {
        Ok(rp_reports::gross_margin_report(
            self.pool(),
            self.config().org_id,
            store_id,
            from,
            to,
            dimension,
            self.currency(),
        )
        .await?)
    }

    /// Completed returns grouped by reason code and clerk.
    pub async fn returns_by_reason_report(
        &self,
        store_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<ReturnsByReasonReport, EdgeError> {
        Ok(rp_reports::returns_by_reason_report(
            self.pool(),
            self.config().org_id,
            store_id,
            from,
            to,
            self.currency(),
        )
        .await?)
    }

    /// Open layaways / quotes / parked holds with age buckets
    /// and balance owing, as of `as_of` (store-local).
    pub async fn open_documents_aging_report(
        &self,
        store_id: Uuid,
        as_of: NaiveDate,
    ) -> Result<OpenDocumentsAgingReport, EdgeError> {
        Ok(rp_reports::open_documents_aging_report(
            self.pool(),
            self.config().org_id,
            store_id,
            as_of,
            self.currency(),
        )
        .await?)
    }

    /// Shrinkage / adjustments summary for `[from, to]`;
    /// `store_id: None` is every store.
    pub async fn shrinkage_report(
        &self,
        store_id: Option<Uuid>,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<ShrinkageReport, EdgeError> {
        Ok(rp_reports::shrinkage_report(
            self.pool(),
            self.config().org_id,
            store_id,
            from,
            to,
            self.currency(),
        )
        .await?)
    }

    /// Queued scheduled-email deliveries from the configured
    /// outbox directory's `manifest.json`. An absent manifest
    /// reads as an empty outbox; an unconfigured outbox directory
    /// is an error, not an empty list.
    pub async fn email_outbox(&self) -> Result<Vec<EmailDelivery>, EdgeError> {
        let Some(dir) = self.email_outbox_dir() else {
            return Err(EdgeError::NotFound(
                "no email outbox directory configured for this edge (call Edge::set_email_outbox_dir or rp-server edge --email-outbox)"
                    .to_string(),
            ));
        };
        Ok(rp_reports::read_outbox_manifest(&dir)?)
    }

    /// One accounting journal export for a store over `[start,
    /// end]`: returns `(file_name, content_type, body)`. The
    /// store's code names the journal lines (the IIF `NAME`
    /// column). A reversed range or an unknown journal/format is
    /// refused by `rp-accounting`, not exported empty.
    pub async fn accounting_export(
        &self,
        store_id: Uuid,
        journal: AccountingJournal,
        format: ExportFormat,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<(String, String, String), EdgeError> {
        let store = rp_db::get_store(self.pool(), store_id).await?;
        let (file_name, body) = rp_accounting::export_journal(
            self.pool(),
            store_id,
            &store.code,
            journal,
            format,
            start,
            end,
        )
        .await?;
        let content_type = match format {
            ExportFormat::Csv => "text/csv",
            ExportFormat::Iif => "text/plain",
        };
        Ok((file_name, content_type.to_string(), body))
    }

    /// Deliver the outbox's queued (and retry its failed) entries
    /// over SMTP when configured. An unconfigured outbox directory
    /// is `NotFound`, like [`Edge::email_outbox`]; unconfigured
    /// SMTP is *not* an error — the summary reports
    /// `smtp_configured: false` with everything left queued, and
    /// `mailto:` keeps working.
    pub async fn send_queued_mail(&self) -> Result<SendQueuedSummary, EdgeError> {
        let Some(dir) = self.email_outbox_dir() else {
            return Err(EdgeError::NotFound(
                "no email outbox directory configured for this edge (call Edge::set_email_outbox_dir or rp-server edge --email-outbox)"
                    .to_string(),
            ));
        };
        let Some(config) = self.smtp_config().await? else {
            let deliveries = rp_reports::read_outbox_manifest(&dir)?;
            let total = deliveries.len();
            let skipped = deliveries.iter().filter(|d| d.status == "sent").count();
            return Ok(SendQueuedSummary {
                smtp_configured: false,
                total,
                sent: 0,
                failed: Vec::new(),
                skipped,
            });
        };
        let transport = rp_mail::LettreTransport::new(&config)?;
        Ok(rp_mail::send_queued_mail(&dir, &transport).await?)
    }
}
