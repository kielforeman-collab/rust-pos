//! Checkout, pricing preview, till, hold, quote, layaway, return, and void commands.

use tauri::State;
use uuid::Uuid;

use super::cmd_err;
use crate::PosApp;
use rp_domain::Money;
use rp_edge::{CompletedSale, PricePreview, ReturnLineInput, SaleInput, TenderInput, ZReport};

#[tauri::command]
pub async fn price_preview(
    app: State<'_, PosApp>,
    input: SaleInput,
) -> Result<PricePreview, String> {
    app.price_preview(&input).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn checkout(app: State<'_, PosApp>, input: SaleInput) -> Result<CompletedSale, String> {
    app.checkout(input).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn open_till(
    app: State<'_, PosApp>,
    cashier_id: Uuid,
    opening_float: Money,
) -> Result<rp_db::models::TillSession, String> {
    app.open_till(cashier_id, opening_float)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn close_till(
    app: State<'_, PosApp>,
    till_id: Uuid,
    counted_cash: Money,
) -> Result<ZReport, String> {
    app.close_till(till_id, counted_cash).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn park_hold(app: State<'_, PosApp>, input: SaleInput) -> Result<Uuid, String> {
    app.park_hold(input).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn list_holds(app: State<'_, PosApp>) -> Result<Vec<Uuid>, String> {
    Ok(app.list_holds().await)
}

#[tauri::command]
pub async fn resume_hold(app: State<'_, PosApp>, hold_id: Uuid) -> Result<SaleInput, String> {
    app.resume_hold(hold_id).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn record_quote(app: State<'_, PosApp>, input: SaleInput) -> Result<Uuid, String> {
    app.record_quote(input).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn record_layaway(
    app: State<'_, PosApp>,
    input: SaleInput,
    deposit: TenderInput,
) -> Result<Uuid, String> {
    app.record_layaway(input, deposit).await.map_err(cmd_err)
}

#[tauri::command]
pub async fn record_return(
    app: State<'_, PosApp>,
    original_tx_id: Uuid,
    lines: Vec<ReturnLineInput>,
    reason_code_id: Option<Uuid>,
) -> Result<CompletedSale, String> {
    app.record_return(original_tx_id, lines, reason_code_id)
        .await
        .map_err(cmd_err)
}

#[tauri::command]
pub async fn void_transaction(
    app: State<'_, PosApp>,
    id: Uuid,
) -> Result<rp_db::models::Transaction, String> {
    app.void_transaction(id).await.map_err(cmd_err)
}
