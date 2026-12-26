//! Status, payment-provider switching, barcode scan, and receipt commands.

use tauri::State;

use super::cmd_err;
use crate::{PosApp, ScanCatalogEntry, ScanResult};

#[tauri::command]
pub async fn get_status(app: State<'_, PosApp>) -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({
        "store_id": app.edge().config().store_id,
        "store_name": app.store_name(),
        "currency": app.edge().currency().code(),
        "provider": app.provider_name(),
        "pending_outbox": app.pending_outbox_count().await.map_err(cmd_err)?,
        "receipts_printed": app.receipt_count(),
    }))
}

#[tauri::command]
pub async fn set_provider(app: State<'_, PosApp>, name: String) -> Result<String, String> {
    app.set_provider(&name).map_err(cmd_err)?;
    Ok(app.provider_name())
}

#[tauri::command]
pub async fn scan_barcode(
    app: State<'_, PosApp>,
    input: String,
    catalog: Vec<ScanCatalogEntry>,
) -> Result<ScanResult, String> {
    app.scan_barcode(&input, &catalog).map_err(cmd_err)
}

#[tauri::command]
pub async fn last_receipt_text(app: State<'_, PosApp>) -> Result<String, String> {
    Ok(app.last_receipt_text())
}
