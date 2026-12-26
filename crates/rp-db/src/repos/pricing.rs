use std::str::FromStr;

use rust_decimal::Decimal;
use sqlx::AnyPool;
use sqlx::any::AnyRow;
use uuid::Uuid;

use super::{
    dec_col, dec_str, i32_col, not_found, opt_dec_col, opt_dec_str, opt_dt_col, opt_dt_str,
    opt_uuid_col, opt_uuid_str, text_col, uuid_col, uuid_str,
};
use crate::error::DbError;
use crate::models::{PriceLevel, PricingRuleRow};

fn pricing_rule_from_row(row: &AnyRow) -> Result<PricingRuleRow, DbError> {
    Ok(PricingRuleRow {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        priority: i32_col(row, "priority")?,
        customer_id: opt_uuid_col(row, "customer_id")?,
        job_id: opt_uuid_col(row, "job_id")?,
        price_level_id: opt_uuid_col(row, "price_level_id")?,
        product_id: opt_uuid_col(row, "product_id")?,
        product_line_id: opt_uuid_col(row, "product_line_id")?,
        class_id: opt_uuid_col(row, "class_id")?,
        department_id: opt_uuid_col(row, "department_id")?,
        vendor_id: opt_uuid_col(row, "vendor_id")?,
        min_qty: dec_col(row, "min_qty")?,
        calc_method: text_col(row, "calc_method")?,
        calc_value: dec_col(row, "calc_value")?,
        min_margin_floor: opt_dec_col(row, "min_margin_floor")?,
        effective_from: opt_dt_col(row, "effective_from")?,
        effective_to: opt_dt_col(row, "effective_to")?,
    })
}

// --- price levels -----------------------------------------------------------
/// Fixed UUIDv7 ids for the four seeded price levels
/// (`price_levels`, migration `0014_counter_ui`). Deterministic so
/// the counter UI, tests and any synced copy agree on which level
/// "Gold" is without a lookup by code. The timestamp half is
/// 2026-11-27T00:00:00Z (the day the levels were introduced);
/// the last 12 hex digits are the level number (1–4).
pub const PRICE_LEVEL_RETAIL_ID: Uuid = Uuid::from_u128(0x01a21a4d_4000_7000_8000_000000000001);
pub const PRICE_LEVEL_GOLD_ID: Uuid = Uuid::from_u128(0x01a21a4d_4000_7000_8000_000000000002);
pub const PRICE_LEVEL_WS_ID: Uuid = Uuid::from_u128(0x01a21a4d_4000_7000_8000_000000000003);
pub const PRICE_LEVEL_PLATINUM_ID: Uuid = Uuid::from_u128(0x01a21a4d_4000_7000_8000_000000000004);

fn price_level_from_row(row: &AnyRow) -> Result<PriceLevel, DbError> {
    Ok(PriceLevel {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        code: text_col(row, "code")?,
        name: text_col(row, "name")?,
        discount_pct: dec_col(row, "discount_pct")?,
    })
}

/// Insert a price level, ignoring the insert when the id already
/// exists (the seed below is idempotent).
pub async fn insert_price_level(pool: &AnyPool, level: &PriceLevel) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO price_levels (id, org_id, code, name, discount_pct) VALUES ($1, $2, $3, $4, $5) ON CONFLICT(id) DO NOTHING",
    )
    .bind(uuid_str(level.id))
    .bind(uuid_str(level.org_id))
    .bind(&level.code)
    .bind(&level.name)
    .bind(dec_str(level.discount_pct))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_price_levels(pool: &AnyPool, org_id: Uuid) -> Result<Vec<PriceLevel>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM price_levels WHERE org_id = $1 ORDER BY discount_pct ASC, code ASC",
    )
    .bind(uuid_str(org_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(price_level_from_row).collect()
}

pub async fn get_price_level(pool: &AnyPool, id: Uuid) -> Result<PriceLevel, DbError> {
    let row = sqlx::query("SELECT * FROM price_levels WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("price level {id}")))?;
    price_level_from_row(&row)
}

/// Update a price level's discount fraction (`0.20` = 20% off list)
/// when the row belongs to `org_id`. Returns the updated row, or
/// `None` when the id is unknown or belongs to another org. The
/// edge validates the range before calling this.
///
/// Slice 22 catch: checkout pricing evaluates the level's
/// unscoped matrix rule (`pct_off_list`, percent points), not
/// this fraction — updating the fraction alone would make the
/// Settings edit a display-only fake. So the same transaction
/// syncs every unscoped rule for the level to the new percent
/// (scoped product/customer/job rules keep overriding), and
/// creates the canonical seeded-shape rule when none exists
/// and the discount is above zero (e.g. Retail gaining one).
pub async fn update_price_level_discount_pct(
    pool: &AnyPool,
    org_id: Uuid,
    id: Uuid,
    discount_pct: Decimal,
) -> Result<Option<PriceLevel>, DbError> {
    let mut tx = pool.begin().await?;
    let result =
        sqlx::query("UPDATE price_levels SET discount_pct = $1 WHERE id = $2 AND org_id = $3")
            .bind(dec_str(discount_pct))
            .bind(uuid_str(id))
            .bind(uuid_str(org_id))
            .execute(&mut *tx)
            .await?;
    if result.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(None);
    }
    let rule_pct = discount_pct * Decimal::from(100);
    let synced = sqlx::query(
        "UPDATE pricing_rules SET calc_method = 'pct_off_list', calc_value = $1 \
         WHERE org_id = $2 AND price_level_id = $3 \
         AND customer_id IS NULL AND job_id IS NULL AND product_id IS NULL \
         AND product_line_id IS NULL AND class_id IS NULL \
         AND department_id IS NULL AND vendor_id IS NULL",
    )
    .bind(dec_str(rule_pct))
    .bind(uuid_str(org_id))
    .bind(uuid_str(id))
    .execute(&mut *tx)
    .await?;
    if synced.rows_affected() == 0 && discount_pct > Decimal::ZERO {
        sqlx::query(
            "INSERT INTO pricing_rules (id, org_id, priority, customer_id, job_id, \
             price_level_id, product_id, product_line_id, class_id, department_id, \
             vendor_id, min_qty, calc_method, calc_value, min_margin_floor, \
             effective_from, effective_to) \
             VALUES ($1, $2, 100, NULL, NULL, $3, NULL, NULL, NULL, NULL, NULL, \
             '1', 'pct_off_list', $4, NULL, NULL, NULL)",
        )
        .bind(uuid_str(Uuid::now_v7()))
        .bind(uuid_str(org_id))
        .bind(uuid_str(id))
        .bind(dec_str(rule_pct))
        .execute(&mut *tx)
        .await?;
    }
    let row = sqlx::query("SELECT * FROM price_levels WHERE id = $1 AND org_id = $2")
        .bind(uuid_str(id))
        .bind(uuid_str(org_id))
        .fetch_one(&mut *tx)
        .await?;
    let level = price_level_from_row(&row)?;
    tx.commit().await?;
    Ok(Some(level))
}

/// Seed the four price levels (fixed ids above) plus the matching
/// matrix rules, idempotently — safe to run on every
/// [`crate::migrate`] / edge open. `discount_pct` is a fraction
/// (Gold `0.20`); the rule stores the same discount as percent
/// points (`20`) because `rp-domain::pricing::CalcMethod::PctOffList`
/// takes percent. Retail needs no rule (list price is the fallback).
/// A rule is seeded only when no rule exists yet for that level, so
/// an operator-edited rule is never overwritten.
pub async fn ensure_price_levels(pool: &AnyPool, org_id: Uuid) -> Result<(), DbError> {
    let levels = [
        (
            PRICE_LEVEL_RETAIL_ID,
            "retail",
            "Retail",
            Decimal::ZERO,
            None,
        ),
        (
            PRICE_LEVEL_GOLD_ID,
            "gold",
            "Gold",
            Decimal::from_str("0.20").unwrap(),
            Some(Decimal::from(20)),
        ),
        (
            PRICE_LEVEL_WS_ID,
            "ws",
            "WS",
            Decimal::from_str("0.25").unwrap(),
            Some(Decimal::from(25)),
        ),
        (
            PRICE_LEVEL_PLATINUM_ID,
            "platinum",
            "Platinum",
            Decimal::from_str("0.30").unwrap(),
            Some(Decimal::from(30)),
        ),
    ];
    for (id, code, name, discount_pct, rule_pct) in levels {
        insert_price_level(
            pool,
            &PriceLevel {
                id,
                org_id,
                code: code.to_string(),
                name: name.to_string(),
                discount_pct,
            },
        )
        .await?;
        if let Some(rule_pct) = rule_pct {
            let existing = list_pricing_rules(pool, org_id).await?;
            if existing.iter().any(|rule| rule.price_level_id == Some(id)) {
                continue;
            }
            insert_pricing_rule(
                pool,
                &PricingRuleRow {
                    id: Uuid::now_v7(),
                    org_id,
                    priority: 100,
                    customer_id: None,
                    job_id: None,
                    price_level_id: Some(id),
                    product_id: None,
                    product_line_id: None,
                    class_id: None,
                    department_id: None,
                    vendor_id: None,
                    min_qty: Decimal::ONE,
                    calc_method: "pct_off_list".to_string(),
                    calc_value: rule_pct,
                    min_margin_floor: None,
                    effective_from: None,
                    effective_to: None,
                },
            )
            .await?;
        }
    }
    Ok(())
}

// --- pricing rules ----------------------------------------------------------

pub async fn insert_pricing_rule(pool: &AnyPool, rule: &PricingRuleRow) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO pricing_rules (id, org_id, priority, customer_id, job_id, price_level_id, product_id, product_line_id, class_id, department_id, vendor_id, min_qty, calc_method, calc_value, min_margin_floor, effective_from, effective_to) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)",
    )
    .bind(uuid_str(rule.id))
    .bind(uuid_str(rule.org_id))
    .bind(rule.priority)
    .bind(opt_uuid_str(rule.customer_id))
    .bind(opt_uuid_str(rule.job_id))
    .bind(opt_uuid_str(rule.price_level_id))
    .bind(opt_uuid_str(rule.product_id))
    .bind(opt_uuid_str(rule.product_line_id))
    .bind(opt_uuid_str(rule.class_id))
    .bind(opt_uuid_str(rule.department_id))
    .bind(opt_uuid_str(rule.vendor_id))
    .bind(dec_str(rule.min_qty))
    .bind(&rule.calc_method)
    .bind(dec_str(rule.calc_value))
    .bind(opt_dec_str(rule.min_margin_floor))
    .bind(opt_dt_str(rule.effective_from))
    .bind(opt_dt_str(rule.effective_to))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_pricing_rules(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<Vec<PricingRuleRow>, DbError> {
    let rows = sqlx::query("SELECT * FROM pricing_rules WHERE org_id = $1 ORDER BY priority ASC")
        .bind(uuid_str(org_id))
        .fetch_all(pool)
        .await?;
    rows.iter().map(pricing_rule_from_row).collect()
}

pub async fn get_pricing_rule(pool: &AnyPool, id: Uuid) -> Result<PricingRuleRow, DbError> {
    let row = sqlx::query("SELECT * FROM pricing_rules WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("pricing rule {id}")))?;
    pricing_rule_from_row(&row)
}

/// Update a rule's calculation (method / value / margin floor) in
/// place. Dimensions, priority and validity window are not editable
/// through the bulk pricing editor — they are set at rule creation.
/// The caller validates the new calculation (including the
/// min-margin guardrail) before calling this.
///
/// Slice 23 made a price-level edit sync the level's unscoped
/// `pct_off_list` matrix rule. The reverse direction lives here: when
/// the edited rule is that level's unscoped `pct_off_list` rule, the
/// level's stored discount fraction is updated in the same
/// transaction (`pct / 100`), so Settings cannot show a stale
/// percentage. Scoped overrides (customer/job/product/line/class/
/// department/vendor) and non-percent rules never touch the level
/// fraction.
pub async fn update_pricing_rule(pool: &AnyPool, rule: &PricingRuleRow) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE pricing_rules SET calc_method = $1, calc_value = $2, min_margin_floor = $3 WHERE id = $4",
    )
    .bind(&rule.calc_method)
    .bind(dec_str(rule.calc_value))
    .bind(opt_dec_str(rule.min_margin_floor))
    .bind(uuid_str(rule.id))
    .execute(&mut *tx)
    .await?;

    let unscoped = rule.customer_id.is_none()
        && rule.job_id.is_none()
        && rule.product_id.is_none()
        && rule.product_line_id.is_none()
        && rule.class_id.is_none()
        && rule.department_id.is_none()
        && rule.vendor_id.is_none();
    if unscoped
        && rule.calc_method == "pct_off_list"
        && let Some(level_id) = rule.price_level_id
    {
        let fraction = rule.calc_value / Decimal::from(100);
        sqlx::query("UPDATE price_levels SET discount_pct = $1 WHERE id = $2 AND org_id = $3")
            .bind(dec_str(fraction))
            .bind(uuid_str(level_id))
            .bind(uuid_str(rule.org_id))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}
