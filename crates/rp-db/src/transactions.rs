//! Transaction repositories (Phase 1, spec §5.5).
//!
//! Write functions are generic over any sqlx executor so the edge
//! daemon can run them inside one local SQLite transaction: pass
//! `&pool` for standalone writes, `&mut *tx` for transactional ones.
//! Read functions take `&AnyPool`.
//!
//! Balances are never stored on transactions; totals are written at
//! checkout time from `rp-domain` math and the append-only ledgers
//! (`inventory_ledger`, `ar_ledger`) carry the audit trail.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;
use crate::models::{
    ArLedgerEntry, InvoiceNote, PriceException, SaleSignature, Transaction, TransactionLine,
};

pub(crate) fn transaction_from_row(row: &sqlx::any::AnyRow) -> Result<Transaction, DbError> {
    Ok(Transaction {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        till_session_id: opt_uuid_col(row, "till_session_id")?,
        doc_number: text_col(row, "doc_number")?,
        doc_type: text_col(row, "doc_type")?,
        status: text_col(row, "status")?,
        customer_id: opt_uuid_col(row, "customer_id")?,
        job_id: opt_uuid_col(row, "job_id")?,
        po_number: opt_text_col(row, "po_number")?,
        job_name: opt_text_col(row, "job_name")?,
        salesperson_id: opt_uuid_col(row, "salesperson_id")?,
        cashier_id: opt_uuid_col(row, "cashier_id")?,
        currency: text_col(row, "currency")?,
        subtotal: dec_col(row, "subtotal")?,
        tax_total: dec_col(row, "tax_total")?,
        eco_fee_total: dec_col(row, "eco_fee_total")?,
        pos_fee_total: dec_col(row, "pos_fee_total")?,
        grand_total: dec_col(row, "grand_total")?,
        deposit_paid: dec_col(row, "deposit_paid")?,
        fulfillment_mode: text_col(row, "fulfillment_mode")?,
        scheduled_at: opt_dt_col(row, "scheduled_at")?,
        completed_at: opt_dt_col(row, "completed_at")?,
        created_at: dt_col(row, "created_at")?,
    })
}

fn transaction_line_from_row(row: &sqlx::any::AnyRow) -> Result<TransactionLine, DbError> {
    Ok(TransactionLine {
        id: uuid_col(row, "id")?,
        transaction_id: uuid_col(row, "transaction_id")?,
        line_no: i32_col(row, "line_no")?,
        product_id: uuid_col(row, "product_id")?,
        description: text_col(row, "description")?,
        qty: dec_col(row, "qty")?,
        uom_code: text_col(row, "uom_code")?,
        unit_price: dec_col(row, "unit_price")?,
        base_unit_cost: dec_col(row, "base_unit_cost")?,
        tint_unit_cost: dec_col(row, "tint_unit_cost")?,
        discount_amount: dec_col(row, "discount_amount")?,
        tax_amount: dec_col(row, "tax_amount")?,
        eco_fee_amount: dec_col(row, "eco_fee_amount")?,
        line_total: dec_col(row, "line_total")?,
        tint_formula_id: opt_uuid_col(row, "tint_formula_id")?,
        prompts_json: json_col(row, "prompts_json")?,
        vertical_spec_json: json_col(row, "vertical_spec_json")?,
        linked_po_line_id: opt_uuid_col(row, "linked_po_line_id")?,
        fulfilled_qty: dec_col(row, "fulfilled_qty")?,
    })
}

pub async fn insert_transaction<'e, E>(executor: E, tx: &Transaction) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO transactions (id, org_id, store_id, till_session_id, doc_number, doc_type, status, customer_id, job_id, po_number, job_name, salesperson_id, cashier_id, currency, subtotal, tax_total, eco_fee_total, pos_fee_total, grand_total, deposit_paid, fulfillment_mode, scheduled_at, completed_at, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24)",
    )
    .bind(uuid_str(tx.id))
    .bind(uuid_str(tx.org_id))
    .bind(uuid_str(tx.store_id))
    .bind(opt_uuid_str(tx.till_session_id))
    .bind(&tx.doc_number)
    .bind(&tx.doc_type)
    .bind(&tx.status)
    .bind(opt_uuid_str(tx.customer_id))
    .bind(opt_uuid_str(tx.job_id))
    .bind(&tx.po_number)
    .bind(&tx.job_name)
    .bind(opt_uuid_str(tx.salesperson_id))
    .bind(opt_uuid_str(tx.cashier_id))
    .bind(&tx.currency)
    .bind(dec_str(tx.subtotal))
    .bind(dec_str(tx.tax_total))
    .bind(dec_str(tx.eco_fee_total))
    .bind(dec_str(tx.pos_fee_total))
    .bind(dec_str(tx.grand_total))
    .bind(dec_str(tx.deposit_paid))
    .bind(&tx.fulfillment_mode)
    .bind(opt_dt_str(tx.scheduled_at))
    .bind(opt_dt_str(tx.completed_at))
    .bind(dt_str(tx.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_transaction(pool: &AnyPool, id: Uuid) -> Result<Transaction, DbError> {
    let row = sqlx::query("SELECT * FROM transactions WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("transaction {id}")))?;
    transaction_from_row(&row)
}

/// Executor-generic `get_transaction`, for the sync sink: the ingest
/// endpoint checks the stored row inside the apply transaction before
/// deciding insert / replay / conflict (see `rp-sync::db::DbHq`).
pub async fn get_transaction_exec<'e, E>(
    executor: E,
    id: Uuid,
) -> Result<Option<Transaction>, DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let row = sqlx::query("SELECT * FROM transactions WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_optional(executor)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(transaction_from_row(&row)?)),
    }
}

/// Stamp the original sale a return reverses
/// (`transactions.original_transaction_id`, migration `0041`).
/// Executor-generic so the return path stamps it in the same
/// transaction as the return rows, and sync ingest can backfill
/// it idempotently from the payload. Like the return reason
/// code (migration `0033`) this is a side column rather than a
/// `Transaction` field: only return rows carry it.
pub async fn set_transaction_original_transaction<'e, E>(
    executor: E,
    transaction_id: Uuid,
    original_transaction_id: Uuid,
) -> Result<(), DbError>
where
    E: sqlx::Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE transactions SET original_transaction_id = $1 WHERE id = $2")
        .bind(uuid_str(original_transaction_id))
        .bind(uuid_str(transaction_id))
        .execute(executor)
        .await?;
    Ok(())
}

/// The original sale a transaction reverses, if any (`None` for
/// sales and for returns recorded before migration `0041`).
pub async fn get_transaction_original_transaction_id(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<Option<Uuid>, DbError> {
    let row = sqlx::query("SELECT original_transaction_id FROM transactions WHERE id = $1")
        .bind(uuid_str(transaction_id))
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("transaction {transaction_id}")))?;
    opt_uuid_col(&row, "original_transaction_id")
}

/// Every completed return recorded against one original sale,
/// oldest first. The return path nets these prior returns
/// (quantities and card refunds) before accepting a new one, so
/// a sale can never be returned — or refunded — twice over.
pub async fn list_returns_for_original(
    pool: &AnyPool,
    original_transaction_id: Uuid,
) -> Result<Vec<Transaction>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM transactions WHERE original_transaction_id = $1 \
         AND doc_type = 'return' AND status = 'completed' ORDER BY created_at ASC",
    )
    .bind(uuid_str(original_transaction_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(transaction_from_row).collect()
}

pub async fn list_transactions_for_till(
    pool: &AnyPool,
    till_session_id: Uuid,
) -> Result<Vec<Transaction>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM transactions WHERE till_session_id = $1 ORDER BY created_at ASC",
    )
    .bind(uuid_str(till_session_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(transaction_from_row).collect()
}

/// Count of transactions for a store (used for sequential doc numbers).
pub async fn count_transactions_for_store(pool: &AnyPool, store_id: Uuid) -> Result<i64, DbError> {
    let row = sqlx::query("SELECT COUNT(*) AS n FROM transactions WHERE store_id = $1")
        .bind(uuid_str(store_id))
        .fetch_one(pool)
        .await?;
    i64_col(&row, "n")
}

/// All transactions for a store, oldest first. Prefer
/// [`list_transactions_for_store_filtered`] whenever the caller
/// knows a date window, status, or document type (audit P2):
/// this loads the store's entire history.
pub async fn list_transactions_for_store(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Vec<Transaction>, DbError> {
    list_transactions_for_store_filtered(pool, store_id, &TransactionFilter::default()).await
}

/// SQL-side filters for [`list_transactions_for_store_filtered`].
/// Every field is optional; `None` / empty disables that clause.
/// Date bounds are `[from, to)` on the named timestamp column.
/// Timestamps are stored as RFC 3339 UTC text (see `dt_str`), so
/// the text range is the time range and
/// `idx_transactions_store (store_id, created_at)` serves the
/// `created_at` window. Callers that bucket by store-local date
/// pass the UTC instants of their local-day bounds and keep
/// their exact local-date check in Rust.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransactionFilter<'a> {
    pub created_from: Option<DateTime<Utc>>,
    pub created_to: Option<DateTime<Utc>>,
    pub completed_from: Option<DateTime<Utc>>,
    pub completed_to: Option<DateTime<Utc>>,
    pub status: Option<&'a str>,
    pub doc_types: &'a [&'a str],
    pub salesperson_id: Option<Uuid>,
}

/// Transactions for a store matching `filter`, oldest first —
/// the date/status/doc-type clauses run in SQL (audit P2)
/// instead of loading all history and filtering in Rust.
pub async fn list_transactions_for_store_filtered(
    pool: &AnyPool,
    store_id: Uuid,
    filter: &TransactionFilter<'_>,
) -> Result<Vec<Transaction>, DbError> {
    let mut sql = String::from("SELECT * FROM transactions WHERE store_id = $1");
    let mut binds: Vec<String> = vec![uuid_str(store_id)];
    let mut clause = |sql: &mut String, binds: &mut Vec<String>, text: &str, value: String| {
        binds.push(value);
        sql.push_str(&format!(" AND {text} ${}", binds.len()));
    };
    if let Some(from) = filter.created_from {
        clause(&mut sql, &mut binds, "created_at >=", dt_str(from));
    }
    if let Some(to) = filter.created_to {
        clause(&mut sql, &mut binds, "created_at <", dt_str(to));
    }
    if let Some(from) = filter.completed_from {
        clause(&mut sql, &mut binds, "completed_at >=", dt_str(from));
    }
    if let Some(to) = filter.completed_to {
        clause(&mut sql, &mut binds, "completed_at <", dt_str(to));
    }
    if let Some(status) = filter.status {
        clause(&mut sql, &mut binds, "status =", status.to_string());
    }
    if !filter.doc_types.is_empty() {
        let mut placeholders = Vec::with_capacity(filter.doc_types.len());
        for doc_type in filter.doc_types {
            binds.push((*doc_type).to_string());
            placeholders.push(format!("${}", binds.len()));
        }
        sql.push_str(&format!(" AND doc_type IN ({})", placeholders.join(", ")));
    }
    if let Some(salesperson_id) = filter.salesperson_id {
        clause(
            &mut sql,
            &mut binds,
            "salesperson_id =",
            uuid_str(salesperson_id),
        );
    }
    sql.push_str(" ORDER BY created_at ASC");
    let mut query = sqlx::query(&sql);
    for bind in binds {
        query = query.bind(bind);
    }
    let rows = query.fetch_all(pool).await?;
    rows.iter().map(transaction_from_row).collect()
}

/// Transactions for a store created in `[from, to)`, oldest
/// first (audit P2 date-windowed report loader).
pub async fn list_transactions_for_store_range(
    pool: &AnyPool,
    store_id: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<Transaction>, DbError> {
    list_transactions_for_store_filtered(
        pool,
        store_id,
        &TransactionFilter {
            created_from: Some(from),
            created_to: Some(to),
            ..Default::default()
        },
    )
    .await
}

pub async fn list_transactions_for_customer(
    pool: &AnyPool,
    customer_id: Uuid,
) -> Result<Vec<Transaction>, DbError> {
    let rows =
        sqlx::query("SELECT * FROM transactions WHERE customer_id = $1 ORDER BY created_at DESC")
            .bind(uuid_str(customer_id))
            .fetch_all(pool)
            .await?;
    rows.iter().map(transaction_from_row).collect()
}

pub async fn set_transaction_status(pool: &AnyPool, id: Uuid, status: &str) -> Result<(), DbError> {
    sqlx::query("UPDATE transactions SET status = $1 WHERE id = $2")
        .bind(status)
        .bind(uuid_str(id))
        .execute(pool)
        .await?;
    Ok(())
}

/// Keep `transactions.deposit_paid` in sync with the order's
/// deposits: the caller passes the sum of the order's `held` +
/// `applied` deposits (see `deposited_total`), so the invoice and
/// the till read one number for "deposit paid / balance due".
/// Executor-generic so the take/refund writes run in one
/// transaction with the deposit row and the `payments` row.
pub async fn set_transaction_deposit_paid<'e, E>(
    executor: E,
    id: Uuid,
    deposit_paid: Decimal,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE transactions SET deposit_paid = $1 WHERE id = $2")
        .bind(dec_str(deposit_paid))
        .bind(uuid_str(id))
        .execute(executor)
        .await?;
    Ok(())
}

/// Mark a transaction completed (status + completion timestamp),
/// e.g. a BOPIS pickup collected at the counter.
pub async fn complete_transaction<'e, E>(
    executor: E,
    id: Uuid,
    completed_at: DateTime<Utc>,
) -> Result<(), DbError>
where
    E: sqlx::Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE transactions SET status = 'completed', completed_at = $1 WHERE id = $2")
        .bind(dt_str(completed_at))
        .bind(uuid_str(id))
        .execute(executor)
        .await?;
    Ok(())
}

/// Set a transaction line's fulfilled quantity (BOPIS pickup
/// completion marks each line fully fulfilled).
pub async fn set_transaction_line_fulfilled<'e, E>(
    executor: E,
    line_id: Uuid,
    fulfilled_qty: Decimal,
) -> Result<(), DbError>
where
    E: sqlx::Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE transaction_lines SET fulfilled_qty = $1 WHERE id = $2")
        .bind(dec_str(fulfilled_qty))
        .bind(uuid_str(line_id))
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn insert_transaction_line<'e, E>(
    executor: E,
    line: &TransactionLine,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO transaction_lines (id, transaction_id, line_no, product_id, description, qty, uom_code, unit_price, base_unit_cost, tint_unit_cost, discount_amount, tax_amount, eco_fee_amount, line_total, tint_formula_id, prompts_json, vertical_spec_json, linked_po_line_id, fulfilled_qty) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19)",
    )
    .bind(uuid_str(line.id))
    .bind(uuid_str(line.transaction_id))
    .bind(line.line_no)
    .bind(uuid_str(line.product_id))
    .bind(&line.description)
    .bind(dec_str(line.qty))
    .bind(&line.uom_code)
    .bind(dec_str(line.unit_price))
    .bind(dec_str(line.base_unit_cost))
    .bind(dec_str(line.tint_unit_cost))
    .bind(dec_str(line.discount_amount))
    .bind(dec_str(line.tax_amount))
    .bind(dec_str(line.eco_fee_amount))
    .bind(dec_str(line.line_total))
    .bind(opt_uuid_str(line.tint_formula_id))
    .bind(line.prompts_json.to_string())
    .bind(line.vertical_spec_json.to_string())
    .bind(opt_uuid_str(line.linked_po_line_id))
    .bind(dec_str(line.fulfilled_qty))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn list_transaction_lines(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<Vec<TransactionLine>, DbError> {
    list_transaction_lines_exec(pool, transaction_id).await
}

/// Executor-generic `list_transaction_lines`, so a caller that
/// completes a document (layaway payoff posting stock, quote
/// conversion) reads the lines inside its own transaction.
pub async fn list_transaction_lines_exec<'e, E>(
    executor: E,
    transaction_id: Uuid,
) -> Result<Vec<TransactionLine>, DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let rows = sqlx::query(
        "SELECT * FROM transaction_lines WHERE transaction_id = $1 ORDER BY line_no ASC",
    )
    .bind(uuid_str(transaction_id))
    .fetch_all(executor)
    .await?;
    rows.iter().map(transaction_line_from_row).collect()
}

/// Layaway payment totals update (slice 11): one executor-generic
/// write of the three columns a further layaway payment moves —
/// `deposit_paid` (tendered amounts only, surcharge excluded),
/// `pos_fee_total` (accumulated card surcharge) and `grand_total`
/// (pre-surcharge total + accumulated surcharge). The caller
/// computes the new absolute values from the row it validated
/// inside the same transaction; balance owing is always
/// `grand_total - deposit_paid - pos_fee_total`.
pub async fn update_layaway_totals_exec<'e, E>(
    executor: E,
    id: Uuid,
    deposit_paid: Decimal,
    pos_fee_total: Decimal,
    grand_total: Decimal,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE transactions SET deposit_paid = $1, pos_fee_total = $2, grand_total = $3 WHERE id = $4",
    )
    .bind(dec_str(deposit_paid))
    .bind(dec_str(pos_fee_total))
    .bind(dec_str(grand_total))
    .bind(uuid_str(id))
    .execute(executor)
    .await?;
    Ok(())
}

/// Conditional status flip (slice 11 quote conversion): sets
/// `status = $new` only while the row is still `$expected` with
/// the given `doc_type` at the given store, returning rows
/// affected. Zero means the document was already converted /
/// closed by a racing caller — the caller refuses instead of
/// handing the same quote out twice.
pub async fn set_transaction_status_if_exec<'e, E>(
    executor: E,
    id: Uuid,
    store_id: Uuid,
    doc_type: &str,
    expected_status: &str,
    new_status: &str,
) -> Result<u64, DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let done = sqlx::query(
        "UPDATE transactions SET status = $1 WHERE id = $2 AND store_id = $3 AND doc_type = $4 AND status = $5",
    )
    .bind(new_status)
    .bind(uuid_str(id))
    .bind(uuid_str(store_id))
    .bind(doc_type)
    .bind(expected_status)
    .execute(executor)
    .await?;
    Ok(done.rows_affected())
}

/// AR entry insert that runs inside a caller's transaction (the
/// pool-based [`crate::insert_ar_entry`] cannot join one).
pub async fn insert_ar_entry_exec<'e, E>(executor: E, entry: &ArLedgerEntry) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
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
    .bind(
        entry
            .due_date
            .map(|d| d.to_string()),
    )
    .bind(opt_uuid_str(entry.statement_id))
    .bind(dt_str(entry.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

// --- POS counter holds (migration 0017) ----------------------------------

/// One parked counter hold persisted in `pos_holds` so holds survive
/// edge restarts.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PosHoldRow {
    pub id: Uuid,
    pub store_id: Uuid,
    pub cashier_id: Option<Uuid>,
    pub payload_json: String,
    pub created_at: DateTime<Utc>,
}

fn pos_hold_from_row(row: &sqlx::any::AnyRow) -> Result<PosHoldRow, DbError> {
    Ok(PosHoldRow {
        id: uuid_col(row, "id")?,
        store_id: uuid_col(row, "store_id")?,
        cashier_id: opt_uuid_col(row, "cashier_id")?,
        payload_json: text_col(row, "payload_json")?,
        created_at: dt_col(row, "created_at")?,
    })
}

pub async fn insert_pos_hold(pool: &AnyPool, hold: &PosHoldRow) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO pos_holds (id, store_id, cashier_id, payload_json, created_at) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(uuid_str(hold.id))
    .bind(uuid_str(hold.store_id))
    .bind(opt_uuid_str(hold.cashier_id))
    .bind(&hold.payload_json)
    .bind(dt_str(hold.created_at))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_pos_holds(pool: &AnyPool, store_id: Uuid) -> Result<Vec<PosHoldRow>, DbError> {
    let rows =
        sqlx::query("SELECT * FROM pos_holds WHERE store_id = $1 ORDER BY created_at ASC, id ASC")
            .bind(uuid_str(store_id))
            .fetch_all(pool)
            .await?;
    rows.iter().map(pos_hold_from_row).collect()
}

/// Atomically fetch and remove one parked hold for `(store_id, id)`.
/// Returns [`DbError::NotFound`] if the hold does not exist or was
/// already resumed.
pub async fn take_pos_hold(
    pool: &AnyPool,
    store_id: Uuid,
    id: Uuid,
) -> Result<PosHoldRow, DbError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query("SELECT * FROM pos_holds WHERE id = $1 AND store_id = $2")
        .bind(uuid_str(id))
        .bind(uuid_str(store_id))
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("hold {id}")))?;
    let hold = pos_hold_from_row(&row)?;
    let deleted = sqlx::query("DELETE FROM pos_holds WHERE id = $1 AND store_id = $2")
        .bind(uuid_str(id))
        .bind(uuid_str(store_id))
        .execute(&mut *tx)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(DbError::NotFound(format!("hold {id}")));
    }
    tx.commit().await?;
    Ok(hold)
}

// --- sale signatures (feature #6) ------------------------------------------

fn sale_signature_from_row(row: &sqlx::any::AnyRow) -> Result<SaleSignature, DbError> {
    Ok(SaleSignature {
        id: uuid_col(row, "id")?,
        transaction_id: uuid_col(row, "transaction_id")?,
        signature_b64: text_col(row, "signature_b64")?,
        signature_sha256: text_col(row, "signature_sha256")?,
        signer_name: text_col(row, "signer_name")?,
        captured_at: dt_col(row, "captured_at")?,
        created_at: dt_col(row, "created_at")?,
    })
}

/// Store a till-captured signature for a sale. Executor-generic so
/// checkout writes it in the same local transaction as the sale
/// itself — a failed sale never leaves a signature behind, and a
/// signature never lands without its sale.
pub async fn insert_sale_signature_exec<'e, E>(
    executor: E,
    signature: &SaleSignature,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO sale_signatures (id, transaction_id, signature_b64, signature_sha256, signer_name, captured_at, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(uuid_str(signature.id))
    .bind(uuid_str(signature.transaction_id))
    .bind(&signature.signature_b64)
    .bind(&signature.signature_sha256)
    .bind(&signature.signer_name)
    .bind(dt_str(signature.captured_at))
    .bind(dt_str(signature.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

/// The signature captured for a sale, if any. One row at most per
/// transaction (`transaction_id` is UNIQUE).
pub async fn get_sale_signature_for_transaction(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<Option<SaleSignature>, DbError> {
    let row = sqlx::query("SELECT * FROM sale_signatures WHERE transaction_id = $1")
        .bind(uuid_str(transaction_id))
        .fetch_optional(pool)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(sale_signature_from_row(&row)?)),
    }
}

// --- invoice history search + technical notes (Wave 4 #7) ------------------

fn invoice_note_from_row(row: &sqlx::any::AnyRow) -> Result<InvoiceNote, DbError> {
    Ok(InvoiceNote {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        transaction_id: uuid_col(row, "transaction_id")?,
        author_user_id: uuid_col(row, "author_user_id")?,
        body: text_col(row, "body")?,
        created_at: dt_col(row, "created_at")?,
    })
}

/// Append one technical note to a transaction (migration `0031`).
/// The caller validates the transaction exists and the body is
/// non-blank; the FK cascades notes away with their transaction.
pub async fn insert_invoice_note(pool: &AnyPool, note: &InvoiceNote) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO invoice_notes (id, org_id, store_id, transaction_id, author_user_id, body, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(uuid_str(note.id))
    .bind(uuid_str(note.org_id))
    .bind(uuid_str(note.store_id))
    .bind(uuid_str(note.transaction_id))
    .bind(uuid_str(note.author_user_id))
    .bind(&note.body)
    .bind(dt_str(note.created_at))
    .execute(pool)
    .await?;
    Ok(())
}

/// A transaction's technical notes, oldest first (the order they
/// were written — a running log, read top to bottom).
pub async fn list_invoice_notes(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<Vec<InvoiceNote>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM invoice_notes WHERE transaction_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(uuid_str(transaction_id))
    .fetch_all(pool)
    .await?;
    rows.iter().map(invoice_note_from_row).collect()
}

// --- price exceptions (Wave 5 #18) -----------------------------------------

fn price_exception_from_row(row: &sqlx::any::AnyRow) -> Result<PriceException, DbError> {
    Ok(PriceException {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        transaction_id: uuid_col(row, "transaction_id")?,
        doc_number: text_col(row, "doc_number")?,
        cashier_id: opt_uuid_col(row, "cashier_id")?,
        cashier_name: opt_text_col(row, "cashier_name")?,
        product_id: uuid_col(row, "product_id")?,
        sku: text_col(row, "sku")?,
        description: text_col(row, "description")?,
        qty: dec_col(row, "qty")?,
        original_unit_price: dec_col(row, "original_unit_price")?,
        edited_unit_price: dec_col(row, "edited_unit_price")?,
        final_unit_price: dec_col(row, "final_unit_price")?,
        unit_cost: dec_col(row, "unit_cost")?,
        margin_amount: dec_col(row, "margin_amount")?,
        margin_pct: opt_dec_col(row, "margin_pct")?,
        discount_pct: dec_col(row, "discount_pct")?,
        reason: opt_text_col(row, "reason")?,
        approved_by_user_id: opt_uuid_col(row, "approved_by_user_id")?,
        created_at: dt_col(row, "created_at")?,
    })
}

/// Record one manually discounted sale line (migration `0032`).
/// Executor-generic so checkout writes it in the same local
/// transaction as the sale itself — a failed sale never leaves an
/// exception behind, and an exception never lands without its sale.
pub async fn insert_price_exception_exec<'e, E>(
    executor: E,
    exception: &PriceException,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO price_exceptions (id, org_id, store_id, transaction_id, doc_number, cashier_id, cashier_name, product_id, sku, description, qty, original_unit_price, edited_unit_price, final_unit_price, unit_cost, margin_amount, margin_pct, discount_pct, reason, approved_by_user_id, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21)",
    )
    .bind(uuid_str(exception.id))
    .bind(uuid_str(exception.org_id))
    .bind(uuid_str(exception.store_id))
    .bind(uuid_str(exception.transaction_id))
    .bind(&exception.doc_number)
    .bind(opt_uuid_str(exception.cashier_id))
    .bind(&exception.cashier_name)
    .bind(uuid_str(exception.product_id))
    .bind(&exception.sku)
    .bind(&exception.description)
    .bind(dec_str(exception.qty))
    .bind(dec_str(exception.original_unit_price))
    .bind(dec_str(exception.edited_unit_price))
    .bind(dec_str(exception.final_unit_price))
    .bind(dec_str(exception.unit_cost))
    .bind(dec_str(exception.margin_amount))
    .bind(opt_dec_str(exception.margin_pct))
    .bind(dec_str(exception.discount_pct))
    .bind(&exception.reason)
    .bind(opt_uuid_str(exception.approved_by_user_id))
    .bind(dt_str(exception.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

/// Price exceptions for one org in `[from, to)` (RFC 3339 text
/// bounds on `created_at`, stored as RFC 3339 text in both
/// dialects, so the text range is the time range — the same
/// convention as [`TransactionSearchFilter`]), oldest first.
/// `store_id` narrows to one store; `None` is every store in the
/// org.
pub async fn list_price_exceptions(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: &str,
    to: &str,
) -> Result<Vec<PriceException>, DbError> {
    let rows = sqlx::query(
        "SELECT * FROM price_exceptions WHERE org_id = $1 AND ($2 IS NULL OR store_id = $2) AND created_at >= $3 AND created_at < $4 ORDER BY created_at ASC, id ASC",
    )
    .bind(uuid_str(org_id))
    .bind(opt_uuid_str(store_id))
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    rows.iter().map(price_exception_from_row).collect()
}

/// Filters for [`search_transactions_page`]. Every field is
/// optional; `None` disables that clause except for `doc_type` /
/// `status`, where `None` means the history defaults (sales +
/// returns, completed) and `Some("any")` disables the clause —
/// so a plain search shows real invoices, not quotes/orders/voids,
/// while an explicit pick can still reach them.
///
/// `date_from` / `date_to` are RFC 3339 text bounds on
/// `created_at` (stored as RFC 3339 text in both dialects, so the
/// text range is the time range): `date_from` inclusive,
/// `date_to` **exclusive**. The HTTP handler expands calendar
/// dates into these bounds (from = that day 00:00 UTC, to = the
/// day after 00:00 UTC).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransactionSearchFilter {
    /// Free-form substring, matched case-insensitively against the
    /// doc number, job name, PO number, the customer's account /
    /// company / first / last name / email / phone, any line
    /// description, and any line product's SKU / name / UPC.
    pub q: Option<String>,
    pub customer_id: Option<Uuid>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    /// `grand_total` range (inclusive both ends).
    pub amount_min: Option<Decimal>,
    pub amount_max: Option<Decimal>,
    /// `None` = sale + return; `Some("any")` = every doc type;
    /// otherwise an exact `doc_type`.
    pub doc_type: Option<String>,
    /// `None` = completed; `Some("any")` = every status;
    /// otherwise an exact `status`.
    pub status: Option<String>,
}

/// One summary row of an invoice-history search: enough to render
/// the results table (and its note/line counts) without loading
/// lines or payments. `customer_name` is the company name, else
/// "first last", else `None` for a walk-in.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TransactionSearchRow {
    pub id: Uuid,
    pub doc_number: String,
    pub doc_type: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub customer_account_number: Option<String>,
    pub grand_total: Decimal,
    pub line_count: i64,
    pub note_count: i64,
}

/// Escape a user substring for a `LIKE` pattern (`%` / `_` / `\`
/// are literals, never wildcards) — same rule as `tint.rs`.
fn like_pattern(needle: &str) -> String {
    let mut out = String::with_capacity(needle.len() + 2);
    out.push('%');
    for ch in needle.chars() {
        if ch == '%' || ch == '_' || ch == '\\' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

fn transaction_search_row_from_row(
    row: &sqlx::any::AnyRow,
) -> Result<TransactionSearchRow, DbError> {
    let company = opt_text_col(row, "customer_company_name")?;
    let first = opt_text_col(row, "customer_first_name")?;
    let last = opt_text_col(row, "customer_last_name")?;
    let person = format!(
        "{} {}",
        first.as_deref().unwrap_or_default(),
        last.as_deref().unwrap_or_default()
    );
    let person = person.trim().to_string();
    let customer_name = company
        .filter(|name| !name.trim().is_empty())
        .or_else(|| (!person.is_empty()).then_some(person));
    Ok(TransactionSearchRow {
        id: uuid_col(row, "id")?,
        doc_number: text_col(row, "doc_number")?,
        doc_type: text_col(row, "doc_type")?,
        status: text_col(row, "status")?,
        created_at: dt_col(row, "created_at")?,
        customer_id: opt_uuid_col(row, "customer_id")?,
        customer_name,
        customer_account_number: opt_text_col(row, "customer_account_number")?,
        grand_total: dec_col(row, "grand_total")?,
        line_count: i64_col(row, "line_count")?,
        note_count: i64_col(row, "note_count")?,
    })
}

/// One page of a store's invoice history matching `filter`,
/// newest first, plus the total matching row count (before
/// paging). Modelled on `list_products_page`: one WHERE shape for
/// both dialects, a NULL bind disables that clause, `page` is
/// 1-based and `page_size` is clamped by the caller.
///
/// Amount range: `grand_total` is TEXT, so the range casts both
/// sides with `CAST(... AS NUMERIC)`. On PostgreSQL that is exact
/// decimal arithmetic. SQLite caveat: its NUMERIC cast routes
/// decimal text through a REAL (float), so the comparison is
/// approximate at the boundary — a total within float epsilon of
/// the bound can fall on either side. That is acceptable for a
/// range filter (and why this is a range, never an exact-equality
/// amount match); stored totals themselves stay exact text and
/// are returned untouched. The inner `CAST($n AS TEXT)` pins the
/// bind's type to text in both dialects so PostgreSQL does not
/// deduce a numeric parameter the text bind cannot fill.
pub async fn search_transactions_page(
    pool: &AnyPool,
    store_id: Uuid,
    filter: &TransactionSearchFilter,
    page: i64,
    page_size: i64,
) -> Result<(Vec<TransactionSearchRow>, i64), DbError> {
    let q = filter
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(like_pattern);
    // doc_type resolves to up to two allowed values: the default
    // pair (sale, return), one explicit value, or (NULL, NULL)
    // for "any", which the `IS NULL` arm turns into no filter.
    let (doc_type_a, doc_type_b): (Option<String>, Option<String>) =
        match filter.doc_type.as_deref().map(str::trim) {
            None | Some("") => (Some("sale".to_string()), Some("return".to_string())),
            Some("any") => (None, None),
            Some(other) => (Some(other.to_string()), None),
        };
    let status: Option<String> = match filter.status.as_deref().map(str::trim) {
        None | Some("") => Some("completed".to_string()),
        Some("any") => None,
        Some(other) => Some(other.to_string()),
    };
    // One WHERE shape for both dialects (see `list_products_page`).
    // `ESCAPE '\'` pairs with `like_pattern` so a search for
    // `100%` matches the literal text.
    const FROM_WHERE: &str = "FROM transactions t \
        LEFT JOIN customers c ON c.id = t.customer_id \
        WHERE t.store_id = $1 \
        AND ($2 IS NULL \
            OR LOWER(t.doc_number) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(t.job_name, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(t.po_number, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(c.account_number, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(c.company_name, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(c.first_name, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(c.last_name, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(c.email, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR LOWER(COALESCE(c.phone, '')) LIKE LOWER($2) ESCAPE '\\' \
            OR EXISTS (SELECT 1 FROM transaction_lines tl \
                WHERE tl.transaction_id = t.id \
                AND LOWER(tl.description) LIKE LOWER($2) ESCAPE '\\') \
            OR EXISTS (SELECT 1 FROM transaction_lines tl \
                JOIN products p ON p.id = tl.product_id \
                WHERE tl.transaction_id = t.id \
                AND (LOWER(p.sku) LIKE LOWER($2) ESCAPE '\\' \
                    OR LOWER(p.name) LIKE LOWER($2) ESCAPE '\\' \
                    OR LOWER(COALESCE(p.upc, '')) LIKE LOWER($2) ESCAPE '\\'))) \
        AND ($3 IS NULL OR t.customer_id = $3) \
        AND ($4 IS NULL OR t.created_at >= $4) \
        AND ($5 IS NULL OR t.created_at < $5) \
        AND ($6 IS NULL OR CAST(t.grand_total AS NUMERIC) >= CAST(CAST($6 AS TEXT) AS NUMERIC)) \
        AND ($7 IS NULL OR CAST(t.grand_total AS NUMERIC) <= CAST(CAST($7 AS TEXT) AS NUMERIC)) \
        AND ($8 IS NULL OR t.doc_type = $8 OR t.doc_type = $9) \
        AND ($10 IS NULL OR t.status = $10)";
    let customer_id = opt_uuid_str(filter.customer_id);
    let amount_min = filter.amount_min.map(dec_str);
    let amount_max = filter.amount_max.map(dec_str);
    let count_sql = format!("SELECT COUNT(*) AS n {FROM_WHERE}");
    let count_row = sqlx::query(&count_sql)
        .bind(uuid_str(store_id))
        .bind(q.clone())
        .bind(customer_id.clone())
        .bind(filter.date_from.clone())
        .bind(filter.date_to.clone())
        .bind(amount_min.clone())
        .bind(amount_max.clone())
        .bind(doc_type_a.clone())
        .bind(doc_type_b.clone())
        .bind(status.clone())
        .fetch_one(pool)
        .await?;
    let total = i64_col(&count_row, "n")?;
    let offset = (page - 1).max(0) * page_size;
    let page_sql = format!(
        "SELECT t.id, t.doc_number, t.doc_type, t.status, t.created_at, \
            t.customer_id, t.grand_total, \
            c.company_name AS customer_company_name, \
            c.first_name AS customer_first_name, \
            c.last_name AS customer_last_name, \
            c.account_number AS customer_account_number, \
            (SELECT COUNT(*) FROM transaction_lines tl \
                WHERE tl.transaction_id = t.id) AS line_count, \
            (SELECT COUNT(*) FROM invoice_notes n \
                WHERE n.transaction_id = t.id) AS note_count \
         {FROM_WHERE} \
         ORDER BY t.created_at DESC, t.id DESC LIMIT $11 OFFSET $12"
    );
    let rows = sqlx::query(&page_sql)
        .bind(uuid_str(store_id))
        .bind(q)
        .bind(customer_id)
        .bind(filter.date_from.clone())
        .bind(filter.date_to.clone())
        .bind(amount_min)
        .bind(amount_max)
        .bind(doc_type_a)
        .bind(doc_type_b)
        .bind(status)
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    let rows = rows
        .iter()
        .map(transaction_search_row_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((rows, total))
}

#[cfg(test)]
mod filter_tests {
    use super::*;
    use chrono::TimeZone;

    fn at(day: u32, hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap()
    }

    #[tokio::test]
    async fn filtered_transactions_apply_window_status_doc_and_rep_in_sql() {
        let pool = crate::connect("sqlite::memory:").await.unwrap();
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        let (org, store, rep) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        // (doc, doc_type, status, salesperson, completed_at, created_at)
        for (i, (doc, doc_type, status, salesperson, completed, created)) in [
            (
                "TX-1",
                "sale",
                "completed",
                Some(rep),
                Some(at(24, 11)),
                at(24, 11),
            ),
            (
                "TX-2",
                "sale",
                "completed",
                None,
                Some(at(23, 11)),
                at(24, 12),
            ),
            ("TX-3", "quote", "open", Some(rep), None, at(24, 13)),
            (
                "TX-4",
                "sale",
                "completed",
                Some(rep),
                Some(at(25, 0)),
                at(25, 0),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            sqlx::query(
                "INSERT INTO transactions (id, org_id, store_id, doc_number, doc_type, status, \
                 salesperson_id, subtotal, tax_total, grand_total, completed_at, created_at) \
                 VALUES ($1,$2,$3,$4,$5,$6,$7,'10','1','11',$8,$9)",
            )
            .bind(uuid_str(Uuid::from_u128(10 + i as u128)))
            .bind(uuid_str(org))
            .bind(uuid_str(store))
            .bind(doc)
            .bind(doc_type)
            .bind(status)
            .bind(salesperson.map(uuid_str))
            .bind(completed.map(dt_str))
            .bind(dt_str(created))
            .execute(&pool)
            .await
            .unwrap();
        }
        let docs = |rows: Vec<Transaction>| {
            rows.iter()
                .map(|tx| tx.doc_number.clone())
                .collect::<Vec<_>>()
        };
        // [from, to) on created_at: TX-4 at exactly `to` is out.
        let rows = list_transactions_for_store_range(&pool, store, at(24, 0), at(25, 0))
            .await
            .unwrap();
        assert_eq!(docs(rows), ["TX-1", "TX-2", "TX-3"]);
        // Completed window + status/doc/rep clauses together.
        let rows = list_transactions_for_store_filtered(
            &pool,
            store,
            &TransactionFilter {
                completed_from: Some(at(24, 0)),
                completed_to: Some(at(25, 0)),
                status: Some("completed"),
                doc_types: &["sale", "return"],
                salesperson_id: Some(rep),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(docs(rows), ["TX-1"]);
        // Open-document filter.
        let rows = list_transactions_for_store_filtered(
            &pool,
            store,
            &TransactionFilter {
                status: Some("open"),
                doc_types: &["quote", "layaway"],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(docs(rows), ["TX-3"]);
    }
}
