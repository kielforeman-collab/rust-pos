use sqlx::any::AnyRow;
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use super::{
    dt_col, dt_str, json_col, not_found, opt_dec_col, opt_dec_str, opt_i32_col, opt_text_col,
    opt_uuid_col, opt_uuid_str, text_col, uuid_col, uuid_str,
};
use crate::codec::bool_col;
use crate::error::DbError;
use crate::models::{FinanceChargeSettings, HardwareSettings, Organization, Store, UserRow};

fn org_from_row(row: &AnyRow) -> Result<Organization, DbError> {
    Ok(Organization {
        id: uuid_col(row, "id")?,
        name: text_col(row, "name")?,
        default_currency: text_col(row, "default_currency")?,
        enabled_modules: json_col(row, "enabled_modules")?,
        settings_json: json_col(row, "settings_json")?,
        created_at: dt_col(row, "created_at")?,
    })
}

fn store_from_row(row: &AnyRow) -> Result<Store, DbError> {
    Ok(Store {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        code: text_col(row, "code")?,
        name: text_col(row, "name")?,
        country_code: text_col(row, "country_code")?,
        region_code: text_col(row, "region_code")?,
        postal_code: text_col(row, "postal_code")?,
        currency: text_col(row, "currency")?,
        tax_zone_id: uuid_col(row, "tax_zone_id")?,
        timezone: text_col(row, "timezone")?,
        is_warehouse: bool_col(row, "is_warehouse")?,
    })
}

pub(crate) fn user_from_row(row: &AnyRow) -> Result<UserRow, DbError> {
    Ok(UserRow {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        email: text_col(row, "email")?,
        display_name: text_col(row, "display_name")?,
        password_hash: opt_text_col(row, "password_hash")?,
        oidc_subject: opt_text_col(row, "oidc_subject")?,
        counter_pin_hash: opt_text_col(row, "counter_pin_hash")?,
        badge_token_hash: opt_text_col(row, "badge_token_hash")?,
        role_id: uuid_col(row, "role_id")?,
        portal_customer_id: opt_uuid_col(row, "portal_customer_id")?,
        active: bool_col(row, "active")?,
    })
}

// --- organizations --------------------------------------------------------

/// Insert an organization over any executor, so a caller holding
/// a transaction (e.g. first-run setup) can join the insert to it.
/// [`insert_organization`] is the pool shorthand.
pub async fn insert_organization_exec<'e, E>(executor: E, org: &Organization) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO organizations (id, name, default_currency, enabled_modules, settings_json, created_at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(uuid_str(org.id))
    .bind(&org.name)
    .bind(&org.default_currency)
    .bind(org.enabled_modules.to_string())
    .bind(org.settings_json.to_string())
    .bind(dt_str(org.created_at))
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_organization(pool: &AnyPool, org: &Organization) -> Result<(), DbError> {
    insert_organization_exec(pool, org).await
}

pub async fn get_organization(pool: &AnyPool, id: Uuid) -> Result<Organization, DbError> {
    let row = sqlx::query("SELECT * FROM organizations WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("organization {id}")))?;
    org_from_row(&row)
}

// --- stores ---------------------------------------------------------------

pub async fn insert_store(pool: &AnyPool, store: &Store) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO stores (id, org_id, code, name, country_code, region_code, postal_code, currency, tax_zone_id, timezone, is_warehouse) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(uuid_str(store.id))
    .bind(uuid_str(store.org_id))
    .bind(&store.code)
    .bind(&store.name)
    .bind(&store.country_code)
    .bind(&store.region_code)
    .bind(&store.postal_code)
    .bind(&store.currency)
    .bind(uuid_str(store.tax_zone_id))
    .bind(&store.timezone)
    .bind(store.is_warehouse)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_store_by_code(pool: &AnyPool, org_id: Uuid, code: &str) -> Result<Store, DbError> {
    let row = sqlx::query("SELECT * FROM stores WHERE org_id = $1 AND code = $2")
        .bind(uuid_str(org_id))
        .bind(code)
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("store {code}")))?;
    store_from_row(&row)
}

pub async fn get_store(pool: &AnyPool, id: Uuid) -> Result<Store, DbError> {
    let row = sqlx::query("SELECT * FROM stores WHERE id = $1")
        .bind(uuid_str(id))
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("store {id}")))?;
    store_from_row(&row)
}

/// Every store of an org, ordered by code — the raw material for
/// org-wide reports (e.g. the eco-fee remittance, which groups by
/// each store's country/region jurisdiction).
pub async fn list_stores_for_org(pool: &AnyPool, org_id: Uuid) -> Result<Vec<Store>, DbError> {
    let rows = sqlx::query("SELECT * FROM stores WHERE org_id = $1 ORDER BY code ASC")
        .bind(uuid_str(org_id))
        .fetch_all(pool)
        .await?;
    rows.iter().map(store_from_row).collect()
}

/// Update an existing store's editable configuration fields (name,
/// code, jurisdiction, postal code, currency, timezone, warehouse flag).
/// Returns [`DbError::NotFound`] if the store does not exist in `org_id`.
pub async fn update_store(pool: &AnyPool, store: &Store) -> Result<(), DbError> {
    let result = sqlx::query(
        "UPDATE stores \
         SET code = $1, name = $2, country_code = $3, region_code = $4, \
             postal_code = $5, currency = $6, timezone = $7, is_warehouse = $8 \
         WHERE id = $9 AND org_id = $10",
    )
    .bind(&store.code)
    .bind(&store.name)
    .bind(&store.country_code)
    .bind(&store.region_code)
    .bind(&store.postal_code)
    .bind(&store.currency)
    .bind(&store.timezone)
    .bind(store.is_warehouse)
    .bind(uuid_str(store.id))
    .bind(uuid_str(store.org_id))
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(DbError::NotFound(format!("store {}", store.id)));
    }
    Ok(())
}

// --- store hardware settings (migration 0021) ----------------------------

fn hardware_settings_from_row(row: &AnyRow) -> Result<HardwareSettings, DbError> {
    Ok(HardwareSettings {
        store_id: uuid_col(row, "store_id")?,
        receipt_printer_host: opt_text_col(row, "receipt_printer_host")?,
        receipt_printer_port: opt_i32_col(row, "receipt_printer_port")?,
        zpl_printer_host: opt_text_col(row, "zpl_printer_host")?,
        zpl_printer_port: opt_i32_col(row, "zpl_printer_port")?,
        terminal_provider: opt_text_col(row, "terminal_provider")?,
        terminal_reader_id: opt_text_col(row, "terminal_reader_id")?,
        terminal_location_id: opt_text_col(row, "terminal_location_id")?,
    })
}

/// The store's saved hardware settings, or `None` when no row has
/// been saved yet (a missing row means "everything from env vars /
/// defaults" — see [`HardwareSettings::blank`]).
pub async fn get_hardware_settings(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Option<HardwareSettings>, DbError> {
    let row = sqlx::query("SELECT * FROM store_hardware_settings WHERE store_id = $1")
        .bind(uuid_str(store_id))
        .fetch_optional(pool)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => hardware_settings_from_row(&row).map(Some),
    }
}

/// Insert or replace the store's hardware settings row (one row per
/// store; `ON CONFLICT` upsert works on both dialects — same shape
/// as `sync_state` in `inventory.rs`). Callers validate the values
/// first (host shape, port range, provider name); this function
/// stores exactly what it is given, with `None` for "unset".
pub async fn upsert_hardware_settings(
    pool: &AnyPool,
    settings: &HardwareSettings,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO store_hardware_settings (store_id, receipt_printer_host, receipt_printer_port, zpl_printer_host, zpl_printer_port, terminal_provider, terminal_reader_id, terminal_location_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT(store_id) DO UPDATE SET receipt_printer_host = excluded.receipt_printer_host, receipt_printer_port = excluded.receipt_printer_port, zpl_printer_host = excluded.zpl_printer_host, zpl_printer_port = excluded.zpl_printer_port, terminal_provider = excluded.terminal_provider, terminal_reader_id = excluded.terminal_reader_id, terminal_location_id = excluded.terminal_location_id",
    )
    .bind(uuid_str(settings.store_id))
    .bind(&settings.receipt_printer_host)
    .bind(settings.receipt_printer_port)
    .bind(&settings.zpl_printer_host)
    .bind(settings.zpl_printer_port)
    .bind(&settings.terminal_provider)
    .bind(&settings.terminal_reader_id)
    .bind(&settings.terminal_location_id)
    .execute(pool)
    .await?;
    Ok(())
}

// --- store finance-charge settings (migration 0027) ------------------------

fn finance_charge_settings_from_row(row: &AnyRow) -> Result<FinanceChargeSettings, DbError> {
    Ok(FinanceChargeSettings {
        store_id: uuid_col(row, "store_id")?,
        default_rate_pct_monthly: opt_dec_col(row, "default_rate_pct_monthly")?,
        grace_days: opt_i32_col(row, "grace_days")?,
        min_balance: opt_dec_col(row, "min_balance")?,
        min_assessment: opt_dec_col(row, "min_assessment")?,
        description: opt_text_col(row, "description")?,
    })
}

/// The store's saved finance-charge settings, or `None` when no row
/// has been saved yet (a missing row means "everything from the
/// built-in defaults" — see [`FinanceChargeSettings::blank`]).
pub async fn get_finance_charge_settings(
    pool: &AnyPool,
    store_id: Uuid,
) -> Result<Option<FinanceChargeSettings>, DbError> {
    let row = sqlx::query("SELECT * FROM store_finance_charge_settings WHERE store_id = $1")
        .bind(uuid_str(store_id))
        .fetch_optional(pool)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => finance_charge_settings_from_row(&row).map(Some),
    }
}

/// Insert or replace the store's finance-charge settings row (one
/// row per store; `ON CONFLICT` upsert works on both dialects —
/// same shape as `upsert_hardware_settings`). Callers validate the
/// values first (rate range, grace range, non-negative minimums);
/// this function stores exactly what it is given, with `None` for
/// "unset".
pub async fn upsert_finance_charge_settings(
    pool: &AnyPool,
    settings: &FinanceChargeSettings,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO store_finance_charge_settings (store_id, default_rate_pct_monthly, grace_days, min_balance, min_assessment, description) VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT(store_id) DO UPDATE SET default_rate_pct_monthly = excluded.default_rate_pct_monthly, grace_days = excluded.grace_days, min_balance = excluded.min_balance, min_assessment = excluded.min_assessment, description = excluded.description",
    )
    .bind(uuid_str(settings.store_id))
    .bind(opt_dec_str(settings.default_rate_pct_monthly))
    .bind(settings.grace_days)
    .bind(opt_dec_str(settings.min_balance))
    .bind(opt_dec_str(settings.min_assessment))
    .bind(&settings.description)
    .execute(pool)
    .await?;
    Ok(())
}

// --- users ----------------------------------------------------------------

/// Insert a user over any executor, so a caller holding a
/// transaction (e.g. first-run setup) can join the insert to it.
/// [`insert_user`] is the pool shorthand.
pub async fn insert_user_exec<'e, E>(executor: E, user: &UserRow) -> Result<(), DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    sqlx::query(
        "INSERT INTO users (id, org_id, email, display_name, password_hash, oidc_subject, counter_pin_hash, badge_token_hash, role_id, portal_customer_id, active) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(uuid_str(user.id))
    .bind(uuid_str(user.org_id))
    .bind(&user.email)
    .bind(&user.display_name)
    .bind(&user.password_hash)
    .bind(&user.oidc_subject)
    .bind(&user.counter_pin_hash)
    .bind(&user.badge_token_hash)
    .bind(uuid_str(user.role_id))
    .bind(opt_uuid_str(user.portal_customer_id))
    .bind(user.active)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_user(pool: &AnyPool, user: &UserRow) -> Result<(), DbError> {
    insert_user_exec(pool, user).await
}

pub async fn get_user_by_email(pool: &AnyPool, email: &str) -> Result<UserRow, DbError> {
    let row = sqlx::query("SELECT * FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("user {email}")))?;
    user_from_row(&row)
}

// --- products -------------------------------------------------------------
