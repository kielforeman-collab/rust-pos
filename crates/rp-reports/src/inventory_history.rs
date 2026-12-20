//! Inventory transaction history (Wave 6 #20): every stock
//! movement in the append-only `inventory_ledger`, oldest first,
//! with the exact running on-hand balance after each movement.
//!
//! The ledger's raw `reason_type` strings are grouped into the
//! movement types the old app's screen showed — `receipt`
//! (`po_receive`, plus the legacy `receipt` seed rows), `sale`,
//! `transfer`, `adjustment` (`count_adj`) — with `return`,
//! `order` (committed stock), `migration` (opening-stock import)
//! and `other` (anything unrecognized, raw value preserved in
//! `reason_type`) kept distinct rather than folded away.
//!
//! Running-balance semantics, stated plainly:
//!
//! * The balance is per (store, product) — the same derivation
//!   [`rp_db::inventory_balances`] uses, never a stored balance.
//! * A date range starts from the opening balance: every delta
//!   posted before `from` is summed in, so the first row's
//!   running balance is the true on-hand after that movement,
//!   not a from-zero subtotal.
//! * A movement-type filter only narrows which rows are shown.
//!   Non-matching movements in range still move the running
//!   balance, so a sale-only view still reconciles to on-hand.
//! * The summary's net deltas sum the **shown** rows only.
//!
//! Clerk and reason are best-effort joins (see
//! [`rp_db::InventoryMovementRow`]): sales/returns name their
//! cashier, count adjustments carry the count line's note, and
//! receipts / transfers record no actor in the schema, so they
//! report `None` — never an invented name. All quantities are
//! exact [`Decimal`]s. Dates are UTC calendar days, matching the
//! other BI reports; `from` / `to` may be omitted for the full
//! history (the product drawer).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;

/// The movement category a ledger `reason_type` belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InventoryMovementType {
    Receipt,
    Sale,
    Return,
    Transfer,
    Adjustment,
    Order,
    Migration,
    Other,
}

impl InventoryMovementType {
    /// Group a raw ledger `reason_type` into its category.
    pub fn from_reason_type(reason_type: &str) -> Self {
        match reason_type {
            "po_receive" | "receipt" => Self::Receipt,
            "sale" => Self::Sale,
            "return" => Self::Return,
            "transfer" => Self::Transfer,
            "count_adj" => Self::Adjustment,
            "order" => Self::Order,
            "migration" => Self::Migration,
            _ => Self::Other,
        }
    }

    /// The wire / filter spelling (`receipt`, `sale`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Receipt => "receipt",
            Self::Sale => "sale",
            Self::Return => "return",
            Self::Transfer => "transfer",
            Self::Adjustment => "adjustment",
            Self::Order => "order",
            Self::Migration => "migration",
            Self::Other => "other",
        }
    }

    /// Parse a filter value: a category name, or a raw ledger
    /// `reason_type` (`po_receive`, `count_adj`) as an alias for
    /// its category. Anything else is refused, not ignored.
    pub fn parse(text: &str) -> Result<Self, ReportError> {
        Ok(match text {
            "receipt" | "po_receive" => Self::Receipt,
            "sale" => Self::Sale,
            "return" => Self::Return,
            "transfer" => Self::Transfer,
            "adjustment" | "count_adj" => Self::Adjustment,
            "order" => Self::Order,
            "migration" => Self::Migration,
            "other" => Self::Other,
            _ => {
                return Err(ReportError::InvalidInput(format!(
                    "movement_type must be receipt, sale, return, transfer, \
                     adjustment, order, migration or other, got {text:?}"
                )));
            }
        })
    }
}

/// Filters for [`inventory_history_report`]. Every field is
/// optional; `None` disables that clause. `from` / `to` are UTC
/// calendar days, inclusive both ends.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InventoryHistoryFilter {
    pub store_id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub movement_type: Option<InventoryMovementType>,
}

/// One shown movement: the joined ledger row plus its category,
/// its on-hand quantity delta, and the exact on-hand balance
/// for its (store, product) immediately after it posted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryHistoryRow {
    pub id: Uuid,
    pub store_id: Uuid,
    pub store_code: Option<String>,
    pub store_name: Option<String>,
    pub product_id: Uuid,
    pub sku: Option<String>,
    pub product_name: Option<String>,
    pub base_uom: Option<String>,
    pub lot_number: Option<String>,
    pub movement_type: InventoryMovementType,
    /// The raw ledger `reason_type` (`po_receive`, `sale`, …).
    pub reason_type: String,
    /// On-hand quantity delta — the movement's signed qty.
    pub qty_delta: Decimal,
    pub delta_committed: Decimal,
    pub delta_on_order: Decimal,
    pub delta_in_transit: Decimal,
    /// On-hand balance for this (store, product) after this
    /// movement, opening balance and non-shown movement types
    /// included (see the module docs).
    pub running_balance: Decimal,
    pub unit_cost: Decimal,
    pub reference_id: Uuid,
    /// Doc / PO number, transfer reference or count name.
    pub reference_label: Option<String>,
    /// The referenced transaction's cashier (else salesperson);
    /// `None` where the schema records no actor.
    pub clerk_id: Option<Uuid>,
    pub clerk_name: Option<String>,
    /// The count line's note for an adjustment; else `None`.
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Headline numbers over the **shown** rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryHistorySummary {
    pub count: u32,
    pub net_delta_on_hand: Decimal,
    pub net_delta_committed: Decimal,
    pub net_delta_on_order: Decimal,
    pub net_delta_in_transit: Decimal,
}

/// The movement history for one org under one filter set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryHistoryReport {
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub movement_type: Option<InventoryMovementType>,
    /// Shown movements, oldest first.
    pub movements: Vec<InventoryHistoryRow>,
    pub summary: InventoryHistorySummary,
}

impl InventoryHistoryReport {
    /// Plain-text rendering.
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Inventory history — org {} — {} to {}\n",
            self.org_id,
            self.from
                .map(|d| d.to_string())
                .unwrap_or_else(|| "…".into()),
            self.to.map(|d| d.to_string()).unwrap_or_else(|| "…".into()),
        );
        out.push_str(&format!(
            "Summary: {} movement(s), net on-hand delta {}\n",
            self.summary.count, self.summary.net_delta_on_hand,
        ));
        if self.movements.is_empty() {
            out.push_str("  (none)\n");
        }
        for row in &self.movements {
            out.push_str(&format!(
                "  {} {} {} {:+} -> {} (clerk {}, ref {}, reason {})\n",
                row.created_at.date_naive(),
                row.sku.as_deref().unwrap_or("—"),
                row.movement_type.as_str(),
                row.qty_delta,
                row.running_balance,
                row.clerk_name.as_deref().unwrap_or("—"),
                row.reference_label.as_deref().unwrap_or("—"),
                row.reason.as_deref().unwrap_or("—"),
            ));
        }
        out
    }
}

/// One CSV field: quote when it contains a comma, quote, or newline.
fn csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// The shown movements as CSV — the same values as the JSON
/// rows, in the same order.
pub fn render_inventory_history_csv(report: &InventoryHistoryReport) -> String {
    let mut out = String::from(
        "created_at,store_code,store_id,sku,product_name,product_id,movement_type,reason_type,reference_label,reference_id,clerk_id,clerk_name,reason,lot_number,qty_delta,delta_committed,delta_on_order,delta_in_transit,running_balance,unit_cost\n",
    );
    for row in &report.movements {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            row.created_at.to_rfc3339(),
            csv_field(row.store_code.as_deref().unwrap_or_default()),
            row.store_id,
            csv_field(row.sku.as_deref().unwrap_or_default()),
            csv_field(row.product_name.as_deref().unwrap_or_default()),
            row.product_id,
            row.movement_type.as_str(),
            csv_field(&row.reason_type),
            csv_field(row.reference_label.as_deref().unwrap_or_default()),
            row.reference_id,
            row.clerk_id.map(|id| id.to_string()).unwrap_or_default(),
            csv_field(row.clerk_name.as_deref().unwrap_or_default()),
            csv_field(row.reason.as_deref().unwrap_or_default()),
            csv_field(row.lot_number.as_deref().unwrap_or_default()),
            row.qty_delta,
            row.delta_committed,
            row.delta_on_order,
            row.delta_in_transit,
            row.running_balance,
            row.unit_cost,
        ));
    }
    out
}

/// Compute the inventory transaction history for one org under
/// `filter` (Wave 6 #20). A reversed date range is refused, not
/// reported empty. Empty comes back as `[]` / zeros, never null.
pub async fn inventory_history_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    filter: &InventoryHistoryFilter,
) -> Result<InventoryHistoryReport, ReportError> {
    if let (Some(from), Some(to)) = (filter.from, filter.to) {
        if from > to {
            return Err(ReportError::InvalidInput(format!(
                "from {from} is after to {to}"
            )));
        }
    }
    // RFC 3339 text bounds on `created_at`: from = that day
    // 00:00 UTC inclusive, to = the day after 00:00 UTC
    // exclusive (the price-exceptions convention).
    let from_bound = filter.from.map(|from| format!("{from}T00:00:00+00:00"));
    let to_bound = match filter.to {
        None => None,
        Some(to) => Some(format!(
            "{}T00:00:00+00:00",
            to.succ_opt().ok_or_else(|| {
                ReportError::InvalidInput(format!("to {to} has no following day"))
            })?
        )),
    };

    // Opening on-hand per (store, product): everything posted
    // before the range. No `from` means the full history, so
    // the opening balance is zero by definition.
    let mut running: HashMap<(Uuid, Uuid), Decimal> = HashMap::new();
    if let Some(from_bound) = &from_bound {
        let opening = rp_db::list_inventory_deltas_before(
            pool,
            org_id,
            filter.store_id,
            filter.product_id,
            from_bound,
        )
        .await?;
        for delta in opening {
            *running
                .entry((delta.store_id, delta.product_id))
                .or_insert(Decimal::ZERO) += delta.delta_on_hand;
        }
    }

    // Every movement type in range, oldest first: the running
    // balance advances on all of them, the type filter only
    // decides which rows are shown.
    let stored = rp_db::list_inventory_movements(
        pool,
        &rp_db::InventoryMovementFilter {
            org_id,
            store_id: filter.store_id,
            product_id: filter.product_id,
            from: from_bound,
            to: to_bound,
        },
    )
    .await?;

    let mut movements = Vec::new();
    let mut summary = InventoryHistorySummary {
        count: 0,
        net_delta_on_hand: Decimal::ZERO,
        net_delta_committed: Decimal::ZERO,
        net_delta_on_order: Decimal::ZERO,
        net_delta_in_transit: Decimal::ZERO,
    };
    for row in stored {
        let balance = running
            .entry((row.store_id, row.product_id))
            .or_insert(Decimal::ZERO);
        *balance += row.delta_on_hand;
        let running_balance = *balance;
        let movement_type = InventoryMovementType::from_reason_type(&row.reason_type);
        if filter
            .movement_type
            .is_some_and(|want| want != movement_type)
        {
            continue;
        }
        summary.count += 1;
        summary.net_delta_on_hand += row.delta_on_hand;
        summary.net_delta_committed += row.delta_committed;
        summary.net_delta_on_order += row.delta_on_order;
        summary.net_delta_in_transit += row.delta_in_transit;
        // Normalize quantity scale (10.25 - 0.25 is 10.00 in
        // Decimal arithmetic) so JSON and CSV spell the same
        // exact value the same way. Unit cost keeps its stored
        // money scale.
        let running_balance = running_balance.normalize();
        movements.push(InventoryHistoryRow {
            id: row.id,
            store_id: row.store_id,
            store_code: row.store_code,
            store_name: row.store_name,
            product_id: row.product_id,
            sku: row.sku,
            product_name: row.product_name,
            base_uom: row.base_uom,
            lot_number: row.lot_number,
            movement_type,
            reason_type: row.reason_type,
            qty_delta: row.delta_on_hand.normalize(),
            delta_committed: row.delta_committed.normalize(),
            delta_on_order: row.delta_on_order.normalize(),
            delta_in_transit: row.delta_in_transit.normalize(),
            running_balance,
            unit_cost: row.unit_cost,
            reference_id: row.reference_id,
            reference_label: row.reference_label,
            clerk_id: row.clerk_id,
            clerk_name: row.clerk_name,
            reason: row.reason,
            created_at: row.created_at,
        });
    }

    Ok(InventoryHistoryReport {
        org_id,
        store_id: filter.store_id,
        product_id: filter.product_id,
        from: filter.from,
        to: filter.to,
        movement_type: filter.movement_type,
        movements,
        summary: InventoryHistorySummary {
            count: summary.count,
            net_delta_on_hand: summary.net_delta_on_hand.normalize(),
            net_delta_committed: summary.net_delta_committed.normalize(),
            net_delta_on_order: summary.net_delta_on_order.normalize(),
            net_delta_in_transit: summary.net_delta_in_transit.normalize(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::{Datelike, TimeZone};
    use rp_db::models::{
        CountLine, InventoryLedgerEntry, InventoryTransfer, Organization, PhysicalCount, Product,
        PurchaseOrderRow, Store, Transaction, UserRow,
    };
    use std::str::FromStr;

    const ORG: u128 = 0x2000;
    const STORE: u128 = 0x1000;
    const STORE2: u128 = 0x1001;
    const PRODUCT: u128 = 0x3000;
    const PRODUCT2: u128 = 0x3001;
    const CLERK: u128 = 0x5000;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn noon(day: NaiveDate) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(day.year(), day.month(), day.day(), 12, 0, 0)
            .unwrap()
    }

    async fn seed_org_store_product(pool: &rp_db::AnyPool) {
        rp_db::insert_organization(
            pool,
            &Organization {
                id: Uuid::from_u128(ORG),
                name: "Test Paint Co".to_string(),
                default_currency: "USD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        for (id, code) in [(STORE, "MAIN"), (STORE2, "WEST")] {
            rp_db::insert_store(
                pool,
                &Store {
                    id: Uuid::from_u128(id),
                    org_id: Uuid::from_u128(ORG),
                    code: code.to_string(),
                    name: format!("{code} Store"),
                    country_code: "US".to_string(),
                    region_code: "CA".to_string(),
                    postal_code: "90210".to_string(),
                    currency: "USD".to_string(),
                    tax_zone_id: Uuid::now_v7(),
                    timezone: "America/Los_Angeles".to_string(),
                    is_warehouse: false,
                },
            )
            .await
            .unwrap();
        }
        for (id, sku) in [(PRODUCT, "BM-REGAL-1G"), (PRODUCT2, "BM-EXT-1G")] {
            rp_db::insert_product(
                pool,
                &Product {
                    id: Uuid::from_u128(id),
                    org_id: Uuid::from_u128(ORG),
                    sku: sku.to_string(),
                    manufacturer_code: Some("BM".to_string()),
                    name: format!("{sku} Gallon"),
                    department_id: Uuid::now_v7(),
                    class_id: None,
                    product_line_id: None,
                    primary_vendor_id: None,
                    product_type: "paint_base".to_string(),
                    base_uom: "gal".to_string(),
                    list_price: dec("100.0000"),
                    standard_cost: dec("50.0000"),
                    avg_cost: dec("50.0000"),
                    min_margin_pct: None,
                    sheen: None,
                    paint_base_code: None,
                    container_volume_ml: None,
                    eco_fee_category: None,
                    tax_class_id: Uuid::now_v7(),
                    prompt_template_id: None,
                    upc: None,
                    category: Some("INTERIOR".to_string()),
                    line_code: None,
                    color_name: None,
                    size_code: None,
                    source_metadata: None,
                    is_active: true,
                    map: None,
                    msrp: None,
                    merged_into: None,
                    merged_at: None,
                },
            )
            .await
            .unwrap();
        }
        rp_db::insert_user(
            pool,
            &UserRow {
                id: Uuid::from_u128(CLERK),
                org_id: Uuid::from_u128(ORG),
                email: "casey@example.invalid".to_string(),
                display_name: "Casey Clerk".to_string(),
                password_hash: None,
                oidc_subject: None,
                counter_pin_hash: None,
                badge_token_hash: None,
                role_id: Uuid::now_v7(),
                portal_customer_id: None,
                active: true,
            },
        )
        .await
        .unwrap();
    }

    /// Seed one movement of each headline type for PRODUCT at
    /// STORE, plus an opening receipt before the test range, a
    /// second product, and a second store:
    ///
    /// * Dec 1  receipt (po_receive) +10   -> 10  (opening)
    /// * Dec 10 receipt (po_receive) +5.5  -> 15.5
    /// * Dec 11 sale                 -2.25 -> 13.25 (clerk Casey)
    /// * Dec 12 transfer out         -3    -> 10.25 (+3 in transit)
    /// * Dec 13 adjustment (count)   -0.25 -> 10   (reason noted)
    /// * Dec 13 PRODUCT2 receipt     +7    -> 7 (its own balance)
    /// * Dec 14 STORE2 transfer in   +3    -> 3 (its own balance)
    async fn seed_movements(pool: &rp_db::AnyPool) {
        // Referenced documents: PO, sale, transfer, count.
        let po_id = Uuid::from_u128(0x6000);
        rp_db::insert_purchase_order(
            pool,
            &PurchaseOrderRow {
                id: po_id,
                po_number: "PO-100".to_string(),
                vendor_id: "BM".to_string(),
                store_id: Uuid::from_u128(STORE),
                status: "received".to_string(),
                total: dec("500.0000"),
                created_at: noon(date(2026, 12, 1)),
            },
        )
        .await
        .unwrap();
        let tx_id = Uuid::from_u128(0x6001);
        rp_db::insert_transaction(
            pool,
            &Transaction {
                id: tx_id,
                org_id: Uuid::from_u128(ORG),
                store_id: Uuid::from_u128(STORE),
                till_session_id: None,
                doc_number: "TX-000001".to_string(),
                doc_type: "sale".to_string(),
                status: "completed".to_string(),
                customer_id: None,
                job_id: None,
                po_number: None,
                job_name: None,
                salesperson_id: None,
                cashier_id: Some(Uuid::from_u128(CLERK)),
                currency: "USD".to_string(),
                subtotal: dec("225.0000"),
                tax_total: Decimal::ZERO,
                eco_fee_total: Decimal::ZERO,
                pos_fee_total: Decimal::ZERO,
                grand_total: dec("225.0000"),
                deposit_paid: Decimal::ZERO,
                fulfillment_mode: "counter".to_string(),
                scheduled_at: None,
                completed_at: Some(noon(date(2026, 12, 11))),
                created_at: noon(date(2026, 12, 11)),
            },
        )
        .await
        .unwrap();
        let transfer_id = Uuid::from_u128(0x6002);
        rp_db::insert_inventory_transfer(
            pool,
            &InventoryTransfer {
                id: transfer_id,
                org_id: Uuid::from_u128(ORG),
                from_store_id: Uuid::from_u128(STORE),
                to_store_id: Uuid::from_u128(STORE2),
                status: "received".to_string(),
                reference: Some("TR-9".to_string()),
                created_at: noon(date(2026, 12, 12)),
            },
        )
        .await
        .unwrap();
        let count_id = Uuid::from_u128(0x6003);
        rp_db::insert_physical_count(
            pool,
            &PhysicalCount {
                id: count_id,
                store_id: Uuid::from_u128(STORE),
                status: "reconciled".to_string(),
                counted_at: Some(noon(date(2026, 12, 13))),
                created_at: noon(date(2026, 12, 13)),
                name: Some("December count".to_string()),
                filter_category: None,
                filter_line: None,
                filter_vendor_id: None,
            },
        )
        .await
        .unwrap();
        rp_db::insert_count_line(
            pool,
            &CountLine {
                id: Uuid::now_v7(),
                count_id,
                product_id: Uuid::from_u128(PRODUCT),
                counted_qty: dec("10"),
                system_qty: dec("10.25"),
                variance_qty: dec("-0.25"),
                unit_cost: dec("50.0000"),
                reason: Some("damaged, written off".to_string()),
            },
        )
        .await
        .unwrap();

        // (day, store, product, delta_on_hand, delta_in_transit,
        //  reason_type, reference)
        let rows: [(NaiveDate, u128, u128, &str, &str, &str, Uuid); 7] = [
            (
                date(2026, 12, 1),
                STORE,
                PRODUCT,
                "10",
                "0",
                "po_receive",
                po_id,
            ),
            (
                date(2026, 12, 10),
                STORE,
                PRODUCT,
                "5.5",
                "0",
                "po_receive",
                po_id,
            ),
            (
                date(2026, 12, 11),
                STORE,
                PRODUCT,
                "-2.25",
                "0",
                "sale",
                tx_id,
            ),
            (
                date(2026, 12, 12),
                STORE,
                PRODUCT,
                "-3",
                "3",
                "transfer",
                transfer_id,
            ),
            (
                date(2026, 12, 13),
                STORE,
                PRODUCT,
                "-0.25",
                "0",
                "count_adj",
                count_id,
            ),
            (
                date(2026, 12, 13),
                STORE,
                PRODUCT2,
                "7",
                "0",
                "po_receive",
                po_id,
            ),
            (
                date(2026, 12, 14),
                STORE2,
                PRODUCT,
                "3",
                "0",
                "transfer",
                transfer_id,
            ),
        ];
        for (day, store, product, delta, in_transit, reason, reference) in rows {
            rp_db::insert_inventory_delta(
                pool,
                &InventoryLedgerEntry {
                    id: Uuid::now_v7(),
                    org_id: Uuid::from_u128(ORG),
                    store_id: Uuid::from_u128(store),
                    product_id: Uuid::from_u128(product),
                    lot_number: None,
                    delta_on_hand: dec(delta),
                    delta_committed: Decimal::ZERO,
                    delta_on_order: Decimal::ZERO,
                    delta_in_transit: dec(in_transit),
                    unit_cost: dec("50.0000"),
                    reason_type: reason.to_string(),
                    reference_id: reference,
                    created_at: noon(day),
                },
            )
            .await
            .unwrap();
        }
    }

    #[tokio::test]
    async fn history_shows_each_type_chronologically_with_running_balance() {
        let pool = test_pool().await;
        seed_org_store_product(&pool).await;
        seed_movements(&pool).await;

        // Product drawer shape: one product, one store, Dec 10-13.
        // The Dec 1 receipt is the opening balance (10), so the
        // first shown row runs to 15.5, not 5.5.
        let report = inventory_history_report(
            &pool,
            Uuid::from_u128(ORG),
            &InventoryHistoryFilter {
                store_id: Some(Uuid::from_u128(STORE)),
                product_id: Some(Uuid::from_u128(PRODUCT)),
                from: Some(date(2026, 12, 10)),
                to: Some(date(2026, 12, 13)),
                movement_type: None,
            },
        )
        .await
        .unwrap();
        let seen: Vec<(&str, Decimal, Decimal)> = report
            .movements
            .iter()
            .map(|r| (r.movement_type.as_str(), r.qty_delta, r.running_balance))
            .collect();
        assert_eq!(
            seen,
            [
                ("receipt", dec("5.5"), dec("15.5")),
                ("sale", dec("-2.25"), dec("13.25")),
                ("transfer", dec("-3"), dec("10.25")),
                ("adjustment", dec("-0.25"), dec("10")),
            ]
        );
        assert_eq!(report.summary.count, 4);
        // Net of shown rows: 5.5 - 2.25 - 3 - 0.25 = 0.
        assert_eq!(report.summary.net_delta_on_hand, Decimal::ZERO);
        assert_eq!(report.summary.net_delta_in_transit, dec("3"));

        // Joins: SKU/store, clerk on the sale only, references,
        // the count note as the adjustment reason.
        let receipt = &report.movements[0];
        assert_eq!(receipt.sku.as_deref(), Some("BM-REGAL-1G"));
        assert_eq!(receipt.store_code.as_deref(), Some("MAIN"));
        assert_eq!(receipt.reference_label.as_deref(), Some("PO-100"));
        assert_eq!(receipt.clerk_name, None);
        let sale = &report.movements[1];
        assert_eq!(sale.clerk_id, Some(Uuid::from_u128(CLERK)));
        assert_eq!(sale.clerk_name.as_deref(), Some("Casey Clerk"));
        assert_eq!(sale.reference_label.as_deref(), Some("TX-000001"));
        let transfer = &report.movements[2];
        assert_eq!(transfer.reference_label.as_deref(), Some("TR-9"));
        assert_eq!(transfer.delta_in_transit, dec("3"));
        let adjustment = &report.movements[3];
        assert_eq!(adjustment.reason.as_deref(), Some("damaged, written off"));
        assert_eq!(
            adjustment.reference_label.as_deref(),
            Some("December count")
        );

        // CSV matches the JSON rows exactly, comma-quoted reason
        // included.
        let csv = render_inventory_history_csv(&report);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 5);
        assert!(lines[0].starts_with("created_at,store_code,store_id,sku,"));
        assert!(
            lines[1].contains(",receipt,po_receive,PO-100,"),
            "{}",
            lines[1]
        );
        assert!(lines[1].contains(",5.5,0,0,0,15.5,"), "{}", lines[1]);
        assert!(lines[2].contains("Casey Clerk"), "{}", lines[2]);
        assert!(lines[2].contains(",-2.25,0,0,0,13.25,"), "{}", lines[2]);
        assert!(
            lines[4].contains("\"damaged, written off\""),
            "{}",
            lines[4]
        );
        assert!(lines[4].contains(",-0.25,0,0,0,10,"), "{}", lines[4]);
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["movements"][1]["movement_type"], "sale");
        assert_eq!(json["movements"][1]["qty_delta"], "-2.25");
        assert_eq!(json["movements"][1]["running_balance"], "13.25");
        assert!(report.render_text().contains("adjustment"));
    }

    #[tokio::test]
    async fn history_filters_by_type_store_product_and_date() {
        let pool = test_pool().await;
        seed_org_store_product(&pool).await;
        seed_movements(&pool).await;
        let org = Uuid::from_u128(ORG);

        // Type filter: sale only, full history. The running
        // balance still includes the receipts before it.
        let sales = inventory_history_report(
            &pool,
            org,
            &InventoryHistoryFilter {
                movement_type: Some(InventoryMovementType::Sale),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(sales.summary.count, 1);
        assert_eq!(sales.movements[0].running_balance, dec("13.25"));
        assert_eq!(sales.summary.net_delta_on_hand, dec("-2.25"));

        // Raw reason_type aliases parse to their category; junk
        // is refused.
        assert_eq!(
            InventoryMovementType::parse("po_receive").unwrap(),
            InventoryMovementType::Receipt
        );
        assert_eq!(
            InventoryMovementType::parse("count_adj").unwrap(),
            InventoryMovementType::Adjustment
        );
        assert!(matches!(
            InventoryMovementType::parse("bogus"),
            Err(ReportError::InvalidInput(_))
        ));

        // Store filter: WEST sees only its transfer-in, running
        // from its own zero opening.
        let west = inventory_history_report(
            &pool,
            org,
            &InventoryHistoryFilter {
                store_id: Some(Uuid::from_u128(STORE2)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(west.summary.count, 1);
        assert_eq!(west.movements[0].store_code.as_deref(), Some("WEST"));
        assert_eq!(west.movements[0].running_balance, dec("3"));

        // Product filter: PRODUCT2 has its own balance line.
        let ext = inventory_history_report(
            &pool,
            org,
            &InventoryHistoryFilter {
                product_id: Some(Uuid::from_u128(PRODUCT2)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(ext.summary.count, 1);
        assert_eq!(ext.movements[0].running_balance, dec("7"));

        // Date filter excludes both ends outside the range, and
        // the opening balance carries in.
        let one_day = inventory_history_report(
            &pool,
            org,
            &InventoryHistoryFilter {
                store_id: Some(Uuid::from_u128(STORE)),
                product_id: Some(Uuid::from_u128(PRODUCT)),
                from: Some(date(2026, 12, 12)),
                to: Some(date(2026, 12, 12)),
                movement_type: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(one_day.summary.count, 1);
        assert_eq!(
            one_day.movements[0].movement_type,
            InventoryMovementType::Transfer
        );
        assert_eq!(one_day.movements[0].running_balance, dec("10.25"));

        // Unfiltered: all seven movements, chronological.
        let all = inventory_history_report(&pool, org, &InventoryHistoryFilter::default())
            .await
            .unwrap();
        assert_eq!(all.summary.count, 7);
        let days: Vec<NaiveDate> = all
            .movements
            .iter()
            .map(|r| r.created_at.date_naive())
            .collect();
        let mut sorted = days.clone();
        sorted.sort();
        assert_eq!(days, sorted);

        // Reversed range refused; empty range is [] / zeros.
        let reversed = inventory_history_report(
            &pool,
            org,
            &InventoryHistoryFilter {
                from: Some(date(2026, 12, 13)),
                to: Some(date(2026, 12, 10)),
                ..Default::default()
            },
        )
        .await;
        assert!(matches!(reversed, Err(ReportError::InvalidInput(_))));
        let empty = inventory_history_report(
            &pool,
            org,
            &InventoryHistoryFilter {
                from: Some(date(2027, 1, 1)),
                to: Some(date(2027, 1, 31)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(empty.movements.is_empty());
        assert_eq!(empty.summary.count, 0);
        assert_eq!(empty.summary.net_delta_on_hand, Decimal::ZERO);
        assert!(empty.render_text().contains("(none)"));
    }
}
