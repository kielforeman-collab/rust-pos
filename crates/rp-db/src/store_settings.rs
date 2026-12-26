//! Per-store SMTP settings and editable tax/eco-fee rates (slice 26).
//!
//! Migrations `0047_store_smtp_settings` and
//! `0048_store_tax_eco_rates` add two dedicated per-store tables,
//! matching the existing `store_hardware_settings` /
//! `store_finance_charge_settings` pattern (one row per store,
//! no columns bolted onto `stores`).
//!
//! * SMTP: `get_smtp_settings` / `upsert_smtp_settings` keep the
//!   credential server-side. The model deliberately does not
//!   implement `Serialize`; its `Debug` redacts the password, and
//!   the HTTP layer returns only a `password_set` boolean. Audit
//!   rows never carry the password either. At rest the saved
//!   password is PLAINTEXT in this table (audit S5) — backups and
//!   replicas therefore contain it; the HTTP layer and egui say so
//!   plainly. Encryption with an external key / OS keychain is
//!   deferred, not silently implied.
//! * Tax/eco: the shipped `rp_domain::tax` presets are sample
//!   values (the BC EHF / eco-handling-fee table is **UNVERIFIED**
//!   against the official BC schedule). `ensure_store_rates`
//!   lazily seeds rows for the store's current jurisdiction using
//!   those exact specimen values — nothing is invented here.
//!   `list_store_*` reads the effective rows; `update_store_*`
//!   updates one row only when its id belongs to the given
//!   `(org_id, store_id)` (otherwise `DbError::NotFound` -> 404).

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::AnyPool;
use sqlx::any::AnyRow;
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// Stable tax-kind codes stored in `store_tax_rates.kind` and shown
/// on the wire (`SALES`, `GST`, `PST`, `QST`, `HST`).
pub fn tax_kind_code(kind: rp_domain::tax::TaxKind) -> &'static str {
    kind.code()
}

/// Parse a stored/wire tax-kind code back to the domain enum.
pub fn parse_tax_kind(code: &str) -> Option<rp_domain::tax::TaxKind> {
    use rp_domain::tax::TaxKind;
    match code.trim().to_ascii_uppercase().as_str() {
        "SALES" => Some(TaxKind::SalesTax),
        "GST" => Some(TaxKind::Gst),
        "PST" => Some(TaxKind::Pst),
        "QST" => Some(TaxKind::Qst),
        "HST" => Some(TaxKind::Hst),
        _ => None,
    }
}

/// Stable eco-fee category codes stored in
/// `store_eco_fee_rates.category` (the same vocabulary as
/// `products.eco_fee_category`).
pub fn eco_category_code(category: rp_domain::tax::EcoFeeCategory) -> &'static str {
    use rp_domain::tax::EcoFeeCategory;
    match category {
        EcoFeeCategory::ArchitecturalPaint => "architectural_paint",
        EcoFeeCategory::Stain => "stain",
        EcoFeeCategory::Aerosol => "aerosol",
        EcoFeeCategory::None => "none",
    }
}

/// Parse a stored/wire eco-fee category code back to the domain enum.
pub fn parse_eco_category(code: &str) -> Option<rp_domain::tax::EcoFeeCategory> {
    use rp_domain::tax::EcoFeeCategory;
    match code.trim().to_ascii_lowercase().as_str() {
        "architectural_paint" => Some(EcoFeeCategory::ArchitecturalPaint),
        "stain" => Some(EcoFeeCategory::Stain),
        "aerosol" => Some(EcoFeeCategory::Aerosol),
        "none" => Some(EcoFeeCategory::None),
        _ => None,
    }
}

// --- SMTP settings (migration 0047) -------------------------------------

/// One `store_smtp_settings` row. `password` is write-only at the
/// API/audit boundaries; keeping it off `Serialize` and redacting it
/// in `Debug` makes accidental disclosure harder.
#[derive(Clone, PartialEq, Eq)]
pub struct SmtpSettings {
    pub store_id: Uuid,
    pub org_id: Uuid,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub tls: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from_address: Option<String>,
}

impl SmtpSettings {
    /// Blank/default row for a store: no configured host, STARTTLS
    /// selected, no credentials. `blank` mirrors
    /// [`crate::models::HardwareSettings::blank`].
    pub fn blank(org_id: Uuid, store_id: Uuid) -> Self {
        Self {
            store_id,
            org_id,
            host: None,
            port: None,
            tls: "starttls".to_string(),
            username: None,
            password: None,
            from_address: None,
        }
    }
}

impl std::fmt::Debug for SmtpSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpSettings")
            .field("store_id", &self.store_id)
            .field("org_id", &self.org_id)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("from_address", &self.from_address)
            .finish()
    }
}

fn smtp_settings_from_row(row: &AnyRow) -> Result<SmtpSettings, DbError> {
    Ok(SmtpSettings {
        store_id: uuid_col(row, "store_id")?,
        org_id: uuid_col(row, "org_id")?,
        host: opt_text_col(row, "host")?,
        port: opt_i32_col(row, "port")?,
        tls: text_col(row, "tls")?,
        username: opt_text_col(row, "username")?,
        password: opt_text_col(row, "password")?,
        from_address: opt_text_col(row, "from_address")?,
    })
}

/// The store's saved SMTP settings, scoped to `(org_id, store_id)`.
/// `None` when no settings row has been saved yet (env `RP_SMTP_*`
/// still governs).
pub async fn get_smtp_settings(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
) -> Result<Option<SmtpSettings>, DbError> {
    let row = sqlx::query("SELECT * FROM store_smtp_settings WHERE store_id = $1 AND org_id = $2")
        .bind(uuid_str(store_id))
        .bind(uuid_str(org_id))
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(smtp_settings_from_row).transpose()
}

/// Insert or replace the store's saved SMTP settings. Callers
/// validate host/port/from/TLS/auth pairing first; this stores
/// exactly what it is given. The password is stored only here (for
/// the existing SMTP transport) and is never returned or audited.
pub async fn upsert_smtp_settings(pool: &AnyPool, settings: &SmtpSettings) -> Result<(), DbError> {
    // The DO UPDATE ... WHERE guard keeps an existing row owned by
    // another org from being silently re-homed to this org: a
    // cross-scope upsert affects zero rows and is a NotFound.
    let result = sqlx::query(
        "INSERT INTO store_smtp_settings (store_id, org_id, host, port, tls, username, password, from_address) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT(store_id) DO UPDATE SET host = excluded.host, port = excluded.port, tls = excluded.tls, username = excluded.username, password = excluded.password, from_address = excluded.from_address \
         WHERE store_smtp_settings.org_id = excluded.org_id",
    )
    .bind(uuid_str(settings.store_id))
    .bind(uuid_str(settings.org_id))
    .bind(&settings.host)
    .bind(settings.port)
    .bind(&settings.tls)
    .bind(&settings.username)
    .bind(&settings.password)
    .bind(&settings.from_address)
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(DbError::NotFound(format!(
            "smtp settings for store {}",
            settings.store_id
        )));
    }
    Ok(())
}

// --- Tax rates (migration 0048) -----------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct StoreTaxRate {
    pub id: Uuid,
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub country_code: String,
    pub region_code: String,
    /// `SALES`, `GST`, `PST`, `QST`, `HST`.
    pub kind: String,
    /// Exact decimal fraction, e.g. `0.0725` = 7.25%.
    pub rate: Decimal,
}

fn tax_rate_from_row(row: &AnyRow) -> Result<StoreTaxRate, DbError> {
    Ok(StoreTaxRate {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        country_code: text_col(row, "country_code")?,
        region_code: text_col(row, "region_code")?,
        kind: text_col(row, "kind")?,
        rate: dec_col(row, "rate")?,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoreEcoFeeRate {
    pub id: Uuid,
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub country_code: String,
    pub region_code: String,
    /// `architectural_paint`, `stain`, `aerosol` (or `none`).
    pub category: String,
    pub min_volume_ml: i32,
    pub max_volume_ml: i32,
    /// Exact decimal amount in the jurisdiction's currency (USD for
    /// US rows, CAD for CA rows).
    pub fee: Decimal,
    pub is_taxable: bool,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
}

fn eco_rate_from_row(row: &AnyRow) -> Result<StoreEcoFeeRate, DbError> {
    Ok(StoreEcoFeeRate {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: uuid_col(row, "store_id")?,
        country_code: text_col(row, "country_code")?,
        region_code: text_col(row, "region_code")?,
        category: text_col(row, "category")?,
        min_volume_ml: i32_col(row, "min_volume_ml")?,
        max_volume_ml: i32_col(row, "max_volume_ml")?,
        fee: dec_col(row, "fee")?,
        is_taxable: bool_col(row, "is_taxable")?,
        effective_from: date_col(row, "effective_from")?,
        effective_to: opt_date_col(row, "effective_to")?,
    })
}

fn parse_preset_country(code: &str) -> Option<rp_domain::tax::Country> {
    match code.trim().to_ascii_uppercase().as_str() {
        "US" => Some(rp_domain::tax::Country::Us),
        "CA" => Some(rp_domain::tax::Country::Ca),
        _ => None,
    }
}

/// Lazily materialize rate rows for the store's current
/// `(country_code, region_code)` from the shipped sample presets.
/// Existing rows are never overwritten (`ON CONFLICT DO NOTHING`),
/// so the preset/default values stay exact until an Admin edits a
/// specific row. Rows for an older jurisdiction remain in the table
/// but are ignored while the store points at a different region.
///
/// Returns `DbError::NotFound` when the store does not exist or does
/// not belong to `org_id`.
pub async fn ensure_store_rates(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
) -> Result<(), DbError> {
    let store = crate::repos::get_store(pool, store_id).await?;
    if store.org_id != org_id {
        return Err(DbError::NotFound(format!("store {store_id}")));
    }
    let country_code = store.country_code.trim().to_ascii_uppercase();
    let region_code = store.region_code.trim().to_ascii_uppercase();
    let Some(country) = parse_preset_country(&country_code) else {
        return Ok(());
    };

    let tax_presets = rp_domain::tax::tax_presets();
    if let Some(rule) = rp_domain::tax::find_tax_rule(&tax_presets, country, &region_code) {
        for component in &rule.components {
            sqlx::query(
                "INSERT INTO store_tax_rates (id, org_id, store_id, country_code, region_code, kind, rate) VALUES ($1, $2, $3, $4, $5, $6, $7) \
                 ON CONFLICT DO NOTHING",
            )
            .bind(uuid_str(Uuid::now_v7()))
            .bind(uuid_str(org_id))
            .bind(uuid_str(store_id))
            .bind(&country_code)
            .bind(&region_code)
            .bind(tax_kind_code(component.kind))
            .bind(dec_str(component.rate))
            .execute(pool)
            .await?;
        }
    }

    for rule in rp_domain::tax::eco_fee_presets()
        .iter()
        .filter(|rule| rule.country == country && rule.region.eq_ignore_ascii_case(&region_code))
    {
        sqlx::query(
            "INSERT INTO store_eco_fee_rates (id, org_id, store_id, country_code, region_code, category, min_volume_ml, max_volume_ml, fee, is_taxable, effective_from, effective_to) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT DO NOTHING",
        )
        .bind(uuid_str(Uuid::now_v7()))
        .bind(uuid_str(org_id))
        .bind(uuid_str(store_id))
        .bind(&country_code)
        .bind(&region_code)
        .bind(eco_category_code(rule.category))
        .bind(rule.min_volume_ml as i32)
        .bind(rule.max_volume_ml as i32)
        .bind(dec_str(rule.fee.amount()))
        .bind(rule.is_taxable)
        .bind(date_str(rule.effective_from))
        .bind(opt_date_str(rule.effective_to))
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Saved tax-rate rows for one store + jurisdiction, ordered by kind.
pub async fn list_store_tax_rates(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    country_code: &str,
    region_code: &str,
) -> Result<Vec<StoreTaxRate>, DbError> {
    let country = country_code.trim().to_ascii_uppercase();
    let region = region_code.trim().to_ascii_uppercase();
    let rows = sqlx::query(
        "SELECT * FROM store_tax_rates WHERE org_id = $1 AND store_id = $2 AND country_code = $3 AND region_code = $4 ORDER BY kind ASC",
    )
    .bind(uuid_str(org_id))
    .bind(uuid_str(store_id))
    .bind(&country)
    .bind(&region)
    .fetch_all(pool)
    .await?;
    rows.iter().map(tax_rate_from_row).collect()
}

/// Saved eco-fee rows for one store + jurisdiction, ordered by
/// category then container-volume band.
pub async fn list_store_eco_fee_rates(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    country_code: &str,
    region_code: &str,
) -> Result<Vec<StoreEcoFeeRate>, DbError> {
    let country = country_code.trim().to_ascii_uppercase();
    let region = region_code.trim().to_ascii_uppercase();
    let rows = sqlx::query(
        "SELECT * FROM store_eco_fee_rates WHERE org_id = $1 AND store_id = $2 AND country_code = $3 AND region_code = $4 ORDER BY category ASC, min_volume_ml ASC, max_volume_ml ASC",
    )
    .bind(uuid_str(org_id))
    .bind(uuid_str(store_id))
    .bind(&country)
    .bind(&region)
    .fetch_all(pool)
    .await?;
    rows.iter().map(eco_rate_from_row).collect()
}

pub async fn get_store_tax_rate(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    id: Uuid,
) -> Result<StoreTaxRate, DbError> {
    let row = sqlx::query(
        "SELECT * FROM store_tax_rates WHERE id = $1 AND org_id = $2 AND store_id = $3",
    )
    .bind(uuid_str(id))
    .bind(uuid_str(org_id))
    .bind(uuid_str(store_id))
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| DbError::NotFound(format!("tax rate {id}")))?;
    tax_rate_from_row(&row)
}

/// Update one tax component's rate within `(org_id, store_id)`;
/// unknown or other-scope ids return `DbError::NotFound`.
pub async fn update_store_tax_rate(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    id: Uuid,
    rate: Decimal,
) -> Result<StoreTaxRate, DbError> {
    let result = sqlx::query(
        "UPDATE store_tax_rates SET rate = $1 WHERE id = $2 AND org_id = $3 AND store_id = $4",
    )
    .bind(dec_str(rate))
    .bind(uuid_str(id))
    .bind(uuid_str(org_id))
    .bind(uuid_str(store_id))
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(DbError::NotFound(format!("tax rate {id}")));
    }
    get_store_tax_rate(pool, org_id, store_id, id).await
}

pub async fn get_store_eco_fee_rate(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    id: Uuid,
) -> Result<StoreEcoFeeRate, DbError> {
    let row = sqlx::query(
        "SELECT * FROM store_eco_fee_rates WHERE id = $1 AND org_id = $2 AND store_id = $3",
    )
    .bind(uuid_str(id))
    .bind(uuid_str(org_id))
    .bind(uuid_str(store_id))
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| DbError::NotFound(format!("eco fee rate {id}")))?;
    eco_rate_from_row(&row)
}

/// Update one eco-fee band's amount within `(org_id, store_id)`;
/// unknown or other-scope ids return `DbError::NotFound`.
pub async fn update_store_eco_fee_rate(
    pool: &AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    id: Uuid,
    fee: Decimal,
) -> Result<StoreEcoFeeRate, DbError> {
    let result = sqlx::query(
        "UPDATE store_eco_fee_rates SET fee = $1 WHERE id = $2 AND org_id = $3 AND store_id = $4",
    )
    .bind(dec_str(fee))
    .bind(uuid_str(id))
    .bind(uuid_str(org_id))
    .bind(uuid_str(store_id))
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(DbError::NotFound(format!("eco fee rate {id}")));
    }
    get_store_eco_fee_rate(pool, org_id, store_id, id).await
}
