//! Sync state and manual sync trigger commands.

use rp_sync::{ApplyReport, SyncState};
use tauri::State;

use super::cmd_err;
use crate::PosApp;

#[tauri::command]
pub async fn sync_state(app: State<'_, PosApp>) -> Result<SyncState, String> {
    app.sync_state().await.map_err(cmd_err)
}

#[tauri::command]
pub async fn sync_now(app: State<'_, PosApp>) -> Result<ApplyReport, String> {
    app.sync_now().await.map_err(cmd_err)
}
