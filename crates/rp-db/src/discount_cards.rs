//! Discount / loyalty cards (Wave 8 #15; migration
//! `0037_discount_cards`).
//!
//! A card scanned or typed at the till offers `discount_pct`
//! percent off each line's entered unit price. Pricing
//! semantics live in `rp-edge` `pricing::price_lines`: the
//! final unit price is `min(matrix/level price, promo
//! candidate, card candidate)` — never stacked, never raised
//! — and a card discount never writes a Wave 5 #18
//! price-exception row (non-manual). Validation (unknown /
//! inactive / expired / wrong-customer rejection) lives in
//! the edge service; this module is storage plus the
//! transaction snapshot columns the invoice names the card
//! from.
//!
//! Write functions are generic over any sqlx executor, like
//! `tax_exempt_groups.rs`. Read functions take `&AnyPool`.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// One discount / loyalty card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscountCard {
    pub id: Uuid,
    pub org_id: Uuid,
    /// Scanned/typed card number, unique per org (lookup is
    /// case-insensitive; the edge rejects case-insensitive
    /// duplicates on write).
    pub number: String,
    /// Optional label shown with the number, e.g.
    /// `Contractor loyalty`.
    pub name: Option<String>,
    /// Percent off the entered unit price (10 = 10% off),
    /// `0 < discount_pct <= 100` (edge-validated).
    pub discount_pct: Decimal,
    /// Bound customer; `None` = anyone presenting the card
    /// may use it. A bound card is rejected for any other
    /// customer and for walk-ins.
    pub customer_id: Option<Uuid>,
    /// Retired cards are rejected at the till; the row stays
    /// so invoice snapshots remain readable (no delete).
    pub active: bool,
    /// Expiry date; `None` = does not expire. Expiry on the
    /// sale date itself is still valid.
    pub expires_on: Option<NaiveDate>,
    pub created_at: DateTime<Utc>,
}

impl DiscountCard {
    /// Display label naming the card on the till, invoice and
    /// receipt, e.g. `Contractor loyalty (CARD-1, 10% off)`
    /// or `Discount card CARD-1 (10% off)` without a name.
    pub fn display_label(&self) -> String {
        discount_card_label(self.name.as_deref(), &self.number, self.discount_pct)
    }
}

/// [`DiscountCard::display_label`] from snapshot parts, so
/// the invoice renders the same label from the stored
/// transaction columns.
pub fn discount_card_label(name: Option<&str>, number: &str, discount_pct: Decimal) -> String {
    let pct = discount_pct.normalize();
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => format!("{name} ({number}, {pct}% off)"),
        None => format!("Discount card {number} ({pct}% off)"),
    }
}

/// The card snapshot stamped on a transaction (migration
/// `0037` side columns): the card that actually set at least
/// one line's price, as it was at sale time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransactionDiscountCard {
    pub discount_card_id: Option<Uuid>,
    pub number: String,
    pub name: Option<String>,
    pub discount_pct: Decimal,
}

fn card_from_row(row: &sqlx::any::AnyRow) -> Result<DiscountCard, DbError> {
    Ok(DiscountCard {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        number: text_col(row, "number")?,
        name: opt_text_col(row, "name")?,
        discount_pct: dec_col(row, "discount_pct")?,
        customer_id: opt_uuid_col(row, "customer_id")?,
        active: bool_col(row, "active")?,
        expires_on: opt_date_col(row, "expires_on")?,
        created_at: dt_col(row, "created_at")?,
    })
}

pub async fn insert_discount_card<'e, E>(executor: E, card: &DiscountCard) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO discount_cards (id, org_id, number, name, discount_pct, customer_id, active, expires_on, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(uuid_str(card.id))
    .bind(uuid_str(card.org_id))
    .bind(&card.number)
    .bind(&card.name)
    .bind(dec_str(card.discount_pct))
    .bind(opt_uuid_str(card.customer_id))
    .bind(card.active)
    .bind(opt_date_str(card.expires_on))
    .bind(dt_str(card.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_discount_card(pool: &AnyPool, id: Uuid) -> Result<DiscountCard, DbError> {
    let row = sqlx::query("SELECT * FROM discount_cards WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found("discount card"))?;
    card_from_row(&row)
}

/// Till lookup by scanned/typed number: trimmed and
/// case-insensitive, scoped to the org. `None` = unknown
/// number (the edge turns that into a clear till error).
pub async fn get_discount_card_by_number(
    pool: &AnyPool,
    org_id: Uuid,
    number: &str,
) -> Result<Option<DiscountCard>, DbError> {
    let row = sqlx::query(
        "SELECT * FROM discount_cards WHERE org_id = $1 AND UPPER(TRIM(number)) = UPPER(TRIM($2))",
    )
    .bind(uuid_str(org_id))
    .bind(number)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(card_from_row).transpose()
}

/// All cards for the org, number order. Retired rows are
/// included only when `include_inactive` (management
/// screen); there is deliberately no till pick list — the
/// till looks a card up by its exact number.
pub async fn list_discount_cards(
    pool: &AnyPool,
    org_id: Uuid,
    include_inactive: bool,
) -> Result<Vec<DiscountCard>, DbError> {
    let sql = if include_inactive {
        "SELECT * FROM discount_cards WHERE org_id = $1 ORDER BY number ASC"
    } else {
        "SELECT * FROM discount_cards WHERE org_id = $1 AND active = $2 ORDER BY number ASC"
    };
    let mut query = sqlx::query(sql).bind(uuid_str(org_id));
    if !include_inactive {
        query = query.bind(true);
    }
    let rows = query.fetch_all(pool).await?;
    rows.iter().map(card_from_row).collect()
}

/// Rewrite a card's editable fields (everything but `id`,
/// `org_id`, `created_at`). Retiring is `active = false`.
pub async fn update_discount_card<'e, E>(executor: E, card: &DiscountCard) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE discount_cards SET number = $1, name = $2, discount_pct = $3, customer_id = $4, active = $5, expires_on = $6 WHERE id = $7",
    )
    .bind(&card.number)
    .bind(&card.name)
    .bind(dec_str(card.discount_pct))
    .bind(opt_uuid_str(card.customer_id))
    .bind(card.active)
    .bind(opt_date_str(card.expires_on))
    .bind(uuid_str(card.id))
    .execute(executor)
    .await?;
    Ok(())
}

/// Stamp (or clear, with `None`) the discount-card snapshot
/// on a transaction, in the same DB transaction as the sale
/// / quote / layaway. Only a card that set at least one
/// line's price is stamped.
pub async fn set_transaction_discount_card_exec<'e, E>(
    executor: E,
    transaction_id: Uuid,
    card: Option<&DiscountCard>,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE transactions SET discount_card_id = $1, discount_card_number = $2, discount_card_name = $3, discount_card_pct = $4 WHERE id = $5",
    )
    .bind(opt_uuid_str(card.map(|c| c.id)))
    .bind(card.map(|c| c.number.clone()))
    .bind(card.and_then(|c| c.name.clone()))
    .bind(card.map(|c| dec_str(c.discount_pct)))
    .bind(uuid_str(transaction_id))
    .execute(executor)
    .await?;
    Ok(())
}

/// The discount-card snapshot on a transaction, when a card
/// set at least one line's price on it.
pub async fn get_transaction_discount_card(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<Option<TransactionDiscountCard>, DbError> {
    let row = sqlx::query(
        "SELECT discount_card_id, discount_card_number, discount_card_name, discount_card_pct FROM transactions WHERE id = $1",
    )
    .bind(uuid_str(transaction_id))
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let Some(number) = opt_text_col(&row, "discount_card_number")? else {
        return Ok(None);
    };
    Ok(Some(TransactionDiscountCard {
        discount_card_id: opt_uuid_col(&row, "discount_card_id")?,
        number,
        name: opt_text_col(&row, "discount_card_name")?,
        discount_pct: opt_dec_col(&row, "discount_card_pct")?.unwrap_or(Decimal::ZERO),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn label_names_the_card_with_and_without_a_name() {
        let pct = Decimal::from_str("10.0000").unwrap();
        assert_eq!(
            discount_card_label(Some("Contractor loyalty"), "CARD-1", pct),
            "Contractor loyalty (CARD-1, 10% off)"
        );
        assert_eq!(
            discount_card_label(None, "CARD-1", pct),
            "Discount card CARD-1 (10% off)"
        );
        assert_eq!(
            discount_card_label(Some("  "), "CARD-2", Decimal::from_str("12.5").unwrap()),
            "Discount card CARD-2 (12.5% off)"
        );
    }
}
