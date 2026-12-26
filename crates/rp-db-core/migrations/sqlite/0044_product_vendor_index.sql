-- Vendor filter/counts on the inventory browser extract the
-- vendor name from source_metadata_json; index the expression
-- so filtering 3,515+ products stays sub-10 ms (Dec 24, 2026).
CREATE INDEX IF NOT EXISTS idx_products_org_vendor
    ON products (org_id, json_extract(source_metadata_json, '$.Vendor'));
