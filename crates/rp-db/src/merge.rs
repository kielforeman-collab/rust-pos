//! Merge customers / merge inventory (Wave 9 #12, migration
//! `0040`): fold a duplicate customer or product into a survivor.
//!
//! FK inventory (re-derived from migrations `0001`–`0039`, 87
//! tables, both dialects). Referencing columns repointed to the
//! survivor in ONE transaction:
//!
//! * Customer (15): `appointments.customer_id`,
//!   `ar_ledger.customer_id`, `crm_activities.customer_id`,
//!   `customer_jobs.customer_id` (UNIQUE with `job_code`),
//!   `deliveries.customer_id`, `discount_cards.customer_id`,
//!   `email_sent_log.customer_id`, `order_deposits.customer_id`,
//!   `portal_payments.customer_id`, `pricing_rules.customer_id`,
//!   `sessions.customer_id`, `statements.customer_id` (UNIQUE with
//!   the period), `tint_formulas.customer_id`,
//!   `transactions.customer_id`, `users.portal_customer_id`.
//!   Job ids never change, so `job_id` references
//!   (`transactions`, `ar_ledger`, `tint_formulas`,
//!   `pricing_rules`) stay valid untouched.
//! * Product (16): `count_lines.product_id`,
//!   `count_snapshots.product_id` (UNIQUE with `count_id`),
//!   `inventory_ledger.product_id`, `price_exceptions.product_id`,
//!   `pricing_rules.product_id`, `product_barcodes.product_id`,
//!   `product_uoms.product_id` (UNIQUE with `uom_code`),
//!   `promotions.product_id`, `prompt_assignments.product_id`,
//!   `purchase_order_lines.product_id`,
//!   `reorder_points.product_id` (UNIQUE with `store_id`),
//!   `spiffs.product_id`, `tint_formulas.base_product_id`,
//!   `transaction_lines.product_id`, `transfer_lines.product_id`,
//!   `wallpaper_book_index.product_id`.
//!
//! JSON / text references, decided explicitly:
//!
//! * Live `pos_holds.payload_json` (a parked `SaleInput`) is
//!   rewritten to the survivor in the same transaction — a parked
//!   cart must transact against the survivor. A payload that does
//!   not parse is left alone; checkout's merged-away guard then
//!   rejects it if it names the duplicate.
//! * Historical payloads stay history, never rewritten:
//!   `audit_logs` (`entity_id`, before/after JSON) and the sync
//!   tables (`sync_outbox`, `sync_applied_entries`,
//!   `sync_conflicts` payloads / aggregate ids). The merge itself
//!   appends a `merge_log` row plus an audit row naming both ids,
//!   so the trail from duplicate to survivor is explicit.
//!   Reference-snapshot sync carries `merged_into`/`merged_at`
//!   on the customer/product rows and the `merge_log` row
//!   itself as its own reference type (applied last on pull);
//!   the receiving node runs [`apply_remote_merge`], which
//!   repoints its referencing rows with this same engine, so a
//!   merge propagates edge -> HQ -> edge. A duplicate snapshot
//!   stamped `merged_into` may arrive before its `merge_log`
//!   row: the stamp alone rejects the duplicate at the till,
//!   and the later `merge_log` apply still repoints every
//!   referencing row, so the final state is fully merged in
//!   either order.
//!
//! Collision rules (deterministic, previewed, tested):
//!
//! * `customer_jobs` job-code clash: the duplicate's job keeps its
//!   id and is renamed `<code>-MERGED-<n>` (smallest free `n >= 2`).
//! * `statements` same period: totals fold into the survivor's
//!   frozen statement (opening/charges/payments/finance/closing
//!   and each aging bucket summed as `Decimal`; `pdf_sha256`
//!   cleared because the rendered PDF no longer matches), the
//!   duplicate statement row is deleted.
//! * `count_snapshots` same count: quantities sum; unit cost is
//!   the quantity-weighted average (survivor's cost when the
//!   summed quantity is zero); duplicate row deleted.
//!   `count_lines` has no unique constraint — lines just repoint.
//! * `product_uoms` same UOM: survivor's row wins, duplicate's is
//!   deleted (one conversion factor per UOM survives).
//! * `reorder_points` same store: min/max/reorder quantities sum
//!   (the combined product needs the combined shelf), duplicate
//!   row deleted.
//! * `prompt_assignments` same group: duplicate assignment is
//!   deleted instead of creating an exact duplicate row.
//! * `product_barcodes` cannot clash (barcode is unique per org
//!   already); barcodes simply repoint, so scanning the
//!   duplicate's barcode finds the survivor.
//! * Survivor fields win, with one inheritance: a survivor
//!   customer with no `tax_exempt_group_id` inherits the
//!   duplicate's (losing a tax-exempt group silently would start
//!   charging tax). Credit limit / price level / product price
//!   and cost stay the survivor's — the preview names both sides
//!   so the Admin picks the right survivor.
//!
//! The duplicate row is kept: `merged_into` + `merged_at` set,
//! product `is_active` cleared, customer charge/portal disabled.
//! Checkout / returns reject merged-away ids
//! ([`ensure_customer_not_merged`] / [`ensure_products_not_merged`]).
//! Re-merging either side, self-merge and cross-org merges fail
//! before any write. Money and quantities are `Decimal` only.

use std::collections::{BTreeMap, HashSet};
use std::str::FromStr;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Row};
use uuid::Uuid;

use crate::audit::{NewAuditLog, action, insert_audit_log_exec};
use crate::codec::{dec_str, dt_str, i64_col, opt_text_col, text_col, uuid_str};
use crate::error::DbError;

/// Customer referencing columns: `(table, column)`. Order is the
/// preview/report order.
pub const CUSTOMER_REFERENCES: &[(&str, &str)] = &[
    ("appointments", "customer_id"),
    ("ar_ledger", "customer_id"),
    ("crm_activities", "customer_id"),
    ("customer_jobs", "customer_id"),
    ("customer_contacts", "customer_id"),
    ("deliveries", "customer_id"),
    ("discount_cards", "customer_id"),
    ("email_sent_log", "customer_id"),
    ("order_deposits", "customer_id"),
    ("portal_payments", "customer_id"),
    ("pricing_rules", "customer_id"),
    ("sessions", "customer_id"),
    ("statements", "customer_id"),
    ("tint_formulas", "customer_id"),
    ("transactions", "customer_id"),
    ("users", "portal_customer_id"),
];

/// Product referencing columns: `(table, column)`.
pub const PRODUCT_REFERENCES: &[(&str, &str)] = &[
    ("count_lines", "product_id"),
    ("count_snapshots", "product_id"),
    ("inventory_ledger", "product_id"),
    ("price_exceptions", "product_id"),
    ("pricing_rules", "product_id"),
    ("product_barcodes", "product_id"),
    ("product_uoms", "product_id"),
    ("promotions", "product_id"),
    ("prompt_assignments", "product_id"),
    ("purchase_order_lines", "product_id"),
    ("reorder_points", "product_id"),
    ("spiffs", "product_id"),
    ("tint_formulas", "base_product_id"),
    ("transaction_lines", "product_id"),
    ("transfer_lines", "product_id"),
    ("wallpaper_book_index", "product_id"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeKind {
    Customer,
    Product,
}

impl MergeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MergeKind::Customer => "customer",
            MergeKind::Product => "product",
        }
    }
}

/// Rows referencing one side in one table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeTableCount {
    pub table: String,
    pub survivor_rows: i64,
    pub duplicate_rows: i64,
}

/// Reconciliation totals for one side (or both combined).
/// `ar_balance` is the signed sum of `ar_ledger.amount`
/// (charges positive, payments/credits negative);
/// `invoice_count` counts `transactions` for a customer and
/// distinct invoiced transactions (`transaction_lines`) for a
/// product; `on_hand` sums `inventory_ledger.delta_on_hand`
/// across stores. The inapplicable total is exact zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeTotals {
    pub ar_balance: Decimal,
    pub invoice_count: i64,
    pub on_hand: Decimal,
}

impl MergeTotals {
    fn plus(&self, other: &Self) -> Self {
        Self {
            ar_balance: self.ar_balance + other.ar_balance,
            invoice_count: self.invoice_count + other.invoice_count,
            on_hand: self.on_hand + other.on_hand,
        }
    }
}

/// Unique-collision handling the merge will perform, counted in
/// the preview so the Admin confirms with eyes open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeCollisions {
    pub job_code_renames: i64,
    pub statement_period_merges: i64,
    pub count_snapshot_merges: i64,
    pub product_uom_drops: i64,
    pub reorder_point_merges: i64,
    pub prompt_assignment_drops: i64,
    pub pos_holds_rewritten: i64,
    pub tax_exempt_group_inherited: bool,
}

/// Exact preview of a merge: per-table row counts (including a
/// `pos_holds` pseudo-row for live parked carts naming the
/// duplicate), both sides' totals and the combined totals the
/// survivor must show afterwards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergePreview {
    pub kind: MergeKind,
    pub survivor_id: Uuid,
    pub duplicate_id: Uuid,
    pub survivor_label: String,
    pub duplicate_label: String,
    pub tables: Vec<MergeTableCount>,
    pub survivor_totals: MergeTotals,
    pub duplicate_totals: MergeTotals,
    pub combined_totals: MergeTotals,
    pub collisions: MergeCollisions,
}

/// Rows actually processed per table by an executed merge
/// (repointed + collision-merged/dropped). Equals the preview's
/// `duplicate_rows` for every table — enforced before commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeMovedCount {
    pub table: String,
    pub moved_rows: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeOutcome {
    pub merge_log_id: Uuid,
    pub preview: MergePreview,
    pub moved: Vec<MergeMovedCount>,
}

struct Side {
    label: String,
    tax_exempt_group_id: Option<String>,
    merged_into: Option<Uuid>,
}

async fn fetch_side(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    org_id: Uuid,
    id: Uuid,
    role: &str,
) -> Result<Side, DbError> {
    let sql = match kind {
        MergeKind::Customer => {
            "SELECT org_id, merged_into, account_number, company_name, first_name, last_name, tax_exempt_group_id FROM customers WHERE id = $1"
        }
        MergeKind::Product => "SELECT org_id, merged_into, sku, name FROM products WHERE id = $1",
    };
    let row = sqlx::query(sql)
        .bind(uuid_str(id))
        .fetch_optional(&mut **conn)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("{} {id}", kind.as_str())))?;
    let row_org = text_col(&row, "org_id")?;
    if row_org != uuid_str(org_id) {
        return Err(DbError::InvalidData(format!(
            "{} {id} belongs to another organization; cross-org merge refused",
            kind.as_str()
        )));
    }
    let _ = role;
    let merged_into = match opt_text_col(&row, "merged_into")? {
        None => None,
        Some(text) => Some(
            Uuid::parse_str(&text)
                .map_err(|e| DbError::InvalidData(format!("merged_into is not a UUID: {e}")))?,
        ),
    };
    let (label, tax_exempt_group_id) = match kind {
        MergeKind::Customer => {
            let account = text_col(&row, "account_number")?;
            let company = opt_text_col(&row, "company_name")?;
            let person = [
                opt_text_col(&row, "first_name")?,
                opt_text_col(&row, "last_name")?,
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            let name = company.filter(|c| !c.trim().is_empty()).unwrap_or(person);
            let label = if name.trim().is_empty() {
                account
            } else {
                format!("{name} ({account})")
            };
            (label, opt_text_col(&row, "tax_exempt_group_id")?)
        }
        MergeKind::Product => (
            format!("{} — {}", text_col(&row, "sku")?, text_col(&row, "name")?),
            None,
        ),
    };
    Ok(Side {
        label,
        tax_exempt_group_id,
        merged_into,
    })
}

async fn count_ref(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    table: &str,
    column: &str,
    id: Uuid,
) -> Result<i64, DbError> {
    // Table/column come only from the const inventories above.
    let sql = format!("SELECT COUNT(*) AS n FROM {table} WHERE {column} = $1");
    let row = sqlx::query(&sql)
        .bind(uuid_str(id))
        .fetch_one(&mut **conn)
        .await?;
    i64_col(&row, "n")
}

async fn sum_decimal(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    sql: &str,
    id: Uuid,
    column: &str,
) -> Result<Decimal, DbError> {
    let rows = sqlx::query(sql)
        .bind(uuid_str(id))
        .fetch_all(&mut **conn)
        .await?;
    let mut total = Decimal::ZERO;
    for row in &rows {
        let text: String = row
            .try_get(column)
            .map_err(|e| DbError::InvalidData(format!("column {column}: {e}")))?;
        total += Decimal::from_str(&text)
            .map_err(|e| DbError::InvalidData(format!("column {column} is not a decimal: {e}")))?;
    }
    Ok(total)
}

async fn totals(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    id: Uuid,
) -> Result<MergeTotals, DbError> {
    match kind {
        MergeKind::Customer => Ok(MergeTotals {
            ar_balance: sum_decimal(
                conn,
                "SELECT amount FROM ar_ledger WHERE customer_id = $1",
                id,
                "amount",
            )
            .await?,
            invoice_count: count_ref(conn, "transactions", "customer_id", id).await?,
            on_hand: Decimal::ZERO,
        }),
        MergeKind::Product => {
            let row = sqlx::query(
                "SELECT COUNT(DISTINCT transaction_id) AS n FROM transaction_lines WHERE product_id = $1",
            )
            .bind(uuid_str(id))
            .fetch_one(&mut **conn)
            .await?;
            Ok(MergeTotals {
                ar_balance: Decimal::ZERO,
                invoice_count: i64_col(&row, "n")?,
                on_hand: sum_decimal(
                    conn,
                    "SELECT delta_on_hand FROM inventory_ledger WHERE product_id = $1",
                    id,
                    "delta_on_hand",
                )
                .await?,
            })
        }
    }
}

/// Does a live parked-cart payload name `id` for this kind?
fn hold_names(payload: &serde_json::Value, kind: MergeKind, id: Uuid) -> bool {
    let needle = uuid_str(id);
    match kind {
        MergeKind::Customer => {
            payload.get("customer_id").and_then(|v| v.as_str()) == Some(needle.as_str())
        }
        MergeKind::Product => {
            payload
                .get("lines")
                .and_then(|v| v.as_array())
                .is_some_and(|lines| {
                    lines.iter().any(|line| {
                        line.get("product_id").and_then(|v| v.as_str()) == Some(needle.as_str())
                    })
                })
        }
    }
}

async fn pos_holds_naming(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    id: Uuid,
) -> Result<Vec<(String, serde_json::Value)>, DbError> {
    let rows = sqlx::query("SELECT id, payload_json FROM pos_holds")
        .fetch_all(&mut **conn)
        .await?;
    let mut named = Vec::new();
    for row in &rows {
        let payload_text = text_col(row, "payload_json")?;
        // Unparseable payloads are left as-is (checkout's
        // merged-away guard is the backstop).
        if let Ok(payload) = serde_json::from_str::<serde_json::Value>(&payload_text)
            && hold_names(&payload, kind, id)
        {
            named.push((text_col(row, "id")?, payload));
        }
    }
    Ok(named)
}

async fn collision_count(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    sql: &str,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<i64, DbError> {
    let row = sqlx::query(sql)
        .bind(uuid_str(survivor_id))
        .bind(uuid_str(duplicate_id))
        .fetch_one(&mut **conn)
        .await?;
    i64_col(&row, "n")
}

async fn preview_on(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    org_id: Uuid,
    survivor_id: Uuid,
    duplicate_id: Uuid,
    relaxed: bool,
) -> Result<MergePreview, DbError> {
    if survivor_id == duplicate_id {
        return Err(DbError::InvalidData(format!(
            "cannot merge a {} into itself",
            kind.as_str()
        )));
    }
    let survivor = fetch_side(conn, kind, org_id, survivor_id, "survivor").await?;
    let duplicate = fetch_side(conn, kind, org_id, duplicate_id, "duplicate").await?;
    if !relaxed {
        // Local merge: re-merging either side is refused. The
        // remote-merge apply passes `relaxed` after its own
        // checks (duplicate already merged into this survivor
        // still needs its referencing rows repointed).
        for (role, side, id) in [
            ("survivor", &survivor, survivor_id),
            ("duplicate", &duplicate, duplicate_id),
        ] {
            if let Some(into) = side.merged_into {
                return Err(DbError::InvalidData(format!(
                    "{role} {} {id} was already merged into {into}; re-merge refused",
                    kind.as_str()
                )));
            }
        }
    }
    let references = match kind {
        MergeKind::Customer => CUSTOMER_REFERENCES,
        MergeKind::Product => PRODUCT_REFERENCES,
    };
    let mut tables = Vec::with_capacity(references.len() + 1);
    for (table, column) in references {
        tables.push(MergeTableCount {
            table: (*table).to_string(),
            survivor_rows: count_ref(conn, table, column, survivor_id).await?,
            duplicate_rows: count_ref(conn, table, column, duplicate_id).await?,
        });
    }
    let holds = pos_holds_naming(conn, kind, duplicate_id).await?;
    tables.push(MergeTableCount {
        table: "pos_holds".to_string(),
        survivor_rows: pos_holds_naming(conn, kind, survivor_id).await?.len() as i64,
        duplicate_rows: holds.len() as i64,
    });
    let mut collisions = MergeCollisions {
        pos_holds_rewritten: holds.len() as i64,
        tax_exempt_group_inherited: kind == MergeKind::Customer
            && survivor.tax_exempt_group_id.is_none()
            && duplicate.tax_exempt_group_id.is_some(),
        ..MergeCollisions::default()
    };
    match kind {
        MergeKind::Customer => {
            collisions.job_code_renames = collision_count(
                conn,
                "SELECT COUNT(*) AS n FROM customer_jobs d WHERE d.customer_id = $2 AND EXISTS (SELECT 1 FROM customer_jobs s WHERE s.customer_id = $1 AND s.job_code = d.job_code)",
                survivor_id,
                duplicate_id,
            )
            .await?;
            collisions.statement_period_merges = collision_count(
                conn,
                "SELECT COUNT(*) AS n FROM statements d WHERE d.customer_id = $2 AND EXISTS (SELECT 1 FROM statements s WHERE s.customer_id = $1 AND s.period_start = d.period_start AND s.period_end = d.period_end)",
                survivor_id,
                duplicate_id,
            )
            .await?;
        }
        MergeKind::Product => {
            collisions.count_snapshot_merges = collision_count(
                conn,
                "SELECT COUNT(*) AS n FROM count_snapshots d WHERE d.product_id = $2 AND EXISTS (SELECT 1 FROM count_snapshots s WHERE s.product_id = $1 AND s.count_id = d.count_id)",
                survivor_id,
                duplicate_id,
            )
            .await?;
            collisions.product_uom_drops = collision_count(
                conn,
                "SELECT COUNT(*) AS n FROM product_uoms d WHERE d.product_id = $2 AND EXISTS (SELECT 1 FROM product_uoms s WHERE s.product_id = $1 AND s.uom_code = d.uom_code)",
                survivor_id,
                duplicate_id,
            )
            .await?;
            collisions.reorder_point_merges = collision_count(
                conn,
                "SELECT COUNT(*) AS n FROM reorder_points d WHERE d.product_id = $2 AND EXISTS (SELECT 1 FROM reorder_points s WHERE s.product_id = $1 AND s.store_id = d.store_id)",
                survivor_id,
                duplicate_id,
            )
            .await?;
            collisions.prompt_assignment_drops = collision_count(
                conn,
                "SELECT COUNT(*) AS n FROM prompt_assignments d WHERE d.product_id = $2 AND EXISTS (SELECT 1 FROM prompt_assignments s WHERE s.product_id = $1 AND s.group_id = d.group_id)",
                survivor_id,
                duplicate_id,
            )
            .await?;
        }
    }
    let survivor_totals = totals(conn, kind, survivor_id).await?;
    let duplicate_totals = totals(conn, kind, duplicate_id).await?;
    let combined_totals = survivor_totals.plus(&duplicate_totals);
    Ok(MergePreview {
        kind,
        survivor_id,
        duplicate_id,
        survivor_label: survivor.label,
        duplicate_label: duplicate.label,
        tables,
        survivor_totals,
        duplicate_totals,
        combined_totals,
        collisions,
    })
}

/// Preview a customer merge (exact counts + totals, no writes).
pub async fn preview_customer_merge(
    pool: &AnyPool,
    org_id: Uuid,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<MergePreview, DbError> {
    let mut conn = pool.begin().await?;
    preview_on(
        &mut conn,
        MergeKind::Customer,
        org_id,
        survivor_id,
        duplicate_id,
        false,
    )
    .await
}

/// Preview a product merge (exact counts + totals, no writes).
pub async fn preview_product_merge(
    pool: &AnyPool,
    org_id: Uuid,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<MergePreview, DbError> {
    let mut conn = pool.begin().await?;
    preview_on(
        &mut conn,
        MergeKind::Product,
        org_id,
        survivor_id,
        duplicate_id,
        false,
    )
    .await
}

// --- execute ---------------------------------------------------------------

async fn bulk_repoint(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    moved: &mut BTreeMap<String, i64>,
    references: &[(&str, &str)],
    skip: &[&str],
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<(), DbError> {
    for (table, column) in references {
        if skip.contains(table) {
            continue;
        }
        // Table/column come only from the const inventories above.
        let sql = format!("UPDATE {table} SET {column} = $1 WHERE {column} = $2");
        let result = sqlx::query(&sql)
            .bind(uuid_str(survivor_id))
            .bind(uuid_str(duplicate_id))
            .execute(&mut **conn)
            .await?;
        moved.insert((*table).to_string(), result.rows_affected() as i64);
    }
    Ok(())
}

async fn rewrite_pos_holds(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<i64, DbError> {
    let holds = pos_holds_naming(conn, kind, duplicate_id).await?;
    let mut rewritten = 0_i64;
    for (hold_id, mut payload) in holds {
        match kind {
            MergeKind::Customer => {
                payload["customer_id"] = serde_json::Value::String(uuid_str(survivor_id));
            }
            MergeKind::Product => {
                if let Some(lines) = payload.get_mut("lines").and_then(|v| v.as_array_mut()) {
                    for line in lines.iter_mut() {
                        if line.get("product_id").and_then(|v| v.as_str())
                            == Some(uuid_str(duplicate_id).as_str())
                        {
                            line["product_id"] = serde_json::Value::String(uuid_str(survivor_id));
                        }
                    }
                }
            }
        }
        let result = sqlx::query("UPDATE pos_holds SET payload_json = $1 WHERE id = $2")
            .bind(payload.to_string())
            .bind(&hold_id)
            .execute(&mut **conn)
            .await?;
        rewritten += result.rows_affected() as i64;
    }
    Ok(rewritten)
}

fn dec_field(row: &sqlx::any::AnyRow, name: &str) -> Result<Decimal, DbError> {
    let text = text_col(row, name)?;
    Decimal::from_str(&text)
        .map_err(|e| DbError::InvalidData(format!("column {name} is not a decimal: {e}")))
}

/// Customer-only collision tables: `customer_jobs` (rename on
/// job-code clash) and `statements` (fold same-period totals).
/// Returns processed counts per table.
async fn merge_customer_collisions(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<BTreeMap<String, i64>, DbError> {
    let mut moved = BTreeMap::new();

    // Jobs: keep ids (job_id references stay valid); rename the
    // duplicate's clashing codes deterministically.
    let survivor_codes: HashSet<String> =
        sqlx::query("SELECT job_code FROM customer_jobs WHERE customer_id = $1")
            .bind(uuid_str(survivor_id))
            .fetch_all(&mut **conn)
            .await?
            .iter()
            .map(|row| text_col(row, "job_code"))
            .collect::<Result<_, _>>()?;
    let duplicate_jobs =
        sqlx::query("SELECT id, job_code FROM customer_jobs WHERE customer_id = $1 ORDER BY job_code ASC, id ASC")
            .bind(uuid_str(duplicate_id))
            .fetch_all(&mut **conn)
            .await?;
    let mut taken: HashSet<String> = survivor_codes.clone();
    for row in &duplicate_jobs {
        taken.insert(text_col(row, "job_code")?);
    }
    let mut jobs_moved = 0_i64;
    for row in &duplicate_jobs {
        let job_id = text_col(row, "id")?;
        let code = text_col(row, "job_code")?;
        let new_code = if survivor_codes.contains(&code) {
            let mut n = 2_i64;
            loop {
                let candidate = format!("{code}-MERGED-{n}");
                if !taken.contains(&candidate) {
                    taken.insert(candidate.clone());
                    break candidate;
                }
                n += 1;
            }
        } else {
            code
        };
        let result =
            sqlx::query("UPDATE customer_jobs SET customer_id = $1, job_code = $2 WHERE id = $3")
                .bind(uuid_str(survivor_id))
                .bind(&new_code)
                .bind(&job_id)
                .execute(&mut **conn)
                .await?;
        jobs_moved += result.rows_affected() as i64;
    }
    moved.insert("customer_jobs".to_string(), jobs_moved);

    // Statements: same period folds into the survivor's frozen
    // statement; other periods repoint as-is.
    let duplicate_statements = sqlx::query(
        "SELECT id, period_start, period_end, opening_balance, charges_total, payments_total, finance_charge_total, closing_balance, aging_json FROM statements WHERE customer_id = $1 ORDER BY period_start ASC, id ASC",
    )
    .bind(uuid_str(duplicate_id))
    .fetch_all(&mut **conn)
    .await?;
    let mut statements_moved = 0_i64;
    for dup in &duplicate_statements {
        let dup_id = text_col(dup, "id")?;
        let period_start = text_col(dup, "period_start")?;
        let period_end = text_col(dup, "period_end")?;
        let survivor_stmt = sqlx::query(
            "SELECT id, opening_balance, charges_total, payments_total, finance_charge_total, closing_balance, aging_json FROM statements WHERE customer_id = $1 AND period_start = $2 AND period_end = $3",
        )
        .bind(uuid_str(survivor_id))
        .bind(&period_start)
        .bind(&period_end)
        .fetch_optional(&mut **conn)
        .await?;
        match survivor_stmt {
            None => {
                sqlx::query("UPDATE statements SET customer_id = $1 WHERE id = $2")
                    .bind(uuid_str(survivor_id))
                    .bind(&dup_id)
                    .execute(&mut **conn)
                    .await?;
            }
            Some(surv) => {
                let mut aging: BTreeMap<String, Decimal> = BTreeMap::new();
                for row in [&surv, dup] {
                    let parsed: serde_json::Value =
                        serde_json::from_str(&text_col(row, "aging_json")?).map_err(|e| {
                            DbError::InvalidData(format!("statement aging_json is not JSON: {e}"))
                        })?;
                    if let Some(map) = parsed.as_object() {
                        for (bucket, value) in map {
                            let amount = value
                                .as_str()
                                .and_then(|s| Decimal::from_str(s).ok())
                                .ok_or_else(|| {
                                    DbError::InvalidData(format!(
                                        "statement aging bucket {bucket} is not a decimal string"
                                    ))
                                })?;
                            *aging.entry(bucket.clone()).or_insert(Decimal::ZERO) += amount;
                        }
                    }
                }
                let aging_json = serde_json::Value::Object(
                    aging
                        .into_iter()
                        .map(|(k, v)| (k, serde_json::Value::String(v.to_string())))
                        .collect(),
                );
                sqlx::query(
                    "UPDATE statements SET opening_balance = $1, charges_total = $2, payments_total = $3, finance_charge_total = $4, closing_balance = $5, aging_json = $6, pdf_sha256 = NULL WHERE id = $7",
                )
                .bind(dec_str(dec_field(&surv, "opening_balance")? + dec_field(dup, "opening_balance")?))
                .bind(dec_str(dec_field(&surv, "charges_total")? + dec_field(dup, "charges_total")?))
                .bind(dec_str(dec_field(&surv, "payments_total")? + dec_field(dup, "payments_total")?))
                .bind(dec_str(dec_field(&surv, "finance_charge_total")? + dec_field(dup, "finance_charge_total")?))
                .bind(dec_str(dec_field(&surv, "closing_balance")? + dec_field(dup, "closing_balance")?))
                .bind(aging_json.to_string())
                .bind(text_col(&surv, "id")?)
                .execute(&mut **conn)
                .await?;
                sqlx::query("DELETE FROM statements WHERE id = $1")
                    .bind(&dup_id)
                    .execute(&mut **conn)
                    .await?;
            }
        }
        statements_moved += 1;
    }
    moved.insert("statements".to_string(), statements_moved);
    Ok(moved)
}

/// Product-only collision tables: `count_snapshots`,
/// `product_uoms`, `reorder_points`, `prompt_assignments`.
async fn merge_product_collisions(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<BTreeMap<String, i64>, DbError> {
    let mut moved = BTreeMap::new();

    // Count snapshots: same count sums quantities, weighted cost.
    let dup_snapshots = sqlx::query(
        "SELECT id, count_id, snapshot_qty, unit_cost FROM count_snapshots WHERE product_id = $1 ORDER BY count_id ASC, id ASC",
    )
    .bind(uuid_str(duplicate_id))
    .fetch_all(&mut **conn)
    .await?;
    let mut n = 0_i64;
    for dup in &dup_snapshots {
        let dup_id = text_col(dup, "id")?;
        let count_id = text_col(dup, "count_id")?;
        let surv = sqlx::query(
            "SELECT id, snapshot_qty, unit_cost FROM count_snapshots WHERE product_id = $1 AND count_id = $2",
        )
        .bind(uuid_str(survivor_id))
        .bind(&count_id)
        .fetch_optional(&mut **conn)
        .await?;
        match surv {
            None => {
                sqlx::query("UPDATE count_snapshots SET product_id = $1 WHERE id = $2")
                    .bind(uuid_str(survivor_id))
                    .bind(&dup_id)
                    .execute(&mut **conn)
                    .await?;
            }
            Some(surv) => {
                let surv_qty = dec_field(&surv, "snapshot_qty")?;
                let dup_qty = dec_field(dup, "snapshot_qty")?;
                let total_qty = surv_qty + dup_qty;
                let unit_cost = if total_qty.is_zero() {
                    dec_field(&surv, "unit_cost")?
                } else {
                    (surv_qty * dec_field(&surv, "unit_cost")?
                        + dup_qty * dec_field(dup, "unit_cost")?)
                        / total_qty
                };
                sqlx::query(
                    "UPDATE count_snapshots SET snapshot_qty = $1, unit_cost = $2 WHERE id = $3",
                )
                .bind(dec_str(total_qty))
                .bind(dec_str(unit_cost))
                .bind(text_col(&surv, "id")?)
                .execute(&mut **conn)
                .await?;
                sqlx::query("DELETE FROM count_snapshots WHERE id = $1")
                    .bind(&dup_id)
                    .execute(&mut **conn)
                    .await?;
            }
        }
        n += 1;
    }
    moved.insert("count_snapshots".to_string(), n);

    // Product UOMs: survivor's conversion wins a same-UOM clash.
    let dup_uoms = sqlx::query(
        "SELECT id, uom_code FROM product_uoms WHERE product_id = $1 ORDER BY uom_code ASC, id ASC",
    )
    .bind(uuid_str(duplicate_id))
    .fetch_all(&mut **conn)
    .await?;
    let mut n = 0_i64;
    for dup in &dup_uoms {
        let dup_id = text_col(dup, "id")?;
        let clash =
            sqlx::query("SELECT id FROM product_uoms WHERE product_id = $1 AND uom_code = $2")
                .bind(uuid_str(survivor_id))
                .bind(text_col(dup, "uom_code")?)
                .fetch_optional(&mut **conn)
                .await?;
        if clash.is_some() {
            sqlx::query("DELETE FROM product_uoms WHERE id = $1")
                .bind(&dup_id)
                .execute(&mut **conn)
                .await?;
        } else {
            sqlx::query("UPDATE product_uoms SET product_id = $1 WHERE id = $2")
                .bind(uuid_str(survivor_id))
                .bind(&dup_id)
                .execute(&mut **conn)
                .await?;
        }
        n += 1;
    }
    moved.insert("product_uoms".to_string(), n);

    // Reorder points: same store sums min/max/reorder.
    let dup_points = sqlx::query(
        "SELECT id, store_id, min_qty, max_qty, reorder_qty FROM reorder_points WHERE product_id = $1 ORDER BY store_id ASC, id ASC",
    )
    .bind(uuid_str(duplicate_id))
    .fetch_all(&mut **conn)
    .await?;
    let mut n = 0_i64;
    for dup in &dup_points {
        let dup_id = text_col(dup, "id")?;
        let surv = sqlx::query(
            "SELECT id, min_qty, max_qty, reorder_qty FROM reorder_points WHERE product_id = $1 AND store_id = $2",
        )
        .bind(uuid_str(survivor_id))
        .bind(text_col(dup, "store_id")?)
        .fetch_optional(&mut **conn)
        .await?;
        match surv {
            None => {
                sqlx::query("UPDATE reorder_points SET product_id = $1 WHERE id = $2")
                    .bind(uuid_str(survivor_id))
                    .bind(&dup_id)
                    .execute(&mut **conn)
                    .await?;
            }
            Some(surv) => {
                sqlx::query(
                    "UPDATE reorder_points SET min_qty = $1, max_qty = $2, reorder_qty = $3 WHERE id = $4",
                )
                .bind(dec_str(dec_field(&surv, "min_qty")? + dec_field(dup, "min_qty")?))
                .bind(dec_str(dec_field(&surv, "max_qty")? + dec_field(dup, "max_qty")?))
                .bind(dec_str(
                    dec_field(&surv, "reorder_qty")? + dec_field(dup, "reorder_qty")?,
                ))
                .bind(text_col(&surv, "id")?)
                .execute(&mut **conn)
                .await?;
                sqlx::query("DELETE FROM reorder_points WHERE id = $1")
                    .bind(&dup_id)
                    .execute(&mut **conn)
                    .await?;
            }
        }
        n += 1;
    }
    moved.insert("reorder_points".to_string(), n);

    // Prompt assignments: same group would duplicate the row.
    let dup_assignments = sqlx::query(
        "SELECT id, group_id FROM prompt_assignments WHERE product_id = $1 ORDER BY group_id ASC, id ASC",
    )
    .bind(uuid_str(duplicate_id))
    .fetch_all(&mut **conn)
    .await?;
    let mut n = 0_i64;
    for dup in &dup_assignments {
        let dup_id = text_col(dup, "id")?;
        let clash = sqlx::query(
            "SELECT id FROM prompt_assignments WHERE product_id = $1 AND group_id = $2",
        )
        .bind(uuid_str(survivor_id))
        .bind(text_col(dup, "group_id")?)
        .fetch_optional(&mut **conn)
        .await?;
        if clash.is_some() {
            sqlx::query("DELETE FROM prompt_assignments WHERE id = $1")
                .bind(&dup_id)
                .execute(&mut **conn)
                .await?;
        } else {
            sqlx::query("UPDATE prompt_assignments SET product_id = $1 WHERE id = $2")
                .bind(uuid_str(survivor_id))
                .bind(&dup_id)
                .execute(&mut **conn)
                .await?;
        }
        n += 1;
    }
    moved.insert("prompt_assignments".to_string(), n);
    Ok(moved)
}

struct MergeRequest {
    kind: MergeKind,
    org_id: Uuid,
    store_id: Option<Uuid>,
    actor_user_id: Uuid,
    /// Effective survivor: referencing rows repoint here. For a
    /// remote merge whose recorded survivor was itself later
    /// merged away, this is the end of that chain.
    survivor_id: Uuid,
    /// Survivor recorded in `merge_log` / stamped into the
    /// duplicate's `merged_into` (== `survivor_id` locally).
    recorded_survivor_id: Uuid,
    duplicate_id: Uuid,
    fail_after_first_write: bool,
    /// Remote apply: keep the origin `merge_log` id, timestamp
    /// and counts verbatim, allow an already-stamped duplicate,
    /// and audit only when something actually changed.
    merge_log_id: Option<Uuid>,
    merge_at: Option<DateTime<Utc>>,
    counts_json_override: Option<String>,
    remote: bool,
}

async fn execute_merge(pool: &AnyPool, request: MergeRequest) -> Result<MergeOutcome, DbError> {
    let mut tx = pool.begin().await?;
    let (outcome, _changed) = execute_merge_on(&mut tx, request).await?;
    tx.commit().await?;
    Ok(outcome)
}

/// The merge itself, on a caller-owned transaction (the local
/// path opens one; HQ ingest joins its batch transaction).
/// Returns the outcome plus whether anything changed (log row
/// inserted, rows moved, duplicate newly stamped, tax group
/// inherited) — a remote replay that changes nothing writes no
/// second audit row.
async fn execute_merge_on(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    request: MergeRequest,
) -> Result<(MergeOutcome, bool), DbError> {
    let MergeRequest {
        kind,
        org_id,
        store_id,
        actor_user_id,
        survivor_id,
        recorded_survivor_id,
        duplicate_id,
        fail_after_first_write,
        merge_log_id,
        merge_at,
        counts_json_override,
        remote,
    } = request;
    let duplicate_was_merged = merged_into_exec(tx, kind, duplicate_id).await?.is_some();
    let mut preview = preview_on(tx, kind, org_id, survivor_id, duplicate_id, remote).await?;
    preview.survivor_id = recorded_survivor_id;
    let mut moved: BTreeMap<String, i64> = BTreeMap::new();
    match kind {
        MergeKind::Customer => {
            moved.extend(merge_customer_collisions(tx, survivor_id, duplicate_id).await?);
            if fail_after_first_write {
                return Err(DbError::InvalidData(
                    "forced merge failure (test hook)".to_string(),
                ));
            }
            bulk_repoint(
                tx,
                &mut moved,
                CUSTOMER_REFERENCES,
                &["customer_jobs", "statements"],
                survivor_id,
                duplicate_id,
            )
            .await?;
            if preview.collisions.tax_exempt_group_inherited {
                sqlx::query(
                    "UPDATE customers SET tax_exempt_group_id = (SELECT tax_exempt_group_id FROM customers WHERE id = $1) WHERE id = $2 AND tax_exempt_group_id IS NULL",
                )
                .bind(uuid_str(duplicate_id))
                .bind(uuid_str(survivor_id))
                .execute(&mut **tx)
                .await?;
            }
        }
        MergeKind::Product => {
            moved.extend(merge_product_collisions(tx, survivor_id, duplicate_id).await?);
            if fail_after_first_write {
                return Err(DbError::InvalidData(
                    "forced merge failure (test hook)".to_string(),
                ));
            }
            bulk_repoint(
                tx,
                &mut moved,
                PRODUCT_REFERENCES,
                &[
                    "count_snapshots",
                    "product_uoms",
                    "reorder_points",
                    "prompt_assignments",
                ],
                survivor_id,
                duplicate_id,
            )
            .await?;
        }
    }
    let holds_rewritten = rewrite_pos_holds(tx, kind, survivor_id, duplicate_id).await?;
    moved.insert("pos_holds".to_string(), holds_rewritten);

    // Preview counts must match what actually moved, table by
    // table, or the whole merge rolls back.
    for table in &preview.tables {
        let actual = moved.get(&table.table).copied().unwrap_or(0);
        if actual != table.duplicate_rows {
            return Err(DbError::InvalidData(format!(
                "merge count mismatch on {}: preview {} duplicate rows, moved {actual}; rolled back",
                table.table, table.duplicate_rows
            )));
        }
    }

    // Stamp the duplicate (soft-delete; the row stays). The
    // stamp names the recorded survivor even when referencing
    // rows repointed to the end of its merge chain.
    let now = merge_at.unwrap_or_else(Utc::now);
    match kind {
        MergeKind::Customer => {
            sqlx::query(
                "UPDATE customers SET merged_into = $1, merged_at = $2, charge_enabled = FALSE, portal_enabled = FALSE WHERE id = $3",
            )
            .bind(uuid_str(recorded_survivor_id))
            .bind(dt_str(now))
            .bind(uuid_str(duplicate_id))
            .execute(&mut **tx)
            .await?;
        }
        MergeKind::Product => {
            sqlx::query(
                "UPDATE products SET merged_into = $1, merged_at = $2, is_active = FALSE WHERE id = $3",
            )
            .bind(uuid_str(recorded_survivor_id))
            .bind(dt_str(now))
            .bind(uuid_str(duplicate_id))
            .execute(&mut **tx)
            .await?;
        }
    }

    let moved_vec: Vec<MergeMovedCount> = preview
        .tables
        .iter()
        .map(|table| MergeMovedCount {
            table: table.table.clone(),
            moved_rows: moved.get(&table.table).copied().unwrap_or(0),
        })
        .collect();
    let counts_json = serde_json::json!({
        "moved": moved_vec,
        "collisions": preview.collisions,
        "survivor_totals": preview.survivor_totals,
        "duplicate_totals": preview.duplicate_totals,
        "combined_totals": preview.combined_totals,
    });
    let merge_log_id = merge_log_id.unwrap_or_else(rp_domain::new_id);
    let log_counts = counts_json_override.unwrap_or_else(|| counts_json.to_string());
    let log_inserted = sqlx::query(
        "INSERT INTO merge_log (id, org_id, kind, survivor_id, duplicate_id, actor_user_id, counts_json, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(uuid_str(merge_log_id))
    .bind(uuid_str(org_id))
    .bind(kind.as_str())
    .bind(uuid_str(recorded_survivor_id))
    .bind(uuid_str(duplicate_id))
    .bind(uuid_str(actor_user_id))
    .bind(log_counts)
    .bind(dt_str(now))
    .execute(&mut **tx)
    .await?
    .rows_affected()
        > 0;

    let moved_total: i64 = moved_vec.iter().map(|m| m.moved_rows).sum();
    let changed = log_inserted
        || moved_total > 0
        || !duplicate_was_merged
        || preview.collisions.tax_exempt_group_inherited;
    if !remote || changed {
        let after = if remote {
            serde_json::json!({
                "remote": true,
                "merge_log_id": uuid_str(merge_log_id),
                "recorded_survivor_id": uuid_str(recorded_survivor_id),
                "effective_survivor_id": uuid_str(survivor_id),
                "receiving_counts": counts_json,
            })
        } else {
            counts_json
        };
        let mut audit = NewAuditLog::new(
            org_id,
            actor_user_id,
            match kind {
                MergeKind::Customer => action::CUSTOMER_MERGE,
                MergeKind::Product => action::PRODUCT_MERGE,
            },
            kind.as_str(),
            uuid_str(recorded_survivor_id),
        )
        .before(serde_json::json!({
            "survivor_id": uuid_str(recorded_survivor_id),
            "survivor_label": preview.survivor_label,
            "duplicate_id": uuid_str(duplicate_id),
            "duplicate_label": preview.duplicate_label,
        }))
        .after(after);
        if remote {
            audit = audit.reason("remote_merge");
        }
        if let Some(store_id) = store_id {
            audit = audit.store(store_id);
        }
        insert_audit_log_exec(&mut **tx, &audit).await?;
    }

    Ok((
        MergeOutcome {
            merge_log_id,
            preview,
            moved: moved_vec,
        },
        changed,
    ))
}

/// Execute a customer merge in one transaction (see module docs
/// for the collision rules). `actor_user_id` is the Admin session
/// user, recorded in `merge_log` and the audit trail.
pub async fn merge_customers(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    actor_user_id: Uuid,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<MergeOutcome, DbError> {
    execute_merge(
        pool,
        MergeRequest {
            kind: MergeKind::Customer,
            org_id,
            store_id,
            actor_user_id,
            survivor_id,
            recorded_survivor_id: survivor_id,
            duplicate_id,
            fail_after_first_write: false,
            merge_log_id: None,
            merge_at: None,
            counts_json_override: None,
            remote: false,
        },
    )
    .await
}

/// Execute a product merge in one transaction.
pub async fn merge_products(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    actor_user_id: Uuid,
    survivor_id: Uuid,
    duplicate_id: Uuid,
) -> Result<MergeOutcome, DbError> {
    execute_merge(
        pool,
        MergeRequest {
            kind: MergeKind::Product,
            org_id,
            store_id,
            actor_user_id,
            survivor_id,
            recorded_survivor_id: survivor_id,
            duplicate_id,
            fail_after_first_write: false,
            merge_log_id: None,
            merge_at: None,
            counts_json_override: None,
            remote: false,
        },
    )
    .await
}

// --- remote merge apply (sync propagation) -----------------------------------

/// One `merge_log` row as it arrives from another node (the
/// origin edge's merge, carried by reference sync). The row is
/// stored verbatim on the receiving node — same id, same
/// counts — and the repoint runs through the same engine as a
/// local merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteMerge {
    pub id: Uuid,
    pub org_id: Uuid,
    pub kind: MergeKind,
    pub survivor_id: Uuid,
    pub duplicate_id: Uuid,
    pub actor_user_id: Uuid,
    pub counts_json: String,
    pub created_at: DateTime<Utc>,
}

/// Outcome of [`apply_remote_merge`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RemoteMergeOutcome {
    /// The merge was applied on this node (repoint ran and/or
    /// the log row / duplicate stamp landed).
    Applied(Box<MergeOutcome>),
    /// Already fully applied here: same log row present,
    /// duplicate stamped into the same survivor, and no
    /// referencing row still points at the duplicate. A replay
    /// is a no-op success, never a second audit row.
    AlreadyApplied,
    /// Refused without writing anything: the duplicate is
    /// already merged into a *different* survivor (never
    /// overwritten), or the survivor/duplicate row is not on
    /// this node yet, or the log id names a different merge.
    /// The caller records the conflict (HQ: `sync_conflicts` +
    /// edge quarantine; edge pull: `sync_conflicts` + pull
    /// conflict count, retried next cycle) — the same handling
    /// as a conflicting transaction re-send.
    Conflict(String),
}

fn kind_table(kind: MergeKind) -> &'static str {
    match kind {
        MergeKind::Customer => "customers",
        MergeKind::Product => "products",
    }
}

/// `merged_into` for one row on a transaction; `Ok(None)` for a
/// live row and for a missing row.
pub async fn merged_into_exec(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    id: Uuid,
) -> Result<Option<Uuid>, DbError> {
    let sql = format!("SELECT merged_into FROM {} WHERE id = $1", kind_table(kind));
    let row = sqlx::query(&sql)
        .bind(uuid_str(id))
        .fetch_optional(&mut **conn)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => match opt_text_col(&row, "merged_into")? {
            None => Ok(None),
            Some(text) => Uuid::parse_str(&text)
                .map(Some)
                .map_err(|e| DbError::InvalidData(format!("merged_into is not a UUID: {e}"))),
        },
    }
}

/// Follow a `merged_into` chain to the final survivor:
/// `[id, ..., final]`. A missing row ends the chain (the last
/// recorded id stands — reference data may not have synced
/// yet); a cycle is an error, never a loop.
pub async fn resolve_merged_chain_exec(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    id: Uuid,
) -> Result<Vec<Uuid>, DbError> {
    let mut chain = vec![id];
    loop {
        let current = *chain.last().expect("chain is never empty");
        match merged_into_exec(conn, kind, current).await? {
            None => return Ok(chain),
            Some(next) => {
                if chain.contains(&next) {
                    return Err(DbError::InvalidData(format!(
                        "{} {id} merged_into chain cycles at {next}",
                        kind.as_str()
                    )));
                }
                chain.push(next);
            }
        }
    }
}

/// The final survivor a customer id resolves to (itself when
/// live or unknown).
pub async fn resolve_merged_customer(pool: &AnyPool, id: Uuid) -> Result<Uuid, DbError> {
    let mut tx = pool.begin().await?;
    let chain = resolve_merged_chain_exec(&mut tx, MergeKind::Customer, id).await?;
    Ok(*chain.last().expect("chain is never empty"))
}

/// The final survivor a product id resolves to (itself when
/// live or unknown).
pub async fn resolve_merged_product(pool: &AnyPool, id: Uuid) -> Result<Uuid, DbError> {
    let mut tx = pool.begin().await?;
    let chain = resolve_merged_chain_exec(&mut tx, MergeKind::Product, id).await?;
    Ok(*chain.last().expect("chain is never empty"))
}

async fn side_org_and_merged(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    kind: MergeKind,
    id: Uuid,
) -> Result<Option<(String, Option<Uuid>)>, DbError> {
    let sql = format!(
        "SELECT org_id, merged_into FROM {} WHERE id = $1",
        kind_table(kind)
    );
    let row = sqlx::query(&sql)
        .bind(uuid_str(id))
        .fetch_optional(&mut **conn)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => {
            let merged = match opt_text_col(&row, "merged_into")? {
                None => None,
                Some(text) => Some(Uuid::parse_str(&text).map_err(|e| {
                    DbError::InvalidData(format!("merged_into is not a UUID: {e}"))
                })?),
            };
            Ok(Some((text_col(&row, "org_id")?, merged)))
        }
    }
}

/// Apply a merge that happened on another node, on a
/// caller-owned transaction (HQ ingest joins its batch
/// transaction; the edge pull opens one). Idempotent: the
/// `merge_log` row inserts by its origin id, a duplicate
/// already stamped into the same survivor still gets its
/// referencing rows repointed (snapshot-before-log order), and
/// a fully-applied replay changes nothing and writes no second
/// audit row. A survivor that was itself later merged away
/// repoints referencing rows to the end of its chain while the
/// duplicate's stamp keeps naming the recorded survivor.
/// Conflicts write nothing — see [`RemoteMergeOutcome`].
pub async fn apply_remote_merge_exec(
    conn: &mut sqlx::Transaction<'_, sqlx::Any>,
    store_id: Option<Uuid>,
    merge: &RemoteMerge,
) -> Result<RemoteMergeOutcome, DbError> {
    if merge.survivor_id == merge.duplicate_id {
        return Ok(RemoteMergeOutcome::Conflict(format!(
            "remote merge {} merges {} {} into itself",
            merge.id,
            merge.kind.as_str(),
            merge.duplicate_id
        )));
    }
    // Same log id naming a different merge is a conflict; the
    // same merge replayed is the idempotent path below.
    let existing_log =
        sqlx::query("SELECT org_id, kind, survivor_id, duplicate_id FROM merge_log WHERE id = $1")
            .bind(uuid_str(merge.id))
            .fetch_optional(&mut **conn)
            .await?;
    if let Some(row) = existing_log
        && (text_col(&row, "org_id")? != uuid_str(merge.org_id)
            || text_col(&row, "kind")? != merge.kind.as_str()
            || text_col(&row, "survivor_id")? != uuid_str(merge.survivor_id)
            || text_col(&row, "duplicate_id")? != uuid_str(merge.duplicate_id))
    {
        return Ok(RemoteMergeOutcome::Conflict(format!(
            "merge_log {} already exists naming a different merge",
            merge.id
        )));
    }
    let duplicate = match side_org_and_merged(conn, merge.kind, merge.duplicate_id).await? {
        None => {
            return Ok(RemoteMergeOutcome::Conflict(format!(
                "remote merge {} duplicate {} {} is not on this node yet",
                merge.id,
                merge.kind.as_str(),
                merge.duplicate_id
            )));
        }
        Some(side) => side,
    };
    if duplicate.0 != uuid_str(merge.org_id) {
        return Ok(RemoteMergeOutcome::Conflict(format!(
            "remote merge {} duplicate {} belongs to another organization",
            merge.id, merge.duplicate_id
        )));
    }
    if let Some(into) = duplicate.1
        && into != merge.survivor_id
    {
        return Ok(RemoteMergeOutcome::Conflict(format!(
            "remote merge {} duplicate {} {} is already merged into {into}, not {}; never overwritten",
            merge.id,
            merge.kind.as_str(),
            merge.duplicate_id,
            merge.survivor_id
        )));
    }
    let survivor = match side_org_and_merged(conn, merge.kind, merge.survivor_id).await? {
        None => {
            return Ok(RemoteMergeOutcome::Conflict(format!(
                "remote merge {} survivor {} {} is not on this node yet",
                merge.id,
                merge.kind.as_str(),
                merge.survivor_id
            )));
        }
        Some(side) => side,
    };
    if survivor.0 != uuid_str(merge.org_id) {
        return Ok(RemoteMergeOutcome::Conflict(format!(
            "remote merge {} survivor {} belongs to another organization",
            merge.id, merge.survivor_id
        )));
    }
    // Referencing rows land on the end of the survivor's own
    // merge chain (survivor later merged away elsewhere).
    let chain = match resolve_merged_chain_exec(conn, merge.kind, merge.survivor_id).await {
        Ok(chain) => chain,
        Err(err) => return Ok(RemoteMergeOutcome::Conflict(err.to_string())),
    };
    let effective_survivor_id = *chain.last().expect("chain is never empty");
    if effective_survivor_id == merge.duplicate_id {
        return Ok(RemoteMergeOutcome::Conflict(format!(
            "remote merge {} survivor chain ends at the duplicate {}",
            merge.id, merge.duplicate_id
        )));
    }
    match side_org_and_merged(conn, merge.kind, effective_survivor_id).await? {
        None => {
            return Ok(RemoteMergeOutcome::Conflict(format!(
                "remote merge {} effective survivor {} {} is not on this node yet",
                merge.id,
                merge.kind.as_str(),
                effective_survivor_id
            )));
        }
        Some((org, _)) if org != uuid_str(merge.org_id) => {
            return Ok(RemoteMergeOutcome::Conflict(format!(
                "remote merge {} effective survivor {} belongs to another organization",
                merge.id, effective_survivor_id
            )));
        }
        Some(_) => {}
    }
    let (outcome, changed) = execute_merge_on(
        conn,
        MergeRequest {
            kind: merge.kind,
            org_id: merge.org_id,
            store_id,
            actor_user_id: merge.actor_user_id,
            survivor_id: effective_survivor_id,
            recorded_survivor_id: merge.survivor_id,
            duplicate_id: merge.duplicate_id,
            fail_after_first_write: false,
            merge_log_id: Some(merge.id),
            merge_at: Some(merge.created_at),
            counts_json_override: Some(merge.counts_json.clone()),
            remote: true,
        },
    )
    .await?;
    if changed {
        Ok(RemoteMergeOutcome::Applied(Box::new(outcome)))
    } else {
        Ok(RemoteMergeOutcome::AlreadyApplied)
    }
}

/// [`apply_remote_merge_exec`] in its own transaction.
pub async fn apply_remote_merge(
    pool: &AnyPool,
    store_id: Option<Uuid>,
    merge: &RemoteMerge,
) -> Result<RemoteMergeOutcome, DbError> {
    let mut tx = pool.begin().await?;
    let outcome = apply_remote_merge_exec(&mut tx, store_id, merge).await?;
    tx.commit().await?;
    Ok(outcome)
}

// --- merged-away guards ------------------------------------------------------

/// The survivor a customer was merged into, if it was merged.
/// `Ok(None)` for a live customer and for an unknown id (the edge
/// must keep selling when reference data has not synced yet).
pub async fn customer_merged_into(
    pool: &AnyPool,
    customer_id: Uuid,
) -> Result<Option<Uuid>, DbError> {
    let row = sqlx::query("SELECT merged_into FROM customers WHERE id = $1")
        .bind(uuid_str(customer_id))
        .fetch_optional(pool)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => match opt_text_col(&row, "merged_into")? {
            None => Ok(None),
            Some(text) => Uuid::parse_str(&text).map(Some).map_err(|e| {
                DbError::InvalidData(format!("customers.merged_into is not a UUID: {e}"))
            }),
        },
    }
}

/// Reject transacting against a merged-away customer.
pub async fn ensure_customer_not_merged(
    pool: &AnyPool,
    customer_id: Option<Uuid>,
) -> Result<(), DbError> {
    if let Some(customer_id) = customer_id
        && let Some(survivor_id) = customer_merged_into(pool, customer_id).await?
    {
        return Err(DbError::InvalidData(format!(
            "customer {customer_id} was merged into {survivor_id}; use the surviving customer"
        )));
    }
    Ok(())
}

/// Reject transacting against any merged-away product.
pub async fn ensure_products_not_merged(
    pool: &AnyPool,
    product_ids: &[Uuid],
) -> Result<(), DbError> {
    for product_id in product_ids {
        let row = sqlx::query("SELECT merged_into FROM products WHERE id = $1")
            .bind(uuid_str(*product_id))
            .fetch_optional(pool)
            .await?;
        if let Some(row) = row
            && let Some(into) = opt_text_col(&row, "merged_into")?
        {
            return Err(DbError::InvalidData(format!(
                "product {product_id} was merged into {into}; use the surviving product"
            )));
        }
    }
    Ok(())
}

/// Ids of merged-away customers in an org (counter search hides
/// them; the survivor is the only transactable row).
pub async fn list_merged_customer_ids(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<std::collections::HashSet<Uuid>, DbError> {
    merged_ids(pool, "customers", org_id).await
}

/// Ids of merged-away products in an org.
pub async fn list_merged_product_ids(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<std::collections::HashSet<Uuid>, DbError> {
    merged_ids(pool, "products", org_id).await
}

async fn merged_ids(
    pool: &AnyPool,
    table: &str,
    org_id: Uuid,
) -> Result<std::collections::HashSet<Uuid>, DbError> {
    // Table comes only from the two wrappers above.
    let sql = format!("SELECT id FROM {table} WHERE org_id = $1 AND merged_into IS NOT NULL");
    let rows = sqlx::query(&sql)
        .bind(uuid_str(org_id))
        .fetch_all(pool)
        .await?;
    let mut ids = std::collections::HashSet::new();
    for row in &rows {
        ids.insert(
            Uuid::parse_str(&text_col(row, "id")?)
                .map_err(|e| DbError::InvalidData(format!("merged id is not a UUID: {e}")))?,
        );
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dialect, connect, migrate};

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    async fn exec(pool: &AnyPool, sql: String) {
        sqlx::query(&sql).execute(pool).await.unwrap();
    }

    async fn scalar(pool: &AnyPool, sql: String) -> String {
        let row = sqlx::query(&sql).fetch_one(pool).await.unwrap();
        row.try_get::<String, _>("v").unwrap()
    }

    async fn count(pool: &AnyPool, sql: String) -> i64 {
        let row = sqlx::query(&sql).fetch_one(pool).await.unwrap();
        i64_col(&row, "n").unwrap()
    }

    struct Fixture {
        pool: AnyPool,
        org: Uuid,
        store: Uuid,
        actor: Uuid,
        cust_s: Uuid,
        cust_d: Uuid,
        prod_s: Uuid,
        prod_d: Uuid,
    }

    async fn fixture() -> Fixture {
        let pool = connect("sqlite::memory:").await.unwrap();
        migrate(&pool, Dialect::Sqlite).await.unwrap();
        let f = Fixture {
            pool,
            org: Uuid::now_v7(),
            store: Uuid::now_v7(),
            actor: Uuid::now_v7(),
            cust_s: Uuid::now_v7(),
            cust_d: Uuid::now_v7(),
            prod_s: Uuid::now_v7(),
            prod_d: Uuid::now_v7(),
        };
        let now = "2026-12-19T00:00:00+00:00";
        exec(&f.pool, format!(
            "INSERT INTO organizations (id, name, default_currency, enabled_modules, settings_json, created_at) VALUES ('{}', 'Test Paint Co', 'CAD', '{{}}', '{{}}', '{now}')",
            f.org
        )).await;
        for (id, account, name) in [
            (f.cust_s, "C-100", "Acme Painting"),
            (f.cust_d, "C-101", "Acme Paintng"),
        ] {
            exec(&f.pool, format!(
                "INSERT INTO customers (id, org_id, account_number, customer_type, company_name, charge_enabled, credit_limit, payment_terms, credit_hold, require_po_number, require_job_name, portal_enabled) VALUES ('{id}', '{}', '{account}', 'contractor', '{name}', 1, '1000', 'NET30', 0, 0, 0, 1)",
                f.org
            )).await;
        }
        // Duplicate carries the tax-exempt group; survivor has none.
        let group = Uuid::now_v7();
        exec(&f.pool, format!(
            "INSERT INTO tax_exempt_groups (id, org_id, name, cert_number, active, created_at) VALUES ('{group}', '{}', 'First Nations', 'CERT-1', 1, '{now}')",
            f.org
        )).await;
        exec(
            &f.pool,
            format!(
                "UPDATE customers SET tax_exempt_group_id = '{group}' WHERE id = '{}'",
                f.cust_d
            ),
        )
        .await;
        for (id, sku, name) in [
            (f.prod_s, "BM-1G", "Regal Gallon"),
            (f.prod_d, "BM-1G-DUP", "Regal Gallon (dup)"),
        ] {
            exec(&f.pool, format!(
                "INSERT INTO products (id, org_id, sku, name, department_id, product_type, base_uom, list_price, standard_cost, avg_cost, tax_class_id, is_active) VALUES ('{id}', '{}', '{sku}', '{name}', '{}', 'paint', 'gal', '100', '50', '50', '{}', 1)",
                f.org,
                Uuid::now_v7(),
                Uuid::now_v7()
            )).await;
        }
        // AR: survivor 100.10; duplicate 50.25 - 0.35 = 49.90.
        for (cust, amount) in [
            (f.cust_s, "100.10"),
            (f.cust_d, "50.25"),
            (f.cust_d, "-0.35"),
        ] {
            exec(&f.pool, format!(
                "INSERT INTO ar_ledger (id, org_id, store_id, customer_id, entry_type, reference_type, reference_id, amount, created_at) VALUES ('{}', '{}', '{}', '{cust}', 'charge', 'invoice', '{}', '{amount}', '{now}')",
                Uuid::now_v7(), f.org, f.store, Uuid::now_v7()
            )).await;
        }
        // Transactions: survivor 1 invoice, duplicate 2.
        let mut tx_ids = Vec::new();
        for cust in [f.cust_s, f.cust_d, f.cust_d] {
            let tx = Uuid::now_v7();
            tx_ids.push(tx);
            exec(&f.pool, format!(
                "INSERT INTO transactions (id, org_id, store_id, doc_number, doc_type, status, customer_id, currency, subtotal, tax_total, eco_fee_total, pos_fee_total, grand_total, deposit_paid, fulfillment_mode, created_at) VALUES ('{tx}', '{}', '{}', 'TX-{tx}', 'sale', 'completed', '{cust}', 'CAD', '10', '0', '0', '0', '10', '0', 'counter', '{now}')",
                f.org, f.store
            )).await;
        }
        // Jobs: JOB-1 clashes, JOB-2 is duplicate-only.
        for (cust, code) in [
            (f.cust_s, "JOB-1"),
            (f.cust_d, "JOB-1"),
            (f.cust_d, "JOB-2"),
        ] {
            exec(&f.pool, format!(
                "INSERT INTO customer_jobs (id, customer_id, job_code, job_name, is_active) VALUES ('{}', '{cust}', '{code}', 'Site {code}', 1)",
                Uuid::now_v7()
            )).await;
        }
        // Statements: same period on both + a duplicate-only period.
        for (cust, start, end, closing) in [
            (f.cust_s, "2026-11-01", "2026-11-30", "100.10"),
            (f.cust_d, "2026-11-01", "2026-11-30", "49.90"),
            (f.cust_d, "2026-10-01", "2026-10-31", "10.00"),
        ] {
            exec(&f.pool, format!(
                "INSERT INTO statements (id, customer_id, period_start, period_end, opening_balance, charges_total, payments_total, finance_charge_total, closing_balance, aging_json, pdf_sha256, created_at) VALUES ('{}', '{cust}', '{start}', '{end}', '0', '{closing}', '0', '0', '{closing}', '{{\"current\":\"{closing}\"}}', 'abc', '{now}')",
                Uuid::now_v7()
            )).await;
        }
        // Discount card + portal user/session on the duplicate.
        exec(&f.pool, format!(
            "INSERT INTO discount_cards (id, org_id, number, discount_pct, customer_id, active, created_at) VALUES ('{}', '{}', 'CARD-1', '10', '{}', 1, '{now}')",
            Uuid::now_v7(), f.org, f.cust_d
        )).await;
        let portal_user = Uuid::now_v7();
        exec(&f.pool, format!(
            "INSERT INTO users (id, org_id, email, display_name, role_id, active, portal_customer_id) VALUES ('{portal_user}', '{}', 'portal@example.com', 'Portal', '{}', 1, '{}')",
            f.org, Uuid::now_v7(), f.cust_d
        )).await;
        exec(&f.pool, format!(
            "INSERT INTO sessions (id, user_id, token_hash, role, customer_id, created_at, expires_at, last_used_at) VALUES ('{}', '{portal_user}', 'hash1', 'PortalContractor', '{}', '{now}', '{now}', '{now}')",
            Uuid::now_v7(), f.cust_d
        )).await;
        // Live parked cart naming the duplicate customer + product.
        let payload = serde_json::json!({
            "customer_id": f.cust_d.to_string(),
            "lines": [{"product_id": f.prod_d.to_string(), "qty": "1"}],
        });
        exec(&f.pool, format!(
            "INSERT INTO pos_holds (id, store_id, payload_json, created_at) VALUES ('{}', '{}', '{}', '{now}')",
            Uuid::now_v7(), f.store, payload.to_string().replace('\'', "''")
        )).await;

        // Inventory: survivor 3.5; duplicate 2.25 - 0.75 = 1.5.
        for (prod, delta) in [(f.prod_s, "3.5"), (f.prod_d, "2.25"), (f.prod_d, "-0.75")] {
            exec(&f.pool, format!(
                "INSERT INTO inventory_ledger (id, org_id, store_id, product_id, delta_on_hand, delta_committed, delta_on_order, delta_in_transit, unit_cost, reason_type, reference_id, created_at) VALUES ('{}', '{}', '{}', '{prod}', '{delta}', '0', '0', '0', '50', 'receive', '{}', '{now}')",
                Uuid::now_v7(), f.org, f.store, Uuid::now_v7()
            )).await;
        }
        // Transaction lines: survivor product on tx0, duplicate on tx1+tx2.
        for (tx, prod) in [
            (tx_ids[0], f.prod_s),
            (tx_ids[1], f.prod_d),
            (tx_ids[2], f.prod_d),
        ] {
            exec(&f.pool, format!(
                "INSERT INTO transaction_lines (id, transaction_id, line_no, product_id, description, qty, uom_code, unit_price, base_unit_cost, tint_unit_cost, discount_amount, tax_amount, eco_fee_amount, line_total, prompts_json, vertical_spec_json, fulfilled_qty) VALUES ('{}', '{tx}', 1, '{prod}', 'Regal', '1', 'gal', '100', '50', '0', '0', '0', '0', '100', '{{}}', '{{}}', '1')",
                Uuid::now_v7()
            )).await;
        }
        // Count snapshot clash + count line.
        let count_id = Uuid::now_v7();
        exec(&f.pool, format!(
            "INSERT INTO physical_counts (id, store_id, status, created_at) VALUES ('{count_id}', '{}', 'open', '{now}')",
            f.store
        )).await;
        for (prod, qty, cost) in [(f.prod_s, "3", "50"), (f.prod_d, "1", "54")] {
            exec(&f.pool, format!(
                "INSERT INTO count_snapshots (id, count_id, product_id, snapshot_qty, unit_cost) VALUES ('{}', '{count_id}', '{prod}', '{qty}', '{cost}')",
                Uuid::now_v7()
            )).await;
        }
        exec(&f.pool, format!(
            "INSERT INTO count_lines (id, count_id, product_id, counted_qty, system_qty, variance_qty, unit_cost) VALUES ('{}', '{count_id}', '{}', '1', '1', '0', '54')",
            Uuid::now_v7(), f.prod_d
        )).await;
        // UOM clash (gal) + duplicate-only UOM (qt).
        for (prod, uom, factor) in [
            (f.prod_s, "gal", "1"),
            (f.prod_d, "gal", "1"),
            (f.prod_d, "qt", "0.25"),
        ] {
            exec(&f.pool, format!(
                "INSERT INTO product_uoms (id, product_id, uom_code, to_base_factor, is_sellable, is_purchasable) VALUES ('{}', '{prod}', '{uom}', '{factor}', 1, 1)",
                Uuid::now_v7()
            )).await;
        }
        // Reorder clash at the store.
        for (prod, min, max, reorder) in [(f.prod_s, "2", "10", "6"), (f.prod_d, "1", "4", "3")] {
            exec(&f.pool, format!(
                "INSERT INTO reorder_points (id, store_id, product_id, min_qty, max_qty, reorder_qty) VALUES ('{}', '{}', '{prod}', '{min}', '{max}', '{reorder}')",
                Uuid::now_v7(), f.store
            )).await;
        }
        // Prompt assignment clash + barcode on the duplicate.
        let group_id = Uuid::now_v7();
        exec(&f.pool, format!(
            "INSERT INTO prompt_groups (id, org_id, name, active, created_at) VALUES ('{group_id}', '{}', 'Tint', 1, '{now}')",
            f.org
        )).await;
        for prod in [f.prod_s, f.prod_d] {
            exec(&f.pool, format!(
                "INSERT INTO prompt_assignments (id, org_id, group_id, product_id, created_at) VALUES ('{}', '{}', '{group_id}', '{prod}', '{now}')",
                Uuid::now_v7(), f.org
            )).await;
        }
        exec(&f.pool, format!(
            "INSERT INTO product_barcodes (barcode, org_id, product_id, uom_code, qty_multiplier) VALUES ('012345', '{}', '{}', 'gal', '1')",
            f.org, f.prod_d
        )).await;
        f
    }

    #[tokio::test]
    async fn customer_merge_reconciles_and_handles_collisions() {
        let f = fixture().await;
        let preview = preview_customer_merge(&f.pool, f.org, f.cust_s, f.cust_d)
            .await
            .unwrap();
        assert_eq!(preview.survivor_totals.ar_balance, dec("100.10"));
        assert_eq!(preview.duplicate_totals.ar_balance, dec("49.90"));
        assert_eq!(preview.combined_totals.ar_balance, dec("150.00"));
        assert_eq!(preview.combined_totals.invoice_count, 3);
        assert_eq!(preview.collisions.job_code_renames, 1);
        assert_eq!(preview.collisions.statement_period_merges, 1);
        assert_eq!(preview.collisions.pos_holds_rewritten, 1);
        assert!(preview.collisions.tax_exempt_group_inherited);
        let dup_rows = |table: &str| {
            preview
                .tables
                .iter()
                .find(|t| t.table == table)
                .unwrap()
                .duplicate_rows
        };
        assert_eq!(dup_rows("ar_ledger"), 2);
        assert_eq!(dup_rows("transactions"), 2);
        assert_eq!(dup_rows("customer_jobs"), 2);
        assert_eq!(dup_rows("statements"), 2);
        assert_eq!(preview.tables.len(), CUSTOMER_REFERENCES.len() + 1);

        let outcome = merge_customers(&f.pool, f.org, Some(f.store), f.actor, f.cust_s, f.cust_d)
            .await
            .unwrap();
        for moved in &outcome.moved {
            assert_eq!(moved.moved_rows, dup_rows(&moved.table), "{}", moved.table);
        }
        // Survivor now carries the combined AR + invoice count.
        let mut conn = f.pool.begin().await.unwrap();
        let after = totals(&mut conn, MergeKind::Customer, f.cust_s)
            .await
            .unwrap();
        drop(conn);
        assert_eq!(after, preview.combined_totals);
        // No referencing row still names the duplicate.
        for (table, column) in CUSTOMER_REFERENCES {
            assert_eq!(
                count(
                    &f.pool,
                    format!(
                        "SELECT COUNT(*) AS n FROM {table} WHERE {column} = '{}'",
                        f.cust_d
                    )
                )
                .await,
                0,
                "{table}.{column}"
            );
        }
        // Job clash renamed, ids kept; statement folded + PDF cleared.
        assert_eq!(
            scalar(&f.pool, format!(
                "SELECT job_code AS v FROM customer_jobs WHERE customer_id = '{}' AND job_code LIKE 'JOB-1%' ORDER BY job_code DESC LIMIT 1",
                f.cust_s
            )).await,
            "JOB-1-MERGED-2"
        );
        assert_eq!(
            scalar(&f.pool, format!(
                "SELECT closing_balance AS v FROM statements WHERE customer_id = '{}' AND period_start = '2026-11-01'",
                f.cust_s
            )).await,
            "150.00"
        );
        assert_eq!(
            count(&f.pool, format!(
                "SELECT COUNT(*) AS n FROM statements WHERE customer_id = '{}' AND pdf_sha256 IS NULL",
                f.cust_s
            )).await,
            1
        );
        // Tax-exempt group inherited; duplicate stamped + disabled.
        assert_eq!(
            count(&f.pool, format!(
                "SELECT COUNT(*) AS n FROM customers WHERE id = '{}' AND tax_exempt_group_id IS NOT NULL",
                f.cust_s
            )).await,
            1
        );
        assert_eq!(
            scalar(
                &f.pool,
                format!(
                    "SELECT merged_into AS v FROM customers WHERE id = '{}'",
                    f.cust_d
                )
            )
            .await,
            f.cust_s.to_string()
        );
        // Hold rewritten to the survivor; merge_log + audit written.
        let payload = scalar(
            &f.pool,
            "SELECT payload_json AS v FROM pos_holds".to_string(),
        )
        .await;
        assert!(payload.contains(&f.cust_s.to_string()), "{payload}");
        assert_eq!(
            count(
                &f.pool,
                "SELECT COUNT(*) AS n FROM merge_log WHERE kind = 'customer'".to_string()
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &f.pool,
                "SELECT COUNT(*) AS n FROM audit_logs WHERE action = 'customer_merge'".to_string()
            )
            .await,
            1
        );
        // Guards + re-merge / self-merge refusals.
        assert!(
            ensure_customer_not_merged(&f.pool, Some(f.cust_d))
                .await
                .is_err()
        );
        assert!(
            ensure_customer_not_merged(&f.pool, Some(f.cust_s))
                .await
                .is_ok()
        );
        assert!(
            merge_customers(&f.pool, f.org, None, f.actor, f.cust_s, f.cust_d)
                .await
                .is_err()
        );
        assert!(
            merge_customers(&f.pool, f.org, None, f.actor, f.cust_d, f.cust_s)
                .await
                .is_err()
        );
        assert!(
            preview_customer_merge(&f.pool, f.org, f.cust_s, f.cust_s)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn product_merge_reconciles_on_hand_and_handles_collisions() {
        let f = fixture().await;
        let preview = preview_product_merge(&f.pool, f.org, f.prod_s, f.prod_d)
            .await
            .unwrap();
        assert_eq!(preview.survivor_totals.on_hand, dec("3.5"));
        assert_eq!(preview.duplicate_totals.on_hand, dec("1.5"));
        assert_eq!(preview.combined_totals.on_hand, dec("5.0"));
        assert_eq!(preview.combined_totals.invoice_count, 3);
        assert_eq!(preview.collisions.count_snapshot_merges, 1);
        assert_eq!(preview.collisions.product_uom_drops, 1);
        assert_eq!(preview.collisions.reorder_point_merges, 1);
        assert_eq!(preview.collisions.prompt_assignment_drops, 1);
        assert_eq!(preview.tables.len(), PRODUCT_REFERENCES.len() + 1);

        let outcome = merge_products(&f.pool, f.org, Some(f.store), f.actor, f.prod_s, f.prod_d)
            .await
            .unwrap();
        for moved in &outcome.moved {
            let expected = preview
                .tables
                .iter()
                .find(|t| t.table == moved.table)
                .unwrap()
                .duplicate_rows;
            assert_eq!(moved.moved_rows, expected, "{}", moved.table);
        }
        let mut conn = f.pool.begin().await.unwrap();
        let after = totals(&mut conn, MergeKind::Product, f.prod_s)
            .await
            .unwrap();
        drop(conn);
        assert_eq!(after, preview.combined_totals);
        for (table, column) in PRODUCT_REFERENCES {
            assert_eq!(
                count(
                    &f.pool,
                    format!(
                        "SELECT COUNT(*) AS n FROM {table} WHERE {column} = '{}'",
                        f.prod_d
                    )
                )
                .await,
                0,
                "{table}.{column}"
            );
        }
        // Snapshot summed with weighted cost (3*50 + 1*54) / 4 = 51.
        assert_eq!(
            scalar(
                &f.pool,
                format!(
                    "SELECT snapshot_qty AS v FROM count_snapshots WHERE product_id = '{}'",
                    f.prod_s
                )
            )
            .await,
            "4"
        );
        assert_eq!(
            scalar(
                &f.pool,
                format!(
                    "SELECT unit_cost AS v FROM count_snapshots WHERE product_id = '{}'",
                    f.prod_s
                )
            )
            .await,
            "51"
        );
        // UOM clash dropped, qt moved; reorder summed; barcode moved.
        assert_eq!(
            count(
                &f.pool,
                format!(
                    "SELECT COUNT(*) AS n FROM product_uoms WHERE product_id = '{}'",
                    f.prod_s
                )
            )
            .await,
            2
        );
        assert_eq!(
            scalar(
                &f.pool,
                format!(
                    "SELECT min_qty AS v FROM reorder_points WHERE product_id = '{}'",
                    f.prod_s
                )
            )
            .await,
            "3"
        );
        assert_eq!(
            scalar(
                &f.pool,
                "SELECT product_id AS v FROM product_barcodes WHERE barcode = '012345'".to_string()
            )
            .await,
            f.prod_s.to_string()
        );
        assert_eq!(
            count(
                &f.pool,
                format!(
                    "SELECT COUNT(*) AS n FROM prompt_assignments WHERE product_id = '{}'",
                    f.prod_s
                )
            )
            .await,
            1
        );
        // Duplicate stamped inactive; hold line rewritten; guards.
        assert_eq!(count(&f.pool, format!(
            "SELECT COUNT(*) AS n FROM products WHERE id = '{}' AND merged_into = '{}' AND is_active = 0",
            f.prod_d, f.prod_s
        )).await, 1);
        let payload = scalar(
            &f.pool,
            "SELECT payload_json AS v FROM pos_holds".to_string(),
        )
        .await;
        assert!(payload.contains(&f.prod_s.to_string()), "{payload}");
        assert!(
            ensure_products_not_merged(&f.pool, &[f.prod_d])
                .await
                .is_err()
        );
        assert!(
            ensure_products_not_merged(&f.pool, &[f.prod_s])
                .await
                .is_ok()
        );
        assert!(
            merge_products(&f.pool, f.org, None, f.actor, f.prod_s, f.prod_d)
                .await
                .is_err()
        );
        assert_eq!(
            count(
                &f.pool,
                "SELECT COUNT(*) AS n FROM merge_log WHERE kind = 'product'".to_string()
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &f.pool,
                "SELECT COUNT(*) AS n FROM audit_logs WHERE action = 'product_merge'".to_string()
            )
            .await,
            1
        );
    }

    #[tokio::test]
    async fn forced_failure_rolls_back_both_sides_untouched() {
        let f = fixture().await;
        let err = execute_merge(
            &f.pool,
            MergeRequest {
                kind: MergeKind::Customer,
                org_id: f.org,
                store_id: Some(f.store),
                actor_user_id: f.actor,
                survivor_id: f.cust_s,
                recorded_survivor_id: f.cust_s,
                duplicate_id: f.cust_d,
                fail_after_first_write: true,
                merge_log_id: None,
                merge_at: None,
                counts_json_override: None,
                remote: false,
            },
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("forced merge failure"), "{err}");
        // Jobs/statements (written before the forced failure),
        // AR, stamps, log and audit all rolled back.
        assert_eq!(
            count(
                &f.pool,
                format!(
                    "SELECT COUNT(*) AS n FROM customer_jobs WHERE customer_id = '{}'",
                    f.cust_d
                )
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &f.pool,
                format!(
                    "SELECT COUNT(*) AS n FROM statements WHERE customer_id = '{}'",
                    f.cust_d
                )
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &f.pool,
                format!(
                    "SELECT COUNT(*) AS n FROM ar_ledger WHERE customer_id = '{}'",
                    f.cust_d
                )
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &f.pool,
                format!(
                    "SELECT COUNT(*) AS n FROM customers WHERE id = '{}' AND merged_into IS NULL",
                    f.cust_d
                )
            )
            .await,
            1
        );
        assert_eq!(
            count(&f.pool, "SELECT COUNT(*) AS n FROM merge_log".to_string()).await,
            0
        );
        assert_eq!(
            count(
                &f.pool,
                "SELECT COUNT(*) AS n FROM audit_logs WHERE action = 'customer_merge'".to_string()
            )
            .await,
            0
        );
    }

    #[tokio::test]
    async fn cross_org_and_unknown_merges_fail_cleanly() {
        let f = fixture().await;
        let other_org = Uuid::now_v7();
        let foreign = Uuid::now_v7();
        exec(&f.pool, format!(
            "INSERT INTO customers (id, org_id, account_number, customer_type, charge_enabled, credit_limit, payment_terms, credit_hold, require_po_number, require_job_name, portal_enabled) VALUES ('{foreign}', '{other_org}', 'X-1', 'retail', 0, '0', 'COD', 0, 0, 0, 0)"
        )).await;
        assert!(
            preview_customer_merge(&f.pool, f.org, f.cust_s, foreign)
                .await
                .is_err()
        );
        assert!(
            merge_customers(&f.pool, f.org, None, f.actor, f.cust_s, foreign)
                .await
                .is_err()
        );
        assert!(
            preview_product_merge(&f.pool, f.org, f.prod_s, Uuid::now_v7())
                .await
                .is_err()
        );
        assert_eq!(
            count(&f.pool, "SELECT COUNT(*) AS n FROM merge_log".to_string()).await,
            0
        );
    }
}
