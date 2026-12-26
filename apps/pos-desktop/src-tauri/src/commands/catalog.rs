//! Counter read/search, tint, inventory, purchasing, transfers, AR, EDI, vendor, and dashboard commands.

use std::str::FromStr;

use rp_domain::Money;
use rp_edge::{
    AgingView, ArCustomerSummary, CollectionsView, ColorantView, CreatePoLineRequest,
    CreatePurchaseOrderRequest, CreateTintFormulaRequest, CreateTransferRequest,
    CreateVendorRequest, DashboardAggregate, ImportProductsRequest, InvoiceMatchReport,
    InvoiceView, KpiDashboard, OpenInvoiceCharge, PoAcknowledgmentRow, PostedArPayment,
    ProductSearchResult, PurchaseOrderView, ReceivePoLineRequest, ReceivePurchaseOrderRequest,
    ReplenishmentSuggestRequest, SendPoResponse, SetReorderPointRequest, SuggestedPurchaseOrder,
    TransactionView, Transfer, TransferLineView, UpdateVendorRequest, VendorDetail, VendorView,
};
use rust_decimal::Decimal;
use tauri::State;
use uuid::Uuid;

use super::cmd_err;
use crate::PosApp;

// --- Counter-UI port (same JSON shapes as the edge HTTP API;
// the frontend's `api.ts` mappers handle both paths). ---

#[tauri::command]
pub async fn search_products(
    app: State<'_, PosApp>,
    q: Option<String>,
    sku: Option<String>,
    barcode: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<ProductSearchResult>, String> {
    app.search_products(q, sku, barcode, limit)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn list_price_levels(
    app: State<'_, PosApp>,
) -> Result<Vec<rp_db::models::PriceLevel>, String> {
    app.list_price_levels().await.map_err(cmd_err)
}

#[tauri::command]
pub async fn search_customers(
    app: State<'_, PosApp>,
    q: Option<String>,
) -> Result<Vec<rp_db::models::Customer>, String> {
    app.search_customers(q).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn customer_summary(
    app: State<'_, PosApp>,
    id: Uuid,
) -> Result<ArCustomerSummary, String> {
    app.customer_summary(id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn customer_transactions(
    app: State<'_, PosApp>,
    id: Uuid,
    limit: Option<usize>,
) -> Result<Vec<TransactionView>, String> {
    app.customer_transactions(id, limit).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn get_transaction(app: State<'_, PosApp>, id: Uuid) -> Result<TransactionView, String> {
    app.transaction_view(id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn get_invoice(app: State<'_, PosApp>, id: Uuid) -> Result<InvoiceView, String> {
    app.invoice(id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn list_tint_colors(
    app: State<'_, PosApp>,
    manufacturer: Option<String>,
    query: Option<String>,
) -> Result<Vec<rp_db::models::ColorCatalogEntry>, String> {
    app.search_tint_colors(
        manufacturer.as_deref().unwrap_or(""),
        query.as_deref().unwrap_or(""),
    )
    .await
    .map_err(cmd_err)
}

#[tauri::command]
pub async fn list_tint_colorants(app: State<'_, PosApp>) -> Result<Vec<ColorantView>, String> {
    app.tint_colorants().await.map_err(cmd_err)
}

#[tauri::command]
pub async fn list_tint_formulas(
    app: State<'_, PosApp>,
    query: Option<String>,
    customer_id: Option<Uuid>,
    job_id: Option<Uuid>,
) -> Result<Vec<rp_db::models::TintFormula>, String> {
    app.search_tint_formulas(query, customer_id, job_id)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn create_tint_formula(
    app: State<'_, PosApp>,
    request: CreateTintFormulaRequest,
) -> Result<rp_db::models::TintFormula, String> {
    app.create_tint_formula(request).await.map_err(cmd_err)
}

// --- Orders / Transfers / Accounts screens (same JSON shapes
// as the edge HTTP API; the frontend's `api.ts` mappers handle
// both paths). ---

#[tauri::command]
pub async fn list_stores(app: State<'_, PosApp>) -> Result<Vec<rp_db::models::Store>, String> {
    app.list_stores().await.map_err(cmd_err)
}

#[tauri::command]
pub async fn inventory_balances(
    app: State<'_, PosApp>,
    store_id: Uuid,
) -> Result<Vec<rp_db::InventoryBalance>, String> {
    app.inventory_balances(store_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn suggest_replenishment(
    app: State<'_, PosApp>,
    store_id: Option<Uuid>,
    days: Option<i64>,
    lead_time_days: Option<i64>,
) -> Result<Vec<SuggestedPurchaseOrder>, String> {
    app.suggest_replenishment(store_id, days, lead_time_days)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn list_purchase_orders(
    app: State<'_, PosApp>,
    store_id: Uuid,
) -> Result<Vec<PurchaseOrderView>, String> {
    app.list_purchase_orders(store_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn create_purchase_order(
    app: State<'_, PosApp>,
    vendor_id: String,
    store_id: Option<Uuid>,
    lines: Vec<CreatePoLineRequest>,
) -> Result<PurchaseOrderView, String> {
    app.create_purchase_order(vendor_id, store_id, lines)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn receive_purchase_order(
    app: State<'_, PosApp>,
    id: Uuid,
    lines: Vec<ReceivePoLineRequest>,
) -> Result<PurchaseOrderView, String> {
    app.receive_purchase_order(id, lines).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn list_transfers(
    app: State<'_, PosApp>,
    store_id: Uuid,
) -> Result<Vec<Transfer>, String> {
    app.list_transfers(store_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn create_transfer(
    app: State<'_, PosApp>,
    from_store_id: Uuid,
    to_store_id: Uuid,
    lines: Vec<TransferLineView>,
) -> Result<Transfer, String> {
    app.create_transfer(from_store_id, to_store_id, lines)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn ship_transfer(app: State<'_, PosApp>, id: Uuid) -> Result<Transfer, String> {
    app.ship_transfer(id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn receive_transfer(app: State<'_, PosApp>, id: Uuid) -> Result<Transfer, String> {
    app.receive_transfer(id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn get_ar_aging(
    app: State<'_, PosApp>,
    store_id: Uuid,
    as_of: Option<String>,
) -> Result<AgingView, String> {
    app.ar_aging(store_id, as_of).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn get_ar_collections(
    app: State<'_, PosApp>,
    store_id: Uuid,
    as_of: Option<String>,
) -> Result<CollectionsView, String> {
    app.ar_collections(store_id, as_of).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn post_ar_payment(
    app: State<'_, PosApp>,
    customer_id: Uuid,
    amount: Money,
    method: String,
    charge_entry_id: Option<Uuid>,
) -> Result<PostedArPayment, String> {
    app.post_ar_payment(customer_id, amount, method, charge_entry_id)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn open_charges(
    app: State<'_, PosApp>,
    customer_id: Uuid,
) -> Result<Vec<OpenInvoiceCharge>, String> {
    app.open_charges(customer_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn set_customer_price_level(
    app: State<'_, PosApp>,
    id: Uuid,
    price_level_id: Option<Uuid>,
) -> Result<rp_db::models::Customer, String> {
    app.set_customer_price_level(id, price_level_id)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn send_purchase_order(
    app: State<'_, PosApp>,
    id: Uuid,
    out_dir: Option<String>,
) -> Result<SendPoResponse, String> {
    app.send_purchase_order(id, out_dir).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn list_edi_documents(
    app: State<'_, PosApp>,
    po_id: Uuid,
) -> Result<Vec<serde_json::Value>, String> {
    app.list_edi_documents(po_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn list_po_acknowledgments(
    app: State<'_, PosApp>,
    po_id: Uuid,
) -> Result<Vec<PoAcknowledgmentRow>, String> {
    app.list_po_acknowledgments(po_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn three_way_match(
    app: State<'_, PosApp>,
    po_id: Uuid,
) -> Result<InvoiceMatchReport, String> {
    app.three_way_match(po_id).await.map_err(cmd_err)
}

// --- Vendors / Dashboards screens (same JSON shapes as the
// edge HTTP API; the frontend's `api.ts` mappers handle both
// paths). ---

#[tauri::command]
pub async fn list_vendors(app: State<'_, PosApp>) -> Result<Vec<VendorView>, String> {
    app.list_vendors().await.map_err(cmd_err)
}

#[tauri::command]
pub async fn get_vendor(app: State<'_, PosApp>, id: Uuid) -> Result<VendorDetail, String> {
    app.get_vendor(id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn create_vendor(
    app: State<'_, PosApp>,
    name: String,
    display_name: Option<String>,
    contact_name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    edi_enabled: Option<bool>,
) -> Result<VendorView, String> {
    app.create_vendor(name, display_name, contact_name, email, phone, edi_enabled)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn update_vendor(
    app: State<'_, PosApp>,
    id: Uuid,
    display_name: Option<String>,
    contact_name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    edi_enabled: Option<bool>,
) -> Result<VendorView, String> {
    app.update_vendor(id, display_name, contact_name, email, phone, edi_enabled)
        .await
        .map_err(cmd_err)
}

/// Parse a `YYYY-MM-DD` command argument (same rule as the HTTP
/// `bi_date` helper: a malformed date is an error, not a
/// default).
fn dashboard_date(text: &str, label: &str) -> Result<chrono::NaiveDate, String> {
    chrono::NaiveDate::from_str(text)
        .map_err(|_| format!("{label} must be YYYY-MM-DD, got {text:?}"))
}

#[tauri::command]
pub async fn get_dashboard(
    app: State<'_, PosApp>,
    store_id: Uuid,
    start: String,
    end: String,
) -> Result<DashboardAggregate, String> {
    let start = dashboard_date(&start, "start")?;
    let end = dashboard_date(&end, "end")?;
    app.get_dashboard(store_id, start, end)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn get_kpi_dashboard(
    app: State<'_, PosApp>,
    store_id: Uuid,
    start: String,
    end: String,
    as_of: Option<String>,
) -> Result<KpiDashboard, String> {
    let start = dashboard_date(&start, "start")?;
    let end = dashboard_date(&end, "end")?;
    let as_of = match as_of {
        Some(text) => dashboard_date(&text, "as_of")?,
        None => end,
    };
    app.get_kpi_dashboard(store_id, start, end, as_of)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn import_products(
    app: State<'_, PosApp>,
    store_id: Option<Uuid>,
    rows: Vec<rp_db::ImportProductRow>,
) -> Result<rp_db::ProductImportResult, String> {
    app.import_products(store_id, rows).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn list_reorder_points(
    app: State<'_, PosApp>,
    store_id: Uuid,
) -> Result<Vec<rp_db::models::ReorderPoint>, String> {
    app.list_reorder_points(store_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn set_reorder_point(
    app: State<'_, PosApp>,
    store_id: Uuid,
    product_id: Uuid,
    min_qty: Decimal,
    max_qty: Decimal,
    reorder_qty: Decimal,
) -> Result<rp_db::models::ReorderPoint, String> {
    app.set_reorder_point(store_id, product_id, min_qty, max_qty, reorder_qty)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn list_transport_records(
    app: State<'_, PosApp>,
    vendor_id: String,
) -> Result<Vec<serde_json::Value>, String> {
    app.list_transport_records(&vendor_id)
        .await
        .map_err(cmd_err)
}
