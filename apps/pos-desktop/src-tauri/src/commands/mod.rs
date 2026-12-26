//! Tauri IPC command wrappers grouped by domain (Phase 5).
//! All bare `#[tauri::command]` names are unchanged for `@tauri-apps/api`.

use crate::PosError;

pub mod auth;
pub mod catalog;
pub mod checkout;
pub mod hardware;
pub mod sync;

pub(super) fn cmd_err(err: PosError) -> String {
    err.to_string()
}
