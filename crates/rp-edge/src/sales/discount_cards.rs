//! Discount / loyalty cards (Wave 8 #15; migration
//! `0037_discount_cards`).
//!
//! Management half over `rp-db::discount_cards`: list,
//! create, update/retire, plus the till lookup. The pricing
//! half is [`crate::pricing::price_lines`], which takes the
//! validated card as one more candidate —
//! `min(level, promo, card)`, never stacked, never raised,
//! and never a #18 price exception (card discounts are
//! non-manual; only a clerk's manual discount logs one).
//!
//! A presented card is validated before pricing at preview,
//! checkout, quote and layaway: unknown, inactive, expired
//! or bound-to-another-customer cards are rejected with a
//! clear error, never silently ignored — the customer
//! handed over a card, so staff must hear why it did not
//! apply.

use chrono::{NaiveDate, Utc};
use rp_db::DiscountCard;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateDiscountCardRequest {
    /// Scanned/typed card number, unique per org
    /// (case-insensitive).
    pub number: String,
    /// Optional label, e.g. `Contractor loyalty`.
    #[serde(default)]
    pub name: Option<String>,
    /// Percent off the entered unit price (10 = 10% off),
    /// `0 < discount_pct <= 100`.
    pub discount_pct: Decimal,
    /// Bind the card to one customer; omitted/`null` =
    /// anyone presenting it may use it.
    #[serde(default)]
    pub customer_id: Option<Uuid>,
    /// `None` / omitted = card does not expire.
    #[serde(default)]
    pub expires_on: Option<NaiveDate>,
}

/// Partial update: absent fields are left alone; explicit
/// `null` clears `name` / `customer_id` / `expires_on`.
/// Retiring is `active: false`; there is no delete.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateDiscountCardRequest {
    #[serde(default)]
    pub number: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub name: Option<Option<String>>,
    #[serde(default)]
    pub discount_pct: Option<Decimal>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub customer_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub expires_on: Option<Option<NaiveDate>>,
    #[serde(default)]
    pub active: Option<bool>,
}

/// Distinguish absent (`None` = leave) from explicit `null`
/// (`Some(None)` = clear), as in the tax-exempt groups.
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Longest card number the edge accepts. Scanned numbers
/// are short; the cap keeps a paste accident out of the
/// table.
pub const MAX_DISCOUNT_CARD_NUMBER_CHARS: usize = 64;

fn normalize_number(raw: &str) -> Result<String, EdgeError> {
    let number = raw.trim().to_string();
    if number.is_empty() {
        return Err(EdgeError::InvalidInput(
            "discount card number must not be blank".to_string(),
        ));
    }
    if number.chars().count() > MAX_DISCOUNT_CARD_NUMBER_CHARS {
        return Err(EdgeError::InvalidInput(format!(
            "discount card number must be at most {MAX_DISCOUNT_CARD_NUMBER_CHARS} characters"
        )));
    }
    Ok(number)
}

fn normalize_name(raw: Option<String>) -> Option<String> {
    raw.map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

fn validate_pct(pct: Decimal) -> Result<(), EdgeError> {
    if pct <= Decimal::ZERO || pct > Decimal::from(100) {
        return Err(EdgeError::InvalidInput(format!(
            "discount_pct must be greater than 0 and at most 100, got {pct}"
        )));
    }
    Ok(())
}

impl Edge {
    /// Cards for this org, number order. `include_inactive`
    /// also lists retired cards (management screen). The
    /// till has no pick list — it looks a card up by exact
    /// number ([`Edge::lookup_discount_card`]).
    pub async fn list_discount_cards(
        &self,
        include_inactive: bool,
    ) -> Result<Vec<DiscountCard>, EdgeError> {
        Ok(rp_db::list_discount_cards(self.pool(), self.config().org_id, include_inactive).await?)
    }

    async fn validate_discount_card(&self, card: &DiscountCard) -> Result<(), EdgeError> {
        validate_pct(card.discount_pct)?;
        let existing = rp_db::list_discount_cards(self.pool(), self.config().org_id, true).await?;
        if existing
            .iter()
            .any(|c| c.id != card.id && c.number.eq_ignore_ascii_case(&card.number))
        {
            return Err(EdgeError::InvalidInput(format!(
                "discount card number {:?} already exists",
                card.number
            )));
        }
        if let Some(customer_id) = card.customer_id {
            let customer = rp_db::get_customer(self.pool(), customer_id)
                .await
                .map_err(|_| EdgeError::InvalidInput(format!("unknown customer {customer_id}")))?;
            if customer.org_id != self.config().org_id {
                return Err(EdgeError::InvalidInput(format!(
                    "unknown customer {customer_id}"
                )));
            }
        }
        Ok(())
    }

    pub async fn create_discount_card(
        &self,
        req: CreateDiscountCardRequest,
    ) -> Result<DiscountCard, EdgeError> {
        let card = DiscountCard {
            id: rp_domain::new_id(),
            org_id: self.config().org_id,
            number: normalize_number(&req.number)?,
            name: normalize_name(req.name),
            discount_pct: req.discount_pct,
            customer_id: req.customer_id,
            active: true,
            expires_on: req.expires_on,
            created_at: Utc::now(),
        };
        self.validate_discount_card(&card).await?;
        rp_db::insert_discount_card(self.pool(), &card).await?;
        Ok(card)
    }

    /// Update / retire a card in this org.
    pub async fn update_discount_card(
        &self,
        id: Uuid,
        req: UpdateDiscountCardRequest,
    ) -> Result<DiscountCard, EdgeError> {
        let mut card = rp_db::get_discount_card(self.pool(), id).await?;
        if card.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!("discount card {id} not found")));
        }
        if let Some(number) = &req.number {
            card.number = normalize_number(number)?;
        }
        if let Some(name) = req.name {
            card.name = normalize_name(name);
        }
        if let Some(pct) = req.discount_pct {
            card.discount_pct = pct;
        }
        if let Some(customer_id) = req.customer_id {
            card.customer_id = customer_id;
        }
        if let Some(expires_on) = req.expires_on {
            card.expires_on = expires_on;
        }
        if let Some(active) = req.active {
            card.active = active;
        }
        self.validate_discount_card(&card).await?;
        rp_db::update_discount_card(self.pool(), &card).await?;
        Ok(rp_db::get_discount_card(self.pool(), id).await?)
    }

    /// Validate a card presented at the till for a sale to
    /// `customer_id` (`None` = walk-in). Blank/absent number
    /// means no card was presented and prices without one;
    /// a presented number that is unknown, inactive, expired
    /// or bound to another customer is a clear error.
    pub async fn resolve_discount_card(
        &self,
        number: Option<&str>,
        customer_id: Option<Uuid>,
    ) -> Result<Option<DiscountCard>, EdgeError> {
        let Some(number) = number.map(str::trim).filter(|n| !n.is_empty()) else {
            return Ok(None);
        };
        let card = rp_db::get_discount_card_by_number(self.pool(), self.config().org_id, number)
            .await?
            .ok_or_else(|| EdgeError::InvalidInput(format!("unknown discount card {number}")))?;
        if !card.active {
            return Err(EdgeError::InvalidInput(format!(
                "discount card {} is inactive",
                card.number
            )));
        }
        if let Some(expires_on) = card.expires_on
            && expires_on < Utc::now().date_naive()
        {
            return Err(EdgeError::InvalidInput(format!(
                "discount card {} expired {expires_on}",
                card.number
            )));
        }
        if let Some(bound) = card.customer_id
            && customer_id != Some(bound)
        {
            return Err(EdgeError::InvalidInput(format!(
                "discount card {} belongs to another customer",
                card.number
            )));
        }
        Ok(Some(card))
    }

    /// Till scan/type lookup: same validation as pricing, so
    /// the clerk hears about a bad card when it is presented,
    /// not at tender time. `customer_id` is the sale's
    /// customer when one is picked (bound-card check).
    pub async fn lookup_discount_card(
        &self,
        number: &str,
        customer_id: Option<Uuid>,
    ) -> Result<DiscountCard, EdgeError> {
        self.resolve_discount_card(Some(number), customer_id)
            .await?
            .ok_or_else(|| {
                EdgeError::InvalidInput("discount card number must not be blank".to_string())
            })
    }
}
