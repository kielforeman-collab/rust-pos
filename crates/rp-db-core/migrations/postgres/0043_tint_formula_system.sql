-- Per-system tint shot units: Benjamin Moore Gennex 32 shots/fl oz,
-- Sansin 48 (Kiel Dec 24, 2026). Formula carries its system so shots
-- are never interpreted under another system's denominator.
ALTER TABLE tint_formulas ADD COLUMN tint_system TEXT NOT NULL DEFAULT 'Gennex';
ALTER TABLE tint_formulas ADD COLUMN shots_per_fl_oz INTEGER NOT NULL DEFAULT 32;
