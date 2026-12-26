//! `pos-desktop` backend — the counter POS brain (Phase 1, v0.2).
//!
//! A [`PosApp`] owns one in-process [`rp_edge::Edge`] (local SQLite,
//! offline checkout), a [`rp_hw::MockPrinter`] that captures receipt
//! bytes, and two payment providers — [`rp_payments::MockTerminal`]
//! and [`rp_payments::StandaloneTerminal`] — switchable at the
//! counter. The React frontend talks to it in exactly one of two
//! ways:
//!
//! * **Native Tauri app** (`tauri-shell` feature): the frontend
//!   calls the `#[tauri::command]`s below via `@tauri-apps/api`.
//!   The commands are thin wrappers over the plain methods on
//!   [`PosApp`], with the same JSON shapes as the edge HTTP API.
//! * **Dev path** (no Tauri shell): the frontend talks HTTP to a
//!   `rp-server edge` process instead (see
//!   `apps/pos-desktop/README.md`); this crate is then just a plain
//!   library, and the binary prints the dev-path instructions.
//!
//! Money is `rust_decimal::Decimal` throughout — never floats. No
//! card data is handled here: providers return references/tokens
//! only, never PAN/CVV.

use std::str::FromStr;

use rp_edge::EdgeConfig;
use uuid::Uuid;

mod app_state;
#[cfg(feature = "tauri-shell")]
mod commands;
/// OS-keychain session persistence (post-v1.3.0 roadmap item 3).
pub mod keychain;
#[cfg(test)]
mod tests;

pub use app_state::{
    DESKTOP_LOOPBACK_ORIGINS, PROVIDER_MOCK, PROVIDER_STANDALONE, PosApp, PosError,
    ScanCatalogEntry, ScanResult,
};

/// Run the native Tauri shell around an already-opened [`PosApp`].
/// Only available with the `tauri-shell` feature (needs webkit2gtk
/// etc. — see `apps/pos-desktop/README.md`).
#[cfg(feature = "tauri-shell")]
pub fn run(app: PosApp) {
    tauri::Builder::default()
        .manage(app)
        .invoke_handler(tauri::generate_handler![
            commands::auth::get_api_base_url,
            commands::hardware::get_status,
            commands::hardware::set_provider,
            commands::checkout::price_preview,
            commands::checkout::checkout,
            commands::checkout::open_till,
            commands::checkout::close_till,
            commands::checkout::park_hold,
            commands::checkout::list_holds,
            commands::checkout::resume_hold,
            commands::checkout::record_quote,
            commands::checkout::record_layaway,
            commands::checkout::record_return,
            commands::checkout::void_transaction,
            commands::sync::sync_state,
            commands::sync::sync_now,
            commands::hardware::scan_barcode,
            commands::hardware::last_receipt_text,
            commands::catalog::search_products,
            commands::catalog::list_price_levels,
            commands::catalog::search_customers,
            commands::catalog::customer_summary,
            commands::catalog::customer_transactions,
            commands::catalog::get_transaction,
            commands::catalog::get_invoice,
            commands::catalog::list_tint_colors,
            commands::catalog::list_tint_colorants,
            commands::catalog::list_tint_formulas,
            commands::catalog::create_tint_formula,
            commands::catalog::list_stores,
            commands::catalog::inventory_balances,
            commands::catalog::suggest_replenishment,
            commands::catalog::list_purchase_orders,
            commands::catalog::create_purchase_order,
            commands::catalog::receive_purchase_order,
            commands::catalog::list_transfers,
            commands::catalog::create_transfer,
            commands::catalog::ship_transfer,
            commands::catalog::receive_transfer,
            commands::catalog::get_ar_aging,
            commands::catalog::get_ar_collections,
            commands::catalog::post_ar_payment,
            commands::catalog::open_charges,
            commands::catalog::set_customer_price_level,
            commands::catalog::send_purchase_order,
            commands::catalog::list_edi_documents,
            commands::catalog::list_po_acknowledgments,
            commands::catalog::three_way_match,
            commands::catalog::list_vendors,
            commands::catalog::get_vendor,
            commands::catalog::create_vendor,
            commands::catalog::update_vendor,
            commands::catalog::get_dashboard,
            commands::catalog::get_kpi_dashboard,
            commands::catalog::import_products,
            commands::catalog::list_reorder_points,
            commands::catalog::set_reorder_point,
            commands::catalog::list_transport_records,
            commands::auth::auth_login,
            commands::auth::auth_setup,
            commands::auth::auth_setup_status,
            commands::auth::auth_counter_switch,
            commands::auth::auth_logout,
            commands::auth::auth_override_verify,
            commands::auth::auth_keychain_get,
            commands::auth::auth_keychain_store,
            commands::auth::auth_keychain_clear,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Rust POS application");
}

/// Default edge config for the desktop app. Store/org ids come from
/// `RP_STORE_ID` / `RP_ORG_ID` (UUIDs) when set, else fixed demo ids
/// so the local `pos-desktop.db` keeps working across runs.
///
/// Currency comes from `RP_CURRENCY` (`USD` or `CAD`) when set and
/// valid, else `USD`. It only seeds a fresh store row: once the row
/// exists, the Admin screen's saved currency is the runtime
/// currency, so this store runs CAD from the saved row even without
/// `RP_CURRENCY=CAD` (and `RP_COUNTRY=CA` `RP_REGION=BC`, read by
/// [`PosApp::open`] for the first-boot store seed). The `USD`
/// fallback preserves the previous behaviour for any other store;
/// it is not this store's value.
pub fn default_config() -> EdgeConfig {
    let store_id = std::env::var("RP_STORE_ID")
        .ok()
        .and_then(|v| Uuid::parse_str(&v).ok())
        .unwrap_or_else(|| Uuid::from_u128(0xA000));
    let org_id = std::env::var("RP_ORG_ID")
        .ok()
        .and_then(|v| Uuid::parse_str(&v).ok())
        .unwrap_or_else(|| Uuid::from_u128(0xB000));
    let db_url = std::env::var("RP_DB").unwrap_or_else(|_| "sqlite:pos-desktop.db".to_string());
    let store_name =
        std::env::var("RP_STORE_NAME").unwrap_or_else(|_| "Rust POS Store".to_string());
    let currency = std::env::var("RP_CURRENCY")
        .ok()
        .and_then(|v| rp_domain::Currency::from_str(v.trim()).ok())
        .unwrap_or(rp_domain::Currency::Usd);
    EdgeConfig {
        store_id,
        org_id,
        db_url,
        store_name,
        currency,
        surcharge_rules: EdgeConfig::default_surcharge_rules(currency),
    }
}
