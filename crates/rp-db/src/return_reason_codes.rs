//! Return reason codes (Wave 7 #27; migration
//! `0033_return_reason_codes`).
//!
//! Org-scoped config the till picks from on every return: a short
//! stable `code`, a display `name`, an `active` flag (retiring a
//! code is `active = false`; there is no delete, so returns that
//! already point at it stay readable) and a `sort_order` for the
//! pick list. The picked code lands on the return transaction's
//! `return_reason_code_id` column.
//!
//! Defaults are seeded per org on first use
//! ([`ensure_default_return_reason_codes`]) rather than in the
//! migration, because the org id is not known when migrations
//! run. Seeding happens only when the org has no codes at all —
//! an org that retired every default keeps them retired.
//!
//! Write functions are generic over any sqlx executor, like
//! `promotions.rs`: pass `&pool` standalone, `&mut *tx` inside a
//! transaction. Read functions take `&AnyPool`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// One return reason code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnReasonCode {
    pub id: Uuid,
    pub org_id: Uuid,
    /// Short stable key, unique per org (e.g. `DAMAGED`).
    pub code: String,
    /// Till display label (e.g. `Damaged`).
    pub name: String,
    /// Inactive codes stay on historical returns but are
    /// rejected for new ones.
    pub active: bool,
    /// Pick-list order, ascending (ties break by `code`).
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
}

/// The generic defaults seeded for an org with no codes yet:
/// `(code, name, sort_order)`.
pub const DEFAULT_RETURN_REASON_CODES: &[(&str, &str, i32)] = &[
    ("DAMAGED", "Damaged", 10),
    ("DEFECTIVE", "Defective", 20),
    ("WRONG_ITEM", "Wrong item", 30),
    ("EXCESS", "Excess / over-ordered", 40),
    ("EXCHANGE", "Exchange", 50),
    ("OTHER", "Other", 60),
];

fn return_reason_code_from_row(row: &sqlx::any::AnyRow) -> Result<ReturnReasonCode, DbError> {
    Ok(ReturnReasonCode {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        code: text_col(row, "code")?,
        name: text_col(row, "name")?,
        active: bool_col(row, "active")?,
        sort_order: i32_col(row, "sort_order")?,
        created_at: dt_col(row, "created_at")?,
    })
}

pub async fn insert_return_reason_code<'e, E>(
    executor: E,
    code: &ReturnReasonCode,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO return_reason_codes (id, org_id, code, name, active, sort_order, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(uuid_str(code.id))
    .bind(uuid_str(code.org_id))
    .bind(&code.code)
    .bind(&code.name)
    .bind(code.active)
    .bind(code.sort_order)
    .bind(dt_str(code.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_return_reason_code(pool: &AnyPool, id: Uuid) -> Result<ReturnReasonCode, DbError> {
    let row = sqlx::query("SELECT * FROM return_reason_codes WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found("return reason code"))?;
    return_reason_code_from_row(&row)
}

/// All codes for the org in pick-list order. Inactive (retired)
/// rows are included only when `include_inactive` is set — the
/// till pick list wants active only, the management screen wants
/// everyone.
pub async fn list_return_reason_codes(
    pool: &AnyPool,
    org_id: Uuid,
    include_inactive: bool,
) -> Result<Vec<ReturnReasonCode>, DbError> {
    let sql = if include_inactive {
        "SELECT * FROM return_reason_codes WHERE org_id = $1 ORDER BY sort_order ASC, code ASC"
    } else {
        "SELECT * FROM return_reason_codes WHERE org_id = $1 AND active = $2 ORDER BY sort_order ASC, code ASC"
    };
    let mut query = sqlx::query(sql).bind(uuid_str(org_id));
    if !include_inactive {
        query = query.bind(true);
    }
    let rows = query.fetch_all(pool).await?;
    rows.iter().map(return_reason_code_from_row).collect()
}

/// Rewrite a code's editable fields (everything but `id`,
/// `org_id`, `created_at`). Retiring a code is an update with
/// `active = false`.
pub async fn update_return_reason_code<'e, E>(
    executor: E,
    code: &ReturnReasonCode,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "UPDATE return_reason_codes SET code = $1, name = $2, active = $3, sort_order = $4 WHERE id = $5",
    )
    .bind(&code.code)
    .bind(&code.name)
    .bind(code.active)
    .bind(code.sort_order)
    .bind(uuid_str(code.id))
    .execute(executor)
    .await?;
    Ok(())
}

/// Seed [`DEFAULT_RETURN_REASON_CODES`] for `org_id` when the org
/// has no codes at all; a no-op otherwise (so calling it on every
/// list / return is idempotent, and an org that retired every
/// default is not re-seeded). Returns how many rows were seeded.
pub async fn ensure_default_return_reason_codes(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<usize, DbError> {
    let row = sqlx::query("SELECT COUNT(*) AS n FROM return_reason_codes WHERE org_id = $1")
        .bind(uuid_str(org_id))
        .fetch_one(pool)
        .await?;
    if i64_col(&row, "n")? > 0 {
        return Ok(0);
    }
    let now = Utc::now();
    let mut seeded = 0;
    for (code, name, sort_order) in DEFAULT_RETURN_REASON_CODES {
        insert_return_reason_code(
            pool,
            &ReturnReasonCode {
                id: rp_domain::new_id(),
                org_id,
                code: code.to_string(),
                name: name.to_string(),
                active: true,
                sort_order: *sort_order,
                created_at: now,
            },
        )
        .await?;
        seeded += 1;
    }
    Ok(seeded)
}

/// Stamp the picked reason code on a return transaction, inside
/// the caller's transaction so the code and the return land (or
/// roll back) together. Kept separate from
/// `insert_transaction` / the `Transaction` model: the column is
/// return-only, and sales never carry it.
pub async fn set_transaction_return_reason_code<'e, E>(
    executor: E,
    transaction_id: Uuid,
    return_reason_code_id: Uuid,
) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query("UPDATE transactions SET return_reason_code_id = $1 WHERE id = $2")
        .bind(uuid_str(return_reason_code_id))
        .bind(uuid_str(transaction_id))
        .execute(executor)
        .await?;
    Ok(())
}

/// The reason code stamped on a transaction, if any (`None` for
/// sales and for returns recorded before migration `0033`).
pub async fn get_transaction_return_reason_code_id(
    pool: &AnyPool,
    transaction_id: Uuid,
) -> Result<Option<Uuid>, DbError> {
    let row = sqlx::query("SELECT return_reason_code_id FROM transactions WHERE id = $1")
        .bind(uuid_str(transaction_id))
        .fetch_one(pool)
        .await
        .map_err(not_found("transaction"))?;
    opt_uuid_col(&row, "return_reason_code_id")
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_pool() -> AnyPool {
        crate::install_drivers();
        let pool = crate::connect("sqlite::memory:").await.unwrap();
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn defaults_seed_once_and_retired_defaults_stay_retired() {
        let pool = test_pool().await;
        // Migration idempotence neighbour: re-running the migrator
        // over an already-migrated database is a no-op.
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();

        let org_id = rp_domain::new_id();
        assert_eq!(
            ensure_default_return_reason_codes(&pool, org_id)
                .await
                .unwrap(),
            DEFAULT_RETURN_REASON_CODES.len()
        );
        // Second call seeds nothing and duplicates nothing.
        assert_eq!(
            ensure_default_return_reason_codes(&pool, org_id)
                .await
                .unwrap(),
            0
        );
        let codes = list_return_reason_codes(&pool, org_id, false)
            .await
            .unwrap();
        assert_eq!(codes.len(), DEFAULT_RETURN_REASON_CODES.len());
        assert_eq!(codes[0].code, "DAMAGED");
        assert!(codes.iter().all(|c| c.active));

        // Retire every default: ensure must not resurrect them.
        for mut code in codes {
            code.active = false;
            update_return_reason_code(&pool, &code).await.unwrap();
        }
        assert_eq!(
            ensure_default_return_reason_codes(&pool, org_id)
                .await
                .unwrap(),
            0
        );
        assert!(
            list_return_reason_codes(&pool, org_id, false)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            list_return_reason_codes(&pool, org_id, true)
                .await
                .unwrap()
                .len(),
            DEFAULT_RETURN_REASON_CODES.len()
        );

        // Another org seeds its own independent set.
        let other_org = rp_domain::new_id();
        assert_eq!(
            ensure_default_return_reason_codes(&pool, other_org)
                .await
                .unwrap(),
            DEFAULT_RETURN_REASON_CODES.len()
        );
    }
}
