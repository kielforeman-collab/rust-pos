-- Audit S2: single-use, scoped manager-override tokens.
-- Only the SHA-256 hash of the presented token is stored. A token is
-- bound to org (+ store when minted at an edge), approver, requesting
-- user/session and one action; consumed_at is set atomically in the
-- same transaction as the approved sale/layaway. Expiry is short
-- (5 minutes, enforced by rp-db) so a leaked token ages out fast.
CREATE TABLE manager_override_tokens (
    id                    TEXT PRIMARY KEY,
    org_id                TEXT NOT NULL,
    store_id              TEXT,
    approver_user_id      TEXT NOT NULL,
    requesting_user_id    TEXT NOT NULL,
    requesting_session_id TEXT,
    action                TEXT NOT NULL,
    reason_code           TEXT NOT NULL,
    token_hash            TEXT NOT NULL UNIQUE,
    created_at            TEXT NOT NULL,
    expires_at            TEXT NOT NULL,
    consumed_at           TEXT,
    consumed_entity_id    TEXT
);
CREATE INDEX idx_manager_override_tokens_hash
    ON manager_override_tokens(token_hash);
CREATE INDEX idx_manager_override_tokens_expiry
    ON manager_override_tokens(expires_at);
