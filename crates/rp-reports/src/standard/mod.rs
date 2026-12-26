//! Standard reports set: sales breakdown, gross margin,
//! returns by reason, open-document aging, and shrinkage /
//! adjustments summary.
//!
//! Basis, stated plainly:
//!
//! * **Sales breakdown / gross margin** — completed `sale` and
//!   `return` documents in the period, netted: return lines carry
//!   negative quantities and totals, so they reduce revenue and
//!   COGS with the correct sign (the KPI margin definition:
//!   revenue is `line_total - discount_amount`, COGS is
//!   `(base_unit_cost + tint_unit_cost) * qty`, tax/eco excluded).
//!   Dimensions: `department` (the product's `department_id` —
//!   the schema has no department name table, so the id is both
//!   key and label, never an invented name), `vendor`
//!   (`primary_vendor_id`, named from `vendors`), `category`
//!   (the price-list `products.category`, not `product_type`),
//!   and `clerk` (the transaction's `cashier_id`, named from
//!   `users`). Missing vendor/category/clerk land in an explicit
//!   unassigned/uncategorized bucket, never dropped; a line
//!   whose product row has not synced lands in `unknown_product`
//!   for product dimensions (clerk still attributes it).
//! * **Returns by reason** — completed `return` documents grouped
//!   by the stamped return reason code and the clerk; amounts are
//!   positive magnitudes. Returns recorded before reason codes
//!   existed group under `NO_REASON`.
//! * **Open-document aging** — open `layaway` / `quote`
//!   transactions plus parked counter holds (`pos_holds`), with
//!   age buckets, balance owing (layaway deposits/payments
//!   applied), customer, and expiry (`required_by`, else the
//!   scheduled date) when one is recorded. A hold's total is the
//!   parked lines at their parked unit prices (pre-tax — a hold
//!   is not priced until checkout, and the report says so via
//!   `total_is_estimate`).
//! * **Shrinkage / adjustments** — period `inventory_ledger`
//!   entries that are adjustments (`count_adj` plus any reason
//!   that is not a sale/return/receipt/transfer/order/migration),
//!   valued at cost (`delta_on_hand * unit_cost`, signed), grouped
//!   by store, ledger reason, and the count line's reason note
//!   when one was recorded.
//!
//! Period dates are **store-local calendar days** (the store
//! row's IANA `timezone`); every report carries the timezone it
//! bucketed by. A store row that is missing or carries an
//! unparseable timezone falls back to UTC and labels itself
//! `UTC` — the label always names the zone actually used.
//! All money is [`rp_domain::Money`] / exact [`Decimal`] —
//! percentages are `Decimal`, never binary approximations.

use chrono::NaiveDate;

use crate::error::ReportError;

mod open_documents;
mod returns_by_reason;
mod sales_breakdown;
mod shrinkage;
#[cfg(test)]
mod tests;

pub use crate::csv::csv_field;
pub use crate::tz::{
    local_date, local_date_range_utc, local_hour, local_today, parse_timezone, store_timezone,
    utc_date_range,
};
pub use open_documents::*;
pub use returns_by_reason::*;
pub use sales_breakdown::*;
pub use shrinkage::*;

pub(super) fn check_range(from: NaiveDate, to: NaiveDate) -> Result<(), ReportError> {
    if from > to {
        return Err(ReportError::InvalidInput(format!(
            "from {from} is after to {to}"
        )));
    }
    Ok(())
}

pub(super) fn customer_display_name(customer: &rp_db::models::Customer) -> String {
    if let Some(company) = customer
        .company_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        return company.to_string();
    }
    let person = [
        customer.first_name.as_deref(),
        customer.last_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|s| !s.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if person.is_empty() {
        customer.account_number.clone()
    } else {
        person
    }
}
