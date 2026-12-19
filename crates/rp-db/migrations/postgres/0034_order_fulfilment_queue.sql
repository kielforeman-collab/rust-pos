-- Order fulfilment queue — Wave 7 #21 (legacy
-- `FrmReportingDailyOrderFulFillment`).
--
-- * `transactions.required_by` is the calendar date (YYYY-MM-DD
--   text, both dialects) a will-call / delivery order is needed
--   by. NULL = no date promised (every pre-0034 row, and any
--   order taken without one); undated orders sort after dated
--   ones in the queue, never ahead of overdue work.
-- * `transactions.fulfilment_state` is `open` | `fulfilled`.
--   Default `open`: existing will-call / delivery / pickup
--   orders were never marked done, so they belong in the queue
--   until someone marks them. Take-now / counter sales are
--   excluded from the queue by `fulfillment_mode`, whatever
--   their state, and new take-now sales are stamped
--   `fulfilled` at checkout. Marking fulfilled only flips this
--   column (+ `fulfilled_at`); financial totals, status and AR
--   are untouched.
-- * `transactions.fulfilled_at` records when it was marked.
--
-- Same shape in migrations/{sqlite,postgres}/0034_*.sql.

ALTER TABLE transactions ADD COLUMN required_by TEXT;
ALTER TABLE transactions ADD COLUMN fulfilment_state TEXT NOT NULL DEFAULT 'open';
ALTER TABLE transactions ADD COLUMN fulfilled_at TEXT;

CREATE INDEX idx_transactions_fulfilment_queue
    ON transactions (store_id, fulfilment_state, required_by);
