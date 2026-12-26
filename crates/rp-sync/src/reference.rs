//! Bidirectional reference sync: customers, products and the
//! Wave 7/8/9 reference tables (post-v1.2.9 roadmap item 5;
//! merge-sync propagation).
//!
//! Ledger deltas and transactions flow edge → HQ through the outbox
//! (see [`crate::outbox`]); reference rows are mutable, so they
//! replicate in **both** directions on the same machinery:
//!
//! * **Push (edge → HQ).** Reference edits are not enqueued at
//!   their mutation sites (the counter, the GUI import, the
//!   migrator all write rows directly). Instead
//!   [`enqueue_reference_changes`] sweeps the local reference
//!   tables at sync time and enqueues one outbox entry per row
//!   whose full-row snapshot differs from its last-enqueued
//!   snapshot. Customers/products snapshot as their
//!   `rp_db::models` struct JSON (including saved ship-to,
//!   tax-exempt group membership and `merged_into`/`merged_at`);
//!   the generic tables (`tax_exempt_groups`, `discount_cards`,
//!   `prompt_groups`, `item_prompts`, `prompt_assignments`,
//!   `email_sent_log`, `merge_log`) snapshot as row JSON built
//!   from explicit column lists ([`GENERIC_REFERENCE_TABLES`],
//!   org-scoped). Every payload carries a `sync_version` — the
//!   outbox entry's creation time. Rows carry no `updated_at`
//!   column, so the entry time **is** the version (see the
//!   rule-3 note in [`crate::resolve`]). Sweep order is
//!   [`REFERENCE_TYPES`] order: groups/cards/prompts first,
//!   customers/products next, email log, and `merge_log`
//!   **last**, so the rows a merge names exist before the merge
//!   itself is applied on the receiving node.
//! * **Deletes.** Only `prompt_assignments` hard-deletes (every
//!   other reference table retires by flag or is append-only).
//!   The sweep detects a baseline assignment row that is gone
//!   locally and enqueues a tombstone payload
//!   (`{"id": …, "org_id": …, "_deleted": true}`); HQ deletes
//!   the row and keeps serving the tombstone on pull until a
//!   newer snapshot for the id supersedes it, so edges that
//!   pulled the assignment learn the delete. A tombstone pull
//!   deletes the local row unless it holds an unpushed (dirty)
//!   edit, which stays dirty-safe like any other pull.
//! * **Apply (HQ).** [`DbHq`](crate::db::DbHq) and
//!   [`MemoryHq`](crate::sink::MemoryHq) apply reference entries by
//!   rule 3 (newest version wins; equal versions break toward the
//!   incoming record, per [`crate::resolve::resolve_reference`]).
//!   The losing version is never silently overwritten: it is kept
//!   in the audit trail — `sync_conflicts` on the DB HQ (reason
//!   prefixed `reference superseded by`), [`MemoryHq`]'s in-memory
//!   audit list in tests. A replay (same entry id) is a duplicate,
//!   never a second write.
//! * **Merge apply.** A `merge_log` snapshot is not upserted
//!   like other rows: both HQ ingest and edge pull run
//!   `rp_merge::apply_remote_merge`, which repoints every
//!   referencing row to the survivor in one transaction
//!   (idempotent; a duplicate already merged into a different
//!   survivor, or a missing survivor/duplicate, is a recorded
//!   conflict — never an overwrite). A customer/product
//!   snapshot stamped `merged_into` may land before its
//!   `merge_log` row; the later merge apply still repoints, so
//!   either order ends fully merged.
//! * **Pull (HQ → edge).** [`ReferenceSource::list_reference`]
//!   returns HQ's current snapshots with their versions
//!   ([`list_reference_snapshots`], served over HTTP by
//!   `GET /api/v1/sync/reference`). [`apply_reference_pull`]
//!   applies them to the edge DB with the conflict-safe rule:
//!   a missing local row is inserted; an identical row is skipped;
//!   a local row that differs from its last-enqueued snapshot is
//!   **dirty** (an unpushed local edit) and is NEVER overwritten —
//!   it stays local and the next sweep pushes it, so HQ's
//!   newest-wins resolves it; a clean local row is replaced only
//!   when HQ's version is strictly newer, and an HQ snapshot that
//!   is older-or-equal but different is a genuine conflict — the
//!   edge re-asserts its clean row with a fresh version (enqueued
//!   for the next push) and counts it in
//!   [`PullReport::conflicts`], so the divergence converges on the
//!   next cycle instead of persisting forever.
//!
//! No second sync protocol is invented: entries are ordinary outbox
//! rows, idempotency is `sync_applied_entries`, and conflicts reuse
//! `sync_conflicts`. Money stays `rust_decimal::Decimal` (the row
//! structs carry it); no COLORx code.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use chrono::{DateTime, Utc};
use rp_db::models::{Customer, Product};
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor, Row};
use uuid::Uuid;

use crate::error::SyncError;
use crate::outbox::{Outbox, OutboxEntry};

/// Outbox `aggregate_type`s that carry reference rows, in
/// sweep/pull apply order: tax-exempt groups, discount cards
/// and item prompts before the customers/products that name
/// them, the email sent log next, and `merge_log` last so the
/// survivor/duplicate rows exist before a merge is applied.
pub const REFERENCE_TYPES: [&str; 9] = [
    "tax_exempt_group",
    "discount_card",
    "prompt_group",
    "item_prompt",
    "prompt_assignment",
    "customer",
    "product",
    "email_sent_log",
    "merge_log",
];

/// Payload key marking a tombstone (a hard-deleted
/// `prompt_assignments` row; see the module docs).
pub const DELETED_KEY: &str = "_deleted";

/// Payload key carrying a reference entry's version (RFC 3339).
/// The version is the outbox entry's creation time: customers and
/// products carry no `updated_at` column.
pub const SYNC_VERSION_KEY: &str = "sync_version";

/// One reference row as HQ serves it for a pull: the full-row
/// snapshot plus the version of the newest applied entry that
/// produced it (`None` when the row was seeded directly on HQ and
/// never arrived through sync — treated as the oldest version).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferenceSnapshot {
    pub aggregate_type: String,
    pub aggregate_id: Uuid,
    pub version: Option<DateTime<Utc>>,
    pub payload: serde_json::Value,
}

/// Outcome of applying one HQ → edge pull batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullReport {
    /// HQ snapshots inserted or applied over a clean local row.
    pub applied: usize,
    /// Snapshots identical to the local row (no-op).
    pub identical: usize,
    /// Snapshots skipped because the local row holds an unpushed
    /// edit (dirty) — kept local, resolved by the next push.
    pub skipped_dirty: usize,
    /// Genuine conflicts (HQ older-or-equal but different):
    /// the clean local row was re-asserted with a fresh version
    /// for the next push.
    pub conflicts: usize,
}

impl PullReport {
    pub fn empty() -> Self {
        Self {
            applied: 0,
            identical: 0,
            skipped_dirty: 0,
            conflicts: 0,
        }
    }
}

/// Outcome of one full bidirectional cycle (sweep → push → pull).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BidirectionalSyncReport {
    /// Reference entries the sweep enqueued for local edits.
    pub reference_enqueued: usize,
    /// The edge → HQ push report (from [`crate::sink::HqSink`]).
    pub push: crate::sink::ApplyReport,
    /// The HQ → edge pull report.
    pub pull: PullReport,
}

/// A source of HQ reference snapshots for a pull (in-process
/// [`crate::sink::MemoryHq`] or remote HQ over HTTP —
/// [`crate::remote::RemoteHq`]). Same boxed-future shape as
/// [`crate::sink::HqSink`] (a literal `async fn` in the trait is
/// not dyn-compatible).
pub trait ReferenceSource: Send + Sync {
    fn list_reference<'a>(
        &'a self,
        aggregate_type: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ReferenceSnapshot>, SyncError>> + Send + 'a>>;
}

/// The last-enqueued reference state of one aggregate, from the
/// local outbox — the baseline the sweep and the pull compare
/// local rows against.
#[derive(Debug, Clone)]
pub struct ReferenceEntryState {
    pub entry_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub payload: serde_json::Value,
}

// --- snapshots -------------------------------------------------------------

/// Full-row snapshot of a customer (struct JSON; no version key —
/// the caller stamps one with [`with_version`]).
pub fn customer_snapshot(customer: &Customer) -> serde_json::Value {
    serde_json::to_value(customer).unwrap_or(serde_json::Value::Null)
}

/// Full-row snapshot of a product (struct JSON; no version key).
pub fn product_snapshot(product: &Product) -> serde_json::Value {
    serde_json::to_value(product).unwrap_or(serde_json::Value::Null)
}

/// Stamp a snapshot with its version (the outbox entry's creation
/// time, RFC 3339). Parsing ignores the key (neither model denies
/// unknown fields), so a stamped payload round-trips through the
/// row structs unchanged.
pub fn with_version(mut payload: serde_json::Value, version: DateTime<Utc>) -> serde_json::Value {
    if let serde_json::Value::Object(map) = &mut payload {
        map.insert(
            SYNC_VERSION_KEY.to_string(),
            serde_json::Value::String(version.to_rfc3339()),
        );
    }
    payload
}

/// The version stamped on a reference payload, if any.
pub fn snapshot_version(payload: &serde_json::Value) -> Option<DateTime<Utc>> {
    payload
        .get(SYNC_VERSION_KEY)
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

/// A payload with its version key removed, for content comparison
/// (a fresh snapshot has no version; a stored one does).
/// Crate-visible for [`crate::db::DbHq`]'s loser comparison.
pub(crate) fn strip_version_for_compare(payload: &serde_json::Value) -> serde_json::Value {
    strip_version(payload)
}

/// A payload with its version key removed, for content comparison
/// (a fresh snapshot has no version; a stored one does).
fn strip_version(payload: &serde_json::Value) -> serde_json::Value {
    let mut payload = payload.clone();
    if let serde_json::Value::Object(map) = &mut payload {
        map.remove(SYNC_VERSION_KEY);
    }
    payload
}

/// Parse a stamped payload back into a customer row. `None` when
/// the payload is not a customer (unparseable entries are recorded
/// applied and skipped by the sinks, like unparseable transactions).
pub fn parse_customer_snapshot(payload: &serde_json::Value) -> Option<Customer> {
    serde_json::from_value(payload.clone()).ok()
}

/// Parse a stamped payload back into a product row.
pub fn parse_product_snapshot(payload: &serde_json::Value) -> Option<Product> {
    serde_json::from_value(payload.clone()).ok()
}

// --- generic reference tables ------------------------------------------------

/// Column kind in a generic reference table. Ids, money,
/// dates and timestamps are TEXT in both dialects (the rp-db
/// encoding); booleans are native on PostgreSQL and INTEGER
/// 0/1 on SQLite; integers are native in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefColKind {
    Text,
    OptText,
    Bool,
    Int,
}

/// One generic (table-driven) reference type: the explicit
/// column list its snapshot payload is built from, in table
/// order. `id` and `org_id` are always the first two columns.
#[derive(Debug, Clone, Copy)]
pub struct ReferenceTable {
    pub aggregate_type: &'static str,
    pub table: &'static str,
    pub columns: &'static [(&'static str, RefColKind)],
}

use RefColKind::{Bool, Int, OptText, Text};

/// The generic reference tables (Wave 7/8/9), in
/// [`REFERENCE_TYPES`] order. `email_sent_log` status updates
/// propagate like any other row change (the sweep sees the
/// changed snapshot); `merge_log` is append-only on the origin
/// and applied through `rp_merge::apply_remote_merge` on the
/// receiving node, never plain-upserted.
pub const GENERIC_REFERENCE_TABLES: &[ReferenceTable] = &[
    ReferenceTable {
        aggregate_type: "tax_exempt_group",
        table: "tax_exempt_groups",
        columns: &[
            ("id", Text),
            ("org_id", Text),
            ("name", Text),
            ("cert_number", Text),
            ("expires_on", OptText),
            ("active", Bool),
            ("created_at", Text),
        ],
    },
    ReferenceTable {
        aggregate_type: "discount_card",
        table: "discount_cards",
        columns: &[
            ("id", Text),
            ("org_id", Text),
            ("number", Text),
            ("name", OptText),
            ("discount_pct", Text),
            ("customer_id", OptText),
            ("active", Bool),
            ("expires_on", OptText),
            ("created_at", Text),
        ],
    },
    ReferenceTable {
        aggregate_type: "prompt_group",
        table: "prompt_groups",
        columns: &[
            ("id", Text),
            ("org_id", Text),
            ("name", Text),
            ("active", Bool),
            ("created_at", Text),
        ],
    },
    ReferenceTable {
        aggregate_type: "item_prompt",
        table: "item_prompts",
        columns: &[
            ("id", Text),
            ("org_id", Text),
            ("group_id", Text),
            ("text", Text),
            ("required", Bool),
            ("sort_order", Int),
            ("active", Bool),
            ("created_at", Text),
        ],
    },
    ReferenceTable {
        aggregate_type: "prompt_assignment",
        table: "prompt_assignments",
        columns: &[
            ("id", Text),
            ("org_id", Text),
            ("group_id", Text),
            ("product_id", OptText),
            ("category", OptText),
            ("created_at", Text),
        ],
    },
    ReferenceTable {
        aggregate_type: "email_sent_log",
        table: "email_sent_log",
        columns: &[
            ("id", Text),
            ("org_id", Text),
            ("store_id", OptText),
            ("customer_id", OptText),
            ("transaction_id", OptText),
            ("recipient", Text),
            ("subject", Text),
            ("body", Text),
            ("attachment_type", Text),
            ("attachment_ref", OptText),
            ("attachment_file_name", OptText),
            ("status", Text),
            ("error", OptText),
            ("attempts", Int),
            ("queued_by", OptText),
            ("created_at", Text),
            ("last_attempt_at", OptText),
            ("sent_at", OptText),
        ],
    },
    ReferenceTable {
        aggregate_type: "merge_log",
        table: "merge_log",
        columns: &[
            ("id", Text),
            ("org_id", Text),
            ("kind", Text),
            ("survivor_id", Text),
            ("duplicate_id", Text),
            ("actor_user_id", Text),
            ("counts_json", Text),
            ("created_at", Text),
        ],
    },
];

/// The generic table spec for an aggregate type, if it is one.
pub fn generic_table(aggregate_type: &str) -> Option<&'static ReferenceTable> {
    GENERIC_REFERENCE_TABLES
        .iter()
        .find(|t| t.aggregate_type == aggregate_type)
}

/// Is this payload a hard-delete tombstone?
pub fn is_tombstone(payload: &serde_json::Value) -> bool {
    payload
        .get(DELETED_KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// Tombstone payload for a deleted row (version stamped by
/// the caller with [`with_version`]).
pub fn tombstone_payload(id: Uuid, org_id: Uuid) -> serde_json::Value {
    serde_json::json!({
        "id": id.to_string(),
        "org_id": org_id.to_string(),
        DELETED_KEY: true,
    })
}

fn payload_uuid(payload: &serde_json::Value, key: &str) -> Option<Uuid> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
}

/// The org a reference payload belongs to (every reference
/// payload carries `org_id`).
pub fn snapshot_org_id(payload: &serde_json::Value) -> Option<Uuid> {
    payload_uuid(payload, "org_id")
}

/// Validate a generic-table payload: an object whose `id`
/// matches the aggregate, with an `org_id` and every column
/// present at the right JSON type (a missing optional column
/// reads as `null`, so a payload from a build that predates a
/// column still applies). Tombstones validate on id/org only.
pub fn valid_generic_payload(
    spec: &ReferenceTable,
    payload: &serde_json::Value,
    aggregate_id: Uuid,
) -> bool {
    if payload_uuid(payload, "id") != Some(aggregate_id) || snapshot_org_id(payload).is_none() {
        return false;
    }
    if is_tombstone(payload) {
        return spec.aggregate_type == "prompt_assignment";
    }
    spec.columns.iter().all(|(name, kind)| {
        let value = payload.get(*name);
        match kind {
            Text => value.is_some_and(|v| v.is_string()),
            OptText => value.is_none_or(|v| v.is_null() || v.is_string()),
            Bool => value.is_some_and(|v| v.is_boolean()),
            Int => value.is_some_and(|v| v.is_i64()),
        }
    })
}

/// Validate any reference payload for its aggregate type
/// (customer/product struct parse, generic column check).
pub fn valid_reference_payload(
    aggregate_type: &str,
    payload: &serde_json::Value,
    aggregate_id: Uuid,
) -> bool {
    match aggregate_type {
        "customer" => parse_customer_snapshot(payload).is_some_and(|row| row.id == aggregate_id),
        "product" => parse_product_snapshot(payload).is_some_and(|row| row.id == aggregate_id),
        _ => generic_table(aggregate_type)
            .is_some_and(|spec| valid_generic_payload(spec, payload, aggregate_id)),
    }
}

/// Parse a `merge_log` snapshot into the remote-merge record
/// `rp_merge::apply_remote_merge` consumes.
pub fn parse_merge_log_snapshot(payload: &serde_json::Value) -> Option<rp_merge::RemoteMerge> {
    let kind = match payload.get("kind").and_then(|v| v.as_str())? {
        "customer" => rp_merge::MergeKind::Customer,
        "product" => rp_merge::MergeKind::Product,
        _ => return None,
    };
    Some(rp_merge::RemoteMerge {
        id: payload_uuid(payload, "id")?,
        org_id: payload_uuid(payload, "org_id")?,
        kind,
        survivor_id: payload_uuid(payload, "survivor_id")?,
        duplicate_id: payload_uuid(payload, "duplicate_id")?,
        actor_user_id: payload_uuid(payload, "actor_user_id")?,
        counts_json: payload.get("counts_json")?.as_str()?.to_string(),
        created_at: DateTime::parse_from_rfc3339(payload.get("created_at")?.as_str()?)
            .ok()?
            .with_timezone(&Utc),
    })
}

fn generic_snapshot_from_row(
    spec: &ReferenceTable,
    row: &sqlx::any::AnyRow,
) -> Result<(Uuid, serde_json::Value), SyncError> {
    let mut map = serde_json::Map::new();
    let mut id = None;
    for (name, kind) in spec.columns {
        let value = match kind {
            Text => {
                let text: String = row
                    .try_get(*name)
                    .map_err(|e| SyncError::InvalidPayload(format!("column {name}: {e}")))?;
                if *name == "id" {
                    id = Uuid::parse_str(&text).ok();
                }
                serde_json::Value::String(text)
            }
            OptText => {
                let text: Option<String> = row
                    .try_get(*name)
                    .map_err(|e| SyncError::InvalidPayload(format!("column {name}: {e}")))?;
                text.map_or(serde_json::Value::Null, serde_json::Value::String)
            }
            Bool => {
                // PostgreSQL returns a native bool; SQLite
                // returns INTEGER 0/1 (the rp-db codec rule).
                let value = match row.try_get::<bool, _>(*name) {
                    Ok(value) => value,
                    Err(_) => {
                        let n: i64 = row.try_get(*name).map_err(|e| {
                            SyncError::InvalidPayload(format!("column {name}: {e}"))
                        })?;
                        n != 0
                    }
                };
                serde_json::Value::Bool(value)
            }
            Int => {
                let n: i64 = row
                    .try_get(*name)
                    .map_err(|e| SyncError::InvalidPayload(format!("column {name}: {e}")))?;
                serde_json::Value::Number(n.into())
            }
        };
        map.insert((*name).to_string(), value);
    }
    let id = id
        .ok_or_else(|| SyncError::InvalidPayload(format!("{} row id is not a UUID", spec.table)))?;
    Ok((id, serde_json::Value::Object(map)))
}

fn generic_select(spec: &ReferenceTable) -> String {
    let columns: Vec<&str> = spec.columns.iter().map(|(name, _)| *name).collect();
    format!("SELECT {} FROM {}", columns.join(", "), spec.table)
}

/// Every generic-table row of an org as `(id, snapshot)`,
/// ordered by id.
pub async fn list_generic_rows(
    pool: &AnyPool,
    spec: &ReferenceTable,
    org_id: Uuid,
) -> Result<Vec<(Uuid, serde_json::Value)>, SyncError> {
    let sql = format!("{} WHERE org_id = $1 ORDER BY id ASC", generic_select(spec));
    let rows = sqlx::query(&sql)
        .bind(org_id.to_string())
        .fetch_all(pool)
        .await?;
    rows.iter()
        .map(|row| generic_snapshot_from_row(spec, row))
        .collect()
}

/// One generic-table row snapshot by id, on any executor.
pub async fn get_generic_snapshot_exec<'e, E>(
    executor: E,
    spec: &ReferenceTable,
    id: Uuid,
) -> Result<Option<serde_json::Value>, SyncError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let sql = format!("{} WHERE id = $1", generic_select(spec));
    let row = sqlx::query(&sql)
        .bind(id.to_string())
        .fetch_optional(executor)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(generic_snapshot_from_row(spec, &row)?.1)),
    }
}

/// Full-row generic upsert (insert, or replace every column
/// on id conflict) from a validated snapshot payload.
pub async fn upsert_generic_exec<'e, E>(
    executor: E,
    spec: &ReferenceTable,
    payload: &serde_json::Value,
) -> Result<(), SyncError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let columns: Vec<&str> = spec.columns.iter().map(|(name, _)| *name).collect();
    let placeholders: Vec<String> = (1..=columns.len()).map(|i| format!("${i}")).collect();
    let updates: Vec<String> = columns
        .iter()
        .skip(1)
        .map(|name| format!("{name} = excluded.{name}"))
        .collect();
    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({}) ON CONFLICT(id) DO UPDATE SET {}",
        spec.table,
        columns.join(", "),
        placeholders.join(", "),
        updates.join(", ")
    );
    let mut query = sqlx::query(&sql);
    for (name, kind) in spec.columns {
        let value = payload.get(*name);
        query = match kind {
            Text => query.bind(
                value
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            ),
            OptText => query.bind(value.and_then(|v| v.as_str()).map(str::to_string)),
            Bool => query.bind(value.and_then(|v| v.as_bool()).unwrap_or(false)),
            Int => query.bind(value.and_then(|v| v.as_i64()).unwrap_or(0)),
        };
    }
    query.execute(executor).await?;
    Ok(())
}

/// Delete one generic-table row by id (tombstone apply).
pub async fn delete_generic_exec<'e, E>(
    executor: E,
    spec: &ReferenceTable,
    id: Uuid,
) -> Result<(), SyncError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let sql = format!("DELETE FROM {} WHERE id = $1", spec.table);
    sqlx::query(&sql)
        .bind(id.to_string())
        .execute(executor)
        .await?;
    Ok(())
}

/// The local snapshot of one reference row, if it exists —
/// the pull-apply comparison point for every reference type.
pub async fn local_reference_snapshot(
    pool: &AnyPool,
    aggregate_type: &str,
    aggregate_id: Uuid,
) -> Result<Option<serde_json::Value>, SyncError> {
    match aggregate_type {
        "customer" => Ok(rp_db::get_customer(pool, aggregate_id)
            .await
            .ok()
            .map(|row| customer_snapshot(&row))),
        "product" => Ok(rp_db::get_product(pool, aggregate_id)
            .await
            .ok()
            .map(|row| product_snapshot(&row))),
        _ => match generic_table(aggregate_type) {
            Some(spec) => get_generic_snapshot_exec(pool, spec, aggregate_id).await,
            None => Ok(None),
        },
    }
}

// --- binding helpers (rp-db text encoding; sqlx `Any` has no
// Uuid/Decimal codecs) -------------------------------------------------------

fn uuid_str(id: Uuid) -> String {
    id.to_string()
}

fn opt_uuid_str(id: Option<Uuid>) -> Option<String> {
    id.map(|id| id.to_string())
}

fn dec_str(d: rust_decimal::Decimal) -> String {
    d.to_string()
}

fn opt_dec_str(d: Option<rust_decimal::Decimal>) -> Option<String> {
    d.map(|d| d.to_string())
}

fn opt_date_str(d: Option<chrono::NaiveDate>) -> Option<String> {
    d.map(|d| d.format("%Y-%m-%d").to_string())
}

fn opt_dt_str(d: Option<DateTime<Utc>>) -> Option<String> {
    d.map(|d| d.to_rfc3339())
}

/// Full-row customer upsert (insert, or replace every column on id
/// conflict), including saved ship-to (migration `0035`),
/// tax-exempt group membership (`0036`) and the merge stamp
/// (`0040`) — a synced row is a whole row. (The counter's own
/// edit path, `rp_db::update_customer`, deliberately leaves
/// those columns alone so an edit cannot clear ship-to/group
/// or un-merge; sync replaces the whole row by design.)
/// conflict). `ON CONFLICT(id) DO UPDATE` works on both SQLite
/// (3.24+) and PostgreSQL, like the existing `ON CONFLICT(entry_id)
/// DO NOTHING` in the sync tables. Runs on any executor, so
/// [`crate::db::DbHq`] can apply it inside its batch transaction
/// and the edge pull can apply it straight on the pool.
pub async fn upsert_customer_exec<'e, E>(executor: E, customer: &Customer) -> Result<(), SyncError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO customers (id, org_id, account_number, customer_type, company_name, first_name, last_name, email, phone, price_level_id, salesperson_id, tax_exempt_cert, tax_exempt_expires, charge_enabled, credit_limit, payment_terms, terms_days, finance_rate_pct_monthly, credit_hold, require_po_number, require_job_name, portal_enabled, address_line1, address_line2, city, province, postal_code, notes, ship_to_name, ship_to_address_line1, ship_to_address_line2, ship_to_city, ship_to_province, ship_to_postal_code, ship_to_phone, ship_to_instructions, tax_exempt_group_id, merged_into, merged_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30, $31, $32, $33, $34, $35, $36, $37, $38, $39) ON CONFLICT(id) DO UPDATE SET org_id = excluded.org_id, account_number = excluded.account_number, customer_type = excluded.customer_type, company_name = excluded.company_name, first_name = excluded.first_name, last_name = excluded.last_name, email = excluded.email, phone = excluded.phone, price_level_id = excluded.price_level_id, salesperson_id = excluded.salesperson_id, tax_exempt_cert = excluded.tax_exempt_cert, tax_exempt_expires = excluded.tax_exempt_expires, charge_enabled = excluded.charge_enabled, credit_limit = excluded.credit_limit, payment_terms = excluded.payment_terms, terms_days = excluded.terms_days, finance_rate_pct_monthly = excluded.finance_rate_pct_monthly, credit_hold = excluded.credit_hold, require_po_number = excluded.require_po_number, require_job_name = excluded.require_job_name, portal_enabled = excluded.portal_enabled, address_line1 = excluded.address_line1, address_line2 = excluded.address_line2, city = excluded.city, province = excluded.province, postal_code = excluded.postal_code, notes = excluded.notes, ship_to_name = excluded.ship_to_name, ship_to_address_line1 = excluded.ship_to_address_line1, ship_to_address_line2 = excluded.ship_to_address_line2, ship_to_city = excluded.ship_to_city, ship_to_province = excluded.ship_to_province, ship_to_postal_code = excluded.ship_to_postal_code, ship_to_phone = excluded.ship_to_phone, ship_to_instructions = excluded.ship_to_instructions, tax_exempt_group_id = excluded.tax_exempt_group_id, merged_into = excluded.merged_into, merged_at = excluded.merged_at",
    )
    .bind(uuid_str(customer.id))
    .bind(uuid_str(customer.org_id))
    .bind(&customer.account_number)
    .bind(&customer.customer_type)
    .bind(&customer.company_name)
    .bind(&customer.first_name)
    .bind(&customer.last_name)
    .bind(&customer.email)
    .bind(&customer.phone)
    .bind(opt_uuid_str(customer.price_level_id))
    .bind(opt_uuid_str(customer.salesperson_id))
    .bind(&customer.tax_exempt_cert)
    .bind(opt_date_str(customer.tax_exempt_expires))
    .bind(customer.charge_enabled)
    .bind(dec_str(customer.credit_limit))
    .bind(&customer.payment_terms)
    .bind(customer.terms_days)
    .bind(opt_dec_str(customer.finance_rate_pct_monthly))
    .bind(customer.credit_hold)
    .bind(customer.require_po_number)
    .bind(customer.require_job_name)
    .bind(customer.portal_enabled)
    .bind(&customer.address_line1)
    .bind(&customer.address_line2)
    .bind(&customer.city)
    .bind(&customer.province)
    .bind(&customer.postal_code)
    .bind(&customer.notes)
    .bind(&customer.ship_to_name)
    .bind(&customer.ship_to_address_line1)
    .bind(&customer.ship_to_address_line2)
    .bind(&customer.ship_to_city)
    .bind(&customer.ship_to_province)
    .bind(&customer.ship_to_postal_code)
    .bind(&customer.ship_to_phone)
    .bind(&customer.ship_to_instructions)
    .bind(opt_uuid_str(customer.tax_exempt_group_id))
    .bind(opt_uuid_str(customer.merged_into))
    .bind(opt_dt_str(customer.merged_at))
    .execute(executor)
    .await?;
    Ok(())
}

/// Full-row product upsert (insert, or replace every column on id
/// conflict). Column list mirrors `rp_db::insert_product`
/// (migrations `0001` + `0014` + `0018`); the one field the import
/// path deliberately leaves alone (department / tax class / type /
/// UOM on re-import) is *not* left alone here — a synced row is a
/// whole row, so a pull must reproduce it exactly.
pub async fn upsert_product_exec<'e, E>(executor: E, product: &Product) -> Result<(), SyncError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let source_metadata_json = product
        .source_metadata
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    sqlx::query(
        "INSERT INTO products (id, org_id, sku, manufacturer_code, name, department_id, class_id, product_line_id, primary_vendor_id, product_type, base_uom, list_price, standard_cost, avg_cost, msrp, map, min_margin_pct, sheen, paint_base_code, container_volume_ml, eco_fee_category, tax_class_id, prompt_template_id, upc, category, line_code, color_name, size_code, source_metadata_json, is_active, merged_into, merged_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30, $31, $32) ON CONFLICT(id) DO UPDATE SET org_id = excluded.org_id, sku = excluded.sku, manufacturer_code = excluded.manufacturer_code, name = excluded.name, department_id = excluded.department_id, class_id = excluded.class_id, product_line_id = excluded.product_line_id, primary_vendor_id = excluded.primary_vendor_id, product_type = excluded.product_type, base_uom = excluded.base_uom, list_price = excluded.list_price, standard_cost = excluded.standard_cost, avg_cost = excluded.avg_cost, msrp = excluded.msrp, map = excluded.map, min_margin_pct = excluded.min_margin_pct, sheen = excluded.sheen, paint_base_code = excluded.paint_base_code, container_volume_ml = excluded.container_volume_ml, eco_fee_category = excluded.eco_fee_category, tax_class_id = excluded.tax_class_id, prompt_template_id = excluded.prompt_template_id, upc = excluded.upc, category = excluded.category, line_code = excluded.line_code, color_name = excluded.color_name, size_code = excluded.size_code, source_metadata_json = excluded.source_metadata_json, is_active = excluded.is_active, merged_into = excluded.merged_into, merged_at = excluded.merged_at",
    )
    .bind(uuid_str(product.id))
    .bind(uuid_str(product.org_id))
    .bind(&product.sku)
    .bind(&product.manufacturer_code)
    .bind(&product.name)
    .bind(uuid_str(product.department_id))
    .bind(opt_uuid_str(product.class_id))
    .bind(opt_uuid_str(product.product_line_id))
    .bind(opt_uuid_str(product.primary_vendor_id))
    .bind(&product.product_type)
    .bind(&product.base_uom)
    .bind(dec_str(product.list_price))
    .bind(dec_str(product.standard_cost))
    .bind(dec_str(product.avg_cost))
    .bind(opt_dec_str(product.msrp))
    .bind(opt_dec_str(product.map))
    .bind(opt_dec_str(product.min_margin_pct))
    .bind(&product.sheen)
    .bind(&product.paint_base_code)
    .bind(product.container_volume_ml)
    .bind(&product.eco_fee_category)
    .bind(uuid_str(product.tax_class_id))
    .bind(opt_uuid_str(product.prompt_template_id))
    .bind(&product.upc)
    .bind(&product.category)
    .bind(&product.line_code)
    .bind(&product.color_name)
    .bind(&product.size_code)
    .bind(source_metadata_json)
    .bind(product.is_active)
    .bind(opt_uuid_str(product.merged_into))
    .bind(opt_dt_str(product.merged_at))
    .execute(executor)
    .await?;
    Ok(())
}

// --- outbox baseline ---------------------------------------------------------

/// The latest outbox entry per `(aggregate_type, aggregate_id)`
/// for reference rows at a store (newest UUIDv7
/// first). Synced, pending and quarantined entries all count:
/// the baseline is "what this edge last pushed for this row",
/// whatever its current sync state.
pub async fn latest_reference_entries(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<HashMap<(String, Uuid), ReferenceEntryState>, SyncError> {
    // Type names come only from the REFERENCE_TYPES const.
    let types: Vec<String> = REFERENCE_TYPES.iter().map(|t| format!("'{t}'")).collect();
    let sql = format!(
        "SELECT id, aggregate_type, aggregate_id, payload_json, created_at FROM sync_outbox WHERE store_id = $1 AND aggregate_type IN ({}) ORDER BY id DESC",
        types.join(", ")
    );
    let rows = sqlx::query(&sql)
        .bind(store_id.to_string())
        .fetch_all(pool)
        .await?;
    let mut latest: HashMap<(String, Uuid), ReferenceEntryState> = HashMap::new();
    for row in rows {
        let aggregate_type: String = row
            .try_get("aggregate_type")
            .map_err(|e| SyncError::InvalidPayload(format!("column aggregate_type: {e}")))?;
        let aggregate_id_text: String = row
            .try_get("aggregate_id")
            .map_err(|e| SyncError::InvalidPayload(format!("column aggregate_id: {e}")))?;
        let aggregate_id = Uuid::parse_str(&aggregate_id_text)
            .map_err(|e| SyncError::InvalidPayload(format!("column aggregate_id: {e}")))?;
        let key = (aggregate_type, aggregate_id);
        if latest.contains_key(&key) {
            continue;
        }
        let id_text: String = row
            .try_get("id")
            .map_err(|e| SyncError::InvalidPayload(format!("column id: {e}")))?;
        let payload_text: String = row
            .try_get("payload_json")
            .map_err(|e| SyncError::InvalidPayload(format!("column payload_json: {e}")))?;
        let created_text: String = row
            .try_get("created_at")
            .map_err(|e| SyncError::InvalidPayload(format!("column created_at: {e}")))?;
        let created_at = DateTime::parse_from_rfc3339(&created_text)
            .map(|d| d.with_timezone(&Utc))
            .map_err(|e| SyncError::InvalidPayload(format!("column created_at: {e}")))?;
        latest.insert(
            key,
            ReferenceEntryState {
                entry_id: Uuid::parse_str(&id_text)
                    .map_err(|e| SyncError::InvalidPayload(format!("column id: {e}")))?,
                created_at,
                payload: serde_json::from_str(&payload_text)?,
            },
        );
    }
    Ok(latest)
}

// --- push sweep --------------------------------------------------------------

/// Enqueue one reference outbox entry per local reference row
/// whose snapshot differs from its last-enqueued snapshot (or
/// that was never enqueued), in [`REFERENCE_TYPES`] order so a
/// batch applies groups/cards/prompts before customers/
/// products and `merge_log` last. Runs at sync time, before
/// the drain, so edits made through any path — counter
/// customer setup, GUI product import, migrator, a merge —
/// replicate edge → HQ without their mutation sites knowing
/// about sync. A `prompt_assignments` row present in the
/// baseline but gone locally enqueues a tombstone (the one
/// hard delete in reference data). Returns the number of
/// entries enqueued (0 when nothing changed). The sweep is
/// idempotent: running it twice without an edit enqueues
/// nothing the second time.
pub async fn enqueue_reference_changes(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
) -> Result<usize, SyncError> {
    let baseline = latest_reference_entries(pool, store_id).await?;
    let mut enqueued = 0;
    let enqueue = |aggregate_type: &str,
                   aggregate_id: Uuid,
                   snapshot: serde_json::Value|
     -> Result<Option<OutboxEntry>, SyncError> {
        let changed = match baseline.get(&(aggregate_type.to_string(), aggregate_id)) {
            None => true,
            Some(state) => strip_version(&state.payload) != snapshot,
        };
        if !changed {
            return Ok(None);
        }
        // One timestamp, not two near-equal ones: the version
        // is the entry's own creation time, so version order
        // == entry id order.
        let mut entry = OutboxEntry::new(store_id, aggregate_type, aggregate_id, snapshot);
        entry.payload = with_version(entry.payload.clone(), entry.created_at);
        Ok(Some(entry))
    };
    for aggregate_type in REFERENCE_TYPES {
        match aggregate_type {
            "customer" => {
                for customer in rp_db::list_customers_for_org(pool, org_id)
                    .await
                    .map_err(|e| SyncError::InvalidPayload(e.to_string()))?
                {
                    if let Some(entry) =
                        enqueue("customer", customer.id, customer_snapshot(&customer))?
                    {
                        Outbox::enqueue(pool, &entry).await?;
                        enqueued += 1;
                    }
                }
            }
            "product" => {
                for product in rp_db::list_products_for_org(pool, org_id)
                    .await
                    .map_err(|e| SyncError::InvalidPayload(e.to_string()))?
                {
                    if let Some(entry) = enqueue("product", product.id, product_snapshot(&product))?
                    {
                        Outbox::enqueue(pool, &entry).await?;
                        enqueued += 1;
                    }
                }
            }
            _ => {
                let spec = generic_table(aggregate_type).expect("generic reference type");
                let rows = list_generic_rows(pool, spec, org_id).await?;
                let present: std::collections::HashSet<Uuid> =
                    rows.iter().map(|(id, _)| *id).collect();
                for (id, snapshot) in rows {
                    if let Some(entry) = enqueue(aggregate_type, id, snapshot)? {
                        Outbox::enqueue(pool, &entry).await?;
                        enqueued += 1;
                    }
                }
                if aggregate_type == "prompt_assignment" {
                    // Hard-delete propagation: a baseline
                    // assignment that is gone locally (and was
                    // not already tombstoned) enqueues one
                    // tombstone. The baseline includes rows
                    // this edge pulled (recorded on pull), so
                    // deleting a pulled assignment propagates
                    // too, not just deleting an origin row.
                    for ((entry_type, aggregate_id), state) in &baseline {
                        if entry_type != "prompt_assignment"
                            || present.contains(aggregate_id)
                            || is_tombstone(&state.payload)
                            || snapshot_org_id(&state.payload) != Some(org_id)
                        {
                            continue;
                        }
                        if let Some(entry) = enqueue(
                            "prompt_assignment",
                            *aggregate_id,
                            tombstone_payload(*aggregate_id, org_id),
                        )? {
                            Outbox::enqueue(pool, &entry).await?;
                            enqueued += 1;
                        }
                    }
                }
            }
        }
    }
    Ok(enqueued)
}

// --- HQ snapshot listing (pull source) ---------------------------------------

/// Latest applied reference entry per aggregate id on an HQ pool:
/// `(entry_id, version, payload)`, keyed by aggregate id. The
/// version is the payload's `sync_version`, falling back to the
/// entry's `applied_at`. Used to version HQ snapshots for pulls.
pub async fn latest_applied_reference_versions(
    pool: &AnyPool,
    aggregate_type: &str,
) -> Result<HashMap<Uuid, (Uuid, DateTime<Utc>, serde_json::Value)>, SyncError> {
    let rows = sqlx::query(
        "SELECT entry_id, aggregate_id, payload_json, applied_at FROM sync_applied_entries WHERE aggregate_type = $1",
    )
    .bind(aggregate_type)
    .fetch_all(pool)
    .await?;
    let mut latest: HashMap<Uuid, (Uuid, DateTime<Utc>, serde_json::Value)> = HashMap::new();
    for row in rows {
        let entry_id = Uuid::parse_str(
            &row.try_get::<String, _>("entry_id")
                .map_err(|e| SyncError::InvalidPayload(format!("column entry_id: {e}")))?,
        )
        .map_err(|e| SyncError::InvalidPayload(format!("column entry_id: {e}")))?;
        let aggregate_id = Uuid::parse_str(
            &row.try_get::<String, _>("aggregate_id")
                .map_err(|e| SyncError::InvalidPayload(format!("column aggregate_id: {e}")))?,
        )
        .map_err(|e| SyncError::InvalidPayload(format!("column aggregate_id: {e}")))?;
        let payload: serde_json::Value = serde_json::from_str(
            &row.try_get::<String, _>("payload_json")
                .map_err(|e| SyncError::InvalidPayload(format!("column payload_json: {e}")))?,
        )?;
        let applied_at = DateTime::parse_from_rfc3339(
            &row.try_get::<String, _>("applied_at")
                .map_err(|e| SyncError::InvalidPayload(format!("column applied_at: {e}")))?,
        )
        .map(|d| d.with_timezone(&Utc))
        .map_err(|e| SyncError::InvalidPayload(format!("column applied_at: {e}")))?;
        let version = snapshot_version(&payload).unwrap_or(applied_at);
        let replace = match latest.get(&aggregate_id) {
            None => true,
            Some((_, stored_version, _)) => version >= *stored_version,
        };
        if replace {
            latest.insert(aggregate_id, (entry_id, version, payload));
        }
    }
    Ok(latest)
}

/// HQ's current reference snapshots for one aggregate type, each
/// with the version of the newest applied entry that produced it
/// (`None` for rows seeded directly on HQ). Served by
/// `GET /api/v1/sync/reference` and used by [`crate::db::DbHq`]'s
/// pull path. Rows are ordered by id for determinism.
/// `prompt_assignment` additionally serves tombstone snapshots
/// for assignments whose newest applied entry is a tombstone
/// and whose row is gone, so a hard delete reaches edges that
/// pulled the assignment earlier.
pub async fn list_reference_snapshots(
    pool: &AnyPool,
    org_id: Uuid,
    aggregate_type: &str,
) -> Result<Vec<ReferenceSnapshot>, SyncError> {
    if !REFERENCE_TYPES.contains(&aggregate_type) {
        return Err(SyncError::InvalidPayload(format!(
            "unknown reference type {aggregate_type:?} (expected one of {})",
            REFERENCE_TYPES.join(", ")
        )));
    }
    let versions = latest_applied_reference_versions(pool, aggregate_type).await?;
    let mut snapshots = Vec::new();
    let mut push_row = |aggregate_id: Uuid, mut payload: serde_json::Value| {
        let version = versions.get(&aggregate_id).map(|(_, v, _)| *v);
        // Stamp the version into the payload only when one
        // exists: an unversioned (HQ-seeded) row must not
        // claim a fresh version it never had.
        if let Some(v) = version {
            payload = with_version(payload, v);
        }
        snapshots.push(ReferenceSnapshot {
            aggregate_type: aggregate_type.to_string(),
            aggregate_id,
            version,
            payload,
        });
    };
    match aggregate_type {
        "customer" => {
            for customer in rp_db::list_customers_for_org(pool, org_id)
                .await
                .map_err(|e| SyncError::InvalidPayload(e.to_string()))?
            {
                push_row(customer.id, customer_snapshot(&customer));
            }
        }
        "product" => {
            for product in rp_db::list_products_for_org(pool, org_id)
                .await
                .map_err(|e| SyncError::InvalidPayload(e.to_string()))?
            {
                push_row(product.id, product_snapshot(&product));
            }
        }
        _ => {
            let spec = generic_table(aggregate_type).expect("generic reference type");
            let rows = list_generic_rows(pool, spec, org_id).await?;
            let present: std::collections::HashSet<Uuid> = rows.iter().map(|(id, _)| *id).collect();
            for (id, payload) in rows {
                push_row(id, payload);
            }
            if aggregate_type == "prompt_assignment" {
                for (aggregate_id, (_, version, payload)) in &versions {
                    if is_tombstone(payload)
                        && !present.contains(aggregate_id)
                        && snapshot_org_id(payload) == Some(org_id)
                    {
                        snapshots.push(ReferenceSnapshot {
                            aggregate_type: aggregate_type.to_string(),
                            aggregate_id: *aggregate_id,
                            version: Some(*version),
                            payload: with_version(strip_version(payload), *version),
                        });
                    }
                }
            }
        }
    }
    snapshots.sort_by_key(|s| s.aggregate_id);
    Ok(snapshots)
}

// --- pull apply ---

/// Record a pulled snapshot as this edge's baseline: an
/// already-synced outbox entry carrying the HQ payload at its
/// HQ version. Without this, the next sweep would echo every
/// pulled row back to HQ as a fresh edit, a pulled row edited
/// locally would look baseline-less (dirty by absence), and
/// deleting a pulled `prompt_assignments` row would leave no
/// baseline for the sweep's tombstone detection. Unversioned
/// (HQ-seeded) snapshots record nothing — there is no version
/// to baseline at.
async fn record_pull_baseline(
    pool: &AnyPool,
    store_id: Uuid,
    snapshot: &ReferenceSnapshot,
    baseline: &mut HashMap<(String, Uuid), ReferenceEntryState>,
) -> Result<(), SyncError> {
    let Some(version) = snapshot.version else {
        return Ok(());
    };
    let key = (snapshot.aggregate_type.clone(), snapshot.aggregate_id);
    if let Some(state) = baseline.get(&key)
        && strip_version(&state.payload) == strip_version(&snapshot.payload)
    {
        return Ok(());
    }
    let payload = with_version(strip_version(&snapshot.payload), version);
    let mut entry = OutboxEntry::new(
        store_id,
        snapshot.aggregate_type.as_str(),
        snapshot.aggregate_id,
        payload.clone(),
    );
    entry.created_at = version;
    entry.synced_at = Some(Utc::now());
    Outbox::enqueue(pool, &entry).await?;
    baseline.insert(
        key,
        ReferenceEntryState {
            entry_id: entry.id,
            created_at: version,
            payload,
        },
    );
    Ok(())
}

/// Record a pull conflict in the edge's `sync_conflicts`
/// (keyed by the merge_log id, so it lands once) for operator
/// triage — the pull-side counterpart of HQ's conflict rows.
async fn record_pull_conflict(
    pool: &AnyPool,
    store_id: Uuid,
    snapshot: &ReferenceSnapshot,
    reason: &str,
) -> Result<(), SyncError> {
    sqlx::query(
        "INSERT INTO sync_conflicts (entry_id, store_id, aggregate_type, aggregate_id, reason, payload_json, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT(entry_id) DO NOTHING",
    )
    .bind(snapshot.aggregate_id.to_string())
    .bind(store_id.to_string())
    .bind(&snapshot.aggregate_type)
    .bind(snapshot.aggregate_id.to_string())
    .bind(reason)
    .bind(snapshot.payload.to_string())
    .bind(Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

/// Apply HQ reference snapshots to the edge DB (conflict-safe;
/// see the module docs). `store_id` is this edge's store — the
/// store the sweep enqueues under, so a re-asserted row goes out
/// under the right store on the next push. Callers pull in
/// [`REFERENCE_TYPES`] order so `merge_log` applies last.
pub async fn apply_reference_pull(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    snapshots: &[ReferenceSnapshot],
) -> Result<PullReport, SyncError> {
    let mut baseline = latest_reference_entries(pool, store_id).await?;
    let mut report = PullReport::empty();
    for snapshot in snapshots {
        if !REFERENCE_TYPES.contains(&snapshot.aggregate_type.as_str()) {
            return Err(SyncError::InvalidPayload(format!(
                "unknown reference type {:?} in pull",
                snapshot.aggregate_type
            )));
        }
        // An unparseable HQ snapshot, or one for another org,
        // is skipped — never write a row we cannot read back,
        // and never plant rows into an org we do not belong to.
        if !valid_reference_payload(
            &snapshot.aggregate_type,
            &snapshot.payload,
            snapshot.aggregate_id,
        ) || snapshot_org_id(&snapshot.payload) != Some(org_id)
        {
            continue;
        }
        // merge_log applies through the merge engine, never a
        // plain upsert: referencing rows repoint to the
        // survivor in the same transaction as the log insert.
        if snapshot.aggregate_type == "merge_log" {
            let Some(remote) = parse_merge_log_snapshot(&snapshot.payload) else {
                continue;
            };
            let outcome = rp_merge::apply_remote_merge(pool, Some(store_id), &remote)
                .await
                .map_err(|e| SyncError::InvalidPayload(e.to_string()))?;
            match outcome {
                rp_merge::RemoteMergeOutcome::Applied(_) => {
                    report.applied += 1;
                    record_pull_baseline(pool, store_id, snapshot, &mut baseline).await?;
                }
                rp_merge::RemoteMergeOutcome::AlreadyApplied => {
                    report.identical += 1;
                    record_pull_baseline(pool, store_id, snapshot, &mut baseline).await?;
                }
                rp_merge::RemoteMergeOutcome::Conflict(reason) => {
                    // Never overwritten, never baselined: the
                    // next pull retries (a missing survivor may
                    // arrive by then), and the conflict is on
                    // record for an operator either way.
                    record_pull_conflict(pool, store_id, snapshot, &reason).await?;
                    report.conflicts += 1;
                }
            }
            continue;
        }
        let fresh = strip_version(&snapshot.payload);
        let local_snapshot =
            local_reference_snapshot(pool, &snapshot.aggregate_type, snapshot.aggregate_id).await?;
        if is_tombstone(&snapshot.payload) {
            match local_snapshot {
                None => {
                    report.identical += 1;
                    record_pull_baseline(pool, store_id, snapshot, &mut baseline).await?;
                }
                Some(local) => {
                    let state =
                        baseline.get(&(snapshot.aggregate_type.clone(), snapshot.aggregate_id));
                    let dirty = state.is_some_and(|state| {
                        !is_tombstone(&state.payload) && strip_version(&state.payload) != local
                    });
                    // A clean local row whose baseline is newer
                    // than the tombstone was re-created /
                    // re-asserted after the delete: keep it and
                    // re-assert, like any older-HQ conflict.
                    let local_newer = state.is_some_and(|state| {
                        let local_version =
                            snapshot_version(&state.payload).unwrap_or(state.created_at);
                        snapshot.version.is_some_and(|v| v <= local_version)
                            && !is_tombstone(&state.payload)
                    });
                    if dirty {
                        report.skipped_dirty += 1;
                    } else if local_newer {
                        let mut entry = OutboxEntry::new(
                            store_id,
                            snapshot.aggregate_type.as_str(),
                            snapshot.aggregate_id,
                            local,
                        );
                        entry.payload = with_version(entry.payload.clone(), entry.created_at);
                        Outbox::enqueue(pool, &entry).await?;
                        report.conflicts += 1;
                    } else {
                        // No baseline (row arrived by pull before
                        // baselines were recorded, or was seeded)
                        // or a clean baseline older than the
                        // tombstone: the explicit delete wins.
                        let spec = generic_table(&snapshot.aggregate_type)
                            .expect("tombstones are generic-table rows");
                        delete_generic_exec(pool, spec, snapshot.aggregate_id).await?;
                        report.applied += 1;
                        record_pull_baseline(pool, store_id, snapshot, &mut baseline).await?;
                    }
                }
            }
            continue;
        }
        match local_snapshot {
            None => {
                // Missing locally: insert the HQ row.
                apply_snapshot(pool, snapshot).await?;
                report.applied += 1;
                record_pull_baseline(pool, store_id, snapshot, &mut baseline).await?;
            }
            Some(local) if local == fresh => {
                report.identical += 1;
                record_pull_baseline(pool, store_id, snapshot, &mut baseline).await?;
            }
            Some(local) => {
                let state = baseline.get(&(snapshot.aggregate_type.clone(), snapshot.aggregate_id));
                match state {
                    None => {
                        // Never enqueued locally: the row predates
                        // reference sync (e.g. seeded). Keep the
                        // local row — the next sweep enqueues it
                        // and HQ's newest-wins resolves the pair.
                        report.skipped_dirty += 1;
                    }
                    Some(state) if strip_version(&state.payload) != local => {
                        // Dirty: an unpushed local edit. Never
                        // overwrite it — the next sweep pushes it
                        // and HQ resolves by version.
                        report.skipped_dirty += 1;
                    }
                    Some(state) => {
                        // Clean local row: HQ wins only when
                        // strictly newer.
                        let local_version =
                            snapshot_version(&state.payload).unwrap_or(state.created_at);
                        let hq_newer = match snapshot.version {
                            Some(v) => v > local_version,
                            None => false,
                        };
                        if hq_newer {
                            apply_snapshot(pool, snapshot).await?;
                            report.applied += 1;
                            record_pull_baseline(pool, store_id, snapshot, &mut baseline).await?;
                        } else {
                            // Genuine conflict (same id, different
                            // content, HQ not newer): re-assert
                            // the clean local row with a fresh
                            // version so the next push resolves it
                            // at HQ (newest-wins) and the divergence
                            // converges instead of persisting.
                            let mut entry = OutboxEntry::new(
                                store_id,
                                snapshot.aggregate_type.as_str(),
                                snapshot.aggregate_id,
                                local,
                            );
                            entry.payload = with_version(entry.payload.clone(), entry.created_at);
                            Outbox::enqueue(pool, &entry).await?;
                            report.conflicts += 1;
                        }
                    }
                }
            }
        }
    }
    Ok(report)
}

/// Insert-or-replace one pulled snapshot row (already parsed and
/// org-checked by the caller). `merge_log` never lands here —
/// it applies through the merge engine.
async fn apply_snapshot(pool: &AnyPool, snapshot: &ReferenceSnapshot) -> Result<(), SyncError> {
    match snapshot.aggregate_type.as_str() {
        "customer" => {
            let Some(row) = parse_customer_snapshot(&snapshot.payload) else {
                return Ok(());
            };
            upsert_customer_exec(pool, &row).await
        }
        "product" => {
            let Some(row) = parse_product_snapshot(&snapshot.payload) else {
                return Ok(());
            };
            upsert_product_exec(pool, &row).await
        }
        _ => match generic_table(&snapshot.aggregate_type) {
            Some(spec) => upsert_generic_exec(pool, spec, &snapshot.payload).await,
            None => Ok(()),
        },
    }
}
