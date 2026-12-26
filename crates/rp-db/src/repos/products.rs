use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::any::AnyRow;
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use super::{
    dec_col, dec_str, dt_str, not_found, opt_dec_col, opt_dec_str, opt_dt_col, opt_dt_str,
    opt_i32_col, opt_json_col, opt_text_col, opt_uuid_col, opt_uuid_str, text_col, uuid_col,
    uuid_str,
};
use crate::codec::{bool_col, color_from_row, colorant_from_row, i64_col, tint_formula_from_row};
use crate::error::DbError;
use crate::models::{ColorCatalogEntry, Colorant, Product, TintFormula};

fn product_from_row(row: &AnyRow) -> Result<Product, DbError> {
    Ok(Product {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        sku: text_col(row, "sku")?,
        manufacturer_code: opt_text_col(row, "manufacturer_code")?,
        name: text_col(row, "name")?,
        department_id: uuid_col(row, "department_id")?,
        class_id: opt_uuid_col(row, "class_id")?,
        product_line_id: opt_uuid_col(row, "product_line_id")?,
        primary_vendor_id: opt_uuid_col(row, "primary_vendor_id")?,
        product_type: text_col(row, "product_type")?,
        base_uom: text_col(row, "base_uom")?,
        list_price: dec_col(row, "list_price")?,
        standard_cost: dec_col(row, "standard_cost")?,
        avg_cost: dec_col(row, "avg_cost")?,
        msrp: opt_dec_col(row, "msrp")?,
        map: opt_dec_col(row, "map")?,
        min_margin_pct: opt_dec_col(row, "min_margin_pct")?,
        sheen: opt_text_col(row, "sheen")?,
        paint_base_code: opt_text_col(row, "paint_base_code")?,
        container_volume_ml: opt_i32_col(row, "container_volume_ml")?,
        eco_fee_category: opt_text_col(row, "eco_fee_category")?,
        tax_class_id: uuid_col(row, "tax_class_id")?,
        prompt_template_id: opt_uuid_col(row, "prompt_template_id")?,
        upc: opt_text_col(row, "upc")?,
        category: opt_text_col(row, "category")?,
        line_code: opt_text_col(row, "line_code")?,
        color_name: opt_text_col(row, "color_name")?,
        size_code: opt_text_col(row, "size_code")?,
        source_metadata: opt_json_col(row, "source_metadata_json")?,
        is_active: bool_col(row, "is_active")?,
        merged_into: opt_uuid_col(row, "merged_into")?,
        merged_at: opt_dt_col(row, "merged_at")?,
    })
}

pub async fn insert_product(pool: &AnyPool, product: &Product) -> Result<(), DbError> {
    let source_metadata_json = product
        .source_metadata
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| DbError::InvalidData(format!("source_metadata_json: {e}")))?;
    sqlx::query(
        "INSERT INTO products (id, org_id, sku, manufacturer_code, name, department_id, class_id, product_line_id, primary_vendor_id, product_type, base_uom, list_price, standard_cost, avg_cost, msrp, map, min_margin_pct, sheen, paint_base_code, container_volume_ml, eco_fee_category, tax_class_id, prompt_template_id, upc, category, line_code, color_name, size_code, source_metadata_json, is_active, merged_into, merged_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30, $31, $32)",
    )
    .bind(uuid_str(product.id))
    .bind(uuid_str(product.org_id))
    .bind(&product.sku)
    .bind(&product.manufacturer_code)
    .bind(&product.name)
    .bind(uuid_str(product.department_id))
    .bind(opt_uuid_str(product.class_id))
    .bind(opt_uuid_str(product.product_line_id))
    .bind(opt_uuid_str(product.primary_vendor_id))
    .bind(&product.product_type)
    .bind(&product.base_uom)
    .bind(dec_str(product.list_price))
    .bind(dec_str(product.standard_cost))
    .bind(dec_str(product.avg_cost))
    .bind(opt_dec_str(product.msrp))
    .bind(opt_dec_str(product.map))
    .bind(opt_dec_str(product.min_margin_pct))
    .bind(&product.sheen)
    .bind(&product.paint_base_code)
    .bind(product.container_volume_ml)
    .bind(&product.eco_fee_category)
    .bind(uuid_str(product.tax_class_id))
    .bind(opt_uuid_str(product.prompt_template_id))
    .bind(&product.upc)
    .bind(&product.category)
    .bind(&product.line_code)
    .bind(&product.color_name)
    .bind(&product.size_code)
    .bind(source_metadata_json)
    .bind(product.is_active)
    .bind(opt_uuid_str(product.merged_into))
    .bind(opt_dt_str(product.merged_at))
    .execute(pool)
    .await?;
    Ok(())
}

/// The fields a re-import may update on an existing product, as
/// one struct so [`update_imported_product`] stays under clippy's
/// argument limit.
pub struct ImportedProductUpdate<'a> {
    pub org_id: Uuid,
    pub sku: &'a str,
    pub name: &'a str,
    pub manufacturer_code: Option<&'a str>,
    pub list_price: Decimal,
    pub standard_cost: Decimal,
    pub msrp: Option<Decimal>,
    pub map: Option<Decimal>,
    pub container_volume_ml: Option<i32>,
    pub upc: Option<&'a str>,
    pub category: Option<&'a str>,
    pub line_code: Option<&'a str>,
    pub color_name: Option<&'a str>,
    pub size_code: Option<&'a str>,
    pub source_metadata: Option<&'a serde_json::Value>,
}

/// Update the import-controlled fields of an existing product:
/// name, manufacturer code, prices, MSRP / MAP, container volume,
/// UPC, category, line, color, size code, and full source spreadsheet
/// metadata. Department, tax class, product type and UOM are left as
/// they were — a re-import reprices and enriches metadata without
/// reclassifying. `merged_into`/`merged_at` are also left alone:
/// a re-import must never un-merge a merged-away product.
/// `None` optional fields leave stored values untouched.
/// `avg_cost` is deliberately NOT updated (slice 19): it is the
/// historical weighted-average cost from receiving, so a price-list
/// re-import must not overwrite it with the new standard cost.
/// Only creation seeds avg_cost = NET.
pub async fn update_imported_product(
    pool: &AnyPool,
    update: ImportedProductUpdate<'_>,
) -> Result<(), DbError> {
    let source_metadata_json = update
        .source_metadata
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| DbError::InvalidData(format!("source_metadata_json: {e}")))?;
    sqlx::query(
        "UPDATE products SET name = $1, manufacturer_code = $2, list_price = $3, standard_cost = $4, msrp = COALESCE($5, msrp), map = COALESCE($6, map), container_volume_ml = COALESCE($7, container_volume_ml), upc = COALESCE($8, upc), category = COALESCE($9, category), line_code = COALESCE($10, line_code), color_name = COALESCE($11, color_name), size_code = COALESCE($12, size_code), source_metadata_json = COALESCE($13, source_metadata_json) WHERE org_id = $14 AND sku = $15",
    )
    .bind(update.name)
    .bind(update.manufacturer_code)
    .bind(dec_str(update.list_price))
    .bind(dec_str(update.standard_cost))
    .bind(opt_dec_str(update.msrp))
    .bind(opt_dec_str(update.map))
    .bind(update.container_volume_ml)
    .bind(update.upc)
    .bind(update.category)
    .bind(update.line_code)
    .bind(update.color_name)
    .bind(update.size_code)
    .bind(source_metadata_json)
    .bind(uuid_str(update.org_id))
    .bind(update.sku)
    .execute(pool)
    .await?;
    Ok(())
}

/// Register or update a barcode (e.g. Product UPC) in `product_barcodes`
/// for `product_id`. Idempotent on `(org_id, barcode)`.
pub async fn upsert_product_barcode(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
    barcode: &str,
    uom_code: &str,
) -> Result<(), DbError> {
    let barcode = barcode.trim();
    if barcode.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO product_barcodes (barcode, org_id, product_id, uom_code, qty_multiplier) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (org_id, barcode) DO UPDATE SET product_id = excluded.product_id, uom_code = excluded.uom_code",
    )
    .bind(barcode)
    .bind(uuid_str(org_id))
    .bind(uuid_str(product_id))
    .bind(uom_code)
    .bind("1")
    .execute(pool)
    .await?;
    Ok(())
}

/// Resolve a scanned barcode to a product: checks `product_barcodes`
/// first, then `products.upc`, then falls back to exact `products.sku`.
pub async fn get_product_by_barcode(
    pool: &AnyPool,
    org_id: Uuid,
    barcode: &str,
) -> Result<Product, DbError> {
    let barcode = barcode.trim();
    if let Some(row) = sqlx::query(
        "SELECT p.* FROM products p \
         INNER JOIN product_barcodes b ON b.product_id = p.id \
         WHERE b.org_id = $1 AND b.barcode = $2 LIMIT 1",
    )
    .bind(uuid_str(org_id))
    .bind(barcode)
    .fetch_optional(pool)
    .await?
    {
        return product_from_row(&row);
    }
    if let Some(row) = sqlx::query("SELECT * FROM products WHERE org_id = $1 AND upc = $2 LIMIT 1")
        .bind(uuid_str(org_id))
        .bind(barcode)
        .fetch_optional(pool)
        .await?
    {
        return product_from_row(&row);
    }
    get_product_by_sku(pool, org_id, barcode).await
}

pub async fn get_product_by_sku(
    pool: &AnyPool,
    org_id: Uuid,
    sku: &str,
) -> Result<Product, DbError> {
    let row = sqlx::query("SELECT * FROM products WHERE org_id = $1 AND sku = $2")
        .bind(uuid_str(org_id))
        .bind(sku)
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("product {sku}")))?;
    product_from_row(&row)
}

pub async fn get_product(pool: &AnyPool, id: Uuid) -> Result<Product, DbError> {
    get_product_exec(pool, id).await
}

/// [`get_product`] on any executor (sync ingest reads the live
/// row inside its batch transaction).
pub async fn get_product_exec<'e, E>(executor: E, id: Uuid) -> Result<Product, DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let row = sqlx::query("SELECT * FROM products WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(executor)
        .await
        .map_err(not_found(&format!("product {id}")))?;
    product_from_row(&row)
}

/// Every product of an org, ordered by SKU. The back-office
/// inventory browser builds on this (balances come from the ledger).
pub async fn list_products_for_org(pool: &AnyPool, org_id: Uuid) -> Result<Vec<Product>, DbError> {
    let rows = sqlx::query("SELECT * FROM products WHERE org_id = $1 ORDER BY sku ASC")
        .bind(uuid_str(org_id))
        .fetch_all(pool)
        .await?;
    rows.iter().map(product_from_row).collect()
}

/// Counter product search in SQL (audit P1): case-insensitive
/// substring over SKU / name / UPC / category / line / colour /
/// source-metadata string values, merged-away products
/// excluded, ordered by SKU, capped at `limit` rows — instead
/// of loading the whole catalog and filtering in Rust on every
/// search. `q` of `None`/blank returns the first `limit`
/// products by SKU. Metadata matching is over string *values*
/// only (nested included), never keys, matching the previous
/// in-Rust walk.
pub async fn search_products_for_org(
    pool: &AnyPool,
    org_id: Uuid,
    q: Option<&str>,
    limit: i64,
) -> Result<Vec<Product>, DbError> {
    let limit = limit.clamp(1, 500);
    let needle = q.map(str::trim).filter(|v| !v.is_empty()).map(|v| {
        format!(
            "%{}%",
            v.to_lowercase()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        )
    });
    // source_metadata_json is TEXT in both dialects.
    let metadata_match = if pool
        .connect_options()
        .database_url
        .scheme()
        .starts_with("postgres")
    {
        "(source_metadata_json IS NOT NULL AND (\
           (jsonb_typeof(source_metadata_json::jsonb) = 'string' \
            AND LOWER(source_metadata_json::jsonb #>> '{}') LIKE $2 ESCAPE '\\') \
           OR EXISTS (\
             SELECT 1 FROM jsonb_path_query(source_metadata_json::jsonb, '$..*') AS v \
             WHERE jsonb_typeof(v) = 'string' AND LOWER(v #>> '{}') LIKE $2 ESCAPE '\\')))"
    } else {
        "EXISTS (SELECT 1 FROM json_tree(products.source_metadata_json) \
                 WHERE type = 'text' AND LOWER(value) LIKE $2 ESCAPE '\\')"
    };
    let sql = format!(
        "SELECT * FROM products WHERE org_id = $1 AND merged_into IS NULL \
         AND ($2 IS NULL \
              OR LOWER(sku) LIKE $2 ESCAPE '\\' \
              OR LOWER(name) LIKE $2 ESCAPE '\\' \
              OR LOWER(COALESCE(upc, '')) LIKE $2 ESCAPE '\\' \
              OR LOWER(COALESCE(category, '')) LIKE $2 ESCAPE '\\' \
              OR LOWER(COALESCE(line_code, '')) LIKE $2 ESCAPE '\\' \
              OR LOWER(COALESCE(color_name, '')) LIKE $2 ESCAPE '\\' \
              OR {metadata_match}) \
         ORDER BY sku ASC LIMIT $3"
    );
    let rows = sqlx::query(&sql)
        .bind(uuid_str(org_id))
        .bind(needle)
        .bind(limit)
        .fetch_all(pool)
        .await?;
    rows.iter().map(product_from_row).collect()
}

/// Filters for the price-list matrix page query. `q` is a
/// case-insensitive substring over SKU / name / UPC; the other
/// three are exact matches on the import-controlled columns.
/// Only the columns the price list actually fills are offered —
/// there are no department / class / vendor tables to filter
/// against (`department_id` / `class_id` are free-form UUIDs,
/// `primary_vendor_id` is unset on imports), so those dimensions
/// are deliberately absent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProductPageFilter {
    pub q: Option<String>,
    pub category: Option<String>,
    pub line_code: Option<String>,
    pub manufacturer_code: Option<String>,
}

/// Escape a user substring for a `LIKE` pattern (`%` / `_` /
/// `\` are literals, never wildcards).
fn like_pattern(needle: &str) -> String {
    let mut out = String::with_capacity(needle.len() + 2);
    out.push('%');
    for ch in needle.chars() {
        if ch == '%' || ch == '_' || ch == '\\' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

/// One page of an org's products for the price-list matrix,
/// ordered by SKU, plus the total matching row count (before
/// paging). Server-side paging keeps the matrix usable at catalog
/// scale (2,771+ products) instead of loading the whole catalog
/// into the browser. `page` is 1-based; `page_size` is clamped
/// to 1..=100 by the caller.
pub async fn list_products_page(
    pool: &AnyPool,
    org_id: Uuid,
    filter: &ProductPageFilter,
    page: i64,
    page_size: i64,
) -> Result<(Vec<Product>, i64), DbError> {
    let q = filter
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(like_pattern);
    let category = filter
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let line_code = filter
        .line_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let manufacturer_code = filter
        .manufacturer_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    // One WHERE shape for both dialects: a NULL bind disables
    // that clause. `ESCAPE '\'` pairs with `like_pattern` so a
    // search for `100%` matches the literal text.
    const WHERE: &str = "WHERE org_id = $1 \
        AND ($2 IS NULL OR LOWER(sku) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(name) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(upc, '')) LIKE LOWER($2) ESCAPE '\\') \
        AND ($3 IS NULL OR category = $3) \
        AND ($4 IS NULL OR line_code = $4) \
        AND ($5 IS NULL OR manufacturer_code = $5)";
    let count_sql = format!("SELECT COUNT(*) AS n FROM products {WHERE}");
    let count_row = sqlx::query(&count_sql)
        .bind(uuid_str(org_id))
        .bind(q.clone())
        .bind(category)
        .bind(line_code)
        .bind(manufacturer_code)
        .fetch_one(pool)
        .await?;
    let total = i64_col(&count_row, "n")?;
    let offset = (page - 1).max(0) * page_size;
    let page_sql = format!("SELECT * FROM products {WHERE} ORDER BY sku ASC LIMIT $6 OFFSET $7");
    let rows = sqlx::query(&page_sql)
        .bind(uuid_str(org_id))
        .bind(q)
        .bind(category)
        .bind(line_code)
        .bind(manufacturer_code)
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    let products = rows
        .iter()
        .map(product_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((products, total))
}

// --- color catalog & colorants --------------------------------------------

pub async fn insert_color(pool: &AnyPool, color: &ColorCatalogEntry) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO color_catalog (id, org_id, manufacturer, color_code, color_name, collection, rgb_hex, recommended_base) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(uuid_str(color.id))
    .bind(uuid_str(color.org_id))
    .bind(&color.manufacturer)
    .bind(&color.color_code)
    .bind(&color.color_name)
    .bind(&color.collection)
    .bind(&color.rgb_hex)
    .bind(&color.recommended_base)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_color_by_code(
    pool: &AnyPool,
    org_id: Uuid,
    manufacturer: &str,
    color_code: &str,
) -> Result<ColorCatalogEntry, DbError> {
    let row = sqlx::query(
        "SELECT * FROM color_catalog WHERE org_id = $1 AND manufacturer = $2 AND color_code = $3",
    )
    .bind(uuid_str(org_id))
    .bind(manufacturer)
    .bind(color_code)
    .fetch_one(pool)
    .await
    .map_err(not_found(&format!("color {manufacturer} {color_code}")))?;
    color_from_row(&row)
}

pub async fn insert_colorant(pool: &AnyPool, colorant: &Colorant) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO colorants (id, org_id, system_name, code, name, cost_per_fl_oz, shots_per_fl_oz) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(uuid_str(colorant.id))
    .bind(uuid_str(colorant.org_id))
    .bind(&colorant.system_name)
    .bind(&colorant.code)
    .bind(&colorant.name)
    .bind(dec_str(colorant.cost_per_fl_oz))
    .bind(colorant.shots_per_fl_oz)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_colorants_for_system(
    pool: &AnyPool,
    org_id: Uuid,
    system_name: &str,
) -> Result<Vec<Colorant>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM colorants WHERE org_id = $1 AND system_name = $2 ORDER BY code ASC",
    )
    .bind(uuid_str(org_id))
    .bind(system_name)
    .fetch_all(pool)
    .await?;
    rows.iter().map(colorant_from_row).collect()
}

/// Every colorant for an org, ordered by system then code. Reports
/// and the edge tinter use this to resolve a colorant *code* (the
/// only thing a stored formula or a dispensed shot carries) to its
/// id, cost and shots-per-ounce without knowing the system name.
/// Codes are unique per (org, system), not per org: if two systems
/// share a code, callers take the first row in this order and should
/// prefer the system-scoped lookups above when the system is known.
pub async fn list_colorants_for_org(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<Vec<Colorant>, DbError> {
    let rows =
        sqlx::query("SELECT * FROM colorants WHERE org_id = $1 ORDER BY system_name ASC, code ASC")
            .bind(uuid_str(org_id))
            .fetch_all(pool)
            .await?;
    rows.iter().map(colorant_from_row).collect()
}

// --- tint formulas ---------------------------------------------------------

pub async fn insert_tint_formula(pool: &AnyPool, formula: &TintFormula) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO tint_formulas (id, org_id, store_id, customer_id, job_id, color_id, color_code_snapshot, color_name_snapshot, base_product_id, container_volume_ml, sheen, room_or_usage, is_custom_match, colorants_json, total_tint_cost, tint_surcharge, dispenser_name, external_formula_ref, tint_system, shots_per_fl_oz, dispensed_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21)",
    )
    .bind(uuid_str(formula.id))
    .bind(uuid_str(formula.org_id))
    .bind(uuid_str(formula.store_id))
    .bind(opt_uuid_str(formula.customer_id))
    .bind(opt_uuid_str(formula.job_id))
    .bind(opt_uuid_str(formula.color_id))
    .bind(&formula.color_code_snapshot)
    .bind(&formula.color_name_snapshot)
    .bind(uuid_str(formula.base_product_id))
    .bind(formula.container_volume_ml)
    .bind(&formula.sheen)
    .bind(&formula.room_or_usage)
    .bind(formula.is_custom_match)
    .bind(formula.colorants_json.to_string())
    .bind(dec_str(formula.total_tint_cost))
    .bind(dec_str(formula.tint_surcharge))
    .bind(&formula.dispenser_name)
    .bind(&formula.external_formula_ref)
    .bind(&formula.tint_system)
    .bind(formula.shots_per_fl_oz)
    .bind(dt_str(formula.dispensed_at))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_tint_formulas_for_customer(
    pool: &AnyPool,
    customer_id: Uuid,
) -> Result<Vec<TintFormula>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM tint_formulas WHERE customer_id = $1 ORDER BY dispensed_at DESC",
    )
    .bind(uuid_str(customer_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(tint_formula_from_row).collect()
}

/// Every stored formula for a store, newest first — the raw material
/// for formula-usage reporting (tracking only: formulas as recorded,
/// never a dispense/machine record). Windowed callers use
/// [`list_tint_formulas_for_store_range`] instead (audit P2).
pub async fn list_tint_formulas_for_store(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Vec<TintFormula>, DbError> {
    list_tint_formulas_for_store_range(pool, store_id, None, None).await
}

/// Stored formulas for a store dispensed in `[from, to)`
/// (either bound optional), newest first (audit P2).
/// Timestamps are RFC 3339 UTC text, so the text range is
/// the time range.
pub async fn list_tint_formulas_for_store_range(
    pool: &AnyPool,
    store_id: Uuid,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
) -> Result<Vec<TintFormula>, DbError> {
    let mut sql = String::from("SELECT * FROM tint_formulas WHERE store_id = $1");
    let mut binds: Vec<String> = vec![uuid_str(store_id)];
    if let Some(from) = from {
        binds.push(dt_str(from));
        sql.push_str(&format!(" AND dispensed_at >= ${}", binds.len()));
    }
    if let Some(to) = to {
        binds.push(dt_str(to));
        sql.push_str(&format!(" AND dispensed_at < ${}", binds.len()));
    }
    sql.push_str(" ORDER BY dispensed_at DESC");
    let mut query = sqlx::query(&sql);
    for bind in binds {
        query = query.bind(bind);
    }
    let rows = query.fetch_all(pool).await?;
    rows.iter().map(tint_formula_from_row).collect()
}
