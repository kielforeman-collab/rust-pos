//! The HQ side of delta sync: the [`HqSink`] trait and [`MemoryHq`].
//!
//! A sink applies a [`DeltaBatch`](crate::outbox::DeltaBatch) and
//! reports how many entries were new vs. replays. Replay safety is a
//! contract on the trait, not an implementation detail: the sink must
//! record applied entry ids and list every resolved id in
//! [`ApplyReport::applied_ids`]; a replayed batch must change nothing.
//! A conflicting transaction entry is skipped, not applied, and the
//! rest of the batch still applies — one poisoned entry never blocks
//! a store's sync (see [`crate::resolve::RESOLUTION_RULES`]).
//! [`crate::resolve::check_transaction_conflict`] is the rule a sink
//! applies when a transaction id arrives twice with different content.
//!
//! [`MemoryHq`] is the in-memory HQ used by tests and by the edge
//! daemon's local sync endpoint. It is deliberately public (not
//! `#[cfg(test)]`): the Phase 1 exit test and `pos-desktop` sync
//! against it. A PostgreSQL HQ sink replaces it in a later phase.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::SyncError;
use crate::outbox::{DeltaBatch, OutboxEntry};
use crate::reference::{
    REFERENCE_TYPES, ReferenceSnapshot, ReferenceSource, parse_merge_log_snapshot,
    snapshot_version, valid_reference_payload,
};
use crate::resolve;

/// Outcome of applying one batch.
///
/// `applied_ids` lists every entry id the sink resolved in this call
/// (newly applied **and** duplicates) — it is the sink's receipt. A
/// caller must mark **only** those ids synced: an entry absent from
/// `applied_ids` was not applied (e.g. skipped as a conflict) and
/// must stay pending, never be marked synced. This is what makes a
/// partially-applied batch safe: a sink that applies a subset and
/// reports it honestly can never lose the remainder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    /// Entries applied for the first time.
    pub applied: usize,
    /// Entries already applied (replays — no state changed).
    pub duplicates: usize,
    /// Entries skipped because they conflicted with already-stored
    /// content (same aggregate id, different payload). Skipped
    /// entries are recorded by the sink (see [`MemoryHq::conflicts`])
    /// and are NOT in `applied_ids`: they stay pending at the edge
    /// so an operator can resolve them — a correction is a new
    /// reversing/adjusting transaction, never an edit in place.
    pub conflicts: usize,
    /// Entry ids resolved by this call (applied + duplicates).
    pub applied_ids: Vec<Uuid>,
    /// Entry ids skipped as conflicts (same aggregate id, different
    /// content). The edge quarantines these ids into its dead-letter
    /// queue (F8) instead of retrying them forever, while HQ preserves
    /// the stored row and logs the conflict in `sync_conflicts`.
    #[serde(default)]
    pub conflict_ids: Vec<Uuid>,
}

impl ApplyReport {
    pub fn empty() -> Self {
        Self {
            applied: 0,
            duplicates: 0,
            conflicts: 0,
            applied_ids: Vec::new(),
            conflict_ids: Vec::new(),
        }
    }
}

/// HQ endpoint for delta batches.
///
/// The task asks for native `async fn` in the trait *and* `&dyn
/// HqSink` — but a literal `async fn` in a trait is not
/// dyn-compatible in Rust 1.99 (E0038), and neither is the
/// `-> impl Future` desugaring. So the trait uses the equivalent
/// native boxed-future form below: no `async_trait` macro, callers
/// still write `sink.apply_batch(&batch).await`, and implementors
/// wrap their async block in `Box::pin` (see [`MemoryHq`]).
pub trait HqSink: Send + Sync {
    fn apply_batch<'a>(
        &'a self,
        batch: &'a DeltaBatch,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<ApplyReport, SyncError>> + Send + 'a>,
    >;
}

/// In-memory HQ: records applied entry ids, inventory ledger deltas
/// (`product_id -> on-hand delta`), AR ledger entries
/// (`customer_id -> balance`) and transactions by id.
///
/// Payload conventions are those documented in [`crate::outbox`]:
/// `inventory_ledger` entries carry `product_id` + `delta_on_hand`,
/// `ar_ledger` entries carry `customer_id` + `amount`, `transaction`
/// entries carry the transaction JSON (keyed by `aggregate_id`).
#[derive(Debug, Default)]
pub struct MemoryHq {
    inner: Mutex<MemoryHqInner>,
}

#[derive(Debug, Default)]
struct MemoryHqInner {
    applied_entry_ids: HashSet<Uuid>,
    inventory: HashMap<Uuid, Decimal>,
    ar: HashMap<Uuid, Decimal>,
    transactions: HashMap<Uuid, serde_json::Value>,
    conflicts: Vec<String>,
    /// Reference rows by id: `(version, full-row payload)`.
    /// Newest version wins (rule 3); the loser is kept in
    /// `reference_audit`, never silently overwritten.
    customers: HashMap<Uuid, (DateTime<Utc>, serde_json::Value)>,
    products: HashMap<Uuid, (DateTime<Utc>, serde_json::Value)>,
    /// Generic reference rows by aggregate type, then id:
    /// `(version, full-row payload)` — tax-exempt groups,
    /// discount cards, prompt groups/prompts/assignments
    /// (tombstones included), email sent log, merge_log.
    /// Same newest-wins + loser-audit rule as customers.
    generic: HashMap<String, HashMap<Uuid, (DateTime<Utc>, serde_json::Value)>>,
    /// Loser audit for reference resolutions (what was superseded
    /// and by which version) — the in-memory counterpart of HQ's
    /// `sync_conflicts` rows.
    reference_audit: Vec<String>,
}

impl MemoryHq {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of distinct entry ids applied so far.
    pub fn applied_count(&self) -> usize {
        self.inner
            .lock()
            .expect("memory hq lock")
            .applied_entry_ids
            .len()
    }

    /// On-hand delta for a product (sum of all applied inventory
    /// deltas for it; zero when nothing was applied).
    pub fn inventory_on_hand(&self, product_id: Uuid) -> Decimal {
        self.inner
            .lock()
            .expect("memory hq lock")
            .inventory
            .get(&product_id)
            .copied()
            .unwrap_or(Decimal::ZERO)
    }

    /// AR balance for a customer (sum of all applied AR entries).
    pub fn ar_balance(&self, customer_id: Uuid) -> Decimal {
        self.inner
            .lock()
            .expect("memory hq lock")
            .ar
            .get(&customer_id)
            .copied()
            .unwrap_or(Decimal::ZERO)
    }

    /// The stored transaction payload for an id, if applied.
    pub fn transaction(&self, id: Uuid) -> Option<serde_json::Value> {
        self.inner
            .lock()
            .expect("memory hq lock")
            .transactions
            .get(&id)
            .cloned()
    }

    /// Conflict descriptions recorded when a conflicting re-send was
    /// rejected (see [`resolve::RESOLUTION_RULES`]).
    pub fn conflicts(&self) -> Vec<String> {
        self.inner.lock().expect("memory hq lock").conflicts.clone()
    }

    /// The stored reference snapshot for a customer id, if applied
    /// (`(version, payload)`), for pull tests and the local sync
    /// endpoint.
    pub fn reference_customer(&self, id: Uuid) -> Option<(DateTime<Utc>, serde_json::Value)> {
        self.inner
            .lock()
            .expect("memory hq lock")
            .customers
            .get(&id)
            .cloned()
    }

    /// The stored reference snapshot for a product id, if applied.
    pub fn reference_product(&self, id: Uuid) -> Option<(DateTime<Utc>, serde_json::Value)> {
        self.inner
            .lock()
            .expect("memory hq lock")
            .products
            .get(&id)
            .cloned()
    }

    /// The stored generic reference snapshot for one aggregate
    /// type + id, if applied (`(version, payload)`).
    pub fn reference_generic(
        &self,
        aggregate_type: &str,
        id: Uuid,
    ) -> Option<(DateTime<Utc>, serde_json::Value)> {
        self.inner
            .lock()
            .expect("memory hq lock")
            .generic
            .get(aggregate_type)
            .and_then(|map| map.get(&id))
            .cloned()
    }

    /// Loser audit for reference resolutions (rule 3): what was
    /// superseded, and by which version. Never empty when a
    /// same-id/different-content reference entry lost.
    pub fn reference_audit(&self) -> Vec<String> {
        self.inner
            .lock()
            .expect("memory hq lock")
            .reference_audit
            .clone()
    }
}

fn payload_uuid(payload: &serde_json::Value, key: &str) -> Option<Uuid> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
}

fn payload_decimal(payload: &serde_json::Value, key: &str) -> Option<Decimal> {
    match payload.get(key) {
        Some(serde_json::Value::String(s)) => Decimal::from_str(s).ok(),
        Some(serde_json::Value::Number(n)) => Decimal::from_str(&n.to_string()).ok(),
        _ => None,
    }
}

/// Known merge mapping for one kind (`duplicate -> survivor`)
/// from stored `merge_log` payloads and stamped
/// customer/product snapshots.
fn known_merges(inner: &MemoryHqInner, kind: &str) -> HashMap<Uuid, Uuid> {
    let mut map = HashMap::new();
    if let Some(logs) = inner.generic.get("merge_log") {
        for (_, payload) in logs.values() {
            if payload.get("kind").and_then(|v| v.as_str()) == Some(kind)
                && let (Some(duplicate), Some(survivor)) = (
                    payload_uuid(payload, "duplicate_id"),
                    payload_uuid(payload, "survivor_id"),
                )
            {
                map.insert(duplicate, survivor);
            }
        }
    }
    let rows = if kind == "customer" {
        &inner.customers
    } else {
        &inner.products
    };
    for (id, (_, payload)) in rows {
        if let Some(survivor) = payload_uuid(payload, "merged_into") {
            map.entry(*id).or_insert(survivor);
        }
    }
    map
}

/// Follow the known `merged_into` chain for `id` to the final
/// survivor (itself when live/unknown; a cycle stops at the
/// last unvisited id).
fn resolve_known(inner: &MemoryHqInner, kind: &str, id: Uuid) -> Uuid {
    let map = known_merges(inner, kind);
    let mut current = id;
    let mut visited = HashSet::new();
    while let Some(next) = map.get(&current) {
        if !visited.insert(current) {
            break;
        }
        current = *next;
    }
    current
}

/// Rule 4, in-memory edition: rewrite a transaction payload's
/// merged-away customer / product line ids to their survivors.
/// Returns the repoint notes for the audit list.
fn repoint_transaction_payload(
    inner: &MemoryHqInner,
    payload: &mut serde_json::Value,
) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(customer_id) = payload_uuid(payload, "customer_id") {
        let survivor = resolve_known(inner, "customer", customer_id);
        if survivor != customer_id {
            payload["customer_id"] = serde_json::Value::String(survivor.to_string());
            notes.push(format!("customer {customer_id} -> {survivor}"));
        }
    }
    if let Some(lines) = payload.get_mut("lines").and_then(|v| v.as_array_mut()) {
        for line in lines.iter_mut() {
            if let Some(product_id) = payload_uuid(line, "product_id") {
                let survivor = resolve_known(inner, "product", product_id);
                if survivor != product_id {
                    line["product_id"] = serde_json::Value::String(survivor.to_string());
                    notes.push(format!("product {product_id} -> {survivor}"));
                }
            }
        }
    }
    notes
}

/// Apply a `merge_log` entry in memory: record the log row,
/// stamp the duplicate snapshot (when held), move ledger
/// balances and rewrite stored transactions to the effective
/// survivor. Unlike the DB HQ, a survivor/duplicate snapshot
/// missing from memory is not a conflict — there are no rows
/// to repoint here, the log itself is the record, and the
/// receiving edge enforces missing-row conflicts on pull. A
/// duplicate already known merged into a *different* survivor
/// is a conflict: recorded, not applied, never overwritten
/// (the DB HQ handling).
fn apply_merge_log_entry(inner: &mut MemoryHqInner, entry: &OutboxEntry, report: &mut ApplyReport) {
    let Some(remote) = parse_merge_log_snapshot(&entry.payload) else {
        inner.applied_entry_ids.insert(entry.id);
        report.applied += 1;
        report.applied_ids.push(entry.id);
        return;
    };
    let kind = remote.kind.as_str();
    let known = known_merges(inner, kind);
    let same_log_different_merge = inner
        .generic
        .get("merge_log")
        .and_then(|map| map.get(&remote.id))
        .is_some_and(|(_, payload)| {
            parse_merge_log_snapshot(payload).is_some_and(|stored| {
                stored.org_id != remote.org_id
                    || stored.kind != remote.kind
                    || stored.survivor_id != remote.survivor_id
                    || stored.duplicate_id != remote.duplicate_id
            })
        });
    if same_log_different_merge
        || known
            .get(&remote.duplicate_id)
            .is_some_and(|into| *into != remote.survivor_id)
    {
        let msg = format!(
            "merge_log {} duplicate {} {} already merged into a different survivor; never overwritten",
            remote.id, kind, remote.duplicate_id
        );
        if !inner.conflicts.contains(&msg) {
            inner.conflicts.push(msg);
        }
        report.conflicts += 1;
        report.conflict_ids.push(entry.id);
        return;
    }
    let version = snapshot_version(&entry.payload).unwrap_or(entry.created_at);
    inner
        .generic
        .entry("merge_log".to_string())
        .or_default()
        .entry(remote.id)
        .or_insert((version, entry.payload.clone()));
    // Effective survivor: end of the recorded survivor's own
    // chain (the new log is in the map, so resolve from the
    // duplicate and from the survivor agree).
    let effective = resolve_known(inner, kind, remote.survivor_id);
    // Stamp the duplicate snapshot when held.
    let rows = if kind == "customer" {
        &mut inner.customers
    } else {
        &mut inner.products
    };
    if let Some((_, payload)) = rows.get_mut(&remote.duplicate_id) {
        payload["merged_into"] = serde_json::Value::String(remote.survivor_id.to_string());
        payload["merged_at"] = serde_json::Value::String(remote.created_at.to_rfc3339());
        if kind == "customer" {
            payload["charge_enabled"] = serde_json::Value::Bool(false);
            payload["portal_enabled"] = serde_json::Value::Bool(false);
        } else {
            payload["is_active"] = serde_json::Value::Bool(false);
        }
    }
    // Move ledger balances duplicate -> effective survivor.
    let balances = if kind == "customer" {
        &mut inner.ar
    } else {
        &mut inner.inventory
    };
    if effective != remote.duplicate_id
        && let Some(balance) = balances.remove(&remote.duplicate_id)
    {
        *balances.entry(effective).or_default() += balance;
    }
    // Rewrite stored transactions naming the duplicate.
    for payload in inner.transactions.values_mut() {
        if kind == "customer" && payload_uuid(payload, "customer_id") == Some(remote.duplicate_id) {
            payload["customer_id"] = serde_json::Value::String(effective.to_string());
        }
        if kind == "product"
            && let Some(lines) = payload.get_mut("lines").and_then(|v| v.as_array_mut())
        {
            for line in lines.iter_mut() {
                if payload_uuid(line, "product_id") == Some(remote.duplicate_id) {
                    line["product_id"] = serde_json::Value::String(effective.to_string());
                }
            }
        }
    }
    inner.reference_audit.push(format!(
        "merge_log {} applied: {} {} -> {} (effective survivor {})",
        remote.id, kind, remote.duplicate_id, remote.survivor_id, effective
    ));
    inner.applied_entry_ids.insert(entry.id);
    report.applied += 1;
    report.applied_ids.push(entry.id);
}

/// Rule 3, in-memory edition: apply one reference entry
/// (customer, product, or a generic table row). The entry is
/// always resolved (marked applied and counted) — the
/// resolution is deterministic, so unlike a conflicting
/// transaction it never stays pending — but the losing
/// version is always recorded in `reference_audit` first. The
/// caller (`apply_batch_inner`) `continue`s after this call, so
/// this function owns the applied-marking. An unparseable payload
/// is recorded applied and skipped (the `MemoryHq` convention for
/// unparseable transaction payloads). `merge_log` entries go
/// through [`apply_merge_log_entry`].
fn apply_reference_entry(inner: &mut MemoryHqInner, entry: &OutboxEntry, report: &mut ApplyReport) {
    if entry.aggregate_type == "merge_log"
        && valid_reference_payload(&entry.aggregate_type, &entry.payload, entry.aggregate_id)
    {
        apply_merge_log_entry(inner, entry, report);
        return;
    }
    let valid = valid_reference_payload(&entry.aggregate_type, &entry.payload, entry.aggregate_id);
    let version = snapshot_version(&entry.payload).unwrap_or(entry.created_at);
    if valid {
        let stored = match entry.aggregate_type.as_str() {
            "customer" => inner.customers.get(&entry.aggregate_id).cloned(),
            "product" => inner.products.get(&entry.aggregate_id).cloned(),
            _ => inner
                .generic
                .get(&entry.aggregate_type)
                .and_then(|map| map.get(&entry.aggregate_id))
                .cloned(),
        };
        let winner = match &stored {
            None => true,
            Some((stored_version, stored_payload)) => {
                if version < *stored_version {
                    inner.reference_audit.push(format!(
                        "{} {} version {} superseded by newer stored version {}",
                        entry.aggregate_type,
                        entry.aggregate_id,
                        version.to_rfc3339(),
                        stored_version.to_rfc3339()
                    ));
                    false
                } else {
                    if stored_payload != &entry.payload {
                        inner.reference_audit.push(format!(
                            "{} {} version {} superseded by newer version {}",
                            entry.aggregate_type,
                            entry.aggregate_id,
                            stored_version.to_rfc3339(),
                            version.to_rfc3339()
                        ));
                    }
                    true
                }
            }
        };
        if winner {
            match entry.aggregate_type.as_str() {
                "customer" => {
                    inner
                        .customers
                        .insert(entry.aggregate_id, (version, entry.payload.clone()));
                }
                "product" => {
                    inner
                        .products
                        .insert(entry.aggregate_id, (version, entry.payload.clone()));
                }
                _ => {
                    inner
                        .generic
                        .entry(entry.aggregate_type.clone())
                        .or_default()
                        .insert(entry.aggregate_id, (version, entry.payload.clone()));
                }
            }
        }
    }
    inner.applied_entry_ids.insert(entry.id);
    report.applied += 1;
    report.applied_ids.push(entry.id);
}

impl ReferenceSource for MemoryHq {
    fn list_reference<'a>(
        &'a self,
        aggregate_type: &'a str,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Vec<ReferenceSnapshot>, SyncError>> + Send + 'a,
        >,
    > {
        let aggregate_type = aggregate_type.to_string();
        Box::pin(async move {
            if !REFERENCE_TYPES.contains(&aggregate_type.as_str()) {
                return Err(SyncError::InvalidPayload(format!(
                    "unknown reference type {aggregate_type:?} (expected one of {})",
                    REFERENCE_TYPES.join(", ")
                )));
            }
            let inner = self.inner.lock().expect("memory hq lock");
            let empty = HashMap::new();
            let map = match aggregate_type.as_str() {
                "customer" => &inner.customers,
                "product" => &inner.products,
                _ => inner.generic.get(&aggregate_type).unwrap_or(&empty),
            };
            let mut snapshots: Vec<ReferenceSnapshot> = map
                .iter()
                .map(|(id, (version, payload))| ReferenceSnapshot {
                    aggregate_type: aggregate_type.clone(),
                    aggregate_id: *id,
                    version: Some(*version),
                    payload: payload.clone(),
                })
                .collect();
            snapshots.sort_by_key(|s| s.aggregate_id);
            Ok(snapshots)
        })
    }
}

impl HqSink for MemoryHq {
    fn apply_batch<'a>(
        &'a self,
        batch: &'a DeltaBatch,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<ApplyReport, SyncError>> + Send + 'a>,
    > {
        Box::pin(async move { self.apply_batch_inner(batch).await })
    }
}

impl MemoryHq {
    async fn apply_batch_inner(&self, batch: &DeltaBatch) -> Result<ApplyReport, SyncError> {
        let mut inner = self.inner.lock().expect("memory hq lock");
        let mut report = ApplyReport::empty();
        // merge_log entries apply after everything else in the
        // batch (same rule as the DB HQ): the snapshots a merge
        // names land before the merge stamps/repoints them.
        let mut ordered: Vec<&OutboxEntry> = batch.entries.iter().collect();
        ordered.sort_by_key(|entry| entry.aggregate_type == "merge_log");
        for entry in ordered {
            if inner.applied_entry_ids.contains(&entry.id) {
                report.duplicates += 1;
                report.applied_ids.push(entry.id);
                continue;
            }
            // Rule 4 (resolve.rs): a late transaction against a
            // merged-away customer/product repoints to the
            // survivor before the rule-2 comparison, so a re-send
            // of the original payload is the same transaction,
            // not a conflict. Totals are untouched.
            let mut tx_payload = entry.payload.clone();
            let mut tx_repoint_notes = Vec::new();
            if entry.aggregate_type == "transaction" {
                tx_repoint_notes = repoint_transaction_payload(&inner, &mut tx_payload);
            }
            // Rule 2 (resolve.rs): a transaction re-send with the same
            // id but different content is a conflict. The entry is
            // SKIPPED — recorded, never overwriting — and the rest of
            // the batch still applies, so one poisoned entry can never
            // block a whole store's sync. The skipped entry is not in
            // `applied_ids`, so the edge leaves it pending.
            if entry.aggregate_type == "transaction"
                && let Some(existing) = inner.transactions.get(&entry.aggregate_id)
                && resolve::check_transaction_conflict(existing, &tx_payload).is_err()
            {
                let msg = format!(
                    "transaction {} re-sent with different content",
                    entry.aggregate_id
                );
                if !inner.conflicts.contains(&msg) {
                    inner.conflicts.push(msg);
                }
                report.conflicts += 1;
                report.conflict_ids.push(entry.id);
                continue;
            }
            match entry.aggregate_type.as_str() {
                "inventory_ledger" => {
                    if let (Some(product_id), Some(delta)) = (
                        payload_uuid(&entry.payload, "product_id"),
                        payload_decimal(&entry.payload, "delta_on_hand"),
                    ) {
                        // Rule 4: late delta against a
                        // merged-away product lands on the
                        // survivor, amount unchanged.
                        let survivor = resolve_known(&inner, "product", product_id);
                        if survivor != product_id {
                            inner.reference_audit.push(format!(
                                "merge repointed late inventory_ledger {} product {product_id} -> {survivor}; entry applied, totals unchanged",
                                entry.id
                            ));
                        }
                        *inner.inventory.entry(survivor).or_default() += delta;
                    }
                }
                "ar_ledger" => {
                    if let (Some(customer_id), Some(amount)) = (
                        payload_uuid(&entry.payload, "customer_id"),
                        payload_decimal(&entry.payload, "amount"),
                    ) {
                        let survivor = resolve_known(&inner, "customer", customer_id);
                        if survivor != customer_id {
                            inner.reference_audit.push(format!(
                                "merge repointed late ar_ledger {} customer {customer_id} -> {survivor}; entry applied, totals unchanged",
                                entry.id
                            ));
                        }
                        *inner.ar.entry(survivor).or_default() += amount;
                    }
                }
                "transaction" => {
                    if !tx_repoint_notes.is_empty()
                        && !inner.transactions.contains_key(&entry.aggregate_id)
                    {
                        inner.reference_audit.push(format!(
                            "merge repointed late transaction {}: {}; entry applied, totals unchanged",
                            entry.aggregate_id,
                            tx_repoint_notes.join(", ")
                        ));
                    }
                    inner.transactions.insert(entry.aggregate_id, tx_payload);
                }
                // Rule 3 (resolve.rs): reference rows resolve
                // newest-version-wins with the loser audited — never
                // silently overwritten, never quarantined (the
                // resolution is deterministic, so the entry still
                // counts applied). merge_log applies through the
                // in-memory merge path instead.
                aggregate_type if REFERENCE_TYPES.contains(&aggregate_type) => {
                    apply_reference_entry(&mut inner, entry, &mut report);
                    continue;
                }
                _ => {
                    // Unknown aggregate types are recorded as applied
                    // (so they are not retried forever) but otherwise
                    // ignored; a future HQ version may interpret them.
                }
            }
            inner.applied_entry_ids.insert(entry.id);
            report.applied += 1;
            report.applied_ids.push(entry.id);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outbox::OutboxEntry;

    fn batch(entries: Vec<OutboxEntry>, store_id: Uuid) -> DeltaBatch {
        DeltaBatch::new(store_id, entries)
    }

    fn tx_entry(store_id: Uuid, tx_id: Uuid, total: &str) -> OutboxEntry {
        OutboxEntry::new(
            store_id,
            "transaction",
            tx_id,
            serde_json::json!({"id": tx_id.to_string(), "grand_total": total}),
        )
    }

    #[tokio::test]
    async fn apply_then_replay_is_a_noop() {
        let hq = MemoryHq::new();
        let store_id = Uuid::now_v7();
        let product_id = Uuid::now_v7();
        let customer_id = Uuid::now_v7();
        let tx_id = Uuid::now_v7();

        let entries = vec![
            tx_entry(store_id, tx_id, "216.1088"),
            OutboxEntry::new(
                store_id,
                "inventory_ledger",
                Uuid::now_v7(),
                serde_json::json!({"product_id": product_id.to_string(), "delta_on_hand": "-2", "reason_type": "sale", "reference_id": tx_id.to_string()}),
            ),
            OutboxEntry::new(
                store_id,
                "ar_ledger",
                Uuid::now_v7(),
                serde_json::json!({"customer_id": customer_id.to_string(), "amount": "50.0000", "entry_type": "charge", "reference_id": tx_id.to_string()}),
            ),
        ];
        let report = hq
            .apply_batch(&batch(entries.clone(), store_id))
            .await
            .unwrap();
        assert_eq!(report.applied, 3);
        assert_eq!(report.duplicates, 0);
        assert_eq!(report.conflicts, 0);
        assert_eq!(report.applied_ids.len(), 3);
        assert_eq!(hq.applied_count(), 3);
        assert_eq!(hq.inventory_on_hand(product_id), Decimal::from(-2));
        assert_eq!(
            hq.ar_balance(customer_id),
            Decimal::from_str("50.0000").unwrap()
        );
        assert_eq!(hq.transaction(tx_id).unwrap()["grand_total"], "216.1088");

        // Replaying the identical batch changes nothing.
        let replay = hq.apply_batch(&batch(entries, store_id)).await.unwrap();
        assert_eq!(replay.applied, 0);
        assert_eq!(replay.duplicates, 3);
        assert_eq!(replay.conflicts, 0);
        assert_eq!(replay.applied_ids.len(), 3);
        assert_eq!(hq.inventory_on_hand(product_id), Decimal::from(-2));
        assert_eq!(
            hq.ar_balance(customer_id),
            Decimal::from_str("50.0000").unwrap()
        );
    }

    #[tokio::test]
    async fn conflicting_transaction_resend_is_skipped_not_applied() {
        let hq = MemoryHq::new();
        let store_id = Uuid::now_v7();
        let tx_id = Uuid::now_v7();
        hq.apply_batch(&batch(
            vec![tx_entry(store_id, tx_id, "100.0000")],
            store_id,
        ))
        .await
        .unwrap();

        // Same transaction id, different totals, batched with a good
        // inventory entry: the conflicting entry is skipped and
        // recorded, the good entry still applies, and the stored
        // transaction is never overwritten.
        let product_id = Uuid::now_v7();
        let bad = tx_entry(store_id, tx_id, "999.0000");
        let good = OutboxEntry::new(
            store_id,
            "inventory_ledger",
            Uuid::now_v7(),
            serde_json::json!({"product_id": product_id.to_string(), "delta_on_hand": "-2"}),
        );
        let report = hq
            .apply_batch(&batch(vec![bad.clone(), good.clone()], store_id))
            .await
            .unwrap();
        assert_eq!(report.applied, 1);
        assert_eq!(report.duplicates, 0);
        assert_eq!(report.conflicts, 1);
        assert_eq!(report.applied_ids, vec![good.id]);
        assert!(!report.applied_ids.contains(&bad.id));
        assert_eq!(hq.transaction(tx_id).unwrap()["grand_total"], "100.0000");
        assert_eq!(hq.conflicts().len(), 1);
        assert_eq!(hq.inventory_on_hand(product_id), Decimal::from(-2));
        // The skipped entry was not marked applied.
        assert_eq!(hq.applied_count(), 2);

        // Re-sending the same conflicting entry records no second
        // conflict (deduplicated) and still applies nothing.
        let report = hq.apply_batch(&batch(vec![bad], store_id)).await.unwrap();
        assert_eq!(report.applied, 0);
        assert_eq!(report.conflicts, 1);
        assert!(report.applied_ids.is_empty());
        assert_eq!(hq.conflicts().len(), 1);
        assert_eq!(hq.applied_count(), 2);
    }

    #[tokio::test]
    async fn ledger_deltas_accumulate_never_overwrite() {
        let hq = MemoryHq::new();
        let store_id = Uuid::now_v7();
        let product_id = Uuid::now_v7();
        let mk = |delta: &str| {
            OutboxEntry::new(
                store_id,
                "inventory_ledger",
                Uuid::now_v7(),
                serde_json::json!({"product_id": product_id.to_string(), "delta_on_hand": delta}),
            )
        };
        hq.apply_batch(&batch(vec![mk("-2"), mk("-3"), mk("1")], store_id))
            .await
            .unwrap();
        assert_eq!(hq.inventory_on_hand(product_id), Decimal::from(-4));
    }
}
