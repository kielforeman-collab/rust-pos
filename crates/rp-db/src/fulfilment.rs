//! Order fulfilment queue + ship-to addresses (Wave 7 #21 + #26;
//! migrations `0034_order_fulfilment_queue`,
//! `0035_ship_to_addresses`).
//!
//! These columns deliberately live beside the `Transaction` /
//! `Customer` models rather than inside them — the same pattern
//! as `return_reason_code_id` (migration `0033`): they are
//! order/delivery concerns, and folding them into the core row
//! models would churn every literal construction in the
//! workspace for fields most documents never carry.
//!
//! Queue membership (the #21 contract): a transaction is in the
//! open queue when it is a `sale` or `order`, not `voided`, its
//! `fulfillment_mode` is `will_call`, `delivery` or `pickup`
//! (portal BOPIS — will-call by another name), and its
//! `fulfilment_state` is `open`. Take-now / `counter` sales are
//! never queued, whatever their state. Existing rows default to
//! `required_by = NULL`, `fulfilment_state = 'open'`, so a
//! pre-0034 will-call/delivery order waits in the queue until
//! marked fulfilled; new take-now sales are stamped
//! `fulfilled` at checkout.
//!
//! Ordering: dated orders first, earliest `required_by` first —
//! so overdue, then due-today, then future — with undated
//! orders after all dated ones; ties break by `created_at`,
//! then id. Marking fulfilled flips only `fulfilment_state` /
//! `fulfilled_at`: totals, status, payments and AR never move.
//!
//! Ship-to (#26): the effective delivery destination is the
//! order's temporary ship-to, else the customer's saved
//! ship-to, else the billing address. Billing
//! (`customers.address_line1` …) is never rewritten by any of
//! this — invoices and AR keep using it.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// One ship-to (or billing) address block. Every field optional
/// on the wire; a block with no `address_line1` is not a usable
/// destination (see [`ShipToAddress::is_present`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShipToAddress {
    pub name: Option<String>,
    pub address_line1: Option<String>,
    pub address_line2: Option<String>,
    pub city: Option<String>,
    pub province: Option<String>,
    pub postal_code: Option<String>,
    pub phone: Option<String>,
    /// Delivery instructions ("leave at back door", gate code…).
    pub instructions: Option<String>,
}

fn clean(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

impl ShipToAddress {
    /// Trim every field, blank → `None`, postal code upper-cased
    /// (matching the billing-address convention).
    pub fn normalized(&self) -> Self {
        Self {
            name: clean(&self.name),
            address_line1: clean(&self.address_line1),
            address_line2: clean(&self.address_line2),
            city: clean(&self.city),
            province: clean(&self.province),
            postal_code: clean(&self.postal_code).map(|p| p.to_uppercase()),
            phone: clean(&self.phone),
            instructions: clean(&self.instructions),
        }
    }

    /// A usable destination needs a street line; a name or phone
    /// alone is not an address.
    pub fn is_present(&self) -> bool {
        clean(&self.address_line1).is_some()
    }

    /// True when every field is blank — the "clear it" shape.
    pub fn is_empty(&self) -> bool {
        self.normalized() == Self::default()
    }

    /// Printable lines, in order: name, street, suite,
    /// "City, Province Postal", phone, instructions.
    pub fn lines(&self) -> Vec<String> {
        let a = self.normalized();
        let mut lines = Vec::new();
        if let Some(name) = a.name {
            lines.push(name);
        }
        if let Some(line1) = a.address_line1 {
            lines.push(line1);
        }
        if let Some(line2) = a.address_line2 {
            lines.push(line2);
        }
        let city_line = match (a.city, a.province, a.postal_code) {
            (Some(city), Some(prov), Some(postal)) => Some(format!("{city}, {prov} {postal}")),
            (Some(city), Some(prov), None) => Some(format!("{city}, {prov}")),
            (Some(city), None, Some(postal)) => Some(format!("{city} {postal}")),
            (Some(city), None, None) => Some(city),
            (None, Some(prov), Some(postal)) => Some(format!("{prov} {postal}")),
            (None, _, Some(postal)) => Some(postal),
            _ => None,
        };
        if let Some(city_line) = city_line {
            lines.push(city_line);
        }
        if let Some(phone) = a.phone {
            lines.push(format!("Phone: {phone}"));
        }
        if let Some(instructions) = a.instructions {
            lines.push(format!("Note: {instructions}"));
        }
        lines
    }

    /// One-line destination for a map query: street, city,
    /// province, postal code (name/phone/instructions excluded —
    /// they only confuse a geocoder).
    pub fn map_query(&self) -> Option<String> {
        let a = self.normalized();
        let parts: Vec<String> = [a.address_line1, a.city, a.province, a.postal_code]
            .into_iter()
            .flatten()
            .collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(", "))
        }
    }

    /// External directions link-out (#26: no embedded maps SDK).
    /// A plain Google Maps directions URL the browser / phone
    /// opens; `None` when there is no street address to route to.
    pub fn directions_url(&self) -> Option<String> {
        let query = self.map_query()?;
        Some(format!(
            "https://www.google.com/maps/dir/?api=1&destination={}",
            percent_encode(&query)
        ))
    }
}

/// RFC 3986 percent-encoding for a query value (unreserved set
/// passes through, everything else `%XX`).
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn ship_to_from_row(
    row: &sqlx::any::AnyRow,
    prefix: &str,
) -> Result<Option<ShipToAddress>, DbError> {
    let get = |suffix: &str| opt_text_col(row, &format!("{prefix}{suffix}"));
    let address = ShipToAddress {
        name: get("name")?,
        address_line1: get("address_line1")?,
        address_line2: get("address_line2")?,
        city: get("city")?,
        province: get("province")?,
        postal_code: get("postal_code")?,
        phone: get("phone")?,
        instructions: get("instructions")?,
    }
    .normalized();
    Ok(address.is_present().then_some(address))
}

/// The fulfilment side-fields of one transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionFulfilment {
    pub required_by: Option<NaiveDate>,
    /// `open` | `fulfilled`.
    pub fulfilment_state: String,
    pub fulfilled_at: Option<DateTime<Utc>>,
    /// Temporary per-order ship-to, when one was entered.
    pub ship_to: Option<ShipToAddress>,
}

/// Stamp fulfilment + temp ship-to on a transaction inside the
/// caller's transaction (checkout writes it with the sale).
#[allow(clippy::too_many_arguments)]
pub async fn set_transaction_fulfilment_exec<'e, E>(
    executor: E,
    transaction_id: Uuid,
    required_by: Option<NaiveDate>,
    fulfilment_state: &str,
    fulfilled_at: Option<DateTime<Utc>>,
    ship_to: Option<&ShipToAddress>,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let ship = ship_to.map(|s| s.normalized()).unwrap_or_default();
    sqlx::query(
        "UPDATE transactions SET required_by = $1, fulfilment_state = $2, fulfilled_at = $3, \
         ship_to_name = $4, ship_to_address_line1 = $5, ship_to_address_line2 = $6, \
         ship_to_city = $7, ship_to_province = $8, ship_to_postal_code = $9, \
         ship_to_phone = $10, ship_to_instructions = $11 WHERE id = $12",
    )
    .bind(opt_date_str(required_by))
    .bind(fulfilment_state)
    .bind(opt_dt_str(fulfilled_at))
    .bind(&ship.name)
    .bind(&ship.address_line1)
    .bind(&ship.address_line2)
    .bind(&ship.city)
    .bind(&ship.province)
    .bind(&ship.postal_code)
    .bind(&ship.phone)
    .bind(&ship.instructions)
    .bind(uuid_str(transaction_id))
    .execute(executor)
    .await?;
    Ok(())
}

/// Change a transaction's stored `fulfillment_mode` (the
/// queue edit path; checkout sets it at insert).
pub async fn set_transaction_fulfillment_mode(
    pool: &AnyPool,
    transaction_id: Uuid,
    mode: &str,
) -> Result<(), DbError> {
    sqlx::query("UPDATE transactions SET fulfillment_mode = $1 WHERE id = $2")
        .bind(mode)
        .bind(uuid_str(transaction_id))
        .execute(pool)
        .await?;
    Ok(())
}

/// Read one transaction's fulfilment side-fields.
pub async fn get_transaction_fulfilment(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<TransactionFulfilment, DbError> {
    let row = sqlx::query(
        "SELECT required_by, fulfilment_state, fulfilled_at, ship_to_name, \
         ship_to_address_line1, ship_to_address_line2, ship_to_city, ship_to_province, \
         ship_to_postal_code, ship_to_phone, ship_to_instructions \
         FROM transactions WHERE id = $1",
    )
    .bind(uuid_str(transaction_id))
    .fetch_one(pool)
    .await
    .map_err(not_found("transaction"))?;
    Ok(TransactionFulfilment {
        required_by: opt_date_col(&row, "required_by")?,
        fulfilment_state: text_col(&row, "fulfilment_state")?,
        fulfilled_at: opt_dt_col(&row, "fulfilled_at")?,
        ship_to: ship_to_from_row(&row, "ship_to_")?,
    })
}

/// Mark one order fulfilled: flips state + timestamp only.
/// Returns rows updated (0 = unknown id, or already fulfilled —
/// the caller decides whether that is an error; the edge treats
/// a repeat mark as a no-op success after checking existence).
pub async fn mark_transaction_fulfilled(
    pool: &AnyPool,
    transaction_id: Uuid,
    fulfilled_at: DateTime<Utc>,
) -> Result<u64, DbError> {
    let result = sqlx::query(
        "UPDATE transactions SET fulfilment_state = 'fulfilled', fulfilled_at = $1 \
         WHERE id = $2 AND fulfilment_state = 'open'",
    )
    .bind(dt_str(fulfilled_at))
    .bind(uuid_str(transaction_id))
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// One open-queue row: the order header plus its effective
/// ship-to destination and where that destination came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FulfilmentQueueRow {
    pub transaction_id: Uuid,
    pub doc_number: String,
    pub doc_type: String,
    pub status: String,
    /// `will_call` | `delivery` | `pickup`.
    pub fulfillment_mode: String,
    pub required_by: Option<NaiveDate>,
    pub fulfilment_state: String,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub customer_account_number: Option<String>,
    pub job_name: Option<String>,
    pub po_number: Option<String>,
    pub grand_total: Decimal,
    pub deposit_paid: Decimal,
    pub created_at: DateTime<Utc>,
    /// Effective destination (temp → saved → billing), if any.
    pub ship_to: Option<ShipToAddress>,
    /// `temp` | `saved` | `billing` | `none`.
    pub ship_to_source: String,
    /// External directions link for `ship_to`, when routable.
    pub directions_url: Option<String>,
}

/// The open fulfilment queue for one store, in queue order
/// (see module docs). `today` is the caller's local date — the
/// ordering itself is date-relative only through
/// `required_by`, so `today` does not change the sort; it is
/// accepted so callers and tests pin the same "today" the UI
/// buckets by.
pub async fn list_fulfilment_queue(
    pool: &AnyPool,
    store_id: Uuid,
    _today: NaiveDate,
) -> Result<Vec<FulfilmentQueueRow>, DbError> {
    let rows = sqlx::query(
        "SELECT t.id, t.doc_number, t.doc_type, t.status, t.fulfillment_mode, \
            t.required_by, t.fulfilment_state, t.customer_id, t.job_name, t.po_number, \
            t.grand_total, t.deposit_paid, t.created_at, \
            t.ship_to_name, t.ship_to_address_line1, t.ship_to_address_line2, \
            t.ship_to_city, t.ship_to_province, t.ship_to_postal_code, \
            t.ship_to_phone, t.ship_to_instructions, \
            c.company_name AS customer_company_name, \
            c.first_name AS customer_first_name, \
            c.last_name AS customer_last_name, \
            c.account_number AS customer_account_number, \
            c.ship_to_name AS saved_name, \
            c.ship_to_address_line1 AS saved_address_line1, \
            c.ship_to_address_line2 AS saved_address_line2, \
            c.ship_to_city AS saved_city, \
            c.ship_to_province AS saved_province, \
            c.ship_to_postal_code AS saved_postal_code, \
            c.ship_to_phone AS saved_phone, \
            c.ship_to_instructions AS saved_instructions, \
            c.address_line1 AS billing_address_line1, \
            c.address_line2 AS billing_address_line2, \
            c.city AS billing_city, \
            c.province AS billing_province, \
            c.postal_code AS billing_postal_code \
         FROM transactions t \
         LEFT JOIN customers c ON c.id = t.customer_id \
         WHERE t.store_id = $1 \
           AND t.doc_type IN ('sale', 'order') \
           AND t.status != 'voided' \
           AND t.fulfillment_mode IN ('will_call', 'delivery', 'pickup') \
           AND t.fulfilment_state = 'open' \
         ORDER BY (t.required_by IS NULL) ASC, t.required_by ASC, \
                  t.created_at ASC, t.id ASC",
    )
    .bind(uuid_str(store_id))
    .fetch_all(pool)
    .await?;
    let mut queue = Vec::with_capacity(rows.len());
    for row in &rows {
        let company = opt_text_col(row, "customer_company_name")?;
        let person = format!(
            "{} {}",
            opt_text_col(row, "customer_first_name")?.unwrap_or_default(),
            opt_text_col(row, "customer_last_name")?.unwrap_or_default()
        );
        let person = person.trim().to_string();
        let customer_name = company
            .filter(|n| !n.trim().is_empty())
            .or_else(|| (!person.is_empty()).then_some(person));
        let temp = ship_to_from_row(row, "ship_to_")?;
        let saved = ship_to_from_row(row, "saved_")?;
        let billing = {
            let address = ShipToAddress {
                name: customer_name.clone(),
                address_line1: opt_text_col(row, "billing_address_line1")?,
                address_line2: opt_text_col(row, "billing_address_line2")?,
                city: opt_text_col(row, "billing_city")?,
                province: opt_text_col(row, "billing_province")?,
                postal_code: opt_text_col(row, "billing_postal_code")?,
                phone: None,
                instructions: None,
            }
            .normalized();
            address.is_present().then_some(address)
        };
        let (ship_to, ship_to_source) = if temp.is_some() {
            (temp, "temp")
        } else if saved.is_some() {
            (saved, "saved")
        } else if billing.is_some() {
            (billing, "billing")
        } else {
            (None, "none")
        };
        let directions_url = ship_to.as_ref().and_then(|s| s.directions_url());
        queue.push(FulfilmentQueueRow {
            transaction_id: uuid_col(row, "id")?,
            doc_number: text_col(row, "doc_number")?,
            doc_type: text_col(row, "doc_type")?,
            status: text_col(row, "status")?,
            fulfillment_mode: text_col(row, "fulfillment_mode")?,
            required_by: opt_date_col(row, "required_by")?,
            fulfilment_state: text_col(row, "fulfilment_state")?,
            customer_id: opt_uuid_col(row, "customer_id")?,
            customer_name,
            customer_account_number: opt_text_col(row, "customer_account_number")?,
            job_name: opt_text_col(row, "job_name")?,
            po_number: opt_text_col(row, "po_number")?,
            grand_total: dec_col(row, "grand_total")?,
            deposit_paid: dec_col(row, "deposit_paid")?,
            created_at: dt_col(row, "created_at")?,
            ship_to,
            ship_to_source: ship_to_source.to_string(),
            directions_url,
        });
    }
    Ok(queue)
}

/// A customer's saved ship-to, when one is set.
pub async fn get_customer_ship_to(
    pool: &AnyPool,
    customer_id: Uuid,
) -> Result<Option<ShipToAddress>, DbError> {
    let row = sqlx::query(
        "SELECT ship_to_name, ship_to_address_line1, ship_to_address_line2, \
         ship_to_city, ship_to_province, ship_to_postal_code, ship_to_phone, \
         ship_to_instructions FROM customers WHERE id = $1",
    )
    .bind(uuid_str(customer_id))
    .fetch_one(pool)
    .await
    .map_err(not_found("customer"))?;
    ship_to_from_row(&row, "ship_to_")
}

/// Replace (or clear, with `None` / an empty block) a customer's
/// saved ship-to. Billing columns are never touched.
pub async fn set_customer_ship_to<'e, E>(
    executor: E,
    customer_id: Uuid,
    ship_to: Option<&ShipToAddress>,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let ship = ship_to.map(|s| s.normalized()).unwrap_or_default();
    sqlx::query(
        "UPDATE customers SET ship_to_name = $1, ship_to_address_line1 = $2, \
         ship_to_address_line2 = $3, ship_to_city = $4, ship_to_province = $5, \
         ship_to_postal_code = $6, ship_to_phone = $7, ship_to_instructions = $8 \
         WHERE id = $9",
    )
    .bind(&ship.name)
    .bind(&ship.address_line1)
    .bind(&ship.address_line2)
    .bind(&ship.city)
    .bind(&ship.province)
    .bind(&ship.postal_code)
    .bind(&ship.phone)
    .bind(&ship.instructions)
    .bind(uuid_str(customer_id))
    .execute(executor)
    .await?;
    Ok(())
}

/// The effective ship-to destination for one transaction
/// (temp → saved → billing) plus its source tag — the packing
/// slip / delivery paperwork destination. `Ok((None, "none"))`
/// when the order has no customer and no temp address.
pub async fn effective_ship_to(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<(Option<ShipToAddress>, String), DbError> {
    let fulfilment = get_transaction_fulfilment(pool, transaction_id).await?;
    if let Some(temp) = fulfilment.ship_to {
        return Ok((Some(temp), "temp".to_string()));
    }
    let transaction = crate::get_transaction(pool, transaction_id).await?;
    let Some(customer_id) = transaction.customer_id else {
        return Ok((None, "none".to_string()));
    };
    if let Some(saved) = get_customer_ship_to(pool, customer_id).await? {
        return Ok((Some(saved), "saved".to_string()));
    }
    let customer = crate::ar::get_customer(pool, customer_id).await?;
    let billing = ShipToAddress {
        name: customer
            .company_name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .or_else(|| {
                let person = format!(
                    "{} {}",
                    customer.first_name.as_deref().unwrap_or_default(),
                    customer.last_name.as_deref().unwrap_or_default()
                );
                let person = person.trim().to_string();
                (!person.is_empty()).then_some(person)
            }),
        address_line1: customer.address_line1.clone(),
        address_line2: customer.address_line2.clone(),
        city: customer.city.clone(),
        province: customer.province.clone(),
        postal_code: customer.postal_code.clone(),
        phone: customer.phone.clone(),
        instructions: None,
    }
    .normalized();
    if billing.is_present() {
        Ok((Some(billing), "billing".to_string()))
    } else {
        Ok((None, "none".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(line1: &str) -> ShipToAddress {
        ShipToAddress {
            name: Some("Site Foreman".to_string()),
            address_line1: Some(line1.to_string()),
            address_line2: None,
            city: Some("Vancouver".to_string()),
            province: Some("BC".to_string()),
            postal_code: Some("v6b 1a1".to_string()),
            phone: None,
            instructions: Some("Back door".to_string()),
        }
    }

    #[test]
    fn ship_to_lines_and_directions_url() {
        let ship = address("123 Main St #4");
        assert!(ship.is_present());
        assert_eq!(
            ship.lines(),
            vec![
                "Site Foreman".to_string(),
                "123 Main St #4".to_string(),
                "Vancouver, BC V6B 1A1".to_string(),
                "Note: Back door".to_string(),
            ]
        );
        assert_eq!(
            ship.directions_url().as_deref(),
            Some(
                "https://www.google.com/maps/dir/?api=1&destination=\
                 123%20Main%20St%20%234%2C%20Vancouver%2C%20BC%2C%20V6B%201A1"
            )
        );
        assert!(!ShipToAddress::default().is_present());
        assert!(ShipToAddress::default().is_empty());
        assert_eq!(ShipToAddress::default().directions_url(), None);
    }

    #[tokio::test]
    async fn migration_idempotence_and_queue_defaults() {
        crate::install_drivers();
        let pool = crate::connect("sqlite::memory:").await.unwrap();
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        // Re-running the migrator (0034/0035 included) is a no-op.
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        let queue = list_fulfilment_queue(
            &pool,
            Uuid::now_v7(),
            NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
        )
        .await
        .unwrap();
        assert!(queue.is_empty());
    }
}
