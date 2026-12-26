//! `PosApp` state, embedded `Edge` bootstrap, and domain methods (Phase 5).

use std::str::FromStr;
use std::sync::{Arc, Mutex};

use rp_domain::Money;
use rp_edge::{
    AgingView, ArCustomerSummary, CollectionsView, ColorantView, CompletedSale,
    CreatePoLineRequest, CreatePurchaseOrderRequest, CreateTintFormulaRequest,
    CreateTransferRequest, CreateVendorRequest, DashboardAggregate, Edge, EdgeConfig,
    ImportProductsRequest, InvoiceMatchReport, InvoiceView, KpiDashboard, OpenInvoiceCharge,
    PoAcknowledgmentRow, PostedArPayment, PricePreview, ProductSearchResult, PurchaseOrderView,
    ReceivePoLineRequest, ReceivePurchaseOrderRequest, ReplenishmentSuggestRequest,
    ReturnLineInput, SaleInput, SendPoResponse, SetReorderPointRequest, SuggestedPurchaseOrder,
    TenderInput, TransactionView, Transfer, TransferLineView, UpdateVendorRequest, VendorDetail,
    VendorView, ZReport,
};
use rp_hw::{BarcodeEntry, MockPrinter, parse_scanner_input};
use rp_payments::{MockTerminal, PaymentProvider, StandaloneTerminal};
use rp_sync::{ApplyReport, SyncState};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum PosError {
    #[error("edge error: {0}")]
    Edge(#[from] rp_edge::EdgeError),
    #[error("hardware error: {0}")]
    Hw(#[from] rp_hw::HwError),
    #[error("unknown payment provider: {0}")]
    UnknownProvider(String),
    #[error("embedded loopback HTTP server error: {0}")]
    Loopback(String),
}

/// Provider names the counter can switch between.
pub const PROVIDER_MOCK: &str = "mock";
pub const PROVIDER_STANDALONE: &str = "standalone";

/// Exact browser origins the Tauri 2 desktop WebView (Linux/macOS
/// WebKit, Windows WebView2) and Vite dev server use when calling the
/// embedded loopback `rp-edge` HTTP server. Wildcards are never used.
pub const DESKTOP_LOOPBACK_ORIGINS: &[&str] = &[
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
    "http://localhost:1420",
    "http://127.0.0.1:1420",
];

/// The counter POS application: one edge + printer + providers +
/// optional embedded loopback HTTP server (serving the full RBAC-gated
/// `rp-edge` API on `127.0.0.1:<ephemeral>` for native Tauri parity).
pub struct PosApp {
    edge: Arc<Edge>,
    printer: Arc<MockPrinter>,
    mock: Arc<MockTerminal>,
    standalone: Arc<StandaloneTerminal>,
    provider_name: Mutex<String>,
    /// In-process HQ sink for `sync_now` (used when `RP_HQ_URL` /
    /// `RP_HQ_TOKEN` are not configured).
    hq: Arc<rp_sync::MemoryHq>,
    /// Base URL (`http://127.0.0.1:<port>`) once
    /// [`PosApp::start_loopback_server`] has bound.
    loopback_url: Mutex<Option<String>>,
}

/// `?as_of=YYYY-MM-DD`, defaulting to today (UTC). A malformed
/// date is an error, not a silent default — same rule as the HTTP
/// `aging_date` helper in `rp-edge`.
fn aging_date_or_today(as_of: Option<String>) -> Result<chrono::NaiveDate, PosError> {
    match as_of {
        None => Ok(chrono::Utc::now().date_naive()),
        Some(text) => chrono::NaiveDate::from_str(&text).map_err(|_| {
            PosError::Edge(rp_edge::EdgeError::InvalidInput(format!(
                "as_of must be YYYY-MM-DD, got {text:?}"
            )))
        }),
    }
}

impl PosApp {
    /// Open the edge on `config`, attach a capturing mock printer
    /// and install the mock terminal as the default provider.
    pub async fn open(config: EdgeConfig) -> Result<Self, PosError> {
        if let Ok(db_path) = rp_backup::db_path_for_url(&config.db_url) {
            match rp_backup::apply_pending_restore(&db_path, config.org_id).await {
                Ok(Some(restored)) => eprintln!(
                    "pos-desktop: restored database from backup {restored} (restart applied)"
                ),
                Ok(None) => {}
                Err(err) => eprintln!(
                    "pos-desktop: WARNING: staged restore failed ({err}) — starting with the live database"
                ),
            }
        }
        let edge = Edge::open(config).await?;
        // First boot seeds the org + store rows (a no-op when they
        // already exist), so the native app prices tax from the
        // configured jurisdiction instead of 0 — same as `rp-server
        // edge`. `RP_COUNTRY` / `RP_REGION` carry the jurisdiction
        // (`CA` / `BC` for this store); absent means a blank seed.
        let country = std::env::var("RP_COUNTRY").ok();
        let region = std::env::var("RP_REGION").ok();
        edge.ensure_configured_store(country.as_deref(), region.as_deref())
            .await?;
        let printer = Arc::new(MockPrinter::new());
        edge.set_printer(printer.clone());
        let mock = Arc::new(MockTerminal::new());
        let standalone = Arc::new(StandaloneTerminal::new());
        edge.set_payment_provider(mock.clone());
        let mut provider_name = PROVIDER_MOCK.to_string();
        if rp_db::get_hardware_settings(edge.pool(), edge.config().store_id)
            .await
            .ok()
            .flatten()
            .is_some()
        {
            match edge.apply_hardware_settings().await {
                Ok(applied) => {
                    provider_name = applied.terminal_provider;
                    if applied.receipt_printer.is_none() {
                        edge.set_printer(printer.clone());
                    }
                }
                Err(err) => eprintln!(
                    "pos-desktop: WARNING: saved hardware settings failed ({err}) — keeping default mock devices"
                ),
            }
        }
        let hq = Arc::new(rp_sync::MemoryHq::new());
        edge.set_hq(hq.clone());
        Ok(Self {
            edge: Arc::new(edge),
            printer,
            mock,
            standalone,
            provider_name: Mutex::new(provider_name),
            hq,
            loopback_url: Mutex::new(None),
        })
    }

    /// Start the embedded loopback `rp-edge` HTTP server bound strictly
    /// to `127.0.0.1:0` (ephemeral OS-assigned port, never exposed on
    /// the LAN). Idempotent: calling twice returns the existing URL.
    ///
    /// Serves the full RBAC-gated `rp-edge` API (all 14 desktop
    /// sections including back-office, Sync dead-letter triage, and
    /// Admin store/user/service-token screens) sharing the exact same
    /// `Arc<Edge>` instance as the hardware/provider commands.
    pub async fn start_loopback_server(&self) -> Result<String, PosError> {
        if let Some(existing) = self.loopback_url() {
            return Ok(existing);
        }
        let mut hardening = rp_auth_http::HttpHardeningConfig::from_env();
        for origin in DESKTOP_LOOPBACK_ORIGINS {
            if !hardening.cors_origins.iter().any(|o| o == origin) {
                hardening.cors_origins.push((*origin).to_string());
            }
        }
        hardening.validate().map_err(PosError::Loopback)?;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| PosError::Loopback(format!("bind 127.0.0.1:0 failed: {e}")))?;
        let addr = listener
            .local_addr()
            .map_err(|e| PosError::Loopback(format!("local_addr failed: {e}")))?;
        let router = rp_edge_http::router_from_arc(Arc::clone(&self.edge), hardening);
        tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });

        let url = format!("http://127.0.0.1:{}", addr.port());
        *self.loopback_url.lock().expect("loopback url lock") = Some(url.clone());
        Ok(url)
    }

    /// Base URL (`http://127.0.0.1:<port>`) of the embedded loopback
    /// edge HTTP server, once [`PosApp::start_loopback_server`] has run.
    pub fn loopback_url(&self) -> Option<String> {
        self.loopback_url.lock().expect("loopback url lock").clone()
    }

    pub fn edge(&self) -> &Edge {
        &self.edge
    }

    pub fn store_name(&self) -> &str {
        &self.edge.config().store_name
    }

    pub fn provider_name(&self) -> String {
        self.provider_name.lock().expect("provider lock").clone()
    }

    /// Switch the payment provider (`"mock"` or `"standalone"`).
    /// Stripe Terminal is not selectable in Phase 1: its live calls
    /// are not implemented yet (see `rp-payments`).
    pub fn set_provider(&self, name: &str) -> Result<(), PosError> {
        match name {
            PROVIDER_MOCK => self.edge.set_payment_provider(self.mock.clone()),
            PROVIDER_STANDALONE => self.edge.set_payment_provider(self.standalone.clone()),
            other => return Err(PosError::UnknownProvider(other.to_string())),
        }
        *self.provider_name.lock().expect("provider lock") = name.to_string();
        Ok(())
    }

    fn provider(&self) -> Arc<dyn PaymentProvider> {
        match self.provider_name().as_str() {
            PROVIDER_STANDALONE => self.standalone.clone(),
            _ => self.mock.clone(),
        }
    }

    /// Totals for a cart without persisting anything.
    pub async fn price_preview(&self, input: &SaleInput) -> Result<PricePreview, PosError> {
        Ok(self.edge.price_preview(input).await?)
    }

    /// Complete a sale offline against the selected provider.
    pub async fn checkout(&self, input: SaleInput) -> Result<CompletedSale, PosError> {
        let provider = self.provider();
        Ok(self.edge.checkout(input, provider.as_ref()).await?)
    }

    pub async fn open_till(
        &self,
        cashier_id: Uuid,
        opening_float: Money,
    ) -> Result<rp_db::models::TillSession, PosError> {
        Ok(self.edge.open_till(cashier_id, opening_float).await?)
    }

    pub async fn close_till(
        &self,
        till_id: Uuid,
        counted_cash: Money,
    ) -> Result<ZReport, PosError> {
        Ok(self.edge.close_till(till_id, counted_cash).await?)
    }

    pub async fn park_hold(&self, input: SaleInput) -> Result<Uuid, PosError> {
        Ok(self.edge.park_hold(input).await?)
    }

    pub async fn list_holds(&self) -> Vec<Uuid> {
        self.edge.list_holds().await
    }

    pub async fn resume_hold(&self, hold_id: Uuid) -> Result<SaleInput, PosError> {
        Ok(self.edge.resume_hold(hold_id).await?)
    }

    pub async fn record_quote(&self, input: SaleInput) -> Result<Uuid, PosError> {
        Ok(self.edge.record_quote(input).await?)
    }

    pub async fn record_layaway(
        &self,
        input: SaleInput,
        deposit: TenderInput,
    ) -> Result<Uuid, PosError> {
        let provider = self.provider();
        Ok(self
            .edge
            .record_layaway(input, deposit, provider.as_ref())
            .await?)
    }

    pub async fn record_return(
        &self,
        original_tx_id: Uuid,
        lines: Vec<ReturnLineInput>,
        reason_code_id: Option<Uuid>,
    ) -> Result<CompletedSale, PosError> {
        Ok(self
            .edge
            .record_return(original_tx_id, lines, reason_code_id)
            .await?)
    }

    pub async fn void_transaction(&self, id: Uuid) -> Result<rp_db::models::Transaction, PosError> {
        Ok(self.edge.void_transaction(id).await?)
    }

    // --- Counter-UI port: products, pricing, customers, invoices,
    // tint (same JSON shapes as the edge HTTP API — see
    // `crates/rp-edge/src/http.rs`; the frontend's `api.ts`
    // mappers handle both paths). ---

    /// Counter product search: exact `sku` / `barcode`, or a
    /// substring over sku/name for `q` (cap 50).
    pub async fn search_products(
        &self,
        q: Option<String>,
        sku: Option<String>,
        barcode: Option<String>,
        limit: Option<usize>,
    ) -> Result<Vec<ProductSearchResult>, PosError> {
        Ok(self
            .edge
            .search_products(q.as_deref(), sku.as_deref(), barcode.as_deref(), limit)
            .await?)
    }

    /// The seeded price levels for this org.
    pub async fn list_price_levels(&self) -> Result<Vec<rp_db::models::PriceLevel>, PosError> {
        Ok(self.edge.list_price_levels().await?)
    }

    /// Counter customer search: substring over account number,
    /// company/first/last name and email.
    pub async fn search_customers(
        &self,
        q: Option<String>,
    ) -> Result<Vec<rp_db::models::Customer>, PosError> {
        Ok(self.edge.search_customers(q.as_deref()).await?)
    }

    /// One customer's AR position (ledger balance + credit
    /// controls + entry count).
    pub async fn customer_summary(&self, id: Uuid) -> Result<ArCustomerSummary, PosError> {
        Ok(self.edge.ar_customer_summary(id).await?)
    }

    /// A customer's transactions, newest first, each with lines
    /// (SKUs resolved) and payments.
    pub async fn customer_transactions(
        &self,
        id: Uuid,
        limit: Option<usize>,
    ) -> Result<Vec<TransactionView>, PosError> {
        Ok(self.edge.customer_transactions(id, limit).await?)
    }

    /// One transaction with its lines (SKUs resolved) and payments.
    pub async fn transaction_view(&self, id: Uuid) -> Result<TransactionView, PosError> {
        Ok(self.edge.transaction_view(id).await?)
    }

    /// The letter-size invoice render data for one transaction.
    pub async fn invoice(&self, id: Uuid) -> Result<InvoiceView, PosError> {
        Ok(self.edge.invoice(id).await?)
    }

    /// Tint color catalog search, scoped to one manufacturer.
    pub async fn search_tint_colors(
        &self,
        manufacturer: &str,
        query: &str,
    ) -> Result<Vec<rp_db::models::ColorCatalogEntry>, PosError> {
        Ok(self.edge.search_colors(manufacturer, query).await?)
    }

    /// Org colorant catalog for the formula builder (formula tracking only).
    pub async fn tint_colorants(&self) -> Result<Vec<ColorantView>, PosError> {
        Ok(self.edge.list_colorants().await?)
    }

    /// Stored tint formulas: by customer colour history
    /// (`customer_id`, optionally one job and/or a color
    /// substring) or by color name/code across the org.
    pub async fn search_tint_formulas(
        &self,
        query: Option<String>,
        customer_id: Option<Uuid>,
        job_id: Option<Uuid>,
    ) -> Result<Vec<rp_db::models::TintFormula>, PosError> {
        Ok(self
            .edge
            .search_tint_formulas(query.as_deref(), customer_id, job_id)
            .await?)
    }

    /// Create a tint formula (formula tracking only — no machine
    /// code anywhere in this path).
    pub async fn create_tint_formula(
        &self,
        request: CreateTintFormulaRequest,
    ) -> Result<rp_db::models::TintFormula, PosError> {
        Ok(self.edge.create_tint_formula(request).await?)
    }

    // --- Orders / Transfers / Accounts screens: the same Edge
    // methods the back office calls over HTTP, wrapped so the
    // Tauri commands below (and the tests) can use them directly. ---

    /// Stores in this org, by code — the destination picker for
    /// inter-store transfers.
    pub async fn list_stores(&self) -> Result<Vec<rp_db::models::Store>, PosError> {
        rp_db::list_stores_for_org(self.edge.pool(), self.edge.config().org_id)
            .await
            .map_err(|e| PosError::Edge(e.into()))
    }

    /// Stock positions for every product at a store.
    pub async fn inventory_balances(
        &self,
        store_id: Uuid,
    ) -> Result<Vec<rp_db::InventoryBalance>, PosError> {
        Ok(self.edge.inventory_balances(store_id).await?)
    }

    /// Replenishment suggestions for a store (nothing is ordered
    /// until a PO is created from one).
    pub async fn suggest_replenishment(
        &self,
        store_id: Option<Uuid>,
        days: Option<i64>,
        lead_time_days: Option<i64>,
    ) -> Result<Vec<SuggestedPurchaseOrder>, PosError> {
        Ok(self
            .edge
            .suggest_replenishment(ReplenishmentSuggestRequest {
                store_id,
                days,
                lead_time_days,
            })
            .await?)
    }

    /// Purchase orders for a store, newest first.
    pub async fn list_purchase_orders(
        &self,
        store_id: Uuid,
    ) -> Result<Vec<PurchaseOrderView>, PosError> {
        Ok(self.edge.list_purchase_orders(store_id).await?)
    }

    /// Create a draft PO from explicit lines.
    pub async fn create_purchase_order(
        &self,
        vendor_id: String,
        store_id: Option<Uuid>,
        lines: Vec<CreatePoLineRequest>,
    ) -> Result<PurchaseOrderView, PosError> {
        Ok(self
            .edge
            .create_purchase_order(CreatePurchaseOrderRequest {
                vendor_id,
                store_id,
                lines,
            })
            .await?)
    }

    /// Receive against a PO (per-line quantities). The desktop
    /// app calls the edge in-process with no outbox replay, so
    /// there is no idempotency key to carry (HTTP/mobile clients
    /// send one; see `ReceivePurchaseOrderRequest`).
    pub async fn receive_purchase_order(
        &self,
        id: Uuid,
        lines: Vec<ReceivePoLineRequest>,
    ) -> Result<PurchaseOrderView, PosError> {
        Ok(self
            .edge
            .receive_purchase_order(
                id,
                ReceivePurchaseOrderRequest {
                    lines,
                    idempotency_key: None,
                },
            )
            .await?)
    }

    // --- Vendors / Dashboards screens: the same Edge methods the
    // back office calls over HTTP, wrapped so the Tauri commands
    // below (and the tests) can use them directly. ---

    /// Vendors for this org, with PO counts.
    pub async fn list_vendors(&self) -> Result<Vec<VendorView>, PosError> {
        Ok(self.edge.list_vendors().await?)
    }

    /// One vendor + its POs, newest first.
    pub async fn get_vendor(&self, id: Uuid) -> Result<VendorDetail, PosError> {
        Ok(self.edge.get_vendor(id).await?)
    }

    /// Create a vendor. `name` is the PO key.
    pub async fn create_vendor(
        &self,
        name: String,
        display_name: Option<String>,
        contact_name: Option<String>,
        email: Option<String>,
        phone: Option<String>,
        edi_enabled: Option<bool>,
    ) -> Result<VendorView, PosError> {
        Ok(self
            .edge
            .create_vendor(CreateVendorRequest {
                name,
                display_name,
                contact_name,
                email,
                phone,
                edi_enabled,
            })
            .await?)
    }

    /// Partial update of a vendor (`None` = leave the stored value
    /// alone). `name` is never editable — it is the PO key.
    pub async fn update_vendor(
        &self,
        id: Uuid,
        display_name: Option<String>,
        contact_name: Option<String>,
        email: Option<String>,
        phone: Option<String>,
        edi_enabled: Option<bool>,
    ) -> Result<VendorView, PosError> {
        Ok(self
            .edge
            .update_vendor(
                id,
                UpdateVendorRequest {
                    display_name,
                    contact_name,
                    email,
                    phone,
                    edi_enabled,
                },
            )
            .await?)
    }

    /// Dashboard aggregate for a store and date range.
    pub async fn get_dashboard(
        &self,
        store_id: Uuid,
        start: chrono::NaiveDate,
        end: chrono::NaiveDate,
    ) -> Result<DashboardAggregate, PosError> {
        Ok(self.edge.dashboard_aggregate(store_id, start, end).await?)
    }

    /// KPI dashboard for a store and date range, AR aging as of
    /// `as_of`.
    pub async fn get_kpi_dashboard(
        &self,
        store_id: Uuid,
        start: chrono::NaiveDate,
        end: chrono::NaiveDate,
        as_of: chrono::NaiveDate,
    ) -> Result<KpiDashboard, PosError> {
        Ok(self.edge.kpi_dashboard(store_id, start, end, as_of).await?)
    }

    /// GUI product import: upsert parsed spreadsheet rows by SKU.
    /// Same response shape as `POST /pos/inventory/import`.
    pub async fn import_products(
        &self,
        store_id: Option<Uuid>,
        rows: Vec<rp_db::ImportProductRow>,
    ) -> Result<rp_db::ProductImportResult, PosError> {
        Ok(self
            .edge
            .import_products(ImportProductsRequest {
                store_id,
                rows,
                refresh_type_uom: false,
            })
            .await?)
    }

    /// All reorder points at a store.
    pub async fn list_reorder_points(
        &self,
        store_id: Uuid,
    ) -> Result<Vec<rp_db::models::ReorderPoint>, PosError> {
        Ok(self.edge.list_reorder_points(store_id).await?)
    }

    /// Set (or replace) the min/max reorder point for a product.
    pub async fn set_reorder_point(
        &self,
        store_id: Uuid,
        product_id: Uuid,
        min_qty: Decimal,
        max_qty: Decimal,
        reorder_qty: Decimal,
    ) -> Result<rp_db::models::ReorderPoint, PosError> {
        Ok(self
            .edge
            .set_reorder_point(SetReorderPointRequest {
                product_id,
                store_id: Some(store_id),
                min_qty,
                max_qty,
                reorder_qty,
            })
            .await?)
    }

    /// Transport audit trail for a vendor. Returned as plain JSON
    /// values — `TransportRecord` lives in `rp-edi`, which this
    /// crate does not depend on (same treatment as
    /// `list_edi_documents`).
    pub async fn list_transport_records(
        &self,
        vendor_id: &str,
    ) -> Result<Vec<serde_json::Value>, PosError> {
        let records = self.edge.list_transport_records(vendor_id).await?;
        records
            .iter()
            .map(|record| {
                serde_json::to_value(record)
                    .map_err(|e| PosError::Edge(rp_edge::EdgeError::InvalidInput(e.to_string())))
            })
            .collect()
    }

    /// Transfers out of or into a store, newest first.
    pub async fn list_transfers(&self, store_id: Uuid) -> Result<Vec<Transfer>, PosError> {
        Ok(self.edge.list_transfers(store_id).await?)
    }

    /// Draft a transfer. Nothing moves until it is shipped.
    pub async fn create_transfer(
        &self,
        from_store_id: Uuid,
        to_store_id: Uuid,
        lines: Vec<TransferLineView>,
    ) -> Result<Transfer, PosError> {
        Ok(self
            .edge
            .create_transfer(CreateTransferRequest {
                from_store_id,
                to_store_id,
                lines,
            })
            .await?)
    }

    /// Ship a draft transfer (stock leaves the source store).
    pub async fn ship_transfer(&self, id: Uuid) -> Result<Transfer, PosError> {
        Ok(self.edge.ship_transfer(id).await?)
    }

    /// Receive a shipped transfer (stock lands at the destination).
    pub async fn receive_transfer(&self, id: Uuid) -> Result<Transfer, PosError> {
        Ok(self.edge.receive_transfer(id).await?)
    }

    /// AR aging for a store (buckets current / 31–60 / 61–90 /
    /// 91–120 / 120+).
    pub async fn ar_aging(
        &self,
        store_id: Uuid,
        as_of: Option<String>,
    ) -> Result<AgingView, PosError> {
        Ok(self
            .edge
            .ar_aging(store_id, aging_date_or_today(as_of)?)
            .await?)
    }

    /// Collections workspace for a store (accounts with a balance).
    pub async fn ar_collections(
        &self,
        store_id: Uuid,
        as_of: Option<String>,
    ) -> Result<CollectionsView, PosError> {
        Ok(self
            .edge
            .ar_collections(store_id, aging_date_or_today(as_of)?)
            .await?)
    }

    /// Take a payment on a charge account (FIFO allocation).
    /// `method` is a label only — no provider authorization here.
    /// When `charge_entry_id` is given, the payment applies to
    /// that one open invoice only (the Apply Payment flow).
    pub async fn post_ar_payment(
        &self,
        customer_id: Uuid,
        amount: Money,
        method: String,
        charge_entry_id: Option<Uuid>,
    ) -> Result<PostedArPayment, PosError> {
        match charge_entry_id {
            Some(charge_entry_id) => Ok(self
                .edge
                .post_ar_payment_to_invoice(customer_id, charge_entry_id, amount, &method)
                .await?),
            None => Ok(self
                .edge
                .post_ar_payment(customer_id, amount, &method)
                .await?),
        }
    }

    /// Open invoices for one customer, oldest first — the Apply
    /// Payment screen's invoice list.
    pub async fn open_charges(
        &self,
        customer_id: Uuid,
    ) -> Result<Vec<OpenInvoiceCharge>, PosError> {
        Ok(self.edge.open_invoice_charges(customer_id).await?)
    }

    /// Set (or clear, with `None`) a customer's price level.
    pub async fn set_customer_price_level(
        &self,
        id: Uuid,
        price_level_id: Option<Uuid>,
    ) -> Result<rp_db::models::Customer, PosError> {
        Ok(self
            .edge
            .set_customer_price_level(id, price_level_id)
            .await?)
    }

    /// Send a draft PO as X12 850 (stages the file; without an
    /// out-dir nothing is written anywhere).
    pub async fn send_purchase_order(
        &self,
        id: Uuid,
        out_dir: Option<String>,
    ) -> Result<SendPoResponse, PosError> {
        Ok(self.edge.send_purchase_order(id, out_dir).await?)
    }

    /// EDI documents linked to a PO (sent 850s, received 856/810/
    /// 855/832). Returned as plain JSON values — `EdiDocument`
    /// lives in `rp-edi`, which this crate does not depend on.
    pub async fn list_edi_documents(
        &self,
        po_id: Uuid,
    ) -> Result<Vec<serde_json::Value>, PosError> {
        let docs = self.edge.list_edi_documents(po_id).await?;
        docs.iter()
            .map(|d| {
                serde_json::to_value(d)
                    .map_err(|e| PosError::Edge(rp_edge::EdgeError::InvalidInput(e.to_string())))
            })
            .collect()
    }

    /// 855 acknowledgments for a PO.
    pub async fn list_po_acknowledgments(
        &self,
        po_id: Uuid,
    ) -> Result<Vec<PoAcknowledgmentRow>, PosError> {
        Ok(self.edge.list_po_acknowledgments(po_id).await?)
    }

    /// 3-way match for a PO (ordered vs shipped vs billed).
    pub async fn three_way_match(&self, po_id: Uuid) -> Result<InvoiceMatchReport, PosError> {
        Ok(self.edge.three_way_match(po_id).await?)
    }

    /// Drain the outbox into the in-process HQ sink.
    pub async fn sync_now(&self) -> Result<ApplyReport, PosError> {
        Ok(self.edge.sync_now(self.hq.as_ref()).await?)
    }

    pub async fn sync_state(&self) -> Result<SyncState, PosError> {
        Ok(self.edge.sync_state().await?)
    }

    pub async fn pending_outbox_count(&self) -> Result<u64, PosError> {
        Ok(self.edge.pending_outbox_count().await?)
    }

    /// Parse scanner input against a catalog (real `rp-hw` logic:
    /// trims CR/LF framing, applies an optional `qty*barcode`
    /// prefix, applies the catalog quantity multiplier).
    pub fn scan_barcode(
        &self,
        input: &str,
        catalog: &[ScanCatalogEntry],
    ) -> Result<ScanResult, PosError> {
        let entries: Vec<BarcodeEntry> = catalog
            .iter()
            .map(|entry| BarcodeEntry {
                barcode: entry.barcode.clone(),
                uom_code: entry.uom_code.clone(),
                qty_multiplier: entry.qty_multiplier.parse().unwrap_or(Decimal::ONE),
            })
            .collect();
        let scan = parse_scanner_input(input, &entries)?;
        Ok(ScanResult {
            barcode: scan.barcode,
            qty: scan.qty.to_string(),
            uom_code: scan.uom_code,
        })
    }

    /// Text of every receipt captured by the mock printer so far
    /// (the receipt preview in the UI).
    pub fn last_receipt_text(&self) -> String {
        self.printer.captured_text()
    }

    /// How many receipts the mock printer has captured.
    pub fn receipt_count(&self) -> usize {
        self.printer.captured().len()
    }
}

/// One catalog row for [`PosApp::scan_barcode`] (JSON in/out).
/// `qty_multiplier` is a decimal string (e.g. `"12"` for a case).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanCatalogEntry {
    pub barcode: String,
    pub uom_code: String,
    pub qty_multiplier: String,
}

/// Result of [`PosApp::scan_barcode`] (JSON out). `qty` is a decimal
/// string in base units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanResult {
    pub barcode: String,
    pub qty: String,
    pub uom_code: String,
}
