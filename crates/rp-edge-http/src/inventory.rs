//! Inventory, purchasing, vendor, transfer, physical count, pricing,
//! and contractor AR handlers (Phase 3+).

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use chrono::NaiveDate;
use rp_db::InventoryBalance;
use rp_db::models::{PricingRuleRow, Product, ReorderPoint, Store};
use rp_domain::Money;
use serde::Deserialize;
use uuid::Uuid;

use super::{ErrorResponse, HandlerResult, audit, err_response, json_or_csv, store_or_default};
use rp_auth_http::AuthSession;
use rp_db::audit::action;
use rp_edge::ar::PostedArPayment;
use rp_edge::edge::Edge;
use rp_edge::error::EdgeError;
use rp_edge::inventory::CountVarianceReport;
use rp_edge::inventory::{
    AgingView, ArCustomerSummary, BarcodeLabelsRequest, BarcodeLabelsResponse, BulkMatrixPreview,
    BulkMatrixResult, BulkMatrixUpdateRequest, BulkPricingRequest, BulkSetReorderPointsRequest,
    BulkSetReorderPointsResponse, CollectionsView, CountReconcileResponse,
    CreatePurchaseOrderRequest, CreateTransferRequest, ImportProductsRequest, MatrixFilter,
    MatrixProductUpdate, MinMaxLevel, PhysicalCount, PriceMatrixPage, PriceMatrixRow,
    PrintBarcodeLabelsResponse, PurchaseOrderView, ReceivePurchaseOrderRequest,
    ReconcileCountRequest, ReplenishmentSuggestRequest, ScanCountRequest, SetReorderPointRequest,
    ShelfTagResponse, StartCountRequest, SuggestedPurchaseOrder, Transfer,
};
use rp_edge::vendors::{CreateVendorRequest, UpdateVendorRequest, VendorDetail, VendorView};

// --- inventory / purchasing / AR (Phase 3) ---------------------------------

#[derive(Debug, Deserialize)]
pub struct BalancesQuery {
    pub store_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct ShelfTagQuery {
    pub product_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct ArAgingQuery {
    pub store_id: Option<Uuid>,
    pub as_of: Option<String>,
    pub format: Option<String>,
}

/// Counter AR payment (`POST /ar/payments`): record a payment
/// against a charge account. `method` is a label only (`Cash`,
/// `Card`, `E-Transfer`, `Cheque`) — no provider authorization
/// happens here; the payment posts to the AR ledger with FIFO
/// allocation via `Edge::post_ar_payment`. When `charge_entry_id`
/// is given, the payment applies to that one open invoice only
/// (the Apply Payment flow): the amount must not exceed the
/// invoice's open balance, and it posts via
/// `Edge::post_ar_payment_to_invoice`.
#[derive(Debug, Deserialize)]
pub struct ArPaymentRequest {
    pub customer_id: Uuid,
    pub amount: Money,
    pub method: String,
    #[serde(default)]
    pub charge_entry_id: Option<Uuid>,
}

/// `?as_of=YYYY-MM-DD`, defaulting to today (UTC). A malformed date
/// is a 400, not a silent default.
fn aging_date(as_of: &Option<String>) -> Result<NaiveDate, (StatusCode, Json<ErrorResponse>)> {
    match as_of {
        None => Ok(chrono::Utc::now().date_naive()),
        Some(text) => NaiveDate::from_str(text).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: format!("as_of must be YYYY-MM-DD, got {text:?}"),
                }),
            )
        }),
    }
}

pub(super) async fn get_balances(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BalancesQuery>,
) -> HandlerResult<Vec<InventoryBalance>> {
    edge.inventory_balances(store_or_default(&edge, query.store_id))
        .await
        .map(Json)
        .map_err(err_response)
}

#[derive(Debug, Deserialize)]
pub struct BalancesPageQuery {
    pub store_id: Option<Uuid>,
    pub q: Option<String>,
    pub vendor: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// Lean paged balances for the inventory browser — the screen
/// must open sub-10 ms at catalog scale, so it never pulls the
/// whole catalog (see `rp_db::inventory_balances_page`).
pub(super) async fn get_balances_page(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BalancesPageQuery>,
) -> HandlerResult<rp_db::InventoryBalancesPage> {
    edge.inventory_balances_page(
        store_or_default(&edge, query.store_id),
        query.q.as_deref(),
        query.vendor.as_deref(),
        query.limit.unwrap_or(100),
        query.offset.unwrap_or(0),
    )
    .await
    .map(Json)
    .map_err(err_response)
}

/// Stores in this org, by code — the destination picker for
/// inter-store transfers (the back office only ever typed a store
/// UUID by hand; there was no list endpoint).
pub(super) async fn list_stores(State(edge): State<Arc<Edge>>) -> HandlerResult<Vec<Store>> {
    rp_db::list_stores_for_org(edge.pool(), edge.config().org_id)
        .await
        .map(Json)
        .map_err(EdgeError::from)
        .map_err(err_response)
}

pub(super) async fn list_reorder_points(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BalancesQuery>,
) -> HandlerResult<Vec<ReorderPoint>> {
    edge.list_reorder_points(store_or_default(&edge, query.store_id))
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn set_reorder_point(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<SetReorderPointRequest>,
) -> HandlerResult<ReorderPoint> {
    edge.set_reorder_point(body)
        .await
        .map(Json)
        .map_err(err_response)
}

/// `POST /inventory/reorder-points/bulk` — bulk min/max save
/// (Wave 5 #9): `{store_id?, rows: [{product_id, min_qty,
/// max_qty, reorder_qty}]}`. All rows validated first; any
/// invalid row rejects the whole batch (400, row-identifying
/// error) and nothing is written. Same `InventoryAdjust` gate as
/// the single save.
pub(super) async fn bulk_set_reorder_points(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<BulkSetReorderPointsRequest>,
) -> HandlerResult<BulkSetReorderPointsResponse> {
    edge.bulk_set_reorder_points(body)
        .await
        .map(Json)
        .map_err(err_response)
}

/// `GET /inventory/min-max-levels?store_id=` — every product
/// with a reorder point at the store, joined with SKU / name /
/// on-hand / on-order / supply / status (`below_min` / `at_min`
/// / `ok`; `needs_reorder` when supply <= min), below-minimum
/// first (Wave 5 #9). `InventoryView`, like the reorder-point
/// list.
pub(super) async fn min_max_levels(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BalancesQuery>,
) -> HandlerResult<Vec<MinMaxLevel>> {
    edge.min_max_levels(store_or_default(&edge, query.store_id))
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn import_products(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(body): Json<ImportProductsRequest>,
) -> HandlerResult<rp_db::ProductImportResult> {
    let store_id = store_or_default(&edge, body.store_id);
    let result = edge.import_products(body).await.map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRODUCT_IMPORT,
            "store",
            store_id.to_string(),
        )
        .after(serde_json::json!({
            "created": result.created,
            "updated": result.updated,
            "failed": result.failed,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(result))
}

/// Audit summary of a product row (identity + price fields).
fn product_audit_json(product: &Product) -> serde_json::Value {
    serde_json::json!({
        "sku": product.sku,
        "name": product.name,
        "list_price": product.list_price.to_string(),
        "standard_cost": product.standard_cost.to_string(),
        "is_active": product.is_active,
    })
}

/// Get one product by id (`GET /pos/inventory/products/{id}`):
/// the full product row, including `product_type` and
/// `is_active`, which the search / balance views do not carry —
/// the Edit form prefills from this. An unknown id (or another
/// org's product) is a 404.
pub(super) async fn get_product(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<Product> {
    let product = rp_db::get_product(edge.pool(), id)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    if product.org_id != edge.config().org_id {
        return Err(err_response(EdgeError::NotFound(format!("product {id}"))));
    }
    Ok(Json(product))
}

/// Create one product (`POST /pos/inventory/products`): the
/// single-product New UI. The SKU must not already exist in this
/// org (a duplicate is a 400); prices must be non-negative.
pub(super) async fn create_product(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(body): Json<rp_db::CreateSingleProduct>,
) -> HandlerResult<Product> {
    let product = rp_db::create_single_product(edge.pool(), edge.config().org_id, &body)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRODUCT_CREATE,
            "product",
            product.id.to_string(),
        )
        .after(product_audit_json(&product)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(product))
}

/// Update one product (`POST /pos/inventory/products/{id}`): the
/// single-product Edit UI — name, list price, standard cost, MSRP
/// / MAP, UPC, category, UOM, and the active flag. A blank UPC /
/// category / MSRP / MAP clears the stored value. SKU, product
/// type, and the import-controlled fields are not editable here.
/// An unknown id (or another org's product) is a 404.
pub(super) async fn update_product(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(body): Json<rp_db::SingleProductUpdate>,
) -> HandlerResult<Product> {
    let before = rp_db::get_product(edge.pool(), id).await.ok();
    let product = rp_db::update_single_product(edge.pool(), edge.config().org_id, id, &body)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    let mut entry = audit::entry(
        &edge,
        &auth,
        action::PRODUCT_UPDATE,
        "product",
        product.id.to_string(),
    )
    .after(product_audit_json(&product));
    if let Some(before) = &before {
        entry = entry.before(product_audit_json(before));
    }
    audit::record(&edge, entry).await.map_err(err_response)?;
    // A list-price / cost move is also a price edit, so the
    // price_edit filter finds it without scanning product edits.
    // (Checkout-time manual discounts stay in `price_exceptions`
    // — Wave 5 #18 — and are not duplicated here.)
    if let Some(before) = &before
        && (before.list_price != product.list_price
            || before.standard_cost != product.standard_cost)
    {
        audit::record(
            &edge,
            audit::entry(
                &edge,
                &auth,
                action::PRICE_EDIT,
                "product",
                product.id.to_string(),
            )
            .before(product_audit_json(before))
            .after(product_audit_json(&product)),
        )
        .await
        .map_err(err_response)?;
    }
    Ok(Json(product))
}

// --- alternate UOMs (slice 27) -------------------------------------------
//
// Exact decimal STRINGS on the wire both ways: a JSON number
// would route through binary float in some clients, so factor
// and prices are strings here even though the domain types are
// Decimal. NULL list_price = derived (base list * factor).

#[derive(Debug, serde::Serialize)]
pub struct ProductUomView {
    pub id: Uuid,
    pub product_id: Uuid,
    pub uom_code: String,
    pub to_base_factor: String,
    pub list_price: Option<String>,
    pub is_sellable: bool,
    pub is_purchasable: bool,
    pub default_waste_pct: Option<String>,
}

impl From<&rp_db::ProductUom> for ProductUomView {
    fn from(u: &rp_db::ProductUom) -> Self {
        Self {
            id: u.id,
            product_id: u.product_id,
            uom_code: u.uom_code.clone(),
            to_base_factor: u.to_base_factor.normalize().to_string(),
            list_price: u.list_price.map(|p| p.to_string()),
            is_sellable: u.is_sellable,
            is_purchasable: u.is_purchasable,
            default_waste_pct: u.default_waste_pct.map(|w| w.normalize().to_string()),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UpsertProductUomRequest {
    pub uom_code: String,
    pub to_base_factor: String,
    #[serde(default)]
    pub list_price: Option<String>,
    #[serde(default = "default_true")]
    pub is_sellable: bool,
    #[serde(default)]
    pub is_purchasable: bool,
    #[serde(default)]
    pub default_waste_pct: Option<String>,
}

fn default_true() -> bool {
    true
}

fn parse_decimal_field(
    name: &str,
    text: &str,
) -> Result<rust_decimal::Decimal, (StatusCode, Json<ErrorResponse>)> {
    rust_decimal::Decimal::from_str(text.trim()).map_err(|_| {
        err_response(EdgeError::InvalidInput(format!(
            "{name} must be an exact decimal string, got {text:?}"
        )))
    })
}

pub(super) async fn list_product_uoms(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<serde_json::Value> {
    let rows = rp_db::list_product_uoms(edge.pool(), edge.config().org_id, id)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    let views: Vec<ProductUomView> = rows.iter().map(ProductUomView::from).collect();
    Ok(Json(serde_json::json!({ "uoms": views })))
}

pub(super) async fn upsert_product_uom(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpsertProductUomRequest>,
) -> HandlerResult<serde_json::Value> {
    let input = rp_db::UpsertProductUom {
        uom_code: body.uom_code.clone(),
        to_base_factor: parse_decimal_field("to_base_factor", &body.to_base_factor)?,
        list_price: body
            .list_price
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| parse_decimal_field("list_price", t))
            .transpose()?,
        is_sellable: body.is_sellable,
        is_purchasable: body.is_purchasable,
        default_waste_pct: body
            .default_waste_pct
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| parse_decimal_field("default_waste_pct", t))
            .transpose()?,
    };
    let before =
        rp_db::get_product_uom(edge.pool(), edge.config().org_id, id, &body.uom_code, false)
            .await
            .ok()
            .flatten();
    let saved = rp_db::upsert_product_uom(edge.pool(), edge.config().org_id, id, &input)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    let mut entry = audit::entry(
        &edge,
        &auth,
        action::PRODUCT_UPDATE,
        "product_uom",
        saved.id.to_string(),
    )
    .after(serde_json::to_value(ProductUomView::from(&saved)).unwrap_or_default());
    if let Some(before) = &before {
        entry =
            entry.before(serde_json::to_value(ProductUomView::from(before)).unwrap_or_default());
    }
    audit::record(&edge, entry).await.map_err(err_response)?;
    let rows = rp_db::list_product_uoms(edge.pool(), edge.config().org_id, id)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    let views: Vec<ProductUomView> = rows.iter().map(ProductUomView::from).collect();
    Ok(Json(serde_json::json!({
        "uom": ProductUomView::from(&saved),
        "uoms": views,
    })))
}

pub(super) async fn delete_product_uom(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path((id, uom_id)): Path<(Uuid, Uuid)>,
) -> HandlerResult<serde_json::Value> {
    let deleted = rp_db::delete_product_uom(edge.pool(), edge.config().org_id, id, uom_id)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRODUCT_UPDATE,
            "product_uom",
            deleted.id.to_string(),
        )
        .before(serde_json::to_value(ProductUomView::from(&deleted)).unwrap_or_default()),
    )
    .await
    .map_err(err_response)?;
    let rows = rp_db::list_product_uoms(edge.pool(), edge.config().org_id, id)
        .await
        .map_err(EdgeError::from)
        .map_err(err_response)?;
    let views: Vec<ProductUomView> = rows.iter().map(ProductUomView::from).collect();
    Ok(Json(serde_json::json!({ "uoms": views })))
}

pub(super) async fn suggest_replenishment(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<ReplenishmentSuggestRequest>,
) -> HandlerResult<Vec<SuggestedPurchaseOrder>> {
    edge.suggest_replenishment(body)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn create_purchase_order(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<CreatePurchaseOrderRequest>,
) -> HandlerResult<PurchaseOrderView> {
    edge.create_purchase_order(body)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn list_purchase_orders(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BalancesQuery>,
) -> HandlerResult<Vec<PurchaseOrderView>> {
    edge.list_purchase_orders(store_or_default(&edge, query.store_id))
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn receive_purchase_order(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    Json(body): Json<ReceivePurchaseOrderRequest>,
) -> HandlerResult<PurchaseOrderView> {
    edge.receive_purchase_order(id, body)
        .await
        .map(Json)
        .map_err(err_response)
}

// --- vendors ---------------------------------------------------------------

pub(super) async fn list_vendors(State(edge): State<Arc<Edge>>) -> HandlerResult<Vec<VendorView>> {
    edge.list_vendors().await.map(Json).map_err(err_response)
}

pub(super) async fn get_vendor(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<VendorDetail> {
    edge.get_vendor(id).await.map(Json).map_err(err_response)
}

pub(super) async fn create_vendor(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<CreateVendorRequest>,
) -> HandlerResult<VendorView> {
    edge.create_vendor(body)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn update_vendor(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateVendorRequest>,
) -> HandlerResult<VendorView> {
    edge.update_vendor(id, body)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn create_transfer(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<CreateTransferRequest>,
) -> HandlerResult<Transfer> {
    edge.create_transfer(body)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn list_transfers(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BalancesQuery>,
) -> HandlerResult<Vec<Transfer>> {
    edge.list_transfers(store_or_default(&edge, query.store_id))
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn ship_transfer(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<Transfer> {
    edge.ship_transfer(id).await.map(Json).map_err(err_response)
}

pub(super) async fn receive_transfer(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<Transfer> {
    edge.receive_transfer(id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn start_count(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<StartCountRequest>,
) -> HandlerResult<PhysicalCount> {
    edge.start_count(body).await.map(Json).map_err(err_response)
}

pub(super) async fn list_counts(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<BalancesQuery>,
) -> HandlerResult<Vec<PhysicalCount>> {
    edge.list_counts(store_or_default(&edge, query.store_id))
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn scan_count(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    Json(body): Json<ScanCountRequest>,
) -> HandlerResult<PhysicalCount> {
    edge.scan_count(id, body)
        .await
        .map(Json)
        .map_err(err_response)
}

/// Variance report for one count (`GET /inventory/counts/{id}/variance`):
/// the count sheet — every product in scope at count start, with
/// its frozen snapshot quantity, the counted quantity when one has
/// been recorded, and the variance against the snapshot — plus the
/// over/under totals priced at cost. Uncounted lines are
/// outstanding, not zero counts.
#[derive(Debug, Deserialize)]
pub struct CountVarianceQuery {
    pub format: Option<String>,
}

/// Count sheet / variance as CSV: one row per snapshot line
/// (uncounted lines blank, never zero) plus a `TOTAL` row with
/// the over/under/net variance value at cost.
fn render_count_variance_csv(report: &CountVarianceReport) -> String {
    let mut out = String::from(
        "product_id,sku,name,snapshot_qty,counted_qty,variance_qty,unit_cost,variance_value,reason\n",
    );
    for line in &report.lines {
        let variance_value = line
            .variance_qty
            .map(|qty| (qty * line.unit_cost).to_string())
            .unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            line.product_id,
            rp_reports::csv_field(&line.sku),
            rp_reports::csv_field(&line.name),
            line.snapshot_qty,
            line.counted_qty.map(|q| q.to_string()).unwrap_or_default(),
            line.variance_qty.map(|q| q.to_string()).unwrap_or_default(),
            line.unit_cost,
            variance_value,
            rp_reports::csv_field(line.reason.as_deref().unwrap_or_default()),
        ));
    }
    out.push_str(&format!(
        ",TOTAL,\"counted {} uncounted {} with_variance {} over_qty {} under_qty {}\",,,,,{},\n",
        report.summary.counted_lines,
        report.summary.uncounted_lines,
        report.summary.lines_with_variance,
        report.summary.over_qty,
        report.summary.under_qty,
        report.summary.net_value,
    ));
    out
}

pub(super) async fn count_variance(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    Query(query): Query<CountVarianceQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let report = edge.count_variance(id).await.map_err(err_response)?;
    json_or_csv(
        query.format.as_deref(),
        &report,
        format!("count-variance-{id}.csv"),
        render_count_variance_csv(&report),
    )
}

pub(super) async fn reconcile_count(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
    body: Option<Json<ReconcileCountRequest>>,
) -> HandlerResult<CountReconcileResponse> {
    // The body is optional (older clients POST with no body or
    // `{}`); only the idempotency key inside it matters.
    edge.reconcile_count(id, body.map(|Json(body)| body).unwrap_or_default())
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn shelf_tag(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<ShelfTagQuery>,
) -> HandlerResult<ShelfTagResponse> {
    edge.shelf_tag(query.product_id)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn preview_barcode_labels(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<BarcodeLabelsRequest>,
) -> HandlerResult<BarcodeLabelsResponse> {
    edge.barcode_labels(body)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn print_barcode_labels(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<BarcodeLabelsRequest>,
) -> HandlerResult<PrintBarcodeLabelsResponse> {
    edge.print_barcode_labels(body)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn list_pricing_rules(
    State(edge): State<Arc<Edge>>,
) -> HandlerResult<Vec<PricingRuleRow>> {
    edge.list_pricing_rules()
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn bulk_pricing(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(body): Json<BulkPricingRequest>,
) -> HandlerResult<Vec<PricingRuleRow>> {
    let rules = edge
        .bulk_update_pricing_rules(body)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "pricing_rules",
            edge.config().store_id.to_string(),
        )
        .after(serde_json::json!({
            "rule_count": rules.len(),
            "rule_ids": rules.iter().map(|r| r.id.to_string()).collect::<Vec<_>>(),
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(rules))
}

/// `GET /pricing/matrix?q=&category=&line_code=&manufacturer_code=&page=&page_size=`:
/// one page of the price-list matrix (products × the four price
/// levels, level prices computed by the matrix engine). Read-only
/// for any role that can view inventory; edits are `PricingManage`.
#[derive(Debug, Deserialize)]
pub struct PriceMatrixQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub line_code: Option<String>,
    #[serde(default)]
    pub manufacturer_code: Option<String>,
    #[serde(default)]
    pub page: Option<i64>,
    #[serde(default)]
    pub page_size: Option<i64>,
}

pub(super) async fn get_price_matrix(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<PriceMatrixQuery>,
) -> HandlerResult<PriceMatrixPage> {
    edge.price_matrix(MatrixFilter {
        q: query.q,
        category: query.category,
        line_code: query.line_code,
        manufacturer_code: query.manufacturer_code,
        page: query.page.unwrap_or(1),
        page_size: query.page_size.unwrap_or(25),
    })
    .await
    .map(Json)
    .map_err(err_response)
}

/// Inline edit of one product's cost / list from the matrix
/// (`POST /pricing/matrix/products/{id}`): the min-margin
/// guardrail is enforced on the new values; a rejection is a 400
/// and nothing is written.
pub(super) async fn update_matrix_product(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(body): Json<MatrixProductUpdate>,
) -> HandlerResult<PriceMatrixRow> {
    let before = rp_db::get_product(edge.pool(), id).await.ok();
    let row = edge
        .update_matrix_product(id, body)
        .await
        .map_err(err_response)?;
    let mut entry = audit::entry(
        &edge,
        &auth,
        action::PRICE_EDIT,
        "product",
        row.product_id.to_string(),
    )
    .after(serde_json::json!({
        "sku": row.sku,
        "list_price": row.list_price.to_string(),
        "standard_cost": row.standard_cost.to_string(),
    }));
    if let Some(before) = &before {
        entry = entry.before(product_audit_json(before));
    }
    audit::record(&edge, entry).await.map_err(err_response)?;
    Ok(Json(row))
}

/// Preview a bulk cost/price update (`POST
/// /pricing/matrix/bulk-preview`): affected row count + up to 5
/// before/after samples. Nothing is written.
pub(super) async fn preview_bulk_matrix_update(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<BulkMatrixUpdateRequest>,
) -> HandlerResult<BulkMatrixPreview> {
    edge.preview_bulk_matrix_update(&body)
        .await
        .map(Json)
        .map_err(err_response)
}

/// Apply a bulk cost/price update (`POST
/// /pricing/matrix/bulk-update`): rows that would go negative or
/// breach the min-margin guardrail are skipped with reasons; the
/// rest apply.
pub(super) async fn apply_bulk_matrix_update(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(body): Json<BulkMatrixUpdateRequest>,
) -> HandlerResult<BulkMatrixResult> {
    let result = edge
        .apply_bulk_matrix_update(body)
        .await
        .map_err(err_response)?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::PRICE_EDIT,
            "product_bulk",
            edge.config().store_id.to_string(),
        )
        .after(serde_json::json!({
            "updated": result.updated,
            "skipped": result.skipped.len(),
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(result))
}

pub(super) async fn ar_customer_summary(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<ArCustomerSummary> {
    edge.ar_customer_summary(id)
        .await
        .map(Json)
        .map_err(err_response)
}

/// AR aging as CSV: one row per customer with the five buckets
/// plus a `TOTAL` row reconciling to the view totals.
fn render_ar_aging_csv(view: &AgingView) -> String {
    let mut out = String::from(
        "customer_id,account_number,balance,current,days_31_60,days_61_90,days_91_120,over_120\n",
    );
    let mut total_balance = rust_decimal::Decimal::ZERO;
    for row in &view.customers {
        total_balance += row.balance.amount();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            row.customer_id,
            rp_reports::csv_field(&row.account_number),
            row.balance.amount(),
            row.buckets[0].amount(),
            row.buckets[1].amount(),
            row.buckets[2].amount(),
            row.buckets[3].amount(),
            row.buckets[4].amount(),
        ));
    }
    out.push_str(&format!(
        ",TOTAL,{},{},{},{},{},{}\n",
        total_balance,
        view.totals[0].amount(),
        view.totals[1].amount(),
        view.totals[2].amount(),
        view.totals[3].amount(),
        view.totals[4].amount(),
    ));
    out
}

pub(super) async fn ar_aging(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<ArAgingQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<ErrorResponse>)> {
    let as_of = aging_date(&query.as_of)?;
    let view = edge
        .ar_aging(store_or_default(&edge, query.store_id), as_of)
        .await
        .map_err(err_response)?;
    json_or_csv(
        query.format.as_deref(),
        &view,
        format!("ar-aging-{as_of}.csv"),
        render_ar_aging_csv(&view),
    )
}

pub(super) async fn ar_collections(
    State(edge): State<Arc<Edge>>,
    Query(query): Query<ArAgingQuery>,
) -> Result<Json<CollectionsView>, (StatusCode, Json<ErrorResponse>)> {
    let as_of = aging_date(&query.as_of)?;
    edge.ar_collections(store_or_default(&edge, query.store_id), as_of)
        .await
        .map(Json)
        .map_err(err_response)
}

pub(super) async fn post_ar_payment(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<ArPaymentRequest>,
) -> HandlerResult<PostedArPayment> {
    match body.charge_entry_id {
        Some(charge_entry_id) => edge
            .post_ar_payment_to_invoice(
                body.customer_id,
                charge_entry_id,
                body.amount,
                &body.method,
            )
            .await
            .map(Json)
            .map_err(err_response),
        None => edge
            .post_ar_payment(body.customer_id, body.amount, &body.method)
            .await
            .map(Json)
            .map_err(err_response),
    }
}

/// Open invoices for one customer, oldest first — the Apply
/// Payment screen's invoice list.
pub(super) async fn open_charges(
    State(edge): State<Arc<Edge>>,
    Path(id): Path<Uuid>,
) -> HandlerResult<Vec<rp_edge::ar::OpenInvoiceCharge>> {
    edge.open_invoice_charges(id)
        .await
        .map(Json)
        .map_err(err_response)
}
