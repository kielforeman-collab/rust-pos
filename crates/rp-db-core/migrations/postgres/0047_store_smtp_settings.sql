-- decor-pos per-store SMTP settings — PostgreSQL HQ schema.
--
-- Slice 26: persistent, org/store-scoped SMTP configuration editable
-- from the Admin surface instead of hand-editing RP_SMTP_* on the
-- counter PC.
--
-- * host — bare SMTP hostname or IP (no scheme, port, path or
--   whitespace). NULL = SMTP not configured here; RP_SMTP_* from the
--   environment still governs when no saved row is present.
-- * port — TCP port 1..65535 (defaults by TLS mode when saved:
--   25 off / 587 starttls / 465 tls).
-- * tls — `off` | `starttls` | `tls`.
-- * username — optional SMTP auth username; paired with password.
-- * password — WRITE-ONLY SMTP credential for auth. It is stored so
--   the existing send path can authenticate, but it is NEVER returned
--   by GET/update responses, never written to audit rows and never
--   logged. Blank/absent on update keeps the existing credential.
--   All fake values in tests only — no real credentials live here.
-- * from_address — validated envelope sender email address.
--
-- Saving a row does NOT send any queued mail and never marks an
-- email_log row sent; only the existing send path does that after
-- the transport accepts a message.
-- No binary floats anywhere. No PAN/CVV columns.

CREATE TABLE store_smtp_settings (
    store_id      TEXT PRIMARY KEY REFERENCES stores(id),
    org_id        TEXT NOT NULL,
    host          TEXT,
    port          INTEGER,
    tls           TEXT NOT NULL DEFAULT 'starttls',
    username      TEXT,
    password      TEXT,
    from_address  TEXT
);
