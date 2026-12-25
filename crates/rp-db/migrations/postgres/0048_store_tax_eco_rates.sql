-- decor-pos per-store tax & eco-fee (EHF) rates — PostgreSQL HQ schema.
--
-- Slice 26: editable, org/store-scoped rates seeded lazily from the
-- shipped `rp_domain::tax` sample presets for the store's current
-- country/region. Existing seed/default values are preserved exactly;
-- nothing here invents official rates.
--
-- * store_tax_rates — one row per tax component (SALES / GST / PST /
--   QST / HST) of the store's jurisdiction. `rate` is an exact decimal
--   string fraction (e.g. `0.0725` = 7.25%) — never a float.
-- * store_eco_fee_rates — one row per container-volume band/category
--   (EHF / PaintCare). `fee` is an exact decimal string amount in the
--   jurisdiction's currency (USD for US rows, CAD for CA rows).
--
-- IMPORTANT / UNVERIFIED: the shipped preset rates — including the
-- BC EHF (eco handling fee) table — are sample values, NOT official
-- schedules. The API labels them UNVERIFIED; validate against official
-- schedules before filing or production use.
--
-- Rows are scoped by (org_id, store_id) and jurisdiction; unknown or
-- another org/store's id is a 404, never a cross-scope update.
-- No binary floats anywhere. No PAN/CVV columns.

CREATE TABLE store_tax_rates (
    id            TEXT PRIMARY KEY,
    org_id        TEXT NOT NULL,
    store_id      TEXT NOT NULL REFERENCES stores(id),
    country_code  TEXT NOT NULL,
    region_code   TEXT NOT NULL,
    kind          TEXT NOT NULL,
    rate          TEXT NOT NULL,
    UNIQUE (store_id, country_code, region_code, kind)
);

CREATE TABLE store_eco_fee_rates (
    id              TEXT PRIMARY KEY,
    org_id          TEXT NOT NULL,
    store_id        TEXT NOT NULL REFERENCES stores(id),
    country_code    TEXT NOT NULL,
    region_code     TEXT NOT NULL,
    category        TEXT NOT NULL,
    min_volume_ml   INTEGER NOT NULL,
    max_volume_ml   INTEGER NOT NULL,
    fee             TEXT NOT NULL,
    is_taxable      BOOLEAN NOT NULL DEFAULT TRUE,
    effective_from  TEXT NOT NULL,
    effective_to    TEXT,
    UNIQUE (
        store_id,
        country_code,
        region_code,
        category,
        min_volume_ml,
        max_volume_ml,
        effective_from
    )
);
