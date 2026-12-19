-- Item prompts at the till — PostgreSQL HQ schema.
--
-- Wave 8 #28 (legacy `FrmMiscellaneousPromptGroups`): adding
-- a prompted item to the cart opens a till modal asking the
-- group's questions (e.g. colour/formula on tintable bases,
-- a note on special items). A `required` prompt blocks
-- checkout (and layaway) until answered; the answer is
-- persisted on the transaction line's existing
-- `prompts_json` column as an array of
-- `{prompt_id, group_id, group_name, text, required,
-- answer}` snapshots and displayed on the invoice/ticket.
-- Holds carry answers in the parked sale payload, so a
-- resumed hold does not re-prompt answered lines; quotes
-- store answers but may be recorded with required prompts
-- still open (a quote is not a completion).
--
-- * `prompt_groups` is org-scoped config: `name` unique per
--   org, `active = FALSE` retires the group (its prompts
--   stop firing; no delete, so line snapshots stay
--   readable).
-- * `item_prompts` are the definitions inside a group:
--   `text` is the question, `required` blocks completion,
--   `sort_order` orders the modal, `active = FALSE` retires
--   one prompt without retiring its group.
-- * `prompt_assignments` attach a group to exactly one
--   product (`product_id`) or one free-text product category
--   (`category`, matching `products.category` trimmed and
--   case-insensitively, like promotions). The CHECK mirrors
--   the edge validation. No FOREIGN KEYs, matching the edge
--   rule for reference data; the resolver ignores dangling /
--   other-org / retired rows.
--
-- Ids/dates/timestamps stay TEXT in both dialects. Same
-- shape as migrations/sqlite/0038_item_prompts.sql.

CREATE TABLE prompt_groups (
    id         TEXT PRIMARY KEY,
    org_id     TEXT NOT NULL,
    name       TEXT NOT NULL,
    active     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TEXT NOT NULL,
    UNIQUE (org_id, name)
);

CREATE INDEX idx_prompt_groups_org
    ON prompt_groups (org_id, active, name);

CREATE TABLE item_prompts (
    id         TEXT PRIMARY KEY,
    org_id     TEXT NOT NULL,
    group_id   TEXT NOT NULL,
    text       TEXT NOT NULL,
    required   BOOLEAN NOT NULL DEFAULT FALSE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    active     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TEXT NOT NULL
);

CREATE INDEX idx_item_prompts_group
    ON item_prompts (group_id, active, sort_order);

CREATE TABLE prompt_assignments (
    id         TEXT PRIMARY KEY,
    org_id     TEXT NOT NULL,
    group_id   TEXT NOT NULL,
    product_id TEXT,
    category   TEXT,
    created_at TEXT NOT NULL,
    CHECK ((product_id IS NULL) <> (category IS NULL))
);

CREATE INDEX idx_prompt_assignments_group
    ON prompt_assignments (group_id);

CREATE INDEX idx_prompt_assignments_product
    ON prompt_assignments (product_id);

CREATE INDEX idx_prompt_assignments_org
    ON prompt_assignments (org_id);
