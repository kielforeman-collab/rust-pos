-- Return reason codes — PostgreSQL HQ schema.
--
-- Wave 7 #27: every return must pick a reason code
-- (`FrmMiscellaneousReturnCodeGroups` in the legacy app), and the
-- voided-orders / duplicate-invoice reports read the transaction
-- + audit tables this migration leaves otherwise untouched.
--
-- * `return_reason_codes` is org-scoped config: `code` is the
--   short stable key (`DAMAGED`, `WRONG_ITEM`, …), unique per org;
--   `name` is the till display label. `sort_order` orders the
--   pick list; `active = FALSE` retires a code — existing returns
--   keep pointing at it, new returns naming it are rejected.
--   There is no delete: history must stay readable.
-- * No seed rows here: the org id is not known at migration
--   time. `rp-db` seeds the generic defaults per org on first
--   use (`ensure_default_return_reason_codes`, only when the org
--   has no codes at all, so retiring every default sticks).
-- * `transactions.return_reason_code_id` is set only on
--   `doc_type = 'return'` rows (NULL on sales and on returns
--   recorded before this migration). No FOREIGN KEY, matching
--   the edge rule for reference data: a return synced to HQ
--   before its code row must not fail ingest. The return path
--   validates the code exists, belongs to the org, and is
--   active before any refund is issued.
--
-- Ids/timestamps stay TEXT in both dialects. No credentials in
-- these tables. Same shape as
-- migrations/sqlite/0033_return_reason_codes.sql.

CREATE TABLE return_reason_codes (
    id         TEXT PRIMARY KEY,
    org_id     TEXT NOT NULL,
    code       TEXT NOT NULL,
    name       TEXT NOT NULL,
    active     BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE (org_id, code)
);

CREATE INDEX idx_return_reason_codes_org
    ON return_reason_codes (org_id, active, sort_order);

ALTER TABLE transactions ADD COLUMN return_reason_code_id TEXT;

CREATE INDEX idx_transactions_return_reason
    ON transactions (return_reason_code_id);
