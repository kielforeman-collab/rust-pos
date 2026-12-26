//! Customer-facing edge modules: account setup, AR ledger, CRM,
//! contractor portal/BOPIS, and tax-exempt groups.

pub mod accounts;
pub mod ar;
pub mod crm;
pub mod portal;
pub mod tax_exempt_groups;

pub use accounts::*;
