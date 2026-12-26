//! Per-store SMTP settings + editable tax/eco-fee rates (slice 26).
//!
//! * `GET /admin/smtp-settings` + `POST /admin/smtp-settings` —
//!   Manager / Admin (`Permission::SyncIngest`, the read gate of the
//!   `/admin/hardware` peer; the write is Manager/Admin here per the
//!   slice-26 direction, unlike hardware's Admin-only write).
//!   Whole-form save like hardware: a missing/null/blank field
//!   clears it, EXCEPT `password`, where blank/absent keeps the
//!   existing credential (`clear_password: true` removes it).
//!   The password is write-only: responses and audit rows carry
//!   only `password_set: bool`, never the credential, and it is
//!   never logged. Saving does not send queued mail; the existing
//!   send path picks the saved row up (saved row beats `RP_SMTP_*`).
//!   At rest (audit S5, stated honestly): a password saved here is
//!   stored PLAINTEXT in the store database, so every database
//!   backup/replica contains it. Responses say so
//!   (`password_storage` + `password_storage_warning`).
//!   Encryption/keychain storage is deferred (needs a key held
//!   outside the DB and a migration story); until then prefer
//!   `RP_SMTP_PASSWORD` from the environment — but note a saved
//!   row currently beats the environment, so clear the saved
//!   settings to use env-only credentials — and treat backups as
//!   credential-bearing.
//! * `GET /admin/tax-rates` — Manager / Admin
//!   (`Permission::PricingManage`, like `POST /pricing/levels/{id}`).
//!   Lazily seeds rows for the store's jurisdiction from the shipped
//!   sample presets, then returns the effective tax components and
//!   eco-fee (EHF) bands.
//! * `POST /admin/tax-rates/{id}` — `{rate: "0.0725"}` exact decimal
//!   fraction, `0..=1`.
//! * `POST /admin/eco-fee-rates/{id}` — `{fee: "1.2500"}` exact
//!   decimal amount, `>= 0`, at most 4 decimal places.
//!
//! Everything is scoped to the edge's `(org_id, store_id)`; an
//! unknown or another scope's rate id is a 404, invalid values a
//! 400, and every write is audited (before/after, password never).
//!
//! UNVERIFIED: the seeded preset rates — including the BC EHF
//! (eco handling fee) table — are sample values, not official
//! schedules. Every tax/eco response carries
//! `preset_rates_unverified: true` and an `unverified_note` saying
//! so; validate against official schedules before filing or
//! production use. Edited rows take effect in pricing
//! (`rp_edge::pricing`) in place of the presets.

use std::str::FromStr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, State};
use rp_auth_http::AuthSession;
use rp_db::audit::action;
use rp_db::{SmtpSettings, StoreEcoFeeRate, StoreTaxRate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{HandlerResult, audit, err_response};
use rp_edge::edge::Edge;
use rp_edge::error::EdgeError;

pub const UNVERIFIED_NOTE: &str = "UNVERIFIED: seeded tax/eco-fee rates (including the BC EHF eco handling fee table) are sample presets, not official schedules; validate against official schedules before filing or production use.";

// --- SMTP settings --------------------------------------------------------

/// What the Admin screen sends to `POST /admin/smtp-settings`.
/// No `Debug` derive: the struct can hold a password and must
/// never be printable into a log.
#[derive(Clone, Deserialize)]
pub struct UpdateSmtpSettingsRequest {
    pub host: Option<String>,
    pub port: Option<i32>,
    pub tls: Option<String>,
    pub username: Option<String>,
    /// Write-only. Blank/absent keeps the existing credential.
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    pub from_address: Option<String>,
}

/// `GET /admin/smtp-settings` (and the `POST` response). There is
/// deliberately no `password` field — only `password_set`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmtpSettingsResponse {
    pub store_id: Uuid,
    pub org_id: Uuid,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub tls: String,
    pub username: Option<String>,
    pub password_set: bool,
    /// Audit S5 honest at-rest label: `plaintext_in_database` when
    /// a password is saved here, else `not_saved`.
    pub password_storage: String,
    /// Plain-language warning when `password_storage` is
    /// `plaintext_in_database`; `None` otherwise.
    pub password_storage_warning: Option<String>,
    pub from_address: Option<String>,
    /// A saved host is present, so the saved row (not `RP_SMTP_*`)
    /// governs sending.
    pub configured: bool,
}

/// Audit S5 warning carried on every SMTP-settings response that
/// has a saved password. Keep in step with the egui label.
pub const SMTP_PASSWORD_STORAGE_WARNING: &str = "SMTP password is stored plaintext in the store database: anyone with a database backup or replica can read it. Treat backups as credential-bearing, or clear these settings and use RP_SMTP_* environment variables instead.";

fn smtp_response(settings: &SmtpSettings) -> SmtpSettingsResponse {
    let password_set = settings
        .password
        .as_deref()
        .is_some_and(|password| !password.is_empty());
    SmtpSettingsResponse {
        store_id: settings.store_id,
        org_id: settings.org_id,
        host: settings.host.clone(),
        port: settings.port,
        tls: settings.tls.clone(),
        username: settings.username.clone(),
        password_set,
        password_storage: if password_set {
            "plaintext_in_database".to_string()
        } else {
            "not_saved".to_string()
        },
        password_storage_warning: password_set.then(|| SMTP_PASSWORD_STORAGE_WARNING.to_string()),
        from_address: settings.from_address.clone(),
        configured: settings
            .host
            .as_deref()
            .is_some_and(|host| !host.trim().is_empty()),
    }
}

fn smtp_audit_json(settings: &SmtpSettings) -> serde_json::Value {
    // Response shape only: password_set, never the password.
    serde_json::to_value(smtp_response(settings)).unwrap_or(serde_json::Value::Null)
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn validate_smtp(
    org_id: Uuid,
    store_id: Uuid,
    existing: Option<&SmtpSettings>,
    body: UpdateSmtpSettingsRequest,
) -> Result<SmtpSettings, EdgeError> {
    let host = blank_to_none(body.host);
    if let Some(host) = &host {
        if host.contains(char::is_whitespace)
            || host.contains("://")
            || host.contains('/')
            || host.contains(':')
            || host.contains('@')
        {
            return Err(EdgeError::InvalidInput(format!(
                "host must be a bare hostname or IP (no scheme, port, or path), got {host:?}"
            )));
        }
    }
    let tls = match blank_to_none(body.tls) {
        None => "starttls".to_string(),
        Some(tls) => {
            let tls = tls.to_ascii_lowercase();
            match tls.as_str() {
                "off" | "starttls" | "tls" => tls,
                _ => {
                    return Err(EdgeError::InvalidInput(format!(
                        "tls must be off, starttls, or tls, got {tls:?}"
                    )));
                }
            }
        }
    };
    let port = match body.port {
        Some(port) if (1..=65535).contains(&port) => Some(port),
        Some(port) => {
            return Err(EdgeError::InvalidInput(format!(
                "port must be a TCP port (1-65535), got {port}"
            )));
        }
        // Default by TLS mode when a host is saved without a port.
        None if host.is_some() => Some(match tls.as_str() {
            "tls" => 465,
            "off" => 25,
            _ => 587,
        }),
        None => None,
    };
    let username = blank_to_none(body.username);
    let from_address = blank_to_none(body.from_address);
    if let Some(from) = &from_address {
        let mut parts = from.split('@');
        let local_ok = parts.next().is_some_and(|local| !local.is_empty());
        let domain = parts.next();
        let domain_ok = domain.is_some_and(|domain| {
            !domain.is_empty() && !domain.starts_with('.') && !domain.ends_with('.')
        });
        if !local_ok || !domain_ok || parts.next().is_some() || from.contains(char::is_whitespace) {
            return Err(EdgeError::InvalidInput(format!(
                "from_address must be an email address, got {from:?}"
            )));
        }
    }
    // Blank/absent password keeps the existing credential;
    // clear_password removes it. A non-blank password is stored
    // exactly as sent (never trimmed).
    let password = if body.clear_password {
        None
    } else {
        match body.password {
            Some(password) if !password.trim().is_empty() => Some(password),
            _ => existing.and_then(|settings| settings.password.clone()),
        }
    };
    if host.is_none() {
        if port.is_some() || username.is_some() || from_address.is_some() || password.is_some() {
            return Err(EdgeError::InvalidInput(
                "host is required when port, username, password, or from_address is set \
                 (clear every field, with clear_password, to unset SMTP)"
                    .to_string(),
            ));
        }
    } else if from_address.is_none() {
        return Err(EdgeError::InvalidInput(
            "from_address is required when host is set".to_string(),
        ));
    }
    if username.is_some() != password.is_some() {
        return Err(EdgeError::InvalidInput(
            "username and password must be set together".to_string(),
        ));
    }
    Ok(SmtpSettings {
        store_id,
        org_id,
        host,
        port,
        tls,
        username,
        password,
        from_address,
    })
}

async fn load_smtp(edge: &Edge) -> Result<SmtpSettings, EdgeError> {
    let config = edge.config();
    Ok(
        rp_db::get_smtp_settings(edge.pool(), config.org_id, config.store_id)
            .await?
            .unwrap_or_else(|| SmtpSettings::blank(config.org_id, config.store_id)),
    )
}

pub(super) async fn get_smtp_settings(
    State(edge): State<Arc<Edge>>,
) -> HandlerResult<SmtpSettingsResponse> {
    let settings = load_smtp(&edge).await.map_err(err_response)?;
    Ok(Json(smtp_response(&settings)))
}

pub(super) async fn update_smtp_settings(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Json(body): Json<UpdateSmtpSettingsRequest>,
) -> HandlerResult<SmtpSettingsResponse> {
    let config = edge.config();
    let existing = rp_db::get_smtp_settings(edge.pool(), config.org_id, config.store_id)
        .await
        .map_err(|err| err_response(err.into()))?;
    let settings = validate_smtp(config.org_id, config.store_id, existing.as_ref(), body)
        .map_err(err_response)?;
    rp_db::upsert_smtp_settings(edge.pool(), &settings)
        .await
        .map_err(|err| err_response(err.into()))?;
    let before = existing
        .as_ref()
        .map(smtp_audit_json)
        .unwrap_or_else(|| smtp_audit_json(&SmtpSettings::blank(config.org_id, config.store_id)));
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::SMTP_SETTINGS_UPDATE,
            "store_smtp_settings",
            config.store_id.to_string(),
        )
        .reason("smtp_settings_update")
        .before(before)
        .after(smtp_audit_json(&settings)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(smtp_response(&settings)))
}

// --- Tax / eco-fee rates ----------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxRateView {
    pub id: Uuid,
    pub country_code: String,
    pub region_code: String,
    pub kind: String,
    /// Exact decimal fraction string (e.g. `"0.0725"` = 7.25%).
    pub rate: String,
}

impl From<&StoreTaxRate> for TaxRateView {
    fn from(row: &StoreTaxRate) -> Self {
        Self {
            id: row.id,
            country_code: row.country_code.clone(),
            region_code: row.region_code.clone(),
            kind: row.kind.clone(),
            rate: row.rate.to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcoFeeRateView {
    pub id: Uuid,
    pub country_code: String,
    pub region_code: String,
    pub category: String,
    pub min_volume_ml: i32,
    pub max_volume_ml: i32,
    /// Exact decimal amount string in the jurisdiction currency.
    pub fee: String,
    pub is_taxable: bool,
    pub effective_from: String,
    pub effective_to: Option<String>,
}

impl From<&StoreEcoFeeRate> for EcoFeeRateView {
    fn from(row: &StoreEcoFeeRate) -> Self {
        Self {
            id: row.id,
            country_code: row.country_code.clone(),
            region_code: row.region_code.clone(),
            category: row.category.clone(),
            min_volume_ml: row.min_volume_ml,
            max_volume_ml: row.max_volume_ml,
            fee: row.fee.to_string(),
            is_taxable: row.is_taxable,
            effective_from: row.effective_from.to_string(),
            effective_to: row.effective_to.map(|date| date.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxRatesResponse {
    pub store_id: Uuid,
    pub country_code: String,
    pub region_code: String,
    pub tax_rates: Vec<TaxRateView>,
    pub eco_fee_rates: Vec<EcoFeeRateView>,
    /// Always true: seeded presets (incl. BC EHF) are UNVERIFIED.
    pub preset_rates_unverified: bool,
    pub unverified_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxRateUpdateResponse {
    pub tax_rate: TaxRateView,
    pub preset_rates_unverified: bool,
    pub unverified_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcoFeeRateUpdateResponse {
    pub eco_fee_rate: EcoFeeRateView,
    pub preset_rates_unverified: bool,
    pub unverified_note: String,
}

/// Decimal-as-string field, parsed here so a bad value is a 400
/// (not an extractor 422) and a JSON number — which would already
/// have lost exactness — is rejected outright.
fn parse_decimal_field(body: &serde_json::Value, field: &str) -> Result<Decimal, EdgeError> {
    match body.get(field) {
        Some(serde_json::Value::String(text)) => Decimal::from_str(text.trim()).map_err(|_| {
            EdgeError::InvalidInput(format!("{field} must be a decimal string, got {text:?}"))
        }),
        Some(_) => Err(EdgeError::InvalidInput(format!(
            "{field} must be a decimal string"
        ))),
        None => Err(EdgeError::InvalidInput(format!("{field} is required"))),
    }
}

pub(super) async fn get_tax_rates(
    State(edge): State<Arc<Edge>>,
) -> HandlerResult<TaxRatesResponse> {
    let config = edge.config();
    // Seed from the shipped presets for the store's jurisdiction
    // (existing/edited rows are never overwritten), then read the
    // effective rows back.
    rp_db::ensure_store_rates(edge.pool(), config.org_id, config.store_id)
        .await
        .map_err(|err| err_response(err.into()))?;
    let store = rp_db::get_store(edge.pool(), config.store_id)
        .await
        .map_err(|err| err_response(err.into()))?;
    let tax_rates = rp_db::list_store_tax_rates(
        edge.pool(),
        config.org_id,
        config.store_id,
        &store.country_code,
        &store.region_code,
    )
    .await
    .map_err(|err| err_response(err.into()))?;
    let eco_fee_rates = rp_db::list_store_eco_fee_rates(
        edge.pool(),
        config.org_id,
        config.store_id,
        &store.country_code,
        &store.region_code,
    )
    .await
    .map_err(|err| err_response(err.into()))?;
    Ok(Json(TaxRatesResponse {
        store_id: config.store_id,
        country_code: store.country_code.trim().to_ascii_uppercase(),
        region_code: store.region_code.trim().to_ascii_uppercase(),
        tax_rates: tax_rates.iter().map(TaxRateView::from).collect(),
        eco_fee_rates: eco_fee_rates.iter().map(EcoFeeRateView::from).collect(),
        preset_rates_unverified: true,
        unverified_note: UNVERIFIED_NOTE.to_string(),
    }))
}

pub(super) async fn update_tax_rate(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(body): Json<serde_json::Value>,
) -> HandlerResult<TaxRateUpdateResponse> {
    let rate = parse_decimal_field(&body, "rate").map_err(err_response)?;
    if rate < Decimal::ZERO || rate > Decimal::ONE || rate.scale() > 8 {
        return Err(err_response(EdgeError::InvalidInput(format!(
            "rate must be a fraction between 0 and 1 with at most 8 decimal places, got {rate}"
        ))));
    }
    let config = edge.config();
    let before = rp_db::get_store_tax_rate(edge.pool(), config.org_id, config.store_id, id)
        .await
        .map_err(|err| err_response(err.into()))?;
    let updated =
        rp_db::update_store_tax_rate(edge.pool(), config.org_id, config.store_id, id, rate)
            .await
            .map_err(|err| err_response(err.into()))?;
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::TAX_RATE_UPDATE,
            "store_tax_rate",
            id.to_string(),
        )
        .reason("tax_rate_update")
        .before(serde_json::json!({
            "country_code": before.country_code,
            "region_code": before.region_code,
            "kind": before.kind,
            "rate": before.rate.to_string(),
        }))
        .after(serde_json::json!({
            "country_code": updated.country_code,
            "region_code": updated.region_code,
            "kind": updated.kind,
            "rate": updated.rate.to_string(),
            "preset_rates_unverified": true,
        })),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(TaxRateUpdateResponse {
        tax_rate: TaxRateView::from(&updated),
        preset_rates_unverified: true,
        unverified_note: UNVERIFIED_NOTE.to_string(),
    }))
}

pub(super) async fn update_eco_fee_rate(
    State(edge): State<Arc<Edge>>,
    Extension(auth): Extension<AuthSession>,
    Path(id): Path<Uuid>,
    Json(body): Json<serde_json::Value>,
) -> HandlerResult<EcoFeeRateUpdateResponse> {
    let fee = parse_decimal_field(&body, "fee").map_err(err_response)?;
    if fee < Decimal::ZERO || fee.scale() > 4 {
        return Err(err_response(EdgeError::InvalidInput(format!(
            "fee must be >= 0 with at most 4 decimal places, got {fee}"
        ))));
    }
    let config = edge.config();
    let before = rp_db::get_store_eco_fee_rate(edge.pool(), config.org_id, config.store_id, id)
        .await
        .map_err(|err| err_response(err.into()))?;
    let updated =
        rp_db::update_store_eco_fee_rate(edge.pool(), config.org_id, config.store_id, id, fee)
            .await
            .map_err(|err| err_response(err.into()))?;
    let audit_json = |row: &StoreEcoFeeRate| {
        serde_json::json!({
            "country_code": row.country_code,
            "region_code": row.region_code,
            "category": row.category,
            "min_volume_ml": row.min_volume_ml,
            "max_volume_ml": row.max_volume_ml,
            "fee": row.fee.to_string(),
            "preset_rates_unverified": true,
        })
    };
    audit::record(
        &edge,
        audit::entry(
            &edge,
            &auth,
            action::ECO_FEE_RATE_UPDATE,
            "store_eco_fee_rate",
            id.to_string(),
        )
        .reason("eco_fee_rate_update")
        .before(audit_json(&before))
        .after(audit_json(&updated)),
    )
    .await
    .map_err(err_response)?;
    Ok(Json(EcoFeeRateUpdateResponse {
        eco_fee_rate: EcoFeeRateView::from(&updated),
        preset_rates_unverified: true,
        unverified_note: UNVERIFIED_NOTE.to_string(),
    }))
}
