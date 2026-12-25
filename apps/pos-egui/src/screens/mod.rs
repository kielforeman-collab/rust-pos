//! Screen modules (slice 16): each screen is an `impl App`
//! block in its own file, moved verbatim from main.rs.
//! App state stays in main.rs as the shared context.

pub(crate) mod colour;
pub(crate) mod customers;
pub(crate) mod daily_work;
pub(crate) mod inventory;
pub(crate) mod modals;
pub(crate) mod price_ops;
pub(crate) mod purchasing;
pub(crate) mod reports;
pub(crate) mod settings;
pub(crate) mod stock_ops;
pub(crate) mod till;
pub(crate) mod till_ops;
pub(crate) mod till_ticket;
