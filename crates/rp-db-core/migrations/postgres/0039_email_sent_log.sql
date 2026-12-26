-- In-app email sent log — PostgreSQL HQ schema.
--
-- Wave 8 #19 (legacy `FrmEmailDialog`): composing an email
-- from the invoice / customer screens queues one row here;
-- the sender (`rp-mail`, via the edge endpoint and the
-- `send-queued-mail` job) moves it to `sent` only after the
-- SMTP transport accepts it, or `failed` with the real
-- reason. With no SMTP configured the row stays `queued`
-- (with a note in `error`) — never a fake `sent`.
--
-- * `attachment_type` records what the compose dialog said
--   the email carries: `invoice`, `statement` or `none`.
--   `attachment_ref` is the invoice doc number or the
--   statement period (`YYYY-MM`). A statement PDF is
--   rendered and attached at send time (existing Typst
--   infra) and `attachment_file_name` then names it; there
--   is no invoice PDF renderer, so an invoice email carries
--   the invoice details in its body and no file — the UI
--   and plan label that limit.
-- * `attempts` / `last_attempt_at` count real send tries;
--   `sent_at` is set only on a transport-accepted send.
-- * No FOREIGN KEYs, matching the edge rule for reference
--   data; the edge validates customer / transaction org
--   ownership before queueing.
--
-- Ids/timestamps stay TEXT in both dialects. Same shape as
-- migrations/sqlite/0039_email_sent_log.sql.

CREATE TABLE email_sent_log (
    id                   TEXT PRIMARY KEY,
    org_id               TEXT NOT NULL,
    store_id             TEXT,
    customer_id          TEXT,
    transaction_id       TEXT,
    recipient            TEXT NOT NULL,
    subject              TEXT NOT NULL,
    body                 TEXT NOT NULL,
    attachment_type      TEXT NOT NULL DEFAULT 'none'
        CHECK (attachment_type IN ('invoice', 'statement', 'none')),
    attachment_ref       TEXT,
    attachment_file_name TEXT,
    status               TEXT NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued', 'sent', 'failed')),
    error                TEXT,
    attempts             INTEGER NOT NULL DEFAULT 0,
    queued_by            TEXT,
    created_at           TEXT NOT NULL,
    last_attempt_at      TEXT,
    sent_at              TEXT
);

CREATE INDEX idx_email_sent_log_org_status
    ON email_sent_log (org_id, status, created_at);

CREATE INDEX idx_email_sent_log_customer
    ON email_sent_log (customer_id, created_at);

CREATE INDEX idx_email_sent_log_transaction
    ON email_sent_log (transaction_id, created_at);
