//! Tint formula costing (spec §5.3 `tint_formulas`, `colorants`).
//!
//! A colorant is dispensed in fluid ounces plus shots. Shots per fluid
//! ounce is a property of the tint system, never a global constant:
//! Benjamin Moore Gennex = 32, Sansin = 48 (Kiel Dec 24, 2026). Every
//! formula carries its system + `shots_per_fl_oz`; conversions between
//! systems are explicit and never silent. Cost is exact
//! decimal arithmetic on `cost_per_fl_oz`.
//!
//! Note: this is the *formula cost* math only. No tinter hardware, no
//! vendor protocol — the Benjamin Moore COLORx integration is deferred
//! post-v1.0 (spec §9) and there is no COLORx code in this crate.

use crate::error::DomainError;
use crate::money::Money;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Benjamin Moore Gennex shots per fluid ounce.
pub const GENNEX_SHOTS_PER_FL_OZ: u32 = 32;
/// Sansin shots per fluid ounce.
pub const SANSIN_SHOTS_PER_FL_OZ: u32 = 48;

/// Canonical shots/fl oz for a named tint system, if known.
pub fn shots_per_fl_oz_for_system(system: &str) -> Option<u32> {
    match system.trim().to_ascii_lowercase().as_str() {
        "gennex" | "benjamin moore" | "benjamin-moore" | "bm" => Some(GENNEX_SHOTS_PER_FL_OZ),
        "sansin" => Some(SANSIN_SHOTS_PER_FL_OZ),
        _ => None,
    }
}

/// One colorant line of a tint formula.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TintColorant {
    pub code: String,
    /// Whole fluid ounces.
    pub ounces: Decimal,
    /// Shots (subdivisions of a fluid ounce).
    pub shots: u32,
    /// Shots per fluid ounce for this line's tint system (Gennex 32, Sansin 48).
    pub shots_per_fl_oz: u32,
    /// Cost per fluid ounce.
    pub cost_per_fl_oz: Money,
}

impl TintColorant {
    /// Total fluid ounces dispensed: `ounces + shots / shots_per_fl_oz`.
    pub fn total_fl_oz(&self) -> Result<Decimal, DomainError> {
        if self.shots_per_fl_oz == 0 {
            return Err(DomainError::DivisionByZero);
        }
        Ok(self.ounces + Decimal::from(self.shots) / Decimal::from(self.shots_per_fl_oz))
    }

    /// Cost of this colorant line.
    pub fn cost(&self) -> Result<Money, DomainError> {
        Ok(self.cost_per_fl_oz.mul_decimal(self.total_fl_oz()?))
    }
}

/// Total tint cost of a formula: the sum of its colorant lines. All
/// lines must share a currency.
pub fn tint_cost(colorants: &[TintColorant]) -> Result<Money, DomainError> {
    // One formula, one tint system: mixed shot denominators mean lines
    // from different systems were combined — refuse, never convert.
    if let Some(first) = colorants.first() {
        if colorants
            .iter()
            .any(|l| l.shots_per_fl_oz != first.shots_per_fl_oz)
        {
            return Err(DomainError::InvalidQuantity(
                "mixed shots_per_fl_oz in one formula (different tint systems)".to_string(),
            ));
        }
    }
    let mut total: Option<Money> = None;
    for line in colorants {
        let cost = line.cost()?;
        total = Some(match total {
            None => cost,
            Some(acc) => acc.checked_add(cost)?,
        });
    }
    Ok(total.unwrap_or_else(|| Money::zero(crate::money::Currency::Usd)))
}

/// Total tint cost plus an optional deep-base surcharge.
pub fn tint_cost_with_surcharge(
    colorants: &[TintColorant],
    surcharge: Money,
) -> Result<Money, DomainError> {
    tint_cost(colorants)?.checked_add(surcharge)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::Currency;

    fn colorant(code: &str, oz: &str, shots: u32, cost: &str) -> TintColorant {
        TintColorant {
            code: code.to_string(),
            ounces: Decimal::from_str_exact(oz).unwrap(),
            shots,
            shots_per_fl_oz: 32,
            cost_per_fl_oz: Money::from_str_amount(cost, Currency::Usd).unwrap(),
        }
    }

    #[test]
    fn tint_cost_sums_ounces_and_shots() {
        // Y3: 0 oz + 14 shots @ $0.42/fl oz = 14/32 * 0.42 = 0.18375
        // R1: 1 oz + 0 shots @ $0.50/fl oz = 0.5000
        let lines = vec![
            colorant("Y3", "0", 14, "0.4200"),
            colorant("R1", "1", 0, "0.5000"),
        ];
        assert_eq!(
            tint_cost(&lines).unwrap(),
            Money::from_str_amount("0.68375", Currency::Usd).unwrap()
        );
    }

    #[test]
    fn sansin_uses_48_shots_per_fl_oz() {
        assert_eq!(shots_per_fl_oz_for_system("Sansin"), Some(48));
        assert_eq!(shots_per_fl_oz_for_system("Gennex"), Some(32));
        let mut line = colorant("S1", "0", 24, "0.4800");
        line.shots_per_fl_oz = SANSIN_SHOTS_PER_FL_OZ;
        // 24/48 fl oz * $0.48 = $0.24
        assert_eq!(
            tint_cost(&[line]).unwrap(),
            Money::from_str_amount("0.24", Currency::Usd).unwrap()
        );
    }

    #[test]
    fn mixed_systems_are_refused_not_converted() {
        let mut sansin = colorant("S1", "0", 24, "0.4800");
        sansin.shots_per_fl_oz = SANSIN_SHOTS_PER_FL_OZ;
        assert!(tint_cost(&[colorant("Y3", "0", 14, "0.4200"), sansin]).is_err());
    }

    #[test]
    fn empty_formula_costs_nothing() {
        assert!(tint_cost(&[]).unwrap().is_zero());
    }
}
