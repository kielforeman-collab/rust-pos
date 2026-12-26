-- Tax-exempt groups — PostgreSQL HQ schema.
--
-- Wave 8 #23 (legacy `FrmMiscellaneousTaxExemptGroups`):
-- customers sharing one exemption certificate (a band, school
-- district, contractor group, ...) join a group instead of each
-- carrying a copy of the cert.
--
-- * `tax_exempt_groups` is org-scoped config: `name` unique per
--   org, `cert_number` the group's certificate, `expires_on`
--   its expiry date (NULL = does not expire), `active = FALSE`
--   retires the group (members stop being exempt; there is no
--   delete, so membership history stays readable).
-- * Membership is `customers.tax_exempt_group_id`: one group
--   per customer (NULL = no group). No FOREIGN KEY, matching
--   the edge rule for reference data — a customer synced before
--   its group row must not fail ingest; the resolver treats a
--   dangling / other-org / retired group as not exempt.
-- * Effective exemption (rp-db `tax_exempt_groups`): a
--   customer's own non-blank `tax_exempt_cert` (with its own
--   `tax_exempt_expires`, NULL = no expiry) overrides the
--   group as a pair; with no own cert the customer inherits
--   the group's cert + expiry. Expired either way = taxed.
--
-- Ids/dates/timestamps stay TEXT in both dialects. Same shape
-- as migrations/sqlite/0036_tax_exempt_groups.sql.

CREATE TABLE tax_exempt_groups (
    id          TEXT PRIMARY KEY,
    org_id      TEXT NOT NULL,
    name        TEXT NOT NULL,
    cert_number TEXT NOT NULL,
    expires_on  TEXT,
    active      BOOLEAN NOT NULL DEFAULT TRUE,
    created_at  TEXT NOT NULL,
    UNIQUE (org_id, name)
);

CREATE INDEX idx_tax_exempt_groups_org
    ON tax_exempt_groups (org_id, active, name);

ALTER TABLE customers ADD COLUMN tax_exempt_group_id TEXT;

CREATE INDEX idx_customers_tax_exempt_group
    ON customers (tax_exempt_group_id);
