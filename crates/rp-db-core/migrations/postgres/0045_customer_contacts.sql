-- Slice 17 contractor depth: multiple contacts per customer.
-- Primary customer email/phone stay on customers; these are
-- additional people (estimator, AP, site lead). No FKs, matching
-- reference-data rule; edge validates org ownership.
CREATE TABLE customer_contacts (
    id TEXT PRIMARY KEY,
    customer_id TEXT NOT NULL,
    name TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT '',
    email TEXT,
    phone TEXT,
    is_primary INTEGER NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_customer_contacts_customer ON customer_contacts(customer_id, is_primary, name);
