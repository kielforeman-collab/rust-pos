//! Inventory ledger, till session, payment and sync-state repositories
//! (Phase 1, spec §5.5).
//!
//! Write functions are generic over any sqlx executor so the edge
//! daemon can run them inside one local SQLite transaction: pass
//! `&pool` for standalone writes, `&mut *tx` for transactional ones.
//! Read functions take `&AnyPool`.
//!
//! Inventory and AR balances are always derived by summing the
//! append-only ledger rows in Rust — never from a stored mutable
//! balance (spec §5).

use rust_decimal::Decimal;
use sqlx::{AnyPool, Executor, Row as _};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;
use crate::models::{InventoryLedgerEntry, PaymentRow, SyncStateRow, TillSession};

fn inventory_entry_from_row(row: &sqlx::any::AnyRow) -> Result<InventoryLedgerEntry, DbError> {
    Ok(InventoryLedgerEntry {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        product_id: uuid_col(row, "product_id")?,
        lot_number: opt_text_col(row, "lot_number")?,
        delta_on_hand: dec_col(row, "delta_on_hand")?,
        delta_committed: dec_col(row, "delta_committed")?,
        delta_on_order: dec_col(row, "delta_on_order")?,
        delta_in_transit: dec_col(row, "delta_in_transit")?,
        unit_cost: dec_col(row, "unit_cost")?,
        reason_type: text_col(row, "reason_type")?,
        reference_id: uuid_col(row, "reference_id")?,
        created_at: dt_col(row, "created_at")?,
    })
}

fn till_session_from_row(row: &sqlx::any::AnyRow) -> Result<TillSession, DbError> {
    Ok(TillSession {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        cashier_id: uuid_col(row, "cashier_id")?,
        opened_at: dt_col(row, "opened_at")?,
        closed_at: opt_dt_col(row, "closed_at")?,
        opening_float: dec_col(row, "opening_float")?,
        counted_cash: opt_dec_col(row, "counted_cash")?,
        expected_cash: opt_dec_col(row, "expected_cash")?,
        status: text_col(row, "status")?,
    })
}

fn payment_row_from_row(row: &sqlx::any::AnyRow) -> Result<PaymentRow, DbError> {
    Ok(PaymentRow {
        id: uuid_col(row, "id")?,
        transaction_id: uuid_col(row, "transaction_id")?,
        tender: text_col(row, "tender")?,
        amount: dec_col(row, "amount")?,
        reference: text_col(row, "reference")?,
        authorization: opt_text_col(row, "authorization")?,
        created_at: dt_col(row, "created_at")?,
    })
}

fn sync_state_from_row(row: &sqlx::any::AnyRow) -> Result<SyncStateRow, DbError> {
    Ok(SyncStateRow {
        store_id: uuid_col(row, "store_id")?,
        last_batch_id: opt_uuid_col(row, "last_batch_id")?,
        last_synced_at: opt_dt_col(row, "last_synced_at")?,
        pending_count: i64_col(row, "pending_count")?,
    })
}

// --- inventory ledger -------------------------------------------------------

pub async fn insert_inventory_delta<'e, E>(
    executor: E,
    entry: &InventoryLedgerEntry,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO inventory_ledger (id, org_id, store_id, product_id, lot_number, delta_on_hand, delta_committed, delta_on_order, delta_in_transit, unit_cost, reason_type, reference_id, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(uuid_str(entry.id))
    .bind(uuid_str(entry.org_id))
    .bind(uuid_str(entry.store_id))
    .bind(uuid_str(entry.product_id))
    .bind(&entry.lot_number)
    .bind(dec_str(entry.delta_on_hand))
    .bind(dec_str(entry.delta_committed))
    .bind(dec_str(entry.delta_on_order))
    .bind(dec_str(entry.delta_in_transit))
    .bind(dec_str(entry.unit_cost))
    .bind(&entry.reason_type)
    .bind(uuid_str(entry.reference_id))
    .bind(dt_str(entry.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

/// One ledger entry by id, executor-generic (sync sink replay check:
/// the ingest endpoint skips a ledger entry whose id already exists).
pub async fn get_inventory_entry_exec<'e, E>(
    executor: E,
    id: Uuid,
) -> Result<Option<InventoryLedgerEntry>, DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let row = sqlx::query("SELECT * FROM inventory_ledger WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_optional(executor)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(inventory_entry_from_row(&row)?)),
    }
}

pub async fn list_inventory_entries_for_product(
    pool: &AnyPool,
    store_id: Uuid,
    product_id: Uuid,
) -> Result<Vec<InventoryLedgerEntry>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM inventory_ledger WHERE store_id = $1 AND product_id = $2 ORDER BY created_at ASC",
    )
    .bind(uuid_str(store_id))
    .bind(uuid_str(product_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(inventory_entry_from_row).collect()
}

/// On-hand balance for a product at a store, derived by summing the
/// append-only ledger in Rust (decimals are TEXT in SQLite, so SQL
/// `SUM` would be lossy/inexact).
pub async fn inventory_on_hand(
    pool: &AnyPool,
    store_id: Uuid,
    product_id: Uuid,
) -> Result<Decimal, DbError> {
    let entries = list_inventory_entries_for_product(pool, store_id, product_id).await?;
    Ok(entries
        .iter()
        .map(|e| e.delta_on_hand)
        .fold(Decimal::ZERO, |acc, delta| acc + delta))
}

/// Find an inventory ledger entry by its `reference_id` at a
/// store, if one exists. The migrator (Phase 6, v1.0) uses this
/// for idempotency: a legacy inventory row maps to a deterministic
/// `reference_id`, so a re-import finds the posted row instead of
/// posting the on-hand twice.
pub async fn find_inventory_entry_by_reference(
    pool: &AnyPool,
    store_id: Uuid,
    reference_id: Uuid,
) -> Result<Option<InventoryLedgerEntry>, DbError> {
    let row =
        sqlx::query("SELECT * FROM inventory_ledger WHERE store_id = $1 AND reference_id = $2")
            .bind(uuid_str(store_id))
            .bind(uuid_str(reference_id))
            .fetch_optional(pool)
            .await?;
    match row {
        Some(row) => Ok(Some(inventory_entry_from_row(&row)?)),
        None => Ok(None),
    }
}

/// One product's stock position at a store, derived from the
/// append-only `inventory_ledger` (spec §5: balances are derived,
/// never stored). Products with no ledger rows yet report zeroes.
/// Sorted by SKU.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InventoryBalance {
    pub product_id: Uuid,
    pub sku: String,
    pub name: String,
    pub base_uom: String,
    pub list_price: Decimal,
    pub standard_cost: Decimal,
    /// The price list's MSRP / MAP, when the import stored them
    /// (migration `0014_counter_ui`; `None` when blank / pre-import).
    pub msrp: Option<Decimal>,
    pub map: Option<Decimal>,
    pub manufacturer_code: Option<String>,
    pub container_volume_ml: Option<i32>,
    pub upc: Option<String>,
    pub category: Option<String>,
    pub line_code: Option<String>,
    pub color_name: Option<String>,
    pub size_code: Option<String>,
    pub source_metadata: Option<serde_json::Value>,
    pub on_hand: Decimal,
    pub committed: Decimal,
    pub on_order: Decimal,
    pub in_transit: Decimal,
}

/// Stock positions for every product of an org at one store.
/// Ledger deltas are folded through a `product_id` index, so
/// this is O(products + ledger rows), not the quadratic
/// O(products × ledger rows) linear scan it replaced (audit
/// P1). Only the delta columns cross the wire; decimals stay
/// exact by summing in Rust.
pub async fn inventory_balances(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
) -> Result<Vec<InventoryBalance>, DbError> {
    let products = crate::list_products_for_org(pool, org_id).await?;
    let entries = sqlx::query(
        "SELECT product_id, delta_on_hand, delta_committed, delta_on_order, delta_in_transit \
         FROM inventory_ledger WHERE store_id = $1",
    )
    .bind(uuid_str(store_id))
    .fetch_all(pool)
    .await?;
    let mut balances: Vec<InventoryBalance> = products
        .into_iter()
        .map(|product| InventoryBalance {
            product_id: product.id,
            sku: product.sku,
            name: product.name,
            base_uom: product.base_uom,
            list_price: product.list_price,
            standard_cost: product.standard_cost,
            msrp: product.msrp,
            map: product.map,
            manufacturer_code: product.manufacturer_code,
            container_volume_ml: product.container_volume_ml,
            upc: product.upc,
            category: product.category,
            line_code: product.line_code,
            color_name: product.color_name,
            size_code: product.size_code,
            source_metadata: product.source_metadata,
            on_hand: Decimal::ZERO,
            committed: Decimal::ZERO,
            on_order: Decimal::ZERO,
            in_transit: Decimal::ZERO,
        })
        .collect();
    let index: std::collections::HashMap<Uuid, usize> = balances
        .iter()
        .enumerate()
        .map(|(i, b)| (b.product_id, i))
        .collect();
    for entry in &entries {
        if let Some(&i) = index.get(&uuid_col(entry, "product_id")?) {
            balances[i].on_hand += dec_col(entry, "delta_on_hand")?;
            balances[i].committed += dec_col(entry, "delta_committed")?;
            balances[i].on_order += dec_col(entry, "delta_on_order")?;
            balances[i].in_transit += dec_col(entry, "delta_in_transit")?;
        }
    }
    balances.sort_by(|a, b| a.sku.cmp(&b.sku));
    Ok(balances)
}

/// On-hand per product for a batch of products at one store,
/// in one ledger query per 500 ids instead of one query (and
/// one full per-product ledger scan) per product (audit P1/P4).
/// Products with no ledger rows are absent from the map;
/// callers read them as zero. Decimals are summed in Rust —
/// they are TEXT, so SQL `SUM` would be inexact on SQLite.
pub async fn inventory_on_hand_for_products(
    pool: &AnyPool,
    store_id: Uuid,
    product_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Decimal>, DbError> {
    let mut on_hand: std::collections::HashMap<Uuid, Decimal> = std::collections::HashMap::new();
    for chunk in product_ids.chunks(500) {
        if chunk.is_empty() {
            continue;
        }
        let placeholders: Vec<String> = (0..chunk.len()).map(|i| format!("${}", i + 2)).collect();
        let sql = format!(
            "SELECT product_id, delta_on_hand FROM inventory_ledger \
             WHERE store_id = $1 AND product_id IN ({})",
            placeholders.join(", ")
        );
        let mut query = sqlx::query(&sql).bind(uuid_str(store_id));
        for product_id in chunk {
            query = query.bind(uuid_str(*product_id));
        }
        for row in query.fetch_all(pool).await? {
            *on_hand.entry(uuid_col(&row, "product_id")?).or_default() +=
                dec_col(&row, "delta_on_hand")?;
        }
    }
    Ok(on_hand)
}

/// One page of inventory balances for the back-office browser,
/// plus the filtered total and per-vendor counts for the filter
/// dropdown. Lean by design (Kiel, Dec 24 2026: 3,515 products
/// must open sub-10 ms): only the columns the list/detail header
/// shows, the vendor name extracted in SQL instead of shipping
/// every row's full `source_metadata_json` (megabytes), and
/// ledger sums only for the page's products. The full metadata
/// still arrives via product search when a row is picked.
/// `source_metadata` on page rows therefore carries only
/// `{"Vendor": ...}` when present.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InventoryBalancesPage {
    pub rows: Vec<InventoryBalance>,
    pub total: i64,
    pub vendor_counts: Vec<VendorCount>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VendorCount {
    pub vendor: String,
    pub count: i64,
}

fn vendor_expr(pool: &AnyPool) -> &'static str {
    // source_metadata_json is TEXT in both dialects.
    if pool
        .connect_options()
        .database_url
        .scheme()
        .starts_with("postgres")
    {
        "(source_metadata_json::jsonb ->> 'Vendor')"
    } else {
        "json_extract(source_metadata_json, '$.Vendor')"
    }
}

pub async fn inventory_balances_page(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    q: Option<&str>,
    vendor: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<InventoryBalancesPage, DbError> {
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);
    let vendor_expr = vendor_expr(pool);
    let needle = q.map(str::trim).filter(|v| !v.is_empty()).map(|v| {
        format!(
            "%{}%",
            v.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        )
    });
    let vendor = vendor.map(str::trim).filter(|v| !v.is_empty());
    // $2 needle, $3 vendor; NULL disables the clause (both dialects).
    let where_sql = format!(
        "WHERE org_id = $1 \
         AND ($2 IS NULL OR LOWER(sku) LIKE LOWER($2) ESCAPE '\\' \
              OR LOWER(name) LIKE LOWER($2) ESCAPE '\\' \
              OR LOWER(COALESCE(upc, '')) LIKE LOWER($2) ESCAPE '\\' \
              OR LOWER(COALESCE(category, '')) LIKE LOWER($2) ESCAPE '\\' \
              OR LOWER(COALESCE(line_code, '')) LIKE LOWER($2) ESCAPE '\\' \
              OR LOWER(COALESCE(color_name, '')) LIKE LOWER($2) ESCAPE '\\') \
         AND ($3 IS NULL OR {vendor_expr} = $3 OR ($3 = 'No vendor' AND {vendor_expr} IS NULL))"
    );
    let total_row = sqlx::query(&format!("SELECT COUNT(*) AS n FROM products {where_sql}"))
        .bind(uuid_str(org_id))
        .bind(needle.clone())
        .bind(vendor)
        .fetch_one(pool)
        .await?;
    let total = i64_col(&total_row, "n")?;

    let count_rows = sqlx::query(&format!(
        "SELECT {vendor_expr} AS vendor, COUNT(*) AS n \
         FROM products WHERE org_id = $1 GROUP BY vendor ORDER BY vendor ASC"
    ))
    .bind(uuid_str(org_id))
    .fetch_all(pool)
    .await?;
    let vendor_counts = count_rows
        .iter()
        .map(|r| {
            Ok(VendorCount {
                vendor: opt_text_col(r, "vendor")?.unwrap_or_else(|| "No vendor".to_string()),
                count: i64_col(r, "n")?,
            })
        })
        .collect::<Result<Vec<_>, DbError>>()?;

    let rows = sqlx::query(&format!(
        "SELECT id, sku, name, base_uom, list_price, standard_cost, msrp, map, \
                manufacturer_code, container_volume_ml, upc, category, line_code, \
                color_name, size_code, {vendor_expr} AS vendor \
         FROM products {where_sql} ORDER BY sku ASC LIMIT $4 OFFSET $5"
    ))
    .bind(uuid_str(org_id))
    .bind(needle)
    .bind(vendor)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    let mut balances: Vec<InventoryBalance> = rows
        .iter()
        .map(|r| {
            let vendor = opt_text_col(r, "vendor")?;
            Ok(InventoryBalance {
                product_id: uuid_col(r, "id")?,
                sku: text_col(r, "sku")?,
                name: text_col(r, "name")?,
                base_uom: text_col(r, "base_uom")?,
                list_price: dec_col(r, "list_price")?,
                standard_cost: dec_col(r, "standard_cost")?,
                msrp: opt_dec_col(r, "msrp")?,
                map: opt_dec_col(r, "map")?,
                manufacturer_code: opt_text_col(r, "manufacturer_code")?,
                container_volume_ml: r
                    .try_get::<Option<i32>, _>("container_volume_ml")
                    .map_err(DbError::from)?,
                upc: opt_text_col(r, "upc")?,
                category: opt_text_col(r, "category")?,
                line_code: opt_text_col(r, "line_code")?,
                color_name: opt_text_col(r, "color_name")?,
                size_code: opt_text_col(r, "size_code")?,
                source_metadata: vendor.map(|v| serde_json::json!({ "Vendor": v })),
                on_hand: Decimal::ZERO,
                committed: Decimal::ZERO,
                on_order: Decimal::ZERO,
                in_transit: Decimal::ZERO,
            })
        })
        .collect::<Result<Vec<_>, DbError>>()?;

    if !balances.is_empty() {
        let placeholders: Vec<String> =
            (0..balances.len()).map(|i| format!("${}", i + 2)).collect();
        let sql = format!(
            "SELECT product_id, delta_on_hand, delta_committed, delta_on_order, delta_in_transit \
             FROM inventory_ledger WHERE store_id = $1 AND product_id IN ({})",
            placeholders.join(", ")
        );
        let mut query = sqlx::query(&sql).bind(uuid_str(store_id));
        for b in &balances {
            query = query.bind(uuid_str(b.product_id));
        }
        let entries = query.fetch_all(pool).await?;
        let index: std::collections::HashMap<Uuid, usize> = balances
            .iter()
            .enumerate()
            .map(|(i, b)| (b.product_id, i))
            .collect();
        for entry in &entries {
            if let Some(&i) = index.get(&uuid_col(entry, "product_id")?) {
                balances[i].on_hand += dec_col(entry, "delta_on_hand")?;
                balances[i].committed += dec_col(entry, "delta_committed")?;
                balances[i].on_order += dec_col(entry, "delta_on_order")?;
                balances[i].in_transit += dec_col(entry, "delta_in_transit")?;
            }
        }
    }
    Ok(InventoryBalancesPage {
        rows: balances,
        total,
        vendor_counts,
    })
}

/// All inventory ledger entries for a store, oldest first — the raw
/// material for a low-stock report, which derives on-hand balances
/// per product by summing `delta_on_hand` in Rust (see
/// [`inventory_on_hand`]).
pub async fn list_inventory_entries_for_store(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Vec<InventoryLedgerEntry>, DbError> {
    let rows =
        sqlx::query("SELECT * FROM inventory_ledger WHERE store_id = $1 ORDER BY created_at ASC")
            .bind(uuid_str(store_id))
            .fetch_all(pool)
            .await?;
    rows.iter().map(inventory_entry_from_row).collect()
}

/// Inventory ledger entries for a store created in
/// `[from, to)` (either bound optional), optionally narrowed
/// to `reason_types`, oldest first (audit P2). Timestamps are
/// RFC 3339 UTC text, so the text range is the time range.
pub async fn list_inventory_entries_for_store_range(
    pool: &AnyPool,
    store_id: Uuid,
    from: Option<chrono::DateTime<chrono::Utc>>,
    to: Option<chrono::DateTime<chrono::Utc>>,
    reason_types: &[&str],
) -> Result<Vec<InventoryLedgerEntry>, DbError> {
    let mut sql = String::from("SELECT * FROM inventory_ledger WHERE store_id = $1");
    let mut binds: Vec<String> = vec![uuid_str(store_id)];
    if let Some(from) = from {
        binds.push(dt_str(from));
        sql.push_str(&format!(" AND created_at >= ${}", binds.len()));
    }
    if let Some(to) = to {
        binds.push(dt_str(to));
        sql.push_str(&format!(" AND created_at < ${}", binds.len()));
    }
    if !reason_types.is_empty() {
        let mut placeholders = Vec::with_capacity(reason_types.len());
        for reason_type in reason_types {
            binds.push((*reason_type).to_string());
            placeholders.push(format!("${}", binds.len()));
        }
        sql.push_str(&format!(
            " AND reason_type IN ({})",
            placeholders.join(", ")
        ));
    }
    sql.push_str(" ORDER BY created_at ASC");
    let mut query = sqlx::query(&sql);
    for bind in binds {
        query = query.bind(bind);
    }
    let rows = query.fetch_all(pool).await?;
    rows.iter().map(inventory_entry_from_row).collect()
}

/// Filters for [`list_inventory_movements`]. `from` / `to` are
/// RFC 3339 text bounds on `created_at` (stored as RFC 3339 text
/// in both dialects, so the text range is the time range):
/// `from` inclusive, `to` **exclusive**. Every field except
/// `org_id` is optional; `None` disables that clause. Movement
/// type is deliberately not a clause here: the history report
/// needs every type in range to keep its running on-hand balance
/// exact, then filters the rows it displays.
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryMovementFilter {
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// One `inventory_ledger` row joined with what the movement
/// history screen shows beside it (Wave 6 #20): product SKU /
/// name / UOM, store code / name, and — where the ledger's
/// `reference_id` names a document that carries them — the clerk
/// and a human reference / reason. The ledger itself stores no
/// clerk or free-text reason, so:
///
/// * `clerk_id` / `clerk_name` come from the referenced
///   transaction's cashier (else its salesperson); receipts,
///   transfers and count adjustments record no actor anywhere in
///   the schema and honestly report `None`.
/// * `reference_label` is the transaction doc number, the PO
///   number, the transfer reference, or the physical count's
///   name, whichever document `reference_id` names.
/// * `reason` is the count line's per-line note for a
///   `count_adj` row; `None` for every other movement.
///
/// Product / store fields are `Option` because the edge schema
/// deliberately allows ledger rows whose reference data has not
/// synced down yet.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InventoryMovementRow {
    pub id: Uuid,
    pub store_id: Uuid,
    pub store_code: Option<String>,
    pub store_name: Option<String>,
    pub product_id: Uuid,
    pub sku: Option<String>,
    pub product_name: Option<String>,
    pub base_uom: Option<String>,
    pub lot_number: Option<String>,
    pub delta_on_hand: Decimal,
    pub delta_committed: Decimal,
    pub delta_on_order: Decimal,
    pub delta_in_transit: Decimal,
    pub unit_cost: Decimal,
    pub reason_type: String,
    pub reference_id: Uuid,
    pub reference_label: Option<String>,
    pub clerk_id: Option<Uuid>,
    pub clerk_name: Option<String>,
    pub reason: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

fn inventory_movement_from_row(row: &sqlx::any::AnyRow) -> Result<InventoryMovementRow, DbError> {
    Ok(InventoryMovementRow {
        id: uuid_col(row, "id")?,
        store_id: uuid_col(row, "store_id")?,
        store_code: opt_text_col(row, "store_code")?,
        store_name: opt_text_col(row, "store_name")?,
        product_id: uuid_col(row, "product_id")?,
        sku: opt_text_col(row, "sku")?,
        product_name: opt_text_col(row, "product_name")?,
        base_uom: opt_text_col(row, "base_uom")?,
        lot_number: opt_text_col(row, "lot_number")?,
        delta_on_hand: dec_col(row, "delta_on_hand")?,
        delta_committed: dec_col(row, "delta_committed")?,
        delta_on_order: dec_col(row, "delta_on_order")?,
        delta_in_transit: dec_col(row, "delta_in_transit")?,
        unit_cost: dec_col(row, "unit_cost")?,
        reason_type: text_col(row, "reason_type")?,
        reference_id: uuid_col(row, "reference_id")?,
        reference_label: opt_text_col(row, "reference_label")?,
        clerk_id: opt_uuid_col(row, "clerk_id")?,
        clerk_name: opt_text_col(row, "clerk_name")?,
        reason: opt_text_col(row, "reason")?,
        created_at: dt_col(row, "created_at")?,
    })
}

/// Inventory movements for one org matching `filter`, oldest
/// first — the raw material for the Wave 6 #20 transaction
/// history report. Every movement type in range is returned
/// (see [`InventoryMovementFilter`]).
pub async fn list_inventory_movements(
    pool: &AnyPool,
    filter: &InventoryMovementFilter,
) -> Result<Vec<InventoryMovementRow>, DbError> {
    let rows = sqlx::query(
        "SELECT l.id AS id, l.store_id AS store_id, s.code AS store_code, \
         s.name AS store_name, l.product_id AS product_id, p.sku AS sku, \
         p.name AS product_name, p.base_uom AS base_uom, \
         l.lot_number AS lot_number, l.delta_on_hand AS delta_on_hand, \
         l.delta_committed AS delta_committed, \
         l.delta_on_order AS delta_on_order, \
         l.delta_in_transit AS delta_in_transit, \
         l.unit_cost AS unit_cost, l.reason_type AS reason_type, \
         l.reference_id AS reference_id, \
         COALESCE(t.doc_number, po.po_number, tr.reference, pc.name) \
           AS reference_label, \
         COALESCE(t.cashier_id, t.salesperson_id) AS clerk_id, \
         u.display_name AS clerk_name, \
         (SELECT cl.reason FROM count_lines cl \
           WHERE cl.count_id = l.reference_id \
             AND cl.product_id = l.product_id LIMIT 1) AS reason, \
         l.created_at AS created_at \
         FROM inventory_ledger l \
         LEFT JOIN products p ON p.id = l.product_id \
         LEFT JOIN stores s ON s.id = l.store_id \
         LEFT JOIN transactions t ON t.id = l.reference_id \
         LEFT JOIN users u \
           ON u.id = COALESCE(t.cashier_id, t.salesperson_id) \
         LEFT JOIN purchase_orders po ON po.id = l.reference_id \
         LEFT JOIN inventory_transfers tr ON tr.id = l.reference_id \
         LEFT JOIN physical_counts pc ON pc.id = l.reference_id \
         WHERE l.org_id = $1 \
           AND ($2 IS NULL OR l.store_id = $2) \
           AND ($3 IS NULL OR l.product_id = $3) \
           AND ($4 IS NULL OR l.created_at >= $4) \
           AND ($5 IS NULL OR l.created_at < $5) \
         ORDER BY l.created_at ASC, l.id ASC",
    )
    .bind(uuid_str(filter.org_id))
    .bind(opt_uuid_str(filter.store_id))
    .bind(opt_uuid_str(filter.product_id))
    .bind(filter.from.clone())
    .bind(filter.to.clone())
    .fetch_all(pool)
    .await?;
    rows.iter().map(inventory_movement_from_row).collect()
}

/// One pre-range ledger delta: the opening-balance raw material
/// for the movement history report (summed per store + product
/// in Rust — decimals are TEXT, so SQL `SUM` would be inexact).
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryOpeningDelta {
    pub store_id: Uuid,
    pub product_id: Uuid,
    pub delta_on_hand: Decimal,
}

/// Every `delta_on_hand` posted before `before` (RFC 3339 text
/// bound, exclusive) for one org, optionally narrowed to one
/// store / product. The caller sums these into the opening
/// on-hand balance each history row's running balance starts
/// from.
pub async fn list_inventory_deltas_before(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    product_id: Option<Uuid>,
    before: &str,
) -> Result<Vec<InventoryOpeningDelta>, DbError> {
    let rows = sqlx::query(
        "SELECT store_id, product_id, delta_on_hand FROM inventory_ledger \
         WHERE org_id = $1 \
           AND ($2 IS NULL OR store_id = $2) \
           AND ($3 IS NULL OR product_id = $3) \
           AND created_at < $4",
    )
    .bind(uuid_str(org_id))
    .bind(opt_uuid_str(store_id))
    .bind(opt_uuid_str(product_id))
    .bind(before)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(InventoryOpeningDelta {
                store_id: uuid_col(row, "store_id")?,
                product_id: uuid_col(row, "product_id")?,
                delta_on_hand: dec_col(row, "delta_on_hand")?,
            })
        })
        .collect()
}

// --- till sessions ----------------------------------------------------------

pub async fn insert_till_session<'e, E>(executor: E, till: &TillSession) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO till_sessions (id, org_id, store_id, cashier_id, opened_at, closed_at, opening_float, counted_cash, expected_cash, status) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(uuid_str(till.id))
    .bind(uuid_str(till.org_id))
    .bind(uuid_str(till.store_id))
    .bind(uuid_str(till.cashier_id))
    .bind(dt_str(till.opened_at))
    .bind(opt_dt_str(till.closed_at))
    .bind(dec_str(till.opening_float))
    .bind(opt_dec_str(till.counted_cash))
    .bind(opt_dec_str(till.expected_cash))
    .bind(&till.status)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_till_session(pool: &AnyPool, id: Uuid) -> Result<TillSession, DbError> {
    let row = sqlx::query("SELECT * FROM till_sessions WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("till session {id}")))?;
    till_session_from_row(&row)
}

/// The currently open till for a store, if any (most recently opened).
pub async fn open_till_for_store(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Option<TillSession>, DbError> {
    let row = sqlx::query(
        "SELECT * FROM till_sessions WHERE store_id = $1 AND status = 'open' ORDER BY opened_at DESC LIMIT 1",
    )
    .bind(uuid_str(store_id))
    .fetch_optional(pool)
    .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(till_session_from_row(&row)?)),
    }
}

/// Close a till: stamp `closed_at`, `counted_cash`, `expected_cash`
/// and set `status = 'closed'`.
pub async fn close_till_session<'e, E>(
    executor: E,
    id: Uuid,
    closed_at: chrono::DateTime<chrono::Utc>,
    counted_cash: Decimal,
    expected_cash: Decimal,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE till_sessions SET closed_at = $1, counted_cash = $2, expected_cash = $3, status = 'closed' WHERE id = $4",
    )
    .bind(dt_str(closed_at))
    .bind(dec_str(counted_cash))
    .bind(dec_str(expected_cash))
    .bind(uuid_str(id))
    .execute(executor)
    .await?;
    Ok(())
}

// --- payments ---------------------------------------------------------------

pub async fn insert_payment<'e, E>(executor: E, payment: &PaymentRow) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO payments (id, transaction_id, tender, amount, reference, \"authorization\", created_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(uuid_str(payment.id))
    .bind(uuid_str(payment.transaction_id))
    .bind(&payment.tender)
    .bind(dec_str(payment.amount))
    .bind(&payment.reference)
    .bind(&payment.authorization)
    .bind(dt_str(payment.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn list_payments_for_transaction(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<Vec<PaymentRow>, DbError> {
    let rows =
        sqlx::query("SELECT * FROM payments WHERE transaction_id = $1 ORDER BY created_at ASC")
            .bind(uuid_str(transaction_id))
            .fetch_all(pool)
            .await?;
    rows.iter().map(payment_row_from_row).collect()
}

// --- sync state -------------------------------------------------------------

pub async fn get_sync_state(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Option<SyncStateRow>, DbError> {
    let row = sqlx::query("SELECT * FROM sync_state WHERE store_id = $1")
        .bind(uuid_str(store_id))
        .fetch_optional(pool)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(sync_state_from_row(&row)?)),
    }
}

/// Insert or replace the sync-state row for a store.
pub async fn upsert_sync_state(pool: &AnyPool, state: &SyncStateRow) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO sync_state (store_id, last_batch_id, last_synced_at, pending_count) VALUES ($1, $2, $3, $4) ON CONFLICT(store_id) DO UPDATE SET last_batch_id = excluded.last_batch_id, last_synced_at = excluded.last_synced_at, pending_count = excluded.pending_count",
    )
    .bind(uuid_str(state.store_id))
    .bind(opt_uuid_str(state.last_batch_id))
    .bind(opt_dt_str(state.last_synced_at))
    .bind(state.pending_count)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod page_tests {
    use super::*;

    #[tokio::test]
    async fn balances_page_filters_pages_and_counts_vendors() {
        let pool = crate::connect("sqlite::memory:").await.unwrap();
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        let org = Uuid::from_u128(1);
        let store = Uuid::from_u128(2);
        for (i, (sku, name, vendor)) in [
            ("A-1", "Alpha paint", "Sansin"),
            ("A-2", "Alpha primer", "Sansin"),
            ("B-1", "Beta brush", "Bennett"),
        ]
        .into_iter()
        .enumerate()
        {
            sqlx::query(
                "INSERT INTO products (id, org_id, sku, name, department_id, product_type, \
                 base_uom, list_price, standard_cost, avg_cost, tax_class_id, source_metadata_json) \
                 VALUES ($1,$2,$3,$4,$5,'sundry','ea','10','5','5',$6,$7)",
            )
            .bind(uuid_str(Uuid::from_u128(10 + i as u128)))
            .bind(uuid_str(org))
            .bind(sku)
            .bind(name)
            .bind(uuid_str(Uuid::from_u128(99)))
            .bind(uuid_str(Uuid::from_u128(98)))
            .bind(format!(r#"{{"Vendor":"{vendor}","Other":"x"}}"#))
            .execute(&pool)
            .await
            .unwrap();
        }
        let page = inventory_balances_page(&pool, org, store, None, Some("Sansin"), 1, 0)
            .await
            .unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].sku, "A-1");
        // Lean payload: only Vendor survives from the metadata.
        assert_eq!(
            page.rows[0].source_metadata,
            Some(serde_json::json!({"Vendor":"Sansin"}))
        );
        assert_eq!(page.vendor_counts.len(), 2);
        let searched = inventory_balances_page(&pool, org, store, Some("beta"), None, 100, 0)
            .await
            .unwrap();
        assert_eq!(searched.total, 1);
        assert_eq!(searched.rows[0].sku, "B-1");
    }

    #[tokio::test]
    async fn search_products_sql_metadata_merged_limit_and_batched_on_hand() {
        let pool = crate::connect("sqlite::memory:").await.unwrap();
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        let org = Uuid::from_u128(1);
        let store = Uuid::from_u128(2);
        // (sku, name, metadata, merged_into)
        for (i, (sku, name, metadata, merged)) in [
            ("A-1", "Alpha 100% paint", r#"{"Vendor":"Sansin"}"#, None),
            ("A-2", "Alpha primer", r#"{"Vendor":"Bennett"}"#, None),
            ("B-1", "Beta brush", r#"{"Vendor":"Sansin"}"#, Some(10u128)),
        ]
        .into_iter()
        .enumerate()
        {
            sqlx::query(
                "INSERT INTO products (id, org_id, sku, name, department_id, product_type, \
                 base_uom, list_price, standard_cost, avg_cost, tax_class_id, \
                 source_metadata_json, merged_into) \
                 VALUES ($1,$2,$3,$4,$5,'sundry','ea','10','5','5',$6,$7,$8)",
            )
            .bind(uuid_str(Uuid::from_u128(10 + i as u128)))
            .bind(uuid_str(org))
            .bind(sku)
            .bind(name)
            .bind(uuid_str(Uuid::from_u128(99)))
            .bind(uuid_str(Uuid::from_u128(98)))
            .bind(metadata)
            .bind(merged.map(|id| uuid_str(Uuid::from_u128(id))))
            .execute(&pool)
            .await
            .unwrap();
        }
        // Metadata string *values* match; the merged product is out.
        let found = crate::search_products_for_org(&pool, org, Some("sansin"), 50)
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].sku, "A-1");
        // Metadata *keys* do not match.
        assert!(
            crate::search_products_for_org(&pool, org, Some("vendor"), 50)
                .await
                .unwrap()
                .is_empty()
        );
        // LIKE wildcards in the query are literal.
        let found = crate::search_products_for_org(&pool, org, Some("100%"), 50)
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        // Limit applies in SQL, ordered by SKU.
        let found = crate::search_products_for_org(&pool, org, Some("alpha"), 1)
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].sku, "A-1");

        for (i, (product, delta)) in [(10u128, "3"), (10, "-1"), (11, "2.5")]
            .into_iter()
            .enumerate()
        {
            sqlx::query(
                "INSERT INTO inventory_ledger (id, org_id, store_id, product_id, \
                 delta_on_hand, unit_cost, reason_type, reference_id, created_at) \
                 VALUES ($1,$2,$3,$4,$5,'5','receive',$6,'2026-12-24T09:00:00Z')",
            )
            .bind(uuid_str(Uuid::from_u128(100 + i as u128)))
            .bind(uuid_str(org))
            .bind(uuid_str(store))
            .bind(uuid_str(Uuid::from_u128(product)))
            .bind(delta)
            .bind(uuid_str(Uuid::from_u128(200 + i as u128)))
            .execute(&pool)
            .await
            .unwrap();
        }
        let on_hand = inventory_on_hand_for_products(
            &pool,
            store,
            &[
                Uuid::from_u128(10),
                Uuid::from_u128(11),
                Uuid::from_u128(12),
            ],
        )
        .await
        .unwrap();
        assert_eq!(on_hand[&Uuid::from_u128(10)], Decimal::from(2));
        assert_eq!(on_hand[&Uuid::from_u128(11)], Decimal::new(25, 1));
        assert!(!on_hand.contains_key(&Uuid::from_u128(12)));
        assert!(
            inventory_on_hand_for_products(&pool, store, &[])
                .await
                .unwrap()
                .is_empty()
        );
        // Full balances fold the same ledger through the index.
        let balances = inventory_balances(&pool, org, store).await.unwrap();
        assert_eq!(balances.len(), 3);
        assert_eq!(balances[0].on_hand, Decimal::from(2));
        assert_eq!(balances[1].on_hand, Decimal::new(25, 1));
        assert_eq!(balances[2].on_hand, Decimal::ZERO);
    }
}
