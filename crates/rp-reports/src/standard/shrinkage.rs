use std::collections::BTreeMap;

use chrono::NaiveDate;
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::check_range;
use crate::csv::csv_field;
use crate::error::ReportError;
use crate::tz::{local_date, store_timezone};

// --- shrinkage / adjustments ------------------------------------------------

/// Ledger reasons that are not adjustments.
const NON_ADJUSTMENT_REASONS: [&str; 9] = [
    "sale",
    "return",
    "po_receive",
    "receipt",
    "receive",
    "transfer",
    "order",
    "migration",
    "merge",
];

/// One (store, ledger reason, count-line reason) group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShrinkageRow {
    pub store_id: Uuid,
    pub store_code: String,
    /// Raw ledger `reason_type` (`count_adj`, …).
    pub reason_type: String,
    /// Count line's reason note when recorded, else empty.
    pub reason: String,
    pub entry_count: u32,
    /// Signed net quantity delta.
    pub qty_delta: Decimal,
    /// Signed value at cost (`delta * unit_cost` summed).
    pub value_at_cost: Money,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShrinkageReport {
    pub org_id: Uuid,
    /// `None` is every store in the org.
    pub store_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub timezone: String,
    /// Largest loss (most negative value) first.
    pub rows: Vec<ShrinkageRow>,
    pub total: ShrinkageRow,
}

impl ShrinkageReport {
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Shrinkage / adjustments — {} to {} ({})\n",
            self.from, self.to, self.timezone
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {} {} {}: {} entr(ies), qty {}, value {}\n",
                row.store_code,
                row.reason_type,
                row.reason,
                row.entry_count,
                row.qty_delta,
                row.value_at_cost.amount()
            ));
        }
        out.push_str(&format!(
            "  TOTAL: qty {}, value {}\n",
            self.total.qty_delta,
            self.total.value_at_cost.amount()
        ));
        out
    }
}

pub async fn shrinkage_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
    currency: Currency,
) -> Result<ShrinkageReport, ReportError> {
    check_range(from, to)?;
    let (timezone, tz) = match store_id {
        Some(id) => store_timezone(pool, id).await?,
        None => ("UTC".to_string(), chrono_tz::Tz::UTC),
    };
    let movements = rp_db::list_inventory_movements(
        pool,
        &rp_db::InventoryMovementFilter {
            org_id,
            store_id,
            product_id: None,
            from: None,
            to: None,
        },
    )
    .await?;

    #[derive(Default)]
    struct Acc {
        store_code: String,
        count: u32,
        qty: Decimal,
        value: Decimal,
    }
    let mut accs: BTreeMap<(Uuid, String, String), Acc> = BTreeMap::new();
    for movement in &movements {
        if NON_ADJUSTMENT_REASONS.contains(&movement.reason_type.as_str()) {
            continue;
        }
        let day = local_date(movement.created_at, tz);
        if day < from || day > to {
            continue;
        }
        let reason = movement
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_default()
            .to_string();
        let acc = accs
            .entry((movement.store_id, movement.reason_type.clone(), reason))
            .or_default();
        if acc.store_code.is_empty() {
            acc.store_code = movement.store_code.clone().unwrap_or_default();
        }
        acc.count += 1;
        acc.qty += movement.delta_on_hand;
        acc.value += movement.delta_on_hand * movement.unit_cost;
    }

    let mut total = ShrinkageRow {
        store_id: store_id.unwrap_or(Uuid::nil()),
        store_code: "TOTAL".to_string(),
        reason_type: String::new(),
        reason: String::new(),
        entry_count: 0,
        qty_delta: Decimal::ZERO,
        value_at_cost: Money::zero(currency),
    };
    let mut rows = Vec::with_capacity(accs.len());
    for ((row_store_id, reason_type, reason), acc) in accs {
        total.entry_count += acc.count;
        total.qty_delta += acc.qty;
        total.value_at_cost = Money::new(total.value_at_cost.amount() + acc.value, currency);
        rows.push(ShrinkageRow {
            store_id: row_store_id,
            store_code: acc.store_code,
            reason_type,
            reason,
            entry_count: acc.count,
            qty_delta: acc.qty,
            value_at_cost: Money::new(acc.value, currency),
        });
    }
    rows.sort_by(|a, b| {
        a.value_at_cost
            .amount()
            .cmp(&b.value_at_cost.amount())
            .then(a.store_code.cmp(&b.store_code))
            .then(a.reason_type.cmp(&b.reason_type))
            .then(a.reason.cmp(&b.reason))
    });
    Ok(ShrinkageReport {
        org_id,
        store_id,
        from,
        to,
        timezone,
        rows,
        total,
    })
}

pub fn render_shrinkage_csv(report: &ShrinkageReport) -> String {
    let mut out = String::from(
        "store_id,store_code,reason_type,reason,entry_count,qty_delta,value_at_cost\n",
    );
    for row in report.rows.iter().chain(std::iter::once(&report.total)) {
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            if row.store_code == "TOTAL" {
                String::new()
            } else {
                row.store_id.to_string()
            },
            csv_field(&row.store_code),
            csv_field(&row.reason_type),
            csv_field(&row.reason),
            row.entry_count,
            row.qty_delta,
            row.value_at_cost.amount(),
        ));
    }
    out
}
