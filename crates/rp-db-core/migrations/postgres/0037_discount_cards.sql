-- Discount / loyalty cards — PostgreSQL HQ schema.
--
-- Wave 8 #15 (legacy `FrmMiscellaneousDiscountCard`): a card
-- scanned or typed at the till offers `discount_pct` percent
-- off each line's entered unit price. Pricing semantics live
-- in `rp-edge` `pricing::price_lines`: the final unit price
-- is `min(matrix/level price, promo candidate, card
-- candidate)`, so a card never stacks with a price level or
-- a promotion and never raises a price. A card discount is
-- non-manual: it never writes a Wave 5 #18 price-exception
-- row (only a clerk's manual discount does).
--
-- * `number` is the scanned/typed card number, unique per
--   org (the edge also rejects case-insensitive duplicates;
--   lookup is case-insensitive). `name` is an optional label
--   ("Contractor loyalty") shown with the number.
-- * `customer_id` optionally binds the card to one customer;
--   a bound card is rejected for any other customer (and for
--   walk-ins). NULL = anyone presenting the card may use it.
--   No FOREIGN KEY, matching the edge rule for reference
--   data.
-- * `active = FALSE` retires the card (no delete, so invoice
--   snapshots stay readable); `expires_on` NULL = does not
--   expire. Inactive / expired / unknown cards are rejected
--   at the till with a clear error, never silently ignored.
-- * The `transactions.discount_card_*` columns snapshot the
--   card that actually set at least one line's price, so the
--   invoice names it even after the card is edited or
--   retired. A card that beat no line (level/promo was
--   lower) stamps nothing.
--
-- Percent values are exact decimal strings; ids/dates/
-- timestamps stay TEXT in both dialects. Same shape as
-- migrations/sqlite/0037_discount_cards.sql.

CREATE TABLE discount_cards (
    id           TEXT PRIMARY KEY,
    org_id       TEXT NOT NULL,
    number       TEXT NOT NULL,
    name         TEXT,
    discount_pct TEXT NOT NULL,
    customer_id  TEXT,
    active       BOOLEAN NOT NULL DEFAULT TRUE,
    expires_on   TEXT,
    created_at   TEXT NOT NULL,
    UNIQUE (org_id, number)
);

CREATE INDEX idx_discount_cards_org
    ON discount_cards (org_id, active, number);

CREATE INDEX idx_discount_cards_customer
    ON discount_cards (customer_id);

ALTER TABLE transactions ADD COLUMN discount_card_id TEXT;
ALTER TABLE transactions ADD COLUMN discount_card_number TEXT;
ALTER TABLE transactions ADD COLUMN discount_card_name TEXT;
ALTER TABLE transactions ADD COLUMN discount_card_pct TEXT;
