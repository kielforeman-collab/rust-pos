use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::AnyPool;
use sqlx::any::AnyRow;
use uuid::Uuid;

use super::{
    dec_col, dec_str, dt_col, dt_str, opt_date_col, opt_date_str, opt_uuid_col, opt_uuid_str,
    text_col, uuid_col, uuid_str,
};
use crate::error::DbError;
use crate::models::ArLedgerEntry;

pub(crate) fn ar_entry_from_row(row: &AnyRow) -> Result<ArLedgerEntry, DbError> {
    Ok(ArLedgerEntry {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        customer_id: uuid_col(row, "customer_id")?,
        job_id: opt_uuid_col(row, "job_id")?,
        entry_type: text_col(row, "entry_type")?,
        reference_type: text_col(row, "reference_type")?,
        reference_id: uuid_col(row, "reference_id")?,
        amount: dec_col(row, "amount")?,
        due_date: opt_date_col(row, "due_date")?,
        statement_id: opt_uuid_col(row, "statement_id")?,
        created_at: dt_col(row, "created_at")?,
    })
}

// --- AR ledger (append-only) ------------------------------------------------

pub async fn insert_ar_entry(pool: &AnyPool, entry: &ArLedgerEntry) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO ar_ledger (id, org_id, store_id, customer_id, job_id, entry_type, reference_type, reference_id, amount, due_date, statement_id, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(uuid_str(entry.id))
    .bind(uuid_str(entry.org_id))
    .bind(uuid_str(entry.store_id))
    .bind(uuid_str(entry.customer_id))
    .bind(opt_uuid_str(entry.job_id))
    .bind(&entry.entry_type)
    .bind(&entry.reference_type)
    .bind(uuid_str(entry.reference_id))
    .bind(dec_str(entry.amount))
    .bind(opt_date_str(entry.due_date))
    .bind(opt_uuid_str(entry.statement_id))
    .bind(dt_str(entry.created_at))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_ar_entries_for_customer(
    pool: &AnyPool,
    customer_id: Uuid,
) -> Result<Vec<ArLedgerEntry>, DbError> {
    let rows =
        sqlx::query("SELECT * FROM ar_ledger WHERE customer_id = $1 ORDER BY created_at ASC")
            .bind(uuid_str(customer_id))
            .fetch_all(pool)
            .await?;
    rows.iter().map(ar_entry_from_row).collect()
}

/// AR balance for a customer, derived by summing the append-only ledger
/// in Rust (never a stored mutable balance).
pub async fn ar_balance_for_customer(
    pool: &AnyPool,
    customer_id: Uuid,
) -> Result<Decimal, DbError> {
    let entries = list_ar_entries_for_customer(pool, customer_id).await?;
    Ok(entries
        .iter()
        .map(|e| e.amount)
        .fold(Decimal::ZERO, |acc, amount| acc + amount))
}

/// Every AR ledger entry for a store, oldest first — the raw material
/// for the aging and collections views (bucketed in Rust with
/// `rp-domain::ar`, never by SQL `SUM` over text decimals).
pub async fn list_ar_entries_for_store(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Vec<ArLedgerEntry>, DbError> {
    let rows = sqlx::query("SELECT * FROM ar_ledger WHERE store_id = $1 ORDER BY created_at ASC")
        .bind(uuid_str(store_id))
        .fetch_all(pool)
        .await?;
    rows.iter().map(ar_entry_from_row).collect()
}

/// Posted `finance_charge` ledger entries for a store with
/// `created_at` in `[from, to)` — the finance-charge journal.
/// `created_at` is the assessment date (midnight of `as_of`), so
/// a calendar-month range is exactly one statement period's run.
pub async fn list_finance_charge_entries(
    pool: &AnyPool,
    store_id: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<ArLedgerEntry>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM ar_ledger WHERE store_id = $1 AND entry_type = 'finance_charge' AND created_at >= $2 AND created_at < $3 ORDER BY created_at ASC",
    )
    .bind(uuid_str(store_id))
    .bind(dt_str(from))
    .bind(dt_str(to))
    .fetch_all(pool)
    .await?;
    rows.iter().map(ar_entry_from_row).collect()
}
