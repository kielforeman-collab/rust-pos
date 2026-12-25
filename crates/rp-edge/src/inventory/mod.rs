//! Back-office inventory, purchasing, transfers, counts, shelf
//! tags, bulk pricing and AR reads on the edge (Phase 3, v0.4;
//! spec §6.1/§7).
//!
//! All money is `rust_decimal::Decimal` — never floats. Every
//! mutation that moves stock posts to the append-only
//! `inventory_ledger` **inside the same SQLite transaction** as the
//! document update, plus an outbox entry, mirroring the checkout
//! path in [`crate::edge`].
//!
//! Persistence is the real migration `0005_phase3` schema with the
//! `rp-db::ar` repositories (Worker A): `inventory_transfers` /
//! `transfer_lines`, `physical_counts` / `count_lines`,
//! `reorder_points`, and the pre-existing `purchase_orders` /
//! `purchase_order_lines` tables from `0004_phase2_edi` (repos in
//! `rp-db::purchase_orders`). Received PO quantities are derived
//! from the `inventory_ledger` (`reason_type = 'po_receive'`), never
//! stored on the PO lines.
//!
//! Two deliberate deviations from a pure repo layer, both for
//! atomicity: the transfer-status and count-reconcile `UPDATE`s run
//! as raw SQL inside the ledger transaction (`set_transfer_status`
//! / `reconcile_physical_count` are pool-only, so they cannot join
//! it — a status flip after the commit would leave shipped stock
//! with a draft transfer). The SQL is identical to the repo
//! statements.
//!
//! # Multi-store note
//!
//! One edge serves one store, but a transfer names both ends
//! explicitly (`from_store_id` / `to_store_id`) and posts ledger
//! rows for each side in the same edge database (the ledger carries
//! `store_id` per row and has no FK to `stores`), so an A→B
//! transfer is verifiable from one edge. A second store row is not
//! required.

mod ar_reads;
mod counts;
mod labels;
mod price_matrix;
mod pricing;
mod purchasing;
mod transfers;

pub use ar_reads::{
    AgingCustomerRow, AgingView, ArCustomerSummary, CollectionsRow, CollectionsView,
};
pub use counts::{
    CountAdjustment, CountLineView, CountReconcileResponse, CountSnapshotLine, CountVarianceReport,
    CountVarianceSummary, PhysicalCount, ReconcileCountRequest, ScanCountRequest,
    StartCountRequest,
};
pub use labels::{
    AVERY_5160_COLUMNS, AVERY_5160_ROWS, BarcodeLabelItem, BarcodeLabelsRequest,
    BarcodeLabelsResponse, MAX_COPIES_PER_ITEM, MAX_LABEL_ITEMS, MAX_TOTAL_LABELS,
    PrintBarcodeLabelsResponse,
};
pub use price_matrix::{
    BulkMatrixPreview, BulkMatrixResult, BulkMatrixSample, BulkMatrixSkipped,
    BulkMatrixUpdateRequest, LevelPrice, MatrixFilter, MatrixProductUpdate, PriceChange,
    PriceMatrixPage, PriceMatrixRow,
};

pub use pricing::{BulkPricingRequest, PricingRuleUpdate};
pub use purchasing::{
    CreatePoLineRequest, CreatePurchaseOrderRequest, PoLineView, PurchaseOrderView,
    ReceivePoLineRequest, ReceivePurchaseOrderRequest, ReplenishmentSuggestRequest, SuggestedLine,
    SuggestedPurchaseOrder,
};
pub use transfers::{CreateTransferRequest, Transfer, TransferLineView};

use std::collections::{HashMap, HashSet};

use rp_db::InventoryBalance;
use rp_db::models::{InventoryLedgerEntry, ReorderPoint};
use rp_domain::Money;
use rp_sync::OutboxEntry;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;

/// GUI product import (`POST /pos/inventory/import`): the back
/// office parses the spreadsheet in the browser and posts the rows
/// as JSON — the file itself is never uploaded. `store_id` selects
/// the store context (defaults to the edge's configured store);
/// `rows` carry their 1-based spreadsheet row numbers so failures
/// point at the exact line in the file. `refresh_type_uom` opts
/// into re-deriving `product_type` / `base_uom` /
/// `container_volume_ml` from each row's Size column on re-import
/// (default off — plain re-import only reprices, see
/// [`rp_db::ImportOptions`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportProductsRequest {
    pub store_id: Option<Uuid>,
    pub rows: Vec<rp_db::ImportProductRow>,
    #[serde(default)]
    pub refresh_type_uom: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetReorderPointRequest {
    pub product_id: Uuid,
    pub store_id: Option<Uuid>,
    pub min_qty: Decimal,
    pub max_qty: Decimal,
    /// Quantity to order when below minimum (before the shortfall
    /// is considered — see [`Edge::suggest_replenishment`]).
    pub reorder_qty: Decimal,
}

/// One row of a bulk min/max save (Wave 5 #9): the same fields
/// as [`SetReorderPointRequest`] minus the store, which the bulk
/// request carries once for the whole batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BulkReorderPointRow {
    pub product_id: Uuid,
    pub min_qty: Decimal,
    pub max_qty: Decimal,
    pub reorder_qty: Decimal,
}

/// Bulk min/max save (`POST /inventory/reorder-points/bulk`):
/// set many products' reorder points at one store in one call —
/// the back-office grid save the one-at-a-time endpoint could not
/// serve. All rows are validated before any write, and the writes
/// run in one transaction: a rejected batch changes nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BulkSetReorderPointsRequest {
    pub store_id: Option<Uuid>,
    pub rows: Vec<BulkReorderPointRow>,
}

/// Outcome of a bulk min/max save: the store written and the
/// points as stored, in request order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BulkSetReorderPointsResponse {
    pub store_id: Uuid,
    pub updated: usize,
    pub points: Vec<ReorderPoint>,
}

/// Where a product's supply sits against its minimum (Wave 5 #9).
/// `supply <= min_qty` needs a reorder — the same trigger
/// [`Edge::suggest_replenishment`] uses — split into below vs
/// exactly at the minimum so the grid can show both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MinMaxStatus {
    /// Supply is below the minimum.
    BelowMin,
    /// Supply is exactly at the minimum (still reorders).
    AtMin,
    /// Supply is above the minimum.
    Ok,
}

/// One row of the min/max levels view
/// (`GET /inventory/min-max-levels`): a product that has a
/// reorder point at the store, joined with its current stock
/// position. `supply` is `on_hand + on_order`, the quantity the
/// replenishment trigger compares against `min_qty`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MinMaxLevel {
    pub product_id: Uuid,
    pub sku: String,
    pub name: String,
    pub min_qty: Decimal,
    pub max_qty: Decimal,
    pub reorder_qty: Decimal,
    pub on_hand: Decimal,
    pub on_order: Decimal,
    pub supply: Decimal,
    pub status: MinMaxStatus,
    /// `supply <= min_qty` — the replenishment trigger.
    pub needs_reorder: bool,
}

/// The shared min/max quantity rules, as an error message (the
/// single save reports it bare; the bulk save prefixes the row).
fn validate_reorder_quantities(
    min_qty: Decimal,
    max_qty: Decimal,
    reorder_qty: Decimal,
) -> Result<(), String> {
    if min_qty < Decimal::ZERO {
        return Err(format!("min_qty must not be negative: {min_qty}"));
    }
    if max_qty < min_qty {
        return Err(format!("max_qty {max_qty} is below min_qty {min_qty}"));
    }
    if reorder_qty <= Decimal::ZERO {
        return Err(format!("reorder_qty must be positive: {reorder_qty}"));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShelfTagResponse {
    pub product_id: Uuid,
    pub sku: String,
    pub name: String,
    pub price: Money,
    /// The barcode encoded on the tag: the product's UPC when
    /// present, falling back to its SKU (Code 128 encodes it verbatim).
    pub barcode: String,
    pub zpl: String,
}

/// Outbox entry for one inventory-ledger row, carrying the full row
/// (all four deltas, unit cost, lot, created_at) so HQ can rebuild
/// it exactly — mirroring checkout. The transfer "close" leg's
/// `delta_in_transit` used to be lost in sync; the full row keeps it.
fn inventory_outbox_entry(store_id: Uuid, entry: &InventoryLedgerEntry) -> OutboxEntry {
    OutboxEntry::new(
        store_id,
        "inventory_ledger",
        entry.id,
        serde_json::json!({
            "product_id": entry.product_id.to_string(),
            "delta_on_hand": entry.delta_on_hand.to_string(),
            "delta_committed": entry.delta_committed.to_string(),
            "delta_on_order": entry.delta_on_order.to_string(),
            "delta_in_transit": entry.delta_in_transit.to_string(),
            "unit_cost": entry.unit_cost.to_string(),
            "lot_number": entry.lot_number,
            "reason_type": entry.reason_type,
            "reference_id": entry.reference_id.to_string(),
            "created_at": entry.created_at.to_rfc3339(),
        }),
    )
}

impl Edge {
    fn store_or_default(&self, store_id: Option<Uuid>) -> Uuid {
        store_id.unwrap_or(self.config().store_id)
    }

    // --- inventory balances -------------------------------------------------

    /// Stock positions for every product at a store, derived from
    /// the append-only ledger.
    pub async fn inventory_balances(
        &self,
        store_id: Uuid,
    ) -> Result<Vec<InventoryBalance>, EdgeError> {
        Ok(rp_db::inventory_balances(self.pool(), self.config().org_id, store_id).await?)
    }

    /// One lean page of balances for the inventory browser
    /// (server-side paging/filtering; see rp_db).
    #[allow(clippy::too_many_arguments)]
    pub async fn inventory_balances_page(
        &self,
        store_id: Uuid,
        q: Option<&str>,
        vendor: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<rp_db::InventoryBalancesPage, EdgeError> {
        Ok(rp_db::inventory_balances_page(
            self.pool(),
            self.config().org_id,
            store_id,
            q,
            vendor,
            limit,
            offset,
        )
        .await?)
    }

    // --- reorder points -----------------------------------------------------

    /// All reorder points at a store (`reorder_points`, 0005).
    pub async fn list_reorder_points(
        &self,
        store_id: Uuid,
    ) -> Result<Vec<ReorderPoint>, EdgeError> {
        Ok(rp_db::list_reorder_points_for_store(self.pool(), store_id).await?)
    }

    // --- product import (GUI) -------------------------------------------------

    /// Upsert a vendor price list into `products` (GUI product
    /// import, `POST /pos/inventory/import`). Rows are validated and
    /// upserted by [`rp_db::import_products`]: new SKUs are created,
    /// existing SKUs are repriced, bad rows are reported without
    /// failing the batch. The store must exist; products themselves
    /// are org-scoped. A 10,000-row cap keeps one request from
    /// importing an unbounded file.
    pub async fn import_products(
        &self,
        request: ImportProductsRequest,
    ) -> Result<rp_db::ProductImportResult, EdgeError> {
        let store_id = self.store_or_default(request.store_id);
        rp_db::get_store(self.pool(), store_id).await?;
        if request.rows.is_empty() {
            return Err(EdgeError::InvalidInput(
                "rows must not be empty".to_string(),
            ));
        }
        if request.rows.len() > 10_000 {
            return Err(EdgeError::InvalidInput(format!(
                "rows exceeds the 10,000-row import limit: {}",
                request.rows.len()
            )));
        }
        Ok(rp_db::import_products_with_options(
            self.pool(),
            self.config().org_id,
            Some(store_id),
            &request.rows,
            &rp_db::ImportOptions {
                refresh_type_uom: request.refresh_type_uom,
            },
        )
        .await?)
    }

    /// Set (or replace) the min/max reorder point for a product
    /// (upsert on the `UNIQUE (store_id, product_id)` key).
    pub async fn set_reorder_point(
        &self,
        request: SetReorderPointRequest,
    ) -> Result<ReorderPoint, EdgeError> {
        validate_reorder_quantities(request.min_qty, request.max_qty, request.reorder_qty)
            .map_err(EdgeError::InvalidInput)?;
        rp_db::get_product(self.pool(), request.product_id).await?;
        let point = ReorderPoint {
            id: Uuid::now_v7(),
            store_id: self.store_or_default(request.store_id),
            product_id: request.product_id,
            min_qty: request.min_qty,
            max_qty: request.max_qty,
            reorder_qty: request.reorder_qty,
        };
        rp_db::upsert_reorder_point(self.pool(), &point).await?;
        Ok(point)
    }

    /// Bulk min/max save (Wave 5 #9): set many products' reorder
    /// points at one store in one call. Every row is validated
    /// first — the same quantity rules as
    /// [`Edge::set_reorder_point`], the product must exist in
    /// this org, and a product may appear only once per batch —
    /// and any invalid row rejects the whole batch with a
    /// row-identifying error (`rows[<index>]`, 0-based, matching
    /// the request array). The writes then run in one
    /// transaction, so a rejected or failed batch leaves no
    /// partial levels behind.
    pub async fn bulk_set_reorder_points(
        &self,
        request: BulkSetReorderPointsRequest,
    ) -> Result<BulkSetReorderPointsResponse, EdgeError> {
        if request.rows.is_empty() {
            return Err(EdgeError::InvalidInput(
                "rows must not be empty".to_string(),
            ));
        }
        if request.rows.len() > 10_000 {
            return Err(EdgeError::InvalidInput(format!(
                "rows exceeds the 10,000-row bulk limit: {}",
                request.rows.len()
            )));
        }
        let store_id = self.store_or_default(request.store_id);
        // Validate ALL rows before any write.
        let mut seen: HashSet<Uuid> = HashSet::with_capacity(request.rows.len());
        for (index, row) in request.rows.iter().enumerate() {
            let row_err = |message: String| {
                EdgeError::InvalidInput(format!(
                    "rows[{index}] (product {}): {message}",
                    row.product_id
                ))
            };
            validate_reorder_quantities(row.min_qty, row.max_qty, row.reorder_qty)
                .map_err(row_err)?;
            if !seen.insert(row.product_id) {
                return Err(row_err(
                    "product appears more than once in this batch".to_string(),
                ));
            }
            match rp_db::get_product(self.pool(), row.product_id).await {
                Ok(product) if product.org_id == self.config().org_id => {}
                Ok(_) => return Err(row_err("product not found in this org".to_string())),
                Err(rp_db::DbError::NotFound(_)) => {
                    return Err(row_err("product not found".to_string()));
                }
                Err(err) => return Err(err.into()),
            }
        }
        let points: Vec<ReorderPoint> = request
            .rows
            .iter()
            .map(|row| ReorderPoint {
                id: Uuid::now_v7(),
                store_id,
                product_id: row.product_id,
                min_qty: row.min_qty,
                max_qty: row.max_qty,
                reorder_qty: row.reorder_qty,
            })
            .collect();
        let mut tx = self.pool().begin().await.map_err(rp_db::DbError::Sqlx)?;
        for point in &points {
            rp_db::upsert_reorder_point_tx(&mut tx, point).await?;
        }
        tx.commit().await.map_err(rp_db::DbError::Sqlx)?;
        Ok(BulkSetReorderPointsResponse {
            store_id,
            updated: points.len(),
            points,
        })
    }

    /// Min/max levels view (Wave 5 #9): every product that has a
    /// reorder point at the store, joined with SKU / name and its
    /// current on-hand / on-order position from
    /// [`Edge::inventory_balances`]. `supply = on_hand + on_order`;
    /// `supply <= min_qty` needs a reorder (the
    /// [`Edge::suggest_replenishment`] trigger). Sorted
    /// below-minimum first, then at-minimum, then ok; within a
    /// group, shortest against the minimum first, then SKU. A
    /// reorder point whose product no longer exists is skipped —
    /// there is nothing truthful to label it with.
    pub async fn min_max_levels(&self, store_id: Uuid) -> Result<Vec<MinMaxLevel>, EdgeError> {
        let points = self.list_reorder_points(store_id).await?;
        if points.is_empty() {
            return Ok(Vec::new());
        }
        let balances = self.inventory_balances(store_id).await?;
        let by_product: HashMap<Uuid, &InventoryBalance> = balances
            .iter()
            .map(|balance| (balance.product_id, balance))
            .collect();
        let mut levels: Vec<MinMaxLevel> = Vec::with_capacity(points.len());
        for point in &points {
            let (sku, name, on_hand, on_order) = match by_product.get(&point.product_id) {
                Some(balance) => (
                    balance.sku.clone(),
                    balance.name.clone(),
                    balance.on_hand,
                    balance.on_order,
                ),
                None => match rp_db::get_product(self.pool(), point.product_id).await {
                    Ok(product) => (product.sku, product.name, Decimal::ZERO, Decimal::ZERO),
                    Err(_) => continue,
                },
            };
            let supply = on_hand + on_order;
            let status = if supply < point.min_qty {
                MinMaxStatus::BelowMin
            } else if supply == point.min_qty {
                MinMaxStatus::AtMin
            } else {
                MinMaxStatus::Ok
            };
            levels.push(MinMaxLevel {
                product_id: point.product_id,
                sku,
                name,
                min_qty: point.min_qty,
                max_qty: point.max_qty,
                reorder_qty: point.reorder_qty,
                on_hand,
                on_order,
                supply,
                status,
                needs_reorder: supply <= point.min_qty,
            });
        }
        fn status_rank(status: MinMaxStatus) -> u8 {
            match status {
                MinMaxStatus::BelowMin => 0,
                MinMaxStatus::AtMin => 1,
                MinMaxStatus::Ok => 2,
            }
        }
        levels.sort_by(|a, b| {
            status_rank(a.status)
                .cmp(&status_rank(b.status))
                .then((a.supply - a.min_qty).cmp(&(b.supply - b.min_qty)))
                .then(a.sku.cmp(&b.sku))
        });
        Ok(levels)
    }

    // --- shelf tags -----------------------------------------------------------

    /// Printable ZPL shelf tag for one product, via the real
    /// `rp-hw` label template (price = list price, store currency).
    /// Encodes `product.upc` when present, falling back to `sku`.
    pub async fn shelf_tag(&self, product_id: Uuid) -> Result<ShelfTagResponse, EdgeError> {
        let product = rp_db::get_product(self.pool(), product_id).await?;
        let price = Money::new(product.list_price, self.currency());
        let barcode = product
            .upc
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| product.sku.clone());
        let zpl = rp_hw::shelf_label_zpl(&product.sku, &product.name, price, &barcode);
        Ok(ShelfTagResponse {
            product_id,
            sku: product.sku,
            name: product.name,
            price,
            barcode,
            zpl,
        })
    }
}
