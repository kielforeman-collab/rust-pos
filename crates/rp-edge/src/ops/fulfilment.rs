//! Order fulfilment queue + ship-to addresses on the edge
//! (Wave 7 #21 + #26; migrations `0034` / `0035`).
//!
//! * The queue is will-call / delivery / pickup sales and
//!   orders still `open`, sorted by required-by date (overdue,
//!   due-today, future, then undated). Take-now (`counter`)
//!   sales are never queued. Marking fulfilled flips only the
//!   fulfilment state — financial totals never move.
//! * Ship-to: a per-order temporary address and a saved
//!   customer address, both distinct from billing. The
//!   effective destination (temp → saved → billing) prints on
//!   packing slips / delivery paperwork; invoices and AR keep
//!   the billing address. Directions are an external map
//!   link-out — no maps SDK.

use chrono::{NaiveDate, Utc};
use rp_db::{FulfilmentQueueRow, ShipToAddress, TransactionFulfilment};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::delivery::PackingSlipLine;
use crate::edge::Edge;
use crate::error::EdgeError;

/// Normalize a till fulfilment pick to its stored
/// `fulfillment_mode` value. `take_now` / `counter` / absent
/// all store as `counter` (the pre-#21 value every consumer
/// already knows); `will_call`, `delivery` and `pickup` store
/// as themselves. Anything else is a 400.
pub fn normalize_fulfilment_mode(mode: Option<&str>) -> Result<String, EdgeError> {
    match mode.map(str::trim).filter(|m| !m.is_empty()) {
        None | Some("take_now") | Some("counter") | Some("Take now") => Ok("counter".to_string()),
        Some("will_call") | Some("Will call") => Ok("will_call".to_string()),
        Some("delivery") | Some("Delivery") => Ok("delivery".to_string()),
        Some("pickup") => Ok("pickup".to_string()),
        Some(other) => Err(EdgeError::InvalidInput(format!(
            "unknown fulfilment mode {other:?} (take_now, will_call, delivery)"
        ))),
    }
}

/// Whether a stored mode belongs in the open queue.
pub fn mode_is_queued(mode: &str) -> bool {
    matches!(mode, "will_call" | "delivery" | "pickup")
}

/// Validate an entered ship-to block: absent / all-blank means
/// "none"; a partial block without a street line is a 400 (a
/// name alone cannot be delivered to).
pub fn validate_ship_to(
    ship_to: Option<&ShipToAddress>,
) -> Result<Option<ShipToAddress>, EdgeError> {
    match ship_to {
        None => Ok(None),
        Some(address) if address.is_empty() => Ok(None),
        Some(address) if address.is_present() => Ok(Some(address.normalized())),
        Some(_) => Err(EdgeError::InvalidInput(
            "ship-to address needs a street address (address_line1)".to_string(),
        )),
    }
}

/// One queue row plus its urgency bucket against `today`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FulfilmentQueueEntry {
    #[serde(flatten)]
    pub row: FulfilmentQueueRow,
    /// `overdue` | `due_today` | `upcoming` | `no_date`.
    pub bucket: String,
}

pub fn bucket_for(required_by: Option<NaiveDate>, today: NaiveDate) -> &'static str {
    match required_by {
        None => "no_date",
        Some(date) if date < today => "overdue",
        Some(date) if date == today => "due_today",
        Some(_) => "upcoming",
    }
}

/// Body of `POST /pos/orders/{id}/fulfilment`: edit an existing
/// order's fulfilment pick, required-by date and/or temporary
/// ship-to. Omitted fields are left alone; the `clear_*` flags
/// remove a stored date / temp address (back to the saved
/// ship-to / billing fallback).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateOrderFulfilmentRequest {
    pub fulfilment_mode: Option<String>,
    pub required_by: Option<NaiveDate>,
    pub clear_required_by: bool,
    pub ship_to: Option<ShipToAddress>,
    pub clear_ship_to: bool,
}

/// What marking fulfilled / editing fulfilment returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderFulfilmentView {
    pub transaction_id: Uuid,
    pub doc_number: String,
    pub doc_type: String,
    pub status: String,
    pub fulfilment_mode: String,
    pub required_by: Option<NaiveDate>,
    pub fulfilment_state: String,
    pub fulfilled_at: Option<chrono::DateTime<Utc>>,
    pub ship_to: Option<ShipToAddress>,
    pub ship_to_source: String,
    pub directions_url: Option<String>,
    /// Unchanged by fulfilment edits — echoed so callers (and
    /// tests) can prove the money did not move.
    pub grand_total: Decimal,
}

/// A packing slip for one order (not a delivery job): the
/// order's lines plus the effective ship-to destination, with
/// the billing address alongside so paperwork can show both
/// without confusing them. `text` / `zpl` are the printable
/// renderings (`rp-delivery::PackingSlip`); the ship-to prints
/// as the destination, billing never does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderPackingSlipView {
    pub transaction_id: Uuid,
    pub doc_number: String,
    pub customer_id: Option<Uuid>,
    pub fulfilment_mode: String,
    pub required_by: Option<NaiveDate>,
    pub ship_to: Option<ShipToAddress>,
    pub ship_to_source: String,
    pub directions_url: Option<String>,
    pub billing_address: Option<ShipToAddress>,
    pub lines: Vec<PackingSlipLine>,
    pub text: String,
    pub zpl: String,
}

impl Edge {
    /// The open fulfilment queue for a store, bucketed against
    /// `today` (the caller's local date; the till sends its
    /// own so "due today" means the store's today).
    pub async fn fulfilment_queue(
        &self,
        store_id: Uuid,
        today: NaiveDate,
    ) -> Result<Vec<FulfilmentQueueEntry>, EdgeError> {
        let rows = rp_db::list_fulfilment_queue(self.pool(), store_id, today).await?;
        Ok(rows
            .into_iter()
            .map(|row| FulfilmentQueueEntry {
                bucket: bucket_for(row.required_by, today).to_string(),
                row,
            })
            .collect())
    }

    async fn order_fulfilment_view(
        &self,
        transaction_id: Uuid,
    ) -> Result<OrderFulfilmentView, EdgeError> {
        let tx = rp_db::get_transaction(self.pool(), transaction_id).await?;
        let fulfilment: TransactionFulfilment =
            rp_db::get_transaction_fulfilment(self.pool(), transaction_id).await?;
        let (ship_to, ship_to_source) =
            rp_db::effective_ship_to(self.pool(), transaction_id).await?;
        Ok(OrderFulfilmentView {
            transaction_id: tx.id,
            doc_number: tx.doc_number,
            doc_type: tx.doc_type,
            status: tx.status,
            fulfilment_mode: tx.fulfillment_mode,
            required_by: fulfilment.required_by,
            fulfilment_state: fulfilment.fulfilment_state,
            fulfilled_at: fulfilment.fulfilled_at,
            directions_url: ship_to.as_ref().and_then(|s| s.directions_url()),
            ship_to,
            ship_to_source,
            grand_total: tx.grand_total,
        })
    }

    /// Mark an order fulfilled: it leaves the open queue;
    /// totals, status, payments and AR are untouched. Marking
    /// an already-fulfilled order is a no-op success (the
    /// warehouse double-tap), marking a take-now sale or a
    /// voided / non-order document is a 400, unknown id 404.
    pub async fn mark_order_fulfilled(
        &self,
        transaction_id: Uuid,
    ) -> Result<OrderFulfilmentView, EdgeError> {
        let tx = rp_db::get_transaction(self.pool(), transaction_id).await?;
        if !matches!(tx.doc_type.as_str(), "sale" | "order") || tx.status == "voided" {
            return Err(EdgeError::InvalidInput(format!(
                "{} {} cannot be marked fulfilled",
                tx.doc_type, tx.doc_number
            )));
        }
        if !mode_is_queued(&tx.fulfillment_mode) {
            return Err(EdgeError::InvalidInput(format!(
                "{} is a take-now sale — it is not in the fulfilment queue",
                tx.doc_number
            )));
        }
        rp_db::mark_transaction_fulfilled(self.pool(), transaction_id, Utc::now()).await?;
        self.order_fulfilment_view(transaction_id).await
    }

    /// Edit an existing order's fulfilment mode / required-by /
    /// temp ship-to. Switching to take-now marks it fulfilled
    /// (it leaves the queue); switching a fulfilled order back
    /// to will-call / delivery re-opens it. Money never moves.
    pub async fn update_order_fulfilment(
        &self,
        transaction_id: Uuid,
        req: UpdateOrderFulfilmentRequest,
    ) -> Result<OrderFulfilmentView, EdgeError> {
        let tx = rp_db::get_transaction(self.pool(), transaction_id).await?;
        if !matches!(tx.doc_type.as_str(), "sale" | "order") || tx.status == "voided" {
            return Err(EdgeError::InvalidInput(format!(
                "{} {} has no editable fulfilment",
                tx.doc_type, tx.doc_number
            )));
        }
        let current = rp_db::get_transaction_fulfilment(self.pool(), transaction_id).await?;
        let mode = match &req.fulfilment_mode {
            Some(mode) => normalize_fulfilment_mode(Some(mode))?,
            None => tx.fulfillment_mode.clone(),
        };
        let required_by = if req.clear_required_by {
            None
        } else {
            req.required_by.or(current.required_by)
        };
        let ship_to = if req.clear_ship_to {
            None
        } else if req.ship_to.is_some() {
            validate_ship_to(req.ship_to.as_ref())?
        } else {
            current.ship_to.clone()
        };
        let (state, fulfilled_at) = if mode_is_queued(&mode) {
            // Switching into (or between) queued modes re-opens
            // a fulfilled order; an edit that leaves the mode
            // alone preserves its state.
            if req.fulfilment_mode.is_some() && mode != tx.fulfillment_mode {
                ("open".to_string(), None)
            } else {
                (current.fulfilment_state.clone(), current.fulfilled_at)
            }
        } else {
            (
                "fulfilled".to_string(),
                current.fulfilled_at.or_else(|| Some(Utc::now())),
            )
        };
        if mode != tx.fulfillment_mode {
            rp_db::set_transaction_fulfillment_mode(self.pool(), transaction_id, &mode).await?;
        }
        rp_db::set_transaction_fulfilment_exec(
            self.pool(),
            transaction_id,
            required_by,
            &state,
            fulfilled_at,
            ship_to.as_ref(),
        )
        .await?;
        self.order_fulfilment_view(transaction_id).await
    }

    /// Packing slip / delivery paperwork for one order: the
    /// effective ship-to is the printed destination; the
    /// billing address rides along in the payload (never as
    /// the destination) so staff can see both.
    pub async fn order_packing_slip(
        &self,
        transaction_id: Uuid,
    ) -> Result<OrderPackingSlipView, EdgeError> {
        let tx = rp_db::get_transaction(self.pool(), transaction_id).await?;
        let fulfilment = rp_db::get_transaction_fulfilment(self.pool(), transaction_id).await?;
        let (ship_to, ship_to_source) =
            rp_db::effective_ship_to(self.pool(), transaction_id).await?;
        let billing_address = match tx.customer_id {
            Some(customer_id) => {
                let customer = rp_db::get_customer(self.pool(), customer_id).await?;
                let billing = ShipToAddress {
                    name: customer.company_name.clone().or_else(|| {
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
                billing.is_present().then_some(billing)
            }
            None => None,
        };
        let mut lines = Vec::new();
        let mut slip_lines = Vec::new();
        for line in rp_db::list_transaction_lines(self.pool(), transaction_id).await? {
            lines.push(PackingSlipLine {
                product_id: line.product_id,
                description: line.description.clone(),
                qty: line.qty,
                uom: line.uom_code.clone(),
            });
            slip_lines.push(rp_delivery::PackingSlipLine {
                description: line.description,
                qty: line.qty,
                uom_code: line.uom_code,
            });
        }
        let customer_name = ship_to
            .as_ref()
            .and_then(|s| s.name.clone())
            .or_else(|| billing_address.as_ref().and_then(|b| b.name.clone()))
            .unwrap_or_else(|| "Customer".to_string());
        let address_lines = ship_to.as_ref().map(|s| s.lines()).unwrap_or_default();
        // No delivery job exists for a bare order slip; the
        // transaction id stands in as the slip's delivery id.
        let mut slip = rp_delivery::PackingSlip::new(
            transaction_id,
            self.config().store_name.clone(),
            tx.doc_number.clone(),
            customer_name,
            address_lines,
            slip_lines,
            0,
        );
        if let Some(required_by) = fulfilment.required_by {
            slip.notes = Some(format!("Required by: {required_by}"));
        }
        Ok(OrderPackingSlipView {
            transaction_id: tx.id,
            doc_number: tx.doc_number,
            customer_id: tx.customer_id,
            fulfilment_mode: tx.fulfillment_mode,
            required_by: fulfilment.required_by,
            directions_url: ship_to.as_ref().and_then(|s| s.directions_url()),
            ship_to,
            ship_to_source,
            billing_address,
            lines,
            text: slip.render_text(),
            zpl: slip.render_zpl(),
        })
    }

    /// A customer's saved ship-to (404 for an unknown /
    /// other-org customer).
    pub async fn customer_ship_to(
        &self,
        customer_id: Uuid,
    ) -> Result<Option<ShipToAddress>, EdgeError> {
        let customer = rp_db::get_customer(self.pool(), customer_id).await?;
        if customer.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!("customer {customer_id}")));
        }
        Ok(rp_db::get_customer_ship_to(self.pool(), customer_id).await?)
    }

    /// Replace / clear a customer's saved ship-to. Billing is
    /// never touched.
    pub async fn set_customer_ship_to(
        &self,
        customer_id: Uuid,
        ship_to: Option<ShipToAddress>,
    ) -> Result<Option<ShipToAddress>, EdgeError> {
        let customer = rp_db::get_customer(self.pool(), customer_id).await?;
        if customer.org_id != self.config().org_id {
            return Err(EdgeError::NotFound(format!("customer {customer_id}")));
        }
        let validated = validate_ship_to(ship_to.as_ref())?;
        rp_db::set_customer_ship_to(self.pool(), customer_id, validated.as_ref()).await?;
        Ok(validated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_normalization_and_buckets() {
        assert_eq!(normalize_fulfilment_mode(None).unwrap(), "counter");
        assert_eq!(
            normalize_fulfilment_mode(Some("take_now")).unwrap(),
            "counter"
        );
        assert_eq!(
            normalize_fulfilment_mode(Some("will_call")).unwrap(),
            "will_call"
        );
        assert_eq!(
            normalize_fulfilment_mode(Some("delivery")).unwrap(),
            "delivery"
        );
        assert!(normalize_fulfilment_mode(Some("teleport")).is_err());
        assert!(!mode_is_queued("counter"));
        assert!(mode_is_queued("will_call"));

        let today = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        assert_eq!(
            bucket_for(NaiveDate::from_ymd_opt(2026, 12, 18), today),
            "overdue"
        );
        assert_eq!(bucket_for(Some(today), today), "due_today");
        assert_eq!(
            bucket_for(NaiveDate::from_ymd_opt(2026, 12, 20), today),
            "upcoming"
        );
        assert_eq!(bucket_for(None, today), "no_date");
    }
}
