-- Merge customers / merge inventory — PostgreSQL HQ schema.
--
-- Wave 9 #12 (legacy `FrmMergeCustomers` / `FrmMergeInventory`):
-- an Admin folds a duplicate customer or product into a survivor
-- in one transaction (`rp_db::merge`). Every referencing row is
-- repointed to the survivor; the duplicate row itself is kept
-- (soft-deleted) with `merged_into` pointing at the survivor and
-- `merged_at` stamping when, so historical ids still resolve and
-- the till can reject the duplicate by name. Products also get
-- `is_active = FALSE`; customers get charge/portal disabled.
--
-- `merge_log` is the durable record of each merge: kind,
-- survivor, duplicate, actor and the exact per-table moved
-- counts as JSON. The same transaction also appends an
-- `audit_logs` row (`customer_merge` / `product_merge`, Wave 6
-- #22) — the log is the merge-specific record, the audit trail
-- is who did what.
--
-- Historical payloads are NOT rewritten: `audit_logs` entity ids
-- and before/after JSON, and `sync_outbox` / `sync_applied_entries`
-- / `sync_conflicts` payloads, stay exactly as recorded (they are
-- history). Live `pos_holds` payloads ARE rewritten to the
-- survivor in the merge transaction — a parked cart must transact
-- against the survivor, never the merged-away duplicate.
--
-- Ids/timestamps stay TEXT in both dialects. Same shape as
-- migrations/sqlite/0040_merge_customers_inventory.sql.

ALTER TABLE customers ADD COLUMN merged_into TEXT REFERENCES customers(id);
ALTER TABLE customers ADD COLUMN merged_at TEXT;

ALTER TABLE products ADD COLUMN merged_into TEXT REFERENCES products(id);
ALTER TABLE products ADD COLUMN merged_at TEXT;

CREATE INDEX idx_customers_merged_into ON customers (merged_into);
CREATE INDEX idx_products_merged_into ON products (merged_into);

CREATE TABLE merge_log (
    id            TEXT PRIMARY KEY,
    org_id        TEXT NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('customer', 'product')),
    survivor_id   TEXT NOT NULL,
    duplicate_id  TEXT NOT NULL,
    actor_user_id TEXT NOT NULL,
    counts_json   TEXT NOT NULL,
    created_at    TEXT NOT NULL
);

CREATE INDEX idx_merge_log_org_created
    ON merge_log (org_id, created_at);

CREATE INDEX idx_merge_log_duplicate
    ON merge_log (duplicate_id);
