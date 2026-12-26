-- rust-pos alternate-UOM explicit list price — PostgreSQL HQ schema.
--
-- Slice 27: `product_uoms` (since 0001) gains an optional explicit
-- list price per alternate unit. NULL (the default for every
-- existing row) means the alternate list price is derived exactly:
-- base `products.list_price * to_base_factor`, rescaled to scale 4
-- (round-half-away-from-zero, the Money rule). A set value is the
-- price for ONE alternate unit (e.g. one case of 12), as an exact
-- decimal string — never a float. Stock always moves in base
-- units: qty * to_base_factor, exact, never rounded.

ALTER TABLE product_uoms ADD COLUMN list_price TEXT;
