//! Repositories over [`sqlx::AnyPool`].
//!
//! One implementation serves both dialects with one SQL text. All
//! queries use `$N` placeholders: sqlx's `Any` driver does NOT rewrite
//! `?` — a literal `?` reaches PostgreSQL, where it is the JSONB
//! operator, so every `?` query syntax-errors on PG (proven live
//! 2026-11-26). `$N` works on both: natively on PG, and as named
//! parameters bound positionally on SQLite.
//!
//! Why strings? sqlx's `Any` driver implements `Encode`/`Decode` only
//! for primitive types — not for `Uuid`, `Decimal` or `DateTime`. So
//! ids, money and timestamps cross the driver boundary as text:
//!
//! * `Uuid` as hyphenated text (TEXT on both dialects).
//! * Money as an exact decimal string (TEXT on both dialects —
//!   spec §5: "scaled integer/text in SQLite").
//! * Timestamps as RFC 3339 text, dates as `YYYY-MM-DD` text.
//!
//! Booleans and integers cross natively. Call [`crate::connect`]
//! (which installs the drivers) before opening a pool.
//!
//! Phase 0 covers the spec §5 tables needed by the core engine.
//! Balances (AR, inventory) are derived in Rust from the append-only
//! ledger rows, never from a stored mutable balance.
//!
//! PostgreSQL note: the migrations are embedded and the SQL is
//! dialect-shared. TEXT columns on PG are deliberate (see `lib.rs`):
//! the `Any` driver cannot decode uuid / numeric / timestamptz /
//! jsonb columns and cannot bind text into them, and the CASTs that
//! would fix that are destructive on SQLite.

use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::Row;
use sqlx::any::AnyRow;
use uuid::Uuid;

mod ar_entries;
mod customers;
mod org_store;
mod pricing;
mod products;

pub use ar_entries::*;
pub use customers::*;
pub use org_store::*;
pub use pricing::*;
pub use products::*;

use crate::error::DbError;

// --- text encode helpers --------------------------------------------------

pub(super) fn uuid_str(id: Uuid) -> String {
    id.to_string()
}

pub(super) fn opt_uuid_str(id: Option<Uuid>) -> Option<String> {
    id.map(|i| i.to_string())
}

pub(super) fn dec_str(amount: Decimal) -> String {
    amount.to_string()
}

pub(super) fn opt_dec_str(amount: Option<Decimal>) -> Option<String> {
    amount.map(|a| a.to_string())
}

pub(super) fn dt_str(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339()
}

pub(super) fn opt_dt_str(dt: Option<DateTime<Utc>>) -> Option<String> {
    dt.map(|d| d.to_rfc3339())
}

pub(super) fn opt_date_str(date: Option<NaiveDate>) -> Option<String> {
    date.map(|d| d.to_string())
}

// --- row decoding helpers -------------------------------------------------

pub(super) fn text_col(row: &AnyRow, name: &str) -> Result<String, DbError> {
    row.try_get(name)
        .map_err(|e| DbError::InvalidData(format!("column {name}: {e}")))
}

pub(super) fn opt_text_col(row: &AnyRow, name: &str) -> Result<Option<String>, DbError> {
    row.try_get(name)
        .map_err(|e| DbError::InvalidData(format!("column {name}: {e}")))
}

pub(super) fn uuid_col(row: &AnyRow, name: &str) -> Result<Uuid, DbError> {
    Uuid::parse_str(&text_col(row, name)?)
        .map_err(|e| DbError::InvalidData(format!("column {name} is not a UUID: {e}")))
}

pub(super) fn opt_uuid_col(row: &AnyRow, name: &str) -> Result<Option<Uuid>, DbError> {
    match opt_text_col(row, name)? {
        None => Ok(None),
        Some(text) => Uuid::parse_str(&text)
            .map(Some)
            .map_err(|e| DbError::InvalidData(format!("column {name} is not a UUID: {e}"))),
    }
}

pub(super) fn dec_col(row: &AnyRow, name: &str) -> Result<Decimal, DbError> {
    Decimal::from_str(&text_col(row, name)?)
        .map_err(|e| DbError::InvalidData(format!("column {name} is not a decimal: {e}")))
}

pub(super) fn opt_dec_col(row: &AnyRow, name: &str) -> Result<Option<Decimal>, DbError> {
    match opt_text_col(row, name)? {
        None => Ok(None),
        Some(text) => Decimal::from_str(&text)
            .map(Some)
            .map_err(|e| DbError::InvalidData(format!("column {name} is not a decimal: {e}"))),
    }
}

pub(super) fn dt_col(row: &AnyRow, name: &str) -> Result<DateTime<Utc>, DbError> {
    let text = text_col(row, name)?;
    DateTime::parse_from_rfc3339(&text)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| DbError::InvalidData(format!("column {name} is not RFC 3339: {e}")))
}

pub(super) fn opt_dt_col(row: &AnyRow, name: &str) -> Result<Option<DateTime<Utc>>, DbError> {
    match opt_text_col(row, name)? {
        None => Ok(None),
        Some(text) => DateTime::parse_from_rfc3339(&text)
            .map(|dt| Some(dt.with_timezone(&Utc)))
            .map_err(|e| DbError::InvalidData(format!("column {name} is not RFC 3339: {e}"))),
    }
}

pub(super) fn opt_date_col(row: &AnyRow, name: &str) -> Result<Option<NaiveDate>, DbError> {
    match opt_text_col(row, name)? {
        None => Ok(None),
        Some(text) => NaiveDate::parse_from_str(&text, "%Y-%m-%d")
            .map(Some)
            .map_err(|e| DbError::InvalidData(format!("column {name} is not a date: {e}"))),
    }
}

pub(super) fn i32_col(row: &AnyRow, name: &str) -> Result<i32, DbError> {
    row.try_get(name)
        .map_err(|e| DbError::InvalidData(format!("column {name}: {e}")))
}

pub(super) fn opt_i32_col(row: &AnyRow, name: &str) -> Result<Option<i32>, DbError> {
    row.try_get(name)
        .map_err(|e| DbError::InvalidData(format!("column {name}: {e}")))
}

pub(super) fn json_col(row: &AnyRow, name: &str) -> Result<serde_json::Value, DbError> {
    let text = text_col(row, name)?;
    serde_json::from_str(&text)
        .map_err(|e| DbError::InvalidData(format!("column {name} is not JSON: {e}")))
}

pub(super) fn opt_json_col(row: &AnyRow, name: &str) -> Result<Option<serde_json::Value>, DbError> {
    match opt_text_col(row, name)? {
        None => Ok(None),
        Some(text) if text.trim().is_empty() => Ok(None),
        Some(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| DbError::InvalidData(format!("column {name} is not JSON: {e}"))),
    }
}

pub(super) fn not_found(what: &str) -> impl Fn(sqlx::Error) -> DbError + '_ {
    move |e| match e {
        sqlx::Error::RowNotFound => DbError::NotFound(what.to_string()),
        other => DbError::Sqlx(other),
    }
}
