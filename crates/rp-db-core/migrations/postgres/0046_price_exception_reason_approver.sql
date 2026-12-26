-- Slice 21: per-line discount/override at the egui till records
-- WHY (clerk-entered reason) and WHO approved it when a manager
-- override PIN authorised a below-cost price. Both nullable:
-- older tills send neither, and a discount that needed no
-- approval has no approver. No FK to users, matching
-- cashier_id on this table.
ALTER TABLE price_exceptions ADD COLUMN reason TEXT;
ALTER TABLE price_exceptions ADD COLUMN approved_by_user_id TEXT;
