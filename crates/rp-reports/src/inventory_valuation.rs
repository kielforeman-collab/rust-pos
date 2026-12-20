//! Inventory valuation + stock status (Wave 6 #25; old app
//! `FrmReportInvValuation` / `FrmReportInvStockStatus`).
//!
//! One store's stock position valued two ways, read-only:
//!
//! * **Extended cost** — on-hand qty × the product's `avg_cost`
//!   (the same unit cost counts, transfers and PO receives post
//!   to the ledger at; `avg_cost` starts at `standard_cost` on
//!   import/create, so it is never a stale zero for a priced
//!   product).
//! * **Extended retail** — on-hand qty × `list_price`.
//!
//! On-hand / committed / on-order / in-transit are the
//! ledger-derived balances ([`rp_db::inventory_balances`]),
//! never a stored balance. `available` is `on_hand - committed`.
//! Extended amounts are [`Money`] (scale 4); group and summary
//! totals are the exact sum of the row amounts, so the CSV
//! `TOTAL` row, the group rows and the JSON summary reconcile
//! to the cent.
//!
//! Rows cover every product with a non-zero balance component
//! (on hand, committed, on order or in transit) — a product with
//! nothing anywhere contributes zero to every total and is left
//! out of the listing, but it still counts in the summary's
//! `total_products` / `out_of_stock_count`. Negative on-hand
//! (sold before it was received, or a count still owed) is
//! flagged per row (`negative_stock`, status `negative`) and
//! valued with its sign, never clamped to zero — clamping would
//! hide exactly the lines the report exists to surface.
//! Inactive products holding stock are included: the stock is
//! still on the shelf and still worth money.
//!
//! Groupings are by price-list `category` (`None` groups under
//! `"Uncategorized"`) and by primary vendor (`None`, or a vendor
//! id with no vendor row, groups under `"No vendor"`). All money
//! is [`rp_domain::Money`] — never floats.

use std::collections::BTreeMap;

use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;

/// Stock status of one product line at the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockStatus {
    /// On hand above zero.
    InStock,
    /// On hand exactly zero (may still have stock on order /
    /// in transit / committed).
    OutOfStock,
    /// On hand below zero — flagged, valued with its sign.
    Negative,
}

impl StockStatus {
    /// The wire / CSV spelling (`in_stock`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InStock => "in_stock",
            Self::OutOfStock => "out_of_stock",
            Self::Negative => "negative",
        }
    }

    fn of(on_hand: Decimal) -> Self {
        if on_hand < Decimal::ZERO {
            Self::Negative
        } else if on_hand > Decimal::ZERO {
            Self::InStock
        } else {
            Self::OutOfStock
        }
    }
}

/// One product's stock position and valuation at the store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryValuationRow {
    pub product_id: Uuid,
    pub sku: String,
    pub name: String,
    pub base_uom: String,
    /// Price-list category, `None` when the product carries none
    /// (grouped under `"Uncategorized"` in `by_category`).
    pub category: Option<String>,
    pub vendor_id: Option<Uuid>,
    /// Primary vendor's display name (falling back to its PO
    /// name), `None` when the product has no primary vendor or
    /// the vendor row is gone.
    pub vendor_name: Option<String>,
    pub on_hand: Decimal,
    pub committed: Decimal,
    pub on_order: Decimal,
    pub in_transit: Decimal,
    /// `on_hand - committed`.
    pub available: Decimal,
    /// Unit cost the line is valued at (`products.avg_cost`).
    pub unit_cost: Money,
    pub list_price: Money,
    /// `on_hand * unit_cost`, signed.
    pub extended_cost: Money,
    /// `on_hand * list_price`, signed.
    pub extended_retail: Money,
    pub status: StockStatus,
    /// `on_hand < 0` — the negative-stock flag.
    pub negative_stock: bool,
}

/// One category / vendor group total. `group` is the display
/// label (`"Uncategorized"` / `"No vendor"` for the ungrouped
/// lines); totals are the exact sum of the group's rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryValuationGroup {
    pub group: String,
    pub product_count: u32,
    pub negative_count: u32,
    pub total_qty: Decimal,
    pub extended_cost: Money,
    pub extended_retail: Money,
}

/// Headline numbers for the report. Status counts cover every
/// product of the org (`total_products`); money/qty totals cover
/// the listed rows (zero-balance products contribute zero).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryValuationSummary {
    /// Products listed in `rows` (a non-zero balance component).
    pub row_count: u32,
    /// Every product of the org, listed or not.
    pub total_products: u32,
    pub in_stock_count: u32,
    pub out_of_stock_count: u32,
    pub negative_count: u32,
    /// Sum of on-hand qty over the listed rows, signed.
    pub total_qty: Decimal,
    pub total_extended_cost: Money,
    pub total_extended_retail: Money,
    /// `total_extended_retail - total_extended_cost`.
    pub potential_margin: Money,
}

/// Inventory valuation + stock status for one store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryValuationReport {
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub currency: Currency,
    /// Sorted by SKU.
    pub rows: Vec<InventoryValuationRow>,
    /// Sorted by group label.
    pub by_category: Vec<InventoryValuationGroup>,
    /// Sorted by group label.
    pub by_vendor: Vec<InventoryValuationGroup>,
    pub summary: InventoryValuationSummary,
}

impl InventoryValuationReport {
    /// Plain-text rendering (summary, groups, flagged lines).
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Inventory valuation — store {} — {} product(s) listed of {}, qty {}, cost {}, retail {}, margin {}\n",
            self.store_id,
            self.summary.row_count,
            self.summary.total_products,
            self.summary.total_qty,
            self.summary.total_extended_cost.amount(),
            self.summary.total_extended_retail.amount(),
            self.summary.potential_margin.amount(),
        );
        out.push_str(&format!(
            "Status: {} in stock, {} out of stock, {} negative\n",
            self.summary.in_stock_count,
            self.summary.out_of_stock_count,
            self.summary.negative_count,
        ));
        for (label, groups) in [
            ("By category", &self.by_category),
            ("By vendor", &self.by_vendor),
        ] {
            out.push_str(&format!("{label}:\n"));
            for group in groups {
                out.push_str(&format!(
                    "  {}: {} product(s), qty {}, cost {}, retail {}\n",
                    group.group,
                    group.product_count,
                    group.total_qty,
                    group.extended_cost.amount(),
                    group.extended_retail.amount(),
                ));
            }
        }
        let negative: Vec<&InventoryValuationRow> =
            self.rows.iter().filter(|row| row.negative_stock).collect();
        if !negative.is_empty() {
            out.push_str("Negative stock:\n");
            for row in negative {
                out.push_str(&format!(
                    "  {} ({}): on hand {}, extended cost {}\n",
                    row.sku,
                    row.name,
                    row.on_hand,
                    row.extended_cost.amount(),
                ));
            }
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

/// The valuation listing as CSV (header + one row per product +
/// a `TOTAL` row carrying the summary qty / extended cost /
/// extended retail, so the file reconciles against the JSON).
pub fn render_inventory_valuation_csv(report: &InventoryValuationReport) -> String {
    let mut out = String::from(
        "sku,name,category,vendor,base_uom,on_hand,committed,on_order,in_transit,available,unit_cost,list_price,extended_cost,extended_retail,status,negative_stock\n",
    );
    for row in &report.rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_field(&row.sku),
            csv_field(&row.name),
            csv_field(row.category.as_deref().unwrap_or("Uncategorized")),
            csv_field(row.vendor_name.as_deref().unwrap_or("No vendor")),
            csv_field(&row.base_uom),
            row.on_hand,
            row.committed,
            row.on_order,
            row.in_transit,
            row.available,
            row.unit_cost.amount(),
            row.list_price.amount(),
            row.extended_cost.amount(),
            row.extended_retail.amount(),
            row.status.as_str(),
            row.negative_stock,
        ));
    }
    out.push_str(&format!(
        "TOTAL,,,,,{},,,,,,{},{},,\n",
        report.summary.total_qty,
        report.summary.total_extended_cost.amount(),
        report.summary.total_extended_retail.amount(),
    ));
    out
}

fn group_rows(
    rows: &[InventoryValuationRow],
    currency: Currency,
    key: impl Fn(&InventoryValuationRow) -> String,
) -> Result<Vec<InventoryValuationGroup>, ReportError> {
    let mut groups: BTreeMap<String, InventoryValuationGroup> = BTreeMap::new();
    for row in rows {
        let label = key(row);
        let group = groups
            .entry(label.clone())
            .or_insert_with(|| InventoryValuationGroup {
                group: label,
                product_count: 0,
                negative_count: 0,
                total_qty: Decimal::ZERO,
                extended_cost: Money::zero(currency),
                extended_retail: Money::zero(currency),
            });
        group.product_count += 1;
        if row.negative_stock {
            group.negative_count += 1;
        }
        group.total_qty += row.on_hand;
        group.extended_cost = group.extended_cost.checked_add(row.extended_cost)?;
        group.extended_retail = group.extended_retail.checked_add(row.extended_retail)?;
    }
    Ok(groups.into_values().collect())
}

/// Compute the inventory valuation + stock status report for one
/// store of an org. Read-only; no migration, no writes.
pub async fn inventory_valuation_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    currency: Currency,
) -> Result<InventoryValuationReport, ReportError> {
    let products = rp_db::list_products_for_org(pool, org_id).await?;
    let balances = rp_db::inventory_balances(pool, org_id, store_id).await?;
    let vendors = rp_db::list_vendors_for_org(pool, org_id).await?;
    let vendor_name = |vendor_id: Option<Uuid>| -> Option<String> {
        let vendor_id = vendor_id?;
        vendors
            .iter()
            .find(|vendor| vendor.id == vendor_id)
            .map(|vendor| {
                vendor
                    .display_name
                    .clone()
                    .unwrap_or_else(|| vendor.name.clone())
            })
    };

    let mut summary = InventoryValuationSummary {
        row_count: 0,
        total_products: u32::try_from(products.len()).unwrap_or(u32::MAX),
        in_stock_count: 0,
        out_of_stock_count: 0,
        negative_count: 0,
        total_qty: Decimal::ZERO,
        total_extended_cost: Money::zero(currency),
        total_extended_retail: Money::zero(currency),
        potential_margin: Money::zero(currency),
    };
    let mut rows = Vec::new();
    for balance in &balances {
        match StockStatus::of(balance.on_hand) {
            StockStatus::InStock => summary.in_stock_count += 1,
            StockStatus::OutOfStock => summary.out_of_stock_count += 1,
            StockStatus::Negative => summary.negative_count += 1,
        }
        if balance.on_hand == Decimal::ZERO
            && balance.committed == Decimal::ZERO
            && balance.on_order == Decimal::ZERO
            && balance.in_transit == Decimal::ZERO
        {
            continue;
        }
        // `inventory_balances` is built from the same product
        // list, so the product is always present; a miss would
        // mean the two reads raced a delete, and the balance
        // (with its standard cost) is still valued rather than
        // dropped.
        let product = products.iter().find(|p| p.id == balance.product_id);
        let unit_cost = Money::new(
            product.map_or(balance.standard_cost, |p| p.avg_cost),
            currency,
        );
        let list_price = Money::new(balance.list_price, currency);
        let row = InventoryValuationRow {
            product_id: balance.product_id,
            sku: balance.sku.clone(),
            name: balance.name.clone(),
            base_uom: balance.base_uom.clone(),
            category: balance.category.clone(),
            vendor_id: product.and_then(|p| p.primary_vendor_id),
            vendor_name: vendor_name(product.and_then(|p| p.primary_vendor_id)),
            on_hand: balance.on_hand,
            committed: balance.committed,
            on_order: balance.on_order,
            in_transit: balance.in_transit,
            available: balance.on_hand - balance.committed,
            unit_cost,
            list_price,
            extended_cost: Money::new(balance.on_hand * unit_cost.amount(), currency),
            extended_retail: Money::new(balance.on_hand * list_price.amount(), currency),
            status: StockStatus::of(balance.on_hand),
            negative_stock: balance.on_hand < Decimal::ZERO,
        };
        summary.total_qty += row.on_hand;
        summary.total_extended_cost = summary.total_extended_cost.checked_add(row.extended_cost)?;
        summary.total_extended_retail = summary
            .total_extended_retail
            .checked_add(row.extended_retail)?;
        rows.push(row);
    }
    rows.sort_by(|a, b| a.sku.cmp(&b.sku));
    summary.row_count = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    summary.potential_margin = summary
        .total_extended_retail
        .checked_sub(summary.total_extended_cost)?;

    let by_category = group_rows(&rows, currency, |row| {
        row.category
            .clone()
            .unwrap_or_else(|| "Uncategorized".to_string())
    })?;
    let by_vendor = group_rows(&rows, currency, |row| {
        row.vendor_name
            .clone()
            .unwrap_or_else(|| "No vendor".to_string())
    })?;

    Ok(InventoryValuationReport {
        org_id,
        store_id,
        currency,
        rows,
        by_category,
        by_vendor,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::Utc;
    use rp_db::models::{InventoryLedgerEntry, Organization, Product, Store, Vendor};
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    const ORG: u128 = 0x2000;
    const STORE: u128 = 0x1000;

    #[allow(clippy::too_many_arguments)]
    fn product(
        id: u128,
        sku: &str,
        category: Option<&str>,
        vendor_id: Option<Uuid>,
        avg_cost: &str,
        list_price: &str,
    ) -> Product {
        Product {
            id: Uuid::from_u128(id),
            org_id: Uuid::from_u128(ORG),
            sku: sku.to_string(),
            manufacturer_code: None,
            name: format!("{sku} name"),
            department_id: Uuid::now_v7(),
            class_id: None,
            product_line_id: None,
            primary_vendor_id: vendor_id,
            product_type: "paint_base".to_string(),
            base_uom: "gal".to_string(),
            list_price: dec(list_price),
            standard_cost: dec(avg_cost),
            avg_cost: dec(avg_cost),
            min_margin_pct: None,
            sheen: None,
            paint_base_code: None,
            container_volume_ml: None,
            eco_fee_category: None,
            tax_class_id: Uuid::now_v7(),
            prompt_template_id: None,
            upc: None,
            category: category.map(str::to_string),
            line_code: None,
            color_name: None,
            size_code: None,
            source_metadata: None,
            is_active: true,
            map: None,
            msrp: None,
            merged_into: None,
            merged_at: None,
        }
    }

    async fn delta(
        pool: &rp_db::AnyPool,
        product_id: u128,
        on_hand: &str,
        committed: &str,
        on_order: &str,
    ) {
        rp_db::insert_inventory_delta(
            pool,
            &InventoryLedgerEntry {
                id: Uuid::now_v7(),
                org_id: Uuid::from_u128(ORG),
                store_id: Uuid::from_u128(STORE),
                product_id: Uuid::from_u128(product_id),
                lot_number: None,
                delta_on_hand: dec(on_hand),
                delta_committed: dec(committed),
                delta_on_order: dec(on_order),
                delta_in_transit: Decimal::ZERO,
                unit_cost: Decimal::ZERO,
                reason_type: "po_receive".to_string(),
                reference_id: Uuid::now_v7(),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
    }

    /// Hand-checked fixture (Wave 6 #25 exit criteria):
    ///
    /// * A-1 INTERIOR / Benjamin Moore, cost 40.25, list 79.99:
    ///   +12 received, −2 sold, 2 committed → on hand 10,
    ///   extended cost 402.50, extended retail 799.90.
    /// * B-1 INTERIOR / Benjamin Moore, cost 12.50, list 24.00:
    ///   −3 sold with no receipt → on hand −3 (negative,
    ///   flagged), extended cost −37.50, retail −72.00.
    /// * C-1 EXTERIOR / Bennett, cost 33.33, list 59.95:
    ///   on hand 2.5 → cost 83.325, retail 149.875.
    /// * D-1 no category / no vendor, cost 5.00, list 9.00:
    ///   on hand 0, on order 4 → out of stock, extended 0.
    /// * E-1 INTERIOR / Benjamin Moore: no ledger rows at all →
    ///   not listed, still counted out of stock.
    ///
    /// Totals: qty 10 − 3 + 2.5 + 0 = 9.5; cost 402.50 − 37.50
    /// + 83.325 = 448.325; retail 799.90 − 72.00 + 149.875
    ///   = 877.775; margin 877.775 − 448.325 = 429.45.
    async fn seed_fixture(pool: &rp_db::AnyPool) {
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
        rp_db::insert_store(
            pool,
            &Store {
                id: Uuid::from_u128(STORE),
                org_id: Uuid::from_u128(ORG),
                code: "MAIN".to_string(),
                name: "Main Store".to_string(),
                country_code: "US".to_string(),
                region_code: "CA".to_string(),
                postal_code: "90210".to_string(),
                currency: "USD".to_string(),
                tax_zone_id: Uuid::now_v7(),
                timezone: "UTC".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
        let bm = Uuid::from_u128(0x4000);
        let bennett = Uuid::from_u128(0x4001);
        for (id, name) in [(bm, "Benjamin Moore"), (bennett, "Bennett")] {
            rp_db::insert_vendor(
                pool,
                &Vendor {
                    id,
                    org_id: Uuid::from_u128(ORG),
                    name: name.to_string(),
                    display_name: Some(name.to_string()),
                    contact_name: None,
                    email: None,
                    phone: None,
                    edi_enabled: false,
                    created_at: Utc::now(),
                },
            )
            .await
            .unwrap();
        }
        for p in [
            product(0x3000, "A-1", Some("INTERIOR"), Some(bm), "40.25", "79.99"),
            product(0x3001, "B-1", Some("INTERIOR"), Some(bm), "12.50", "24.00"),
            product(
                0x3002,
                "C-1",
                Some("EXTERIOR"),
                Some(bennett),
                "33.33",
                "59.95",
            ),
            product(0x3003, "D-1", None, None, "5.00", "9.00"),
            product(0x3004, "E-1", Some("INTERIOR"), Some(bm), "10.00", "20.00"),
        ] {
            rp_db::insert_product(pool, &p).await.unwrap();
        }
        delta(pool, 0x3000, "12", "0", "0").await;
        delta(pool, 0x3000, "-2", "2", "0").await;
        delta(pool, 0x3001, "-3", "0", "0").await;
        delta(pool, 0x3002, "2.5", "0", "0").await;
        delta(pool, 0x3003, "0", "0", "4").await;
    }

    #[tokio::test]
    async fn valuation_reconciles_to_the_cent_and_flags_negative() {
        let pool = test_pool().await;
        seed_fixture(&pool).await;
        let report = inventory_valuation_report(
            &pool,
            Uuid::from_u128(ORG),
            Uuid::from_u128(STORE),
            Currency::Usd,
        )
        .await
        .unwrap();

        // E-1 (no balances) is not listed; the other four are,
        // sorted by SKU.
        let skus: Vec<&str> = report.rows.iter().map(|r| r.sku.as_str()).collect();
        assert_eq!(skus, ["A-1", "B-1", "C-1", "D-1"]);
        let row = |sku: &str| report.rows.iter().find(|r| r.sku == sku).unwrap();

        let a = row("A-1");
        assert_eq!(a.on_hand, dec("10"));
        assert_eq!(a.committed, dec("2"));
        assert_eq!(a.available, dec("8"));
        assert_eq!(a.unit_cost.amount(), dec("40.2500"));
        assert_eq!(a.list_price.amount(), dec("79.9900"));
        assert_eq!(a.extended_cost.amount(), dec("402.5000"));
        assert_eq!(a.extended_retail.amount(), dec("799.9000"));
        assert_eq!(a.status, StockStatus::InStock);
        assert!(!a.negative_stock);
        assert_eq!(a.vendor_name.as_deref(), Some("Benjamin Moore"));

        let b = row("B-1");
        assert_eq!(b.on_hand, dec("-3"));
        assert_eq!(b.extended_cost.amount(), dec("-37.5000"));
        assert_eq!(b.extended_retail.amount(), dec("-72.0000"));
        assert_eq!(b.status, StockStatus::Negative);
        assert!(b.negative_stock);

        let c = row("C-1");
        assert_eq!(c.on_hand, dec("2.5"));
        assert_eq!(c.extended_cost.amount(), dec("83.3250"));
        assert_eq!(c.extended_retail.amount(), dec("149.8750"));

        let d = row("D-1");
        assert_eq!(d.on_hand, Decimal::ZERO);
        assert_eq!(d.on_order, dec("4"));
        assert_eq!(d.status, StockStatus::OutOfStock);
        assert_eq!(d.category, None);
        assert_eq!(d.vendor_name, None);
        assert_eq!(d.extended_cost.amount(), Decimal::ZERO);

        // Summary reconciles with the hand-checked totals.
        assert_eq!(report.summary.row_count, 4);
        assert_eq!(report.summary.total_products, 5);
        assert_eq!(report.summary.in_stock_count, 2);
        assert_eq!(report.summary.out_of_stock_count, 2);
        assert_eq!(report.summary.negative_count, 1);
        assert_eq!(report.summary.total_qty, dec("9.5"));
        assert_eq!(report.summary.total_extended_cost.amount(), dec("448.3250"));
        assert_eq!(
            report.summary.total_extended_retail.amount(),
            dec("877.7750")
        );
        assert_eq!(report.summary.potential_margin.amount(), dec("429.4500"));

        // Category groups: INTERIOR = A+B (qty 7, cost 365.00,
        // retail 727.90, one negative), EXTERIOR = C,
        // Uncategorized = D. Group sums equal the summary.
        let cat = |name: &str| {
            report
                .by_category
                .iter()
                .find(|g| g.group == name)
                .unwrap_or_else(|| panic!("no category group {name}"))
        };
        assert_eq!(cat("INTERIOR").product_count, 2);
        assert_eq!(cat("INTERIOR").negative_count, 1);
        assert_eq!(cat("INTERIOR").total_qty, dec("7"));
        assert_eq!(cat("INTERIOR").extended_cost.amount(), dec("365.0000"));
        assert_eq!(cat("INTERIOR").extended_retail.amount(), dec("727.9000"));
        assert_eq!(cat("EXTERIOR").extended_cost.amount(), dec("83.3250"));
        assert_eq!(cat("Uncategorized").product_count, 1);
        let group_cost: Decimal = report
            .by_category
            .iter()
            .map(|g| g.extended_cost.amount())
            .sum();
        assert_eq!(group_cost, report.summary.total_extended_cost.amount());

        // Vendor groups mirror the same split.
        let vendor = |name: &str| {
            report
                .by_vendor
                .iter()
                .find(|g| g.group == name)
                .unwrap_or_else(|| panic!("no vendor group {name}"))
        };
        assert_eq!(
            vendor("Benjamin Moore").extended_cost.amount(),
            dec("365.0000")
        );
        assert_eq!(vendor("Bennett").extended_retail.amount(), dec("149.8750"));
        assert_eq!(vendor("No vendor").product_count, 1);
        let vendor_retail: Decimal = report
            .by_vendor
            .iter()
            .map(|g| g.extended_retail.amount())
            .sum();
        assert_eq!(vendor_retail, report.summary.total_extended_retail.amount());

        // CSV: header, flagged negative row, TOTAL row matching
        // the JSON summary exactly.
        let csv = render_inventory_valuation_csv(&report);
        assert!(csv.starts_with(
            "sku,name,category,vendor,base_uom,on_hand,committed,on_order,in_transit,available,unit_cost,list_price,extended_cost,extended_retail,status,negative_stock\n"
        ));
        assert!(csv.contains(
            "B-1,B-1 name,INTERIOR,Benjamin Moore,gal,-3,0,0,0,-3,12.5000,24.0000,-37.5000,-72.0000,negative,true\n"
        ));
        assert!(csv.contains("D-1,D-1 name,Uncategorized,No vendor,gal,0,0,4,0,0,"));
        assert!(csv.ends_with("TOTAL,,,,,9.5,,,,,,448.3250,877.7750,,\n"));
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["summary"]["total_extended_cost"]["amount"], "448.3250");
        assert_eq!(json["rows"][1]["status"], "negative");
        assert_eq!(json["rows"][1]["negative_stock"], true);
        assert!(report.render_text().contains("1 negative"));
    }

    #[tokio::test]
    async fn valuation_empty_org_reports_zeroes() {
        let pool = test_pool().await;
        let report = inventory_valuation_report(
            &pool,
            Uuid::from_u128(ORG),
            Uuid::from_u128(STORE),
            Currency::Cad,
        )
        .await
        .unwrap();
        assert!(report.rows.is_empty());
        assert!(report.by_category.is_empty());
        assert!(report.by_vendor.is_empty());
        assert_eq!(report.summary.total_products, 0);
        assert_eq!(report.summary.total_extended_cost.amount(), Decimal::ZERO);
        assert_eq!(
            render_inventory_valuation_csv(&report),
            "sku,name,category,vendor,base_uom,on_hand,committed,on_order,in_transit,available,unit_cost,list_price,extended_cost,extended_retail,status,negative_stock\nTOTAL,,,,,0,,,,,,0.0000,0.0000,,\n"
        );
    }
}
