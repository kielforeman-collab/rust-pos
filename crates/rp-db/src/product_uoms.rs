//! Alternate units of measure per product (slice 27).
//!
//! `product_uoms` has existed since migration `0001` (factor to
//! base units, sellable/purchasable flags); migration `0049` adds
//! the optional explicit `list_price` per alternate unit. This
//! module is the first real repository over the table: pricing,
//! checkout stock posting and the item-record editor all read it.
//!
//! Rules (exact Decimal everywhere, never binary float):
//! * `to_base_factor` > 0, scale at most 6 (domain-validated);
//!   selling qty alternate units moves qty * factor BASE units
//!   out of stock, exact and unrounded.
//! * `list_price` NULL derives base list * factor at scale 4
//!   (round-half-away-from-zero); a set value is the price for
//!   ONE alternate unit.
//! * Codes normalize to trimmed lowercase and may not equal the
//!   product's base UOM.
//! * Every read/write is org-scoped through the product row: a
//!   product (or UOM row) from another org is `NotFound`, never
//!   a cross-org leak or update.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::AnyPool;
use sqlx::any::AnyRow;
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// One `product_uoms` row. Decimal fields serialize as exact
/// strings (rust_decimal serde), matching the rest of the API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProductUom {
    pub id: Uuid,
    pub product_id: Uuid,
    pub uom_code: String,
    pub to_base_factor: Decimal,
    /// Explicit price per alternate unit; `None` = derived
    /// (base list * factor, scale 4).
    pub list_price: Option<Decimal>,
    pub is_sellable: bool,
    pub is_purchasable: bool,
    pub default_waste_pct: Option<Decimal>,
}

/// Create/update payload for one alternate UOM, keyed by
/// (product, normalized code) — saving an existing code edits
/// that row in place (same id).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpsertProductUom {
    pub uom_code: String,
    pub to_base_factor: Decimal,
    #[serde(default)]
    pub list_price: Option<Decimal>,
    #[serde(default = "default_true")]
    pub is_sellable: bool,
    #[serde(default)]
    pub is_purchasable: bool,
    #[serde(default)]
    pub default_waste_pct: Option<Decimal>,
}

fn default_true() -> bool {
    true
}

fn uom_from_row(row: &AnyRow) -> Result<ProductUom, DbError> {
    Ok(ProductUom {
        id: uuid_col(row, "id")?,
        product_id: uuid_col(row, "product_id")?,
        uom_code: text_col(row, "uom_code")?,
        to_base_factor: dec_col(row, "to_base_factor")?,
        list_price: opt_dec_col(row, "list_price")?,
        is_sellable: bool_col(row, "is_sellable")?,
        is_purchasable: bool_col(row, "is_purchasable")?,
        default_waste_pct: opt_dec_col(row, "default_waste_pct")?,
    })
}

const UOM_COLS: &str = "pu.id, pu.product_id, pu.uom_code, pu.to_base_factor, \
     pu.list_price, pu.is_sellable, pu.is_purchasable, pu.default_waste_pct";

/// Normalize + validate a UOM code against the product's base.
pub fn normalize_uom_code(code: &str, base_uom: &str) -> Result<String, DbError> {
    let code = code.trim().to_ascii_lowercase();
    if code.is_empty() || code.chars().count() > 16 {
        return Err(DbError::InvalidData(
            "uom_code is required (max 16 characters)".to_string(),
        ));
    }
    if code.eq_ignore_ascii_case(base_uom.trim()) {
        return Err(DbError::InvalidData(format!(
            "uom_code '{code}' is already the product base UOM"
        )));
    }
    Ok(code)
}

async fn product_base_uom(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
) -> Result<String, DbError> {
    let row = sqlx::query("SELECT base_uom FROM products WHERE id = $1 AND org_id = $2")
        .bind(uuid_str(product_id))
        .bind(uuid_str(org_id))
        .fetch_optional(pool)
        .await?;
    match row {
        Some(row) => text_col(&row, "base_uom"),
        None => Err(DbError::NotFound(format!("product {product_id}"))),
    }
}

/// All alternate UOMs for a product in this org, code order.
/// Unknown / other-org product is `NotFound`.
pub async fn list_product_uoms(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
) -> Result<Vec<ProductUom>, DbError> {
    product_base_uom(pool, org_id, product_id).await?;
    let rows = sqlx::query(&format!(
        "SELECT {UOM_COLS} FROM product_uoms pu \
         JOIN products p ON p.id = pu.product_id \
         WHERE pu.product_id = $1 AND p.org_id = $2 \
         ORDER BY pu.uom_code ASC"
    ))
    .bind(uuid_str(product_id))
    .bind(uuid_str(org_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(uom_from_row).collect()
}

/// One alternate UOM by code (case-insensitive), org-scoped.
/// `sellable_only` for the sale path; returns/restock look up
/// any row (a UOM made non-sellable after the sale must still
/// restock exactly). `None` = no such row.
pub async fn get_product_uom(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
    uom_code: &str,
    sellable_only: bool,
) -> Result<Option<ProductUom>, DbError> {
    let rows = sqlx::query(&format!(
        "SELECT {UOM_COLS} FROM product_uoms pu \
         JOIN products p ON p.id = pu.product_id \
         WHERE pu.product_id = $1 AND p.org_id = $2 \
           AND lower(pu.uom_code) = lower($3)"
    ))
    .bind(uuid_str(product_id))
    .bind(uuid_str(org_id))
    .bind(uom_code.trim())
    .fetch_all(pool)
    .await?;
    let found = rows
        .iter()
        .map(uom_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(found.into_iter().find(|u| !sellable_only || u.is_sellable))
}

/// Create or update one alternate UOM. Validates factor/price
/// through the domain rules; returns the stored row.
pub async fn upsert_product_uom(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
    input: &UpsertProductUom,
) -> Result<ProductUom, DbError> {
    let base_uom = product_base_uom(pool, org_id, product_id).await?;
    let code = normalize_uom_code(&input.uom_code, &base_uom)?;
    rp_domain::uom::validate_factor(input.to_base_factor)
        .map_err(|e| DbError::InvalidData(e.to_string()))?;
    if let Some(price) = input.list_price {
        if price < Decimal::ZERO || price.scale() > 4 {
            return Err(DbError::InvalidData(format!(
                "list_price must be >= 0 with at most 4 decimal places: {price}"
            )));
        }
    }
    if let Some(waste) = input.default_waste_pct
        && (waste < Decimal::ZERO || waste > Decimal::from(100))
    {
        return Err(DbError::InvalidData(format!(
            "default_waste_pct must be in [0, 100]: {waste}"
        )));
    }
    let existing = get_product_uom(pool, org_id, product_id, &code, false).await?;
    let id = existing.map(|u| u.id).unwrap_or_else(Uuid::now_v7);
    // One SQL text both dialects: delete-then-insert inside the
    // caller's pool (no ON CONFLICT dialect split needed; the
    // UNIQUE(product_id, uom_code) constraint still guards).
    sqlx::query("DELETE FROM product_uoms WHERE id = $1")
        .bind(uuid_str(id))
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO product_uoms \
         (id, product_id, uom_code, to_base_factor, list_price, \
          is_sellable, is_purchasable, default_waste_pct) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(uuid_str(id))
    .bind(uuid_str(product_id))
    .bind(&code)
    .bind(dec_str(input.to_base_factor.normalize()))
    .bind(opt_dec_str(input.list_price.map(|p| {
        let mut p = p;
        p.rescale(4);
        p
    })))
    .bind(input.is_sellable)
    .bind(input.is_purchasable)
    .bind(opt_dec_str(input.default_waste_pct))
    .execute(pool)
    .await?;
    get_product_uom(pool, org_id, product_id, &code, false)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("product_uom {code}")))
}

/// Delete one alternate UOM by id, org-scoped. Returns the
/// deleted row (for the audit before-image).
pub async fn delete_product_uom(
    pool: &AnyPool,
    org_id: Uuid,
    product_id: Uuid,
    uom_id: Uuid,
) -> Result<ProductUom, DbError> {
    product_base_uom(pool, org_id, product_id).await?;
    let rows = sqlx::query(&format!(
        "SELECT {UOM_COLS} FROM product_uoms pu \
         JOIN products p ON p.id = pu.product_id \
         WHERE pu.id = $1 AND pu.product_id = $2 AND p.org_id = $3"
    ))
    .bind(uuid_str(uom_id))
    .bind(uuid_str(product_id))
    .bind(uuid_str(org_id))
    .fetch_all(pool)
    .await?;
    let row = rows
        .first()
        .map(uom_from_row)
        .transpose()?
        .ok_or_else(|| DbError::NotFound(format!("product_uom {uom_id}")))?;
    sqlx::query("DELETE FROM product_uoms WHERE id = $1")
        .bind(uuid_str(uom_id))
        .execute(pool)
        .await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    async fn seeded() -> (AnyPool, Uuid, Uuid, Uuid) {
        crate::install_drivers();
        let pool = crate::connect("sqlite::memory:").await.unwrap();
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        let org = Uuid::now_v7();
        let other_org = Uuid::now_v7();
        let product = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO products (id, org_id, sku, name, department_id, \
             product_type, base_uom, list_price, standard_cost, avg_cost, \
             tax_class_id, is_active) VALUES ($1,$2,'EA-1','Each item',$3,\
             'service','ea','10.0000','6.0000','6.0000',$4,1)",
        )
        .bind(uuid_str(product))
        .bind(uuid_str(org))
        .bind(uuid_str(Uuid::now_v7()))
        .bind(uuid_str(Uuid::now_v7()))
        .execute(&pool)
        .await
        .unwrap();
        (pool, org, other_org, product)
    }

    #[tokio::test]
    async fn alternate_uom_crud_org_scoped_exact() {
        let (pool, org, other_org, product) = seeded().await;
        let case = upsert_product_uom(
            &pool,
            org,
            product,
            &UpsertProductUom {
                uom_code: " Case ".into(),
                to_base_factor: d("12"),
                list_price: None,
                is_sellable: true,
                is_purchasable: true,
                default_waste_pct: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(case.uom_code, "case");
        assert_eq!(case.to_base_factor, d("12"));
        assert_eq!(case.list_price, None);
        // Update in place: same id, override price stored scale 4.
        let updated = upsert_product_uom(
            &pool,
            org,
            product,
            &UpsertProductUom {
                uom_code: "case".into(),
                to_base_factor: d("12"),
                list_price: Some(d("110")),
                is_sellable: true,
                is_purchasable: false,
                default_waste_pct: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(updated.id, case.id);
        assert_eq!(updated.list_price, Some(d("110.0000")));
        assert_eq!(
            list_product_uoms(&pool, org, product).await.unwrap().len(),
            1
        );
        // Cross-org: list/upsert/delete all NotFound.
        assert!(list_product_uoms(&pool, other_org, product).await.is_err());
        assert!(
            upsert_product_uom(
                &pool,
                other_org,
                product,
                &UpsertProductUom {
                    uom_code: "pack".into(),
                    to_base_factor: d("6"),
                    list_price: None,
                    is_sellable: true,
                    is_purchasable: false,
                    default_waste_pct: None,
                },
            )
            .await
            .is_err()
        );
        assert!(
            delete_product_uom(&pool, other_org, product, case.id)
                .await
                .is_err()
        );
        // Base code + bad factor refused.
        assert!(
            upsert_product_uom(
                &pool,
                org,
                product,
                &UpsertProductUom {
                    uom_code: "ea".into(),
                    to_base_factor: d("1"),
                    list_price: None,
                    is_sellable: true,
                    is_purchasable: false,
                    default_waste_pct: None,
                },
            )
            .await
            .is_err()
        );
        assert!(
            upsert_product_uom(
                &pool,
                org,
                product,
                &UpsertProductUom {
                    uom_code: "pack".into(),
                    to_base_factor: d("0"),
                    list_price: None,
                    is_sellable: true,
                    is_purchasable: false,
                    default_waste_pct: None,
                },
            )
            .await
            .is_err()
        );
        // Sellable filter + delete.
        let pack = upsert_product_uom(
            &pool,
            org,
            product,
            &UpsertProductUom {
                uom_code: "pack".into(),
                to_base_factor: d("6"),
                list_price: None,
                is_sellable: false,
                is_purchasable: true,
                default_waste_pct: None,
            },
        )
        .await
        .unwrap();
        assert!(
            get_product_uom(&pool, org, product, "pack", true)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            get_product_uom(&pool, org, product, "PACK", false)
                .await
                .unwrap()
                .is_some()
        );
        delete_product_uom(&pool, org, product, pack.id)
            .await
            .unwrap();
        assert_eq!(
            list_product_uoms(&pool, org, product).await.unwrap().len(),
            1
        );
    }
}
