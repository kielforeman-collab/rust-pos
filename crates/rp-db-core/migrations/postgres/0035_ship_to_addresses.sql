-- Ship-to addresses — Wave 7 #26 (legacy `frmTempShipTo`,
-- `frmMapQuest`).
--
-- * Per-order temporary ship-to on `transactions`
--   (`ship_to_*`): where THIS order goes when it differs from
--   the customer's saved ship-to / billing address. All NULL =
--   no temporary address on the order.
-- * Saved ship-to on `customers` (`ship_to_*`): the customer's
--   usual delivery destination, distinct from the billing /
--   mailing address (`address_line1` … migration 0019), which
--   stays the invoice / AR address untouched.
-- * Effective destination for packing slips / delivery
--   paperwork: order temp ship-to, else saved customer
--   ship-to, else billing address. Invoices and AR always use
--   billing. Directions are an external map link-out built
--   from the address text — no maps SDK, no stored coordinates.
--
-- Same shape in migrations/{sqlite,postgres}/0035_*.sql.

ALTER TABLE transactions ADD COLUMN ship_to_name TEXT;
ALTER TABLE transactions ADD COLUMN ship_to_address_line1 TEXT;
ALTER TABLE transactions ADD COLUMN ship_to_address_line2 TEXT;
ALTER TABLE transactions ADD COLUMN ship_to_city TEXT;
ALTER TABLE transactions ADD COLUMN ship_to_province TEXT;
ALTER TABLE transactions ADD COLUMN ship_to_postal_code TEXT;
ALTER TABLE transactions ADD COLUMN ship_to_phone TEXT;
ALTER TABLE transactions ADD COLUMN ship_to_instructions TEXT;

ALTER TABLE customers ADD COLUMN ship_to_name TEXT;
ALTER TABLE customers ADD COLUMN ship_to_address_line1 TEXT;
ALTER TABLE customers ADD COLUMN ship_to_address_line2 TEXT;
ALTER TABLE customers ADD COLUMN ship_to_city TEXT;
ALTER TABLE customers ADD COLUMN ship_to_province TEXT;
ALTER TABLE customers ADD COLUMN ship_to_postal_code TEXT;
ALTER TABLE customers ADD COLUMN ship_to_phone TEXT;
ALTER TABLE customers ADD COLUMN ship_to_instructions TEXT;
