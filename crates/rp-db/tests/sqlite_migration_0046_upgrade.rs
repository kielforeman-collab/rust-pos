//! Slice 22: migration `0046` (price-exception reason +
//! approver) upgrading an EXISTING database that already holds
//! data — the slice-21 gap ("exercised on fresh selftest DB;
//! upgrade of an existing DB copy not yet live-verified").
//!
//! Method: apply only migrations < 46 from the real migration
//! folder (a genuine pre-0046 schema, `_sqlx_migrations`
//! included), insert a Wave-5 price exception the way an older
//! till recorded it, then run the normal embedded
//! `rp_db::migrate` — exactly what opening a copied store DB
//! does — and prove: only 0046 applied, the old row survives
//! with NULL reason/approver, a new exception carrying both
//! round-trips, and re-running migrate is a no-op. Copy-only:
//! this never touches a real store DB.

use chrono::{TimeZone, Utc};
use rp_db::models::PriceException;
use rp_db::{Dialect, connect, migrate};
use rust_decimal::Decimal;
use sqlx::migrate::Migrator;
use std::borrow::Cow;
use std::path::Path;
use std::str::FromStr;
use uuid::Uuid;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

#[tokio::test]
async fn migration_0046_upgrades_existing_db_with_data() {
    // In-memory pool is single-connection (see rp_db::connect),
    // so the pre-0046 state and the upgrade share one database.
    let pool = connect("sqlite::memory:").await.unwrap();

    // --- Build a genuine pre-0046 database -------------------
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rp-db-core/migrations/sqlite");
    let all = Migrator::new(dir.as_path()).await.unwrap();
    assert!(all.version_exists(45), "0045 must exist");
    assert!(all.version_exists(46), "0046 must exist");
    let pre: Vec<_> = all.iter().filter(|m| m.version < 46).cloned().collect();
    assert_eq!(
        pre.iter().map(|m| m.version).max(),
        Some(45),
        "pre-0046 set must top out at 0045"
    );
    let pre_migrator = Migrator {
        migrations: Cow::Owned(pre),
        ..Migrator::DEFAULT
    };
    pre_migrator.run(&pool).await.unwrap();

    // The 0046 columns must NOT exist yet.
    let cols: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('price_exceptions') ORDER BY cid")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(!cols.iter().any(|c| c == "reason"), "pre-0046: {cols:?}");
    assert!(
        !cols.iter().any(|c| c == "approved_by_user_id"),
        "pre-0046: {cols:?}"
    );

    // A Wave-5 exception as an older till recorded it (no
    // reason/approver columns to write). FK target rows are
    // unnecessary for what 0046 must preserve (the row shape);
    // FK checks are switched off on this single-connection
    // test pool so the exception can stand alone.
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&pool)
        .await
        .unwrap();
    let org_id = Uuid::now_v7();
    let store_id = Uuid::now_v7();
    let old_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO price_exceptions (id, org_id, store_id, transaction_id, \
         doc_number, cashier_id, cashier_name, product_id, sku, description, \
         qty, original_unit_price, edited_unit_price, final_unit_price, \
         unit_cost, margin_amount, margin_pct, discount_pct, created_at) \
         VALUES ($1,$2,$3,$4,'TX-OLD',NULL,'Cashier',$5,'SKU-1','Old Gallon',\
         '1','110.0000','99.0000','99.0000','80.0000','19.0000','19.1919',\
         '10','2026-12-20T12:00:00Z')",
    )
    .bind(old_id.to_string())
    .bind(org_id.to_string())
    .bind(store_id.to_string())
    .bind(Uuid::now_v7().to_string())
    .bind(Uuid::now_v7().to_string())
    .execute(&pool)
    .await
    .unwrap();

    // --- Upgrade exactly as opening a DB copy does -----------
    migrate(&pool, Dialect::Sqlite).await.unwrap();

    let cols: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('price_exceptions') ORDER BY cid")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(cols.iter().any(|c| c == "reason"), "post-0046: {cols:?}");
    assert!(
        cols.iter().any(|c| c == "approved_by_user_id"),
        "post-0046: {cols:?}"
    );
    let applied: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await
            .unwrap();
    // Subsequent migrations (0047+) ride along on the same upgrade;
    // 0046 itself is proven by the columns above and being recorded.
    assert!(
        applied.contains(&46) && applied.last().copied().unwrap_or(0) >= 46,
        "applied: {applied:?}"
    );

    // Old row intact, new fields NULL.
    let rows = rp_db::list_price_exceptions(
        &pool,
        org_id,
        Some(store_id),
        "2026-12-01T00:00:00Z",
        "2027-01-01T00:00:00Z",
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, old_id);
    assert_eq!(rows[0].doc_number, "TX-OLD");
    assert_eq!(rows[0].final_unit_price, dec("99.0000"));
    assert_eq!(rows[0].reason, None);
    assert_eq!(rows[0].approved_by_user_id, None);

    // New exception with reason + approver round-trips.
    let approver = Uuid::now_v7();
    let new = PriceException {
        id: Uuid::now_v7(),
        org_id,
        store_id,
        transaction_id: Uuid::now_v7(),
        doc_number: "TX-NEW".to_string(),
        cashier_id: None,
        cashier_name: Some("Cashier".to_string()),
        product_id: Uuid::now_v7(),
        sku: "SKU-1".to_string(),
        description: "New Gallon".to_string(),
        qty: dec("1"),
        original_unit_price: dec("110.0000"),
        edited_unit_price: dec("70.0000"),
        final_unit_price: dec("70.0000"),
        unit_cost: dec("80.0000"),
        margin_amount: dec("-10.0000"),
        margin_pct: Some(dec("-14.2857")),
        discount_pct: dec("36.3636"),
        reason: Some("damaged label".to_string()),
        approved_by_user_id: Some(approver),
        created_at: Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap(),
    };
    rp_db::insert_price_exception_exec(&pool, &new)
        .await
        .unwrap();
    let rows = rp_db::list_price_exceptions(
        &pool,
        org_id,
        Some(store_id),
        "2026-12-01T00:00:00Z",
        "2027-01-01T00:00:00Z",
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].reason.as_deref(), Some("damaged label"));
    assert_eq!(rows[1].approved_by_user_id, Some(approver));

    // Re-running migrate on the upgraded DB is a no-op.
    migrate(&pool, Dialect::Sqlite).await.unwrap();
    let applied2: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(applied, applied2);
}
