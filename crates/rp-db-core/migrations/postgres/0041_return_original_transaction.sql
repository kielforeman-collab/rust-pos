-- Return -> original sale link — PostgreSQL HQ schema.
--
-- Money-correctness fix: a return previously stored no link to
-- the sale it reversed, so the same sale could be returned
-- repeatedly (each event checked only against the original
-- line quantity, and each card refund capped only per event).
-- `transactions.original_transaction_id` is set only on
-- `doc_type = 'return'` rows (NULL on sales and on returns
-- recorded before this migration); the return path nets prior
-- returns against it so cumulative returned quantity per
-- original line and cumulative card refunds per original
-- payment can never exceed what was sold / paid.
--
-- No FOREIGN KEY, matching the return-reason-code rule
-- (migration `0033`): a return synced to HQ before its
-- original sale row must not fail ingest. The edge validates
-- the original is a completed sale before any refund.
--
-- Ids stay TEXT in both dialects. Same shape as
-- migrations/sqlite/0041_return_original_transaction.sql.

ALTER TABLE transactions ADD COLUMN original_transaction_id TEXT;

CREATE INDEX idx_transactions_original_transaction
    ON transactions (original_transaction_id);
