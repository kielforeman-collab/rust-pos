//! Central user log / audit trail (Wave 6 #22) over the
//! `audit_logs` table that has existed since migration `0001`.
//!
//! One writer ([`insert_audit_log_exec`] / [`record_audit_log`])
//! for every choke point — login/logout, manager override, void,
//! refund, till open/close, price edits, customer/product edits —
//! so the row shape and the actor discipline live in exactly one
//! place. Rows are append-only by construction: this module (and
//! the whole codebase) exposes no update or delete for
//! `audit_logs`.
//!
//! Actor discipline: `actor_user_id` always comes from the
//! authenticated session (or, for login/override, from the
//! credential-verified user) — never from a request body field.
//! Callers pass the session user; a body-supplied id is ignored
//! by the HTTP layer before it ever reaches here.
//!
//! The existing schema needed no extension, so Wave 6 adds no
//! migration for this: `org_id`, `store_id`, `actor_user_id`,
//! `approver_user_id`, `action`, `entity_type`, `entity_id`,
//! `reason_code`, `before_json`, `after_json`, `created_at`
//! already cover the viewer filters (actor / action / entity /
//! date range). The delivery audit (`delivery_events`) and the
//! price-exception report (`price_exceptions`, Wave 5 #18) stay
//! separate — this log records *who did what*, not their detail.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, Executor};
use uuid::Uuid;

use crate::codec::{
    dt_col, dt_str, opt_text_col, opt_uuid_col, opt_uuid_str, text_col, uuid_col, uuid_str,
};
use crate::error::DbError;

/// Canonical `audit_logs.action` values. Filters and the viewer
/// UI key off these strings; add new actions here, never inline
/// a fresh literal at a call site.
pub mod action {
    pub const LOGIN: &str = "login";
    pub const LOGOUT: &str = "logout";
    pub const OVERRIDE: &str = "override";
    pub const VOID: &str = "void";
    /// An automatic void of an authorized card failed (checkout
    /// rollback, bill-pay post failure): the authorization may
    /// still be live at the provider and needs manual follow-up.
    /// Entity is the payment reference; after-json names the
    /// provider error.
    pub const VOID_FAILED: &str = "void_failed";
    pub const REFUND: &str = "refund";
    pub const TILL_OPEN: &str = "till_open";
    pub const TILL_CLOSE: &str = "till_close";
    pub const PRICE_EDIT: &str = "price_edit";
    pub const CUSTOMER_CREATE: &str = "customer_create";
    pub const CUSTOMER_UPDATE: &str = "customer_update";
    pub const PRODUCT_CREATE: &str = "product_create";
    pub const PRODUCT_UPDATE: &str = "product_update";
    pub const PRODUCT_IMPORT: &str = "product_import";
    pub const ORDER_FULFILLED: &str = "order_fulfilled";
    pub const ORDER_FULFILMENT_UPDATE: &str = "order_fulfilment_update";
    pub const CUSTOMER_SHIP_TO_UPDATE: &str = "customer_ship_to_update";
    /// In-app email composed and queued (Wave 8 #19); the
    /// after-json records recipient, attachment type/ref and
    /// the real status after any immediate send attempt.
    pub const EMAIL_QUEUED: &str = "email_queued";
    /// A send-queued run over the email sent log (Wave 8
    /// #19); the after-json records the run summary counts.
    pub const EMAIL_SEND_QUEUED: &str = "email_send_queued";
    /// A duplicate customer folded into a survivor (Wave 9
    /// #12); entity is the survivor, before/after JSON name
    /// both sides and the exact moved counts.
    pub const CUSTOMER_MERGE: &str = "customer_merge";
    /// A duplicate product folded into a survivor (Wave 9 #12).
    pub const PRODUCT_MERGE: &str = "product_merge";
    /// Per-store SMTP settings saved from the Admin surface (slice
    /// 26). `before_json` / `after_json` hold the non-secret fields and
    /// `password_set` only — the SMTP password is NEVER written to an
    /// audit row.
    pub const SMTP_SETTINGS_UPDATE: &str = "smtp_settings_update";
    /// One store tax-rate component updated (slice 26). Before/after
    /// JSON carry the exact decimal strings.
    pub const TAX_RATE_UPDATE: &str = "tax_rate_update";
    /// One store eco-fee (EHF) band updated (slice 26). Before/after
    /// JSON carry the exact decimal strings; the shipped/edited table is
    /// UNVERIFIED against official schedules.
    pub const ECO_FEE_RATE_UPDATE: &str = "eco_fee_rate_update";
}

/// One audit row to append. `id` and `created_at` are minted by
/// the writer; everything else is the caller's fact.
#[derive(Debug, Clone)]
pub struct NewAuditLog {
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    /// The session (or credential-verified) user who acted.
    pub actor_user_id: Uuid,
    /// The Manager/Admin who approved, for override-gated actions.
    pub approver_user_id: Option<Uuid>,
    pub action: String,
    pub entity_type: String,
    /// Id of the affected entity as text (UUID for most entities;
    /// bulk operations use the store/org id they ran against).
    pub entity_id: String,
    pub reason_code: Option<String>,
    pub before_json: Option<serde_json::Value>,
    pub after_json: Option<serde_json::Value>,
}

impl NewAuditLog {
    pub fn new(
        org_id: Uuid,
        actor_user_id: Uuid,
        action: &str,
        entity_type: &str,
        entity_id: impl Into<String>,
    ) -> Self {
        Self {
            org_id,
            store_id: None,
            actor_user_id,
            approver_user_id: None,
            action: action.to_string(),
            entity_type: entity_type.to_string(),
            entity_id: entity_id.into(),
            reason_code: None,
            before_json: None,
            after_json: None,
        }
    }

    pub fn store(mut self, store_id: Uuid) -> Self {
        self.store_id = Some(store_id);
        self
    }

    pub fn approver(mut self, approver_user_id: Uuid) -> Self {
        self.approver_user_id = Some(approver_user_id);
        self
    }

    pub fn reason(mut self, reason_code: impl Into<String>) -> Self {
        self.reason_code = Some(reason_code.into());
        self
    }

    pub fn before(mut self, before: serde_json::Value) -> Self {
        self.before_json = Some(before);
        self
    }

    pub fn after(mut self, after: serde_json::Value) -> Self {
        self.after_json = Some(after);
        self
    }
}

/// One stored audit row, with actor/approver display fields joined
/// from `users` for the viewer (`None` if that user row is gone).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub id: Uuid,
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub actor_user_id: Uuid,
    pub actor_name: Option<String>,
    pub actor_email: Option<String>,
    pub approver_user_id: Option<Uuid>,
    pub approver_name: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: String,
    pub reason_code: Option<String>,
    pub before_json: Option<serde_json::Value>,
    pub after_json: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
}

/// Viewer filters; every field optional, combined with AND.
/// `from` is inclusive, `to` exclusive (the HTTP layer expands
/// calendar dates to those bounds).
#[derive(Debug, Clone, Default)]
pub struct AuditLogFilter {
    pub actor_user_id: Option<Uuid>,
    pub action: Option<String>,
    pub entity_type: Option<String>,
    pub entity_id: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Row cap; clamped to 1..=1000, default 200.
    pub limit: Option<i64>,
}

/// Append one audit row over any executor, so a caller holding a
/// transaction (first-run setup) can join the insert to it.
/// Returns the minted row id.
pub async fn insert_audit_log_exec<'e, E>(executor: E, entry: &NewAuditLog) -> Result<Uuid, DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let id = rp_domain::new_id();
    sqlx::query(
        "INSERT INTO audit_logs (id, org_id, store_id, actor_user_id, approver_user_id, action, entity_type, entity_id, reason_code, before_json, after_json, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(uuid_str(id))
    .bind(uuid_str(entry.org_id))
    .bind(opt_uuid_str(entry.store_id))
    .bind(uuid_str(entry.actor_user_id))
    .bind(opt_uuid_str(entry.approver_user_id))
    .bind(&entry.action)
    .bind(&entry.entity_type)
    .bind(&entry.entity_id)
    .bind(&entry.reason_code)
    .bind(entry.before_json.as_ref().map(|v| v.to_string()))
    .bind(entry.after_json.as_ref().map(|v| v.to_string()))
    .bind(dt_str(Utc::now()))
    .execute(executor)
    .await?;
    Ok(id)
}

/// Append one audit row on the pool — the central writer every
/// choke point calls after its action succeeds.
pub async fn record_audit_log(pool: &AnyPool, entry: &NewAuditLog) -> Result<Uuid, DbError> {
    insert_audit_log_exec(pool, entry).await
}

/// The one action a manager-override token may currently be minted
/// for (audit S2). Future override-gated flows add their own action
/// string here and consume with it — a token minted for one action
/// never authorizes another.
pub const OVERRIDE_ACTION_BELOW_COST: &str = "below_cost_manual_discount";

/// Override-token lifetime. Short on purpose: the manager is standing
/// at the till; five minutes covers completing the ticket and no more.
pub const OVERRIDE_TOKEN_TTL_MINUTES: i64 = 5;

/// Scope a minted override token is bound to. `store_id`/`session_id`
/// are `None` only when minted without an edge/session context (HQ,
/// locked till); redemption then still requires the same requesting
/// user and action, and a store-bound token never redeems elsewhere.
#[derive(Debug, Clone)]
pub struct OverrideTokenScope {
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub approver_user_id: Uuid,
    pub requesting_user_id: Uuid,
    pub requesting_session_id: Option<Uuid>,
    pub action: String,
    pub reason_code: String,
}

/// Mint a single-use override token (audit S2): stores only the
/// SHA-256 hash, returns `(presented_token, expires_at)`. The raw
/// token is returned exactly once and never logged or audited.
pub async fn mint_override_token(
    pool: &AnyPool,
    scope: &OverrideTokenScope,
) -> Result<(String, DateTime<Utc>), DbError> {
    let token = rp_auth::generate_override_token();
    let now = Utc::now();
    let expires_at = now + chrono::Duration::minutes(OVERRIDE_TOKEN_TTL_MINUTES);
    // Opportunistic prune of long-expired rows so the table cannot
    // grow without bound on a busy till (best-effort).
    let _ = sqlx::query("DELETE FROM manager_override_tokens WHERE expires_at < $1")
        .bind(dt_str(now - chrono::Duration::days(1)))
        .execute(pool)
        .await;
    sqlx::query(
        "INSERT INTO manager_override_tokens (id, org_id, store_id, approver_user_id, requesting_user_id, requesting_session_id, action, reason_code, token_hash, created_at, expires_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(uuid_str(rp_domain::new_id()))
    .bind(uuid_str(scope.org_id))
    .bind(opt_uuid_str(scope.store_id))
    .bind(uuid_str(scope.approver_user_id))
    .bind(uuid_str(scope.requesting_user_id))
    .bind(opt_uuid_str(scope.requesting_session_id))
    .bind(&scope.action)
    .bind(&scope.reason_code)
    .bind(rp_auth::hash_token(&token))
    .bind(dt_str(now))
    .bind(dt_str(expires_at))
    .execute(pool)
    .await?;
    Ok((token, expires_at))
}

/// What redemption must match. Mirrors the mint scope minus the
/// approver (which redemption returns) and reason.
#[derive(Debug, Clone)]
pub struct OverrideRedemption {
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub requesting_user_id: Uuid,
    pub requesting_session_id: Option<Uuid>,
    pub action: String,
}

/// Peek (without consuming) whether `token` is currently redeemable
/// under `scope`, returning the approver. Checkout peeks before card
/// authorization so a bad token fails before money moves, then
/// consumes atomically inside the persist transaction.
pub async fn peek_override_token(
    pool: &AnyPool,
    token: &str,
    scope: &OverrideRedemption,
) -> Result<Option<Uuid>, DbError> {
    let row = sqlx::query(
        "SELECT approver_user_id FROM manager_override_tokens \
         WHERE token_hash = $1 AND org_id = $2 AND action = $3 \
           AND requesting_user_id = $4 \
           AND (store_id IS NULL OR store_id = $5) \
           AND (requesting_session_id IS NULL OR requesting_session_id = $6) \
           AND consumed_at IS NULL AND expires_at > $7",
    )
    .bind(rp_auth::hash_token(token.trim()))
    .bind(uuid_str(scope.org_id))
    .bind(&scope.action)
    .bind(uuid_str(scope.requesting_user_id))
    .bind(uuid_str(scope.store_id))
    .bind(opt_uuid_str(scope.requesting_session_id))
    .bind(dt_str(Utc::now()))
    .fetch_optional(pool)
    .await?;
    match row {
        Some(row) => Ok(Some(uuid_col(&row, "approver_user_id")?)),
        None => Ok(None),
    }
}

/// Atomically consume `token` under `scope` over any executor, so
/// the caller joins it to the sale/layaway transaction: either the
/// sale and the consumption both commit, or neither does. Returns
/// `true` when this call consumed it, `false` when the token is
/// unknown, expired, already consumed, or scoped to
/// someone/something else (the caller then aborts its transaction).
/// The single conditional UPDATE is the race guard — of two
/// concurrent redemptions exactly one affects a row. Approver
/// identity comes from the caller's prior peek.
pub async fn consume_override_token_exec<'e, E>(
    executor: E,
    token: &str,
    scope: &OverrideRedemption,
    consumed_entity_id: &str,
) -> Result<bool, DbError>
where
    E: Executor<'e, Database = sqlx::Any>,
{
    let result = sqlx::query(
        "UPDATE manager_override_tokens \
         SET consumed_at = $1, consumed_entity_id = $2 \
         WHERE token_hash = $3 AND org_id = $4 AND action = $5 \
           AND requesting_user_id = $6 \
           AND (store_id IS NULL OR store_id = $7) \
           AND (requesting_session_id IS NULL OR requesting_session_id = $8) \
           AND consumed_at IS NULL AND expires_at > $1",
    )
    .bind(dt_str(Utc::now()))
    .bind(consumed_entity_id)
    .bind(rp_auth::hash_token(token.trim()))
    .bind(uuid_str(scope.org_id))
    .bind(&scope.action)
    .bind(uuid_str(scope.requesting_user_id))
    .bind(uuid_str(scope.store_id))
    .bind(opt_uuid_str(scope.requesting_session_id))
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

fn audit_from_row(row: &sqlx::any::AnyRow) -> Result<AuditLogEntry, DbError> {
    let parse_json = |name: &str| -> Result<Option<serde_json::Value>, DbError> {
        match opt_text_col(row, name)? {
            None => Ok(None),
            Some(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|e| DbError::InvalidData(format!("column {name} is not JSON: {e}"))),
        }
    };
    Ok(AuditLogEntry {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: opt_uuid_col(row, "store_id")?,
        actor_user_id: uuid_col(row, "actor_user_id")?,
        actor_name: opt_text_col(row, "actor_name")?,
        actor_email: opt_text_col(row, "actor_email")?,
        approver_user_id: opt_uuid_col(row, "approver_user_id")?,
        approver_name: opt_text_col(row, "approver_name")?,
        action: text_col(row, "action")?,
        entity_type: text_col(row, "entity_type")?,
        entity_id: text_col(row, "entity_id")?,
        reason_code: opt_text_col(row, "reason_code")?,
        before_json: parse_json("before_json")?,
        after_json: parse_json("after_json")?,
        created_at: dt_col(row, "created_at")?,
    })
}

/// Filtered audit rows for one org, newest first. The
/// `($n IS NULL OR col = $n)` shape keeps one SQL text for both
/// dialects (see `list_price_exceptions` for the same pattern);
/// `created_at` bounds compare as RFC 3339 text, which orders
/// correctly for the UTC `+00:00` form the writer stores.
pub async fn list_audit_logs(
    pool: &AnyPool,
    org_id: Uuid,
    filter: &AuditLogFilter,
) -> Result<Vec<AuditLogEntry>, DbError> {
    let limit = filter.limit.unwrap_or(200).clamp(1, 1000);
    let rows = sqlx::query(
        "SELECT a.id, a.org_id, a.store_id, a.actor_user_id, \
                actor.display_name AS actor_name, actor.email AS actor_email, \
                a.approver_user_id, approver.display_name AS approver_name, \
                a.action, a.entity_type, a.entity_id, a.reason_code, \
                a.before_json, a.after_json, a.created_at \
         FROM audit_logs a \
         LEFT JOIN users actor ON actor.id = a.actor_user_id \
         LEFT JOIN users approver ON approver.id = a.approver_user_id \
         WHERE a.org_id = $1 \
           AND ($2 IS NULL OR a.actor_user_id = $2) \
           AND ($3 IS NULL OR a.action = $3) \
           AND ($4 IS NULL OR a.entity_type = $4) \
           AND ($5 IS NULL OR a.entity_id = $5) \
           AND ($6 IS NULL OR a.created_at >= $6) \
           AND ($7 IS NULL OR a.created_at < $7) \
         ORDER BY a.created_at DESC, a.id DESC LIMIT $8",
    )
    .bind(uuid_str(org_id))
    .bind(opt_uuid_str(filter.actor_user_id))
    .bind(&filter.action)
    .bind(&filter.entity_type)
    .bind(&filter.entity_id)
    .bind(filter.from.map(dt_str))
    .bind(filter.to.map(dt_str))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(audit_from_row).collect()
}

/// Earliest `customer_create` audit instant per customer in
/// one org — the account-opened date the Wave 8 #29
/// new-accounts report uses. The `customers` table carries
/// no `created_at`, and a customer's UUIDv7 mint time is
/// **not** an opened date (the legacy migrator mints fresh
/// ids at import), so the audit row is the only honest
/// source: a customer with no `customer_create` row
/// (imported, synced, or created before the audit hook)
/// is absent from the map and reported as opened-date
/// unknown, never assigned an invented date. `MIN` over
/// the RFC 3339 text orders correctly for the UTC form the
/// writer stores, on both dialects.
pub async fn customer_opened_dates(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<std::collections::BTreeMap<Uuid, DateTime<Utc>>, DbError> {
    let rows = sqlx::query(
        "SELECT entity_id, MIN(created_at) AS opened_at FROM audit_logs \
         WHERE org_id = $1 AND action = $2 AND entity_type = 'customer' \
         GROUP BY entity_id",
    )
    .bind(uuid_str(org_id))
    .bind(action::CUSTOMER_CREATE)
    .fetch_all(pool)
    .await?;
    let mut opened = std::collections::BTreeMap::new();
    for row in &rows {
        // A non-UUID entity id cannot name a customer; skip
        // it rather than failing the whole report.
        if let Ok(customer_id) = uuid_col(row, "entity_id") {
            opened.insert(customer_id, dt_col(row, "opened_at")?);
        }
    }
    Ok(opened)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Organization, UserRow};

    async fn seeded_pool() -> (AnyPool, Uuid, Uuid, Uuid) {
        crate::install_drivers();
        let pool = crate::connect("sqlite::memory:").await.unwrap();
        crate::migrate(&pool, crate::Dialect::Sqlite).await.unwrap();
        let org_id = rp_domain::new_id();
        crate::insert_organization(
            &pool,
            &Organization {
                id: org_id,
                name: "Audit Test".to_string(),
                default_currency: "USD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        let mk_user = |email: &str, name: &str| UserRow {
            id: rp_domain::new_id(),
            org_id,
            email: email.to_string(),
            display_name: name.to_string(),
            password_hash: None,
            oidc_subject: None,
            counter_pin_hash: None,
            badge_token_hash: None,
            role_id: rp_domain::new_id(),
            portal_customer_id: None,
            active: true,
        };
        let cashier = mk_user("cashier@example.invalid", "Casey Cashier");
        let manager = mk_user("manager@example.invalid", "Manny Manager");
        crate::insert_user(&pool, &cashier).await.unwrap();
        crate::insert_user(&pool, &manager).await.unwrap();
        (pool, org_id, cashier.id, manager.id)
    }

    #[tokio::test]
    async fn writer_and_filters_round_trip() {
        let (pool, org_id, cashier, manager) = seeded_pool().await;
        let tx_id = rp_domain::new_id();
        record_audit_log(
            &pool,
            &NewAuditLog::new(org_id, cashier, action::LOGIN, "session", tx_id.to_string())
                .after(serde_json::json!({"method": "password"})),
        )
        .await
        .unwrap();
        record_audit_log(
            &pool,
            &NewAuditLog::new(
                org_id,
                cashier,
                action::VOID,
                "transaction",
                tx_id.to_string(),
            )
            .approver(manager)
            .reason("damaged")
            .before(serde_json::json!({"status": "completed"}))
            .after(serde_json::json!({"status": "voided"})),
        )
        .await
        .unwrap();
        record_audit_log(
            &pool,
            &NewAuditLog::new(org_id, manager, action::PRICE_EDIT, "product", "p-1")
                .after(serde_json::json!({"list_price": "10.0000"})),
        )
        .await
        .unwrap();

        // Unfiltered: all three, newest first, names joined.
        let all = list_audit_logs(&pool, org_id, &AuditLogFilter::default())
            .await
            .unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].action, action::PRICE_EDIT);
        assert_eq!(all[0].actor_name.as_deref(), Some("Manny Manager"));
        let void = all.iter().find(|e| e.action == action::VOID).unwrap();
        assert_eq!(void.actor_user_id, cashier);
        assert_eq!(void.actor_email.as_deref(), Some("cashier@example.invalid"));
        assert_eq!(void.approver_user_id, Some(manager));
        assert_eq!(void.approver_name.as_deref(), Some("Manny Manager"));
        assert_eq!(void.reason_code.as_deref(), Some("damaged"));
        assert_eq!(void.before_json.as_ref().unwrap()["status"], "completed");
        assert_eq!(void.after_json.as_ref().unwrap()["status"], "voided");

        // Actor + action + entity filters combine.
        let by_actor = list_audit_logs(
            &pool,
            org_id,
            &AuditLogFilter {
                actor_user_id: Some(cashier),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(by_actor.len(), 2);
        let by_action_entity = list_audit_logs(
            &pool,
            org_id,
            &AuditLogFilter {
                action: Some(action::VOID.to_string()),
                entity_type: Some("transaction".to_string()),
                entity_id: Some(tx_id.to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(by_action_entity.len(), 1);

        // Date range: a future lower bound excludes everything;
        // a past window includes all; limit clamps.
        let future = list_audit_logs(
            &pool,
            org_id,
            &AuditLogFilter {
                from: Some(Utc::now() + chrono::Duration::days(1)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(future.is_empty());
        let window = list_audit_logs(
            &pool,
            org_id,
            &AuditLogFilter {
                from: Some(Utc::now() - chrono::Duration::days(1)),
                to: Some(Utc::now() + chrono::Duration::days(1)),
                limit: Some(2),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(window.len(), 2);

        // Another org sees nothing.
        let other = list_audit_logs(&pool, rp_domain::new_id(), &AuditLogFilter::default())
            .await
            .unwrap();
        assert!(other.is_empty());
    }
}
