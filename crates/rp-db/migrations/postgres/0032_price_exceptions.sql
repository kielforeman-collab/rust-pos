-- Daily price exception report — PostgreSQL HQ schema.
--
-- Wave 5 #18: when a clerk manually discounts a line at the till
-- (per-line discount % folded into the entered unit price), the
-- sale records one `price_exceptions` row per discounted line, in
-- the same transaction as the sale, so a manager can review the
-- day's manual price edits: who (cashier), what (product), the
-- original / edited / final unit prices, the cost and the margin
-- left after the edit. Audit only — pricing math is unchanged;
-- matrix / promotion pricing may still move the final price below
-- the clerk's edited price, which is why both are stored.
--
-- * `cashier_id` is the sale's stamped cashier (session user, or
--   the open till's cashier); NULL when neither was known.
--   `cashier_name` is a display-name snapshot resolved at sale
--   time; NULL when the user row could not be resolved (the edge
--   must keep selling when user data has not synced). No FK to
--   `users`, matching `invoice_notes.author_user_id`.
-- * `original_unit_price` is the pre-discount list price the till
--   reported; `edited_unit_price` is the price after the clerk's
--   manual discount; `final_unit_price` is what pricing actually
--   charged. `discount_pct` is the manual discount percent the
--   till reported (10 = 10% off).
-- * `margin_amount` is per unit: `final_unit_price - unit_cost`.
--   `margin_pct` is `margin_amount / final_unit_price * 100`,
--   NULL when the final price is zero.
-- * Deleting the transaction cascades its exceptions away.
--
-- Money/ids/timestamps stay TEXT in both dialects. No f32/f64
-- anywhere. No credentials in this table.

CREATE TABLE price_exceptions (
    id                    TEXT PRIMARY KEY,
    org_id                TEXT NOT NULL,
    store_id              TEXT NOT NULL,
    transaction_id        TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    doc_number            TEXT NOT NULL,
    cashier_id            TEXT,
    cashier_name          TEXT,
    product_id            TEXT NOT NULL,
    sku                   TEXT NOT NULL,
    description           TEXT NOT NULL,
    qty                   TEXT NOT NULL,
    original_unit_price   TEXT NOT NULL,
    edited_unit_price     TEXT NOT NULL,
    final_unit_price      TEXT NOT NULL,
    unit_cost             TEXT NOT NULL,
    margin_amount         TEXT NOT NULL,
    margin_pct            TEXT,
    discount_pct          TEXT NOT NULL,
    created_at            TEXT NOT NULL
);

CREATE INDEX idx_price_exceptions_org_store_created
    ON price_exceptions (org_id, store_id, created_at);
CREATE INDEX idx_price_exceptions_transaction
    ON price_exceptions (transaction_id);
