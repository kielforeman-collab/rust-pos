//! `rp-db-core` — shared sqlx pool, embedded migrations, row codecs,
//! models, audit log, auth repositories, and org/store/user primitives.
//!
//! Extracted from `rp-db` (Phase 2) so auth/service consumers such as
//! `rp-auth-http` and `rp-mcp` do not recompile domain repositories on
//! every repository edit.

pub mod audit;
pub mod auth;
pub mod codec;
pub mod error;
pub mod models;
pub mod org_store;

pub use audit::{
    AuditLogEntry, AuditLogFilter, NewAuditLog, OVERRIDE_ACTION_BELOW_COST,
    OVERRIDE_TOKEN_TTL_MINUTES, OverrideRedemption, OverrideTokenScope,
    consume_override_token_exec, customer_opened_dates, insert_audit_log_exec, list_audit_logs,
    mint_override_token, peek_override_token, record_audit_log,
};
pub use auth::*;
pub use error::DbError;
pub use models::*;
pub use org_store::*;
pub use sqlx::AnyPool;

/// Which migration set to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Postgres,
    Sqlite,
}

/// Install the sqlx `Any` drivers (PostgreSQL + SQLite). Call once
/// before [`connect`].
pub fn install_drivers() {
    sqlx::any::install_default_drivers();
}

/// Open a pool. For `sqlite::memory:` URLs the pool is limited to a
/// single connection, because each SQLite in-memory connection is a
/// separate database.
pub async fn connect(url: &str) -> Result<AnyPool, DbError> {
    install_drivers();
    let mut options = sqlx::any::AnyPoolOptions::new();
    if url.contains(":memory:") {
        options = options.max_connections(1);
    }
    // sqlx's SQLite driver opens an existing file but does not create
    // a missing one unless `mode=rwc` is set — so a fresh
    // `sqlite:edge.db` (the form `rp-server edge --help` documents)
    // failed with "unable to open database file". Append the mode for
    // file URLs that do not already set one.
    let owned;
    let url = if url.starts_with("sqlite:") && !url.contains(":memory:") && !url.contains("mode=") {
        let sep = if url.contains('?') { '&' } else { '?' };
        owned = format!("{url}{sep}mode=rwc");
        &owned
    } else {
        url
    };
    Ok(options.connect(url).await?)
}

/// Run the embedded migrations for a dialect against a pool.
pub async fn migrate(pool: &AnyPool, dialect: Dialect) -> Result<(), DbError> {
    match dialect {
        Dialect::Postgres => {
            sqlx::migrate!("migrations/postgres").run(pool).await?;
        }
        Dialect::Sqlite => {
            sqlx::migrate!("migrations/sqlite").run(pool).await?;
        }
    }
    Ok(())
}

/// Redact the userinfo (username/password) from a database URL for
/// safe logging: `postgres://user:secret@host/db` becomes
/// `postgres://***@host/db`. SQLite URLs and URLs without userinfo
/// are returned unchanged. Callers must use this — never log a raw
/// `--db` URL — because a PostgreSQL URL carries the password.
pub fn redact_db_url(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let after_scheme = &url[scheme_end + 3..];
    // Userinfo, if any, ends at the last '@' before the first '/'.
    let path_start = after_scheme.find('/').unwrap_or(after_scheme.len());
    let Some(at) = after_scheme[..path_start].rfind('@') else {
        return url.to_string();
    };
    format!("{}://***@{}", &url[..scheme_end], &after_scheme[at + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_db_url_hides_postgres_password() {
        assert_eq!(
            redact_db_url("postgres://decor:secret123@db.internal:5432/rustpos"),
            "postgres://***@db.internal:5432/rustpos"
        );
        // Password containing '@': the userinfo runs to the LAST '@'.
        assert_eq!(
            redact_db_url("postgres://decor:p@ss@db.internal/rustpos"),
            "postgres://***@db.internal/rustpos"
        );
        // No userinfo: unchanged.
        assert_eq!(
            redact_db_url("postgres://db.internal/rustpos"),
            "postgres://db.internal/rustpos"
        );
        // SQLite URLs: unchanged.
        assert_eq!(redact_db_url("sqlite:edge.db"), "sqlite:edge.db");
        assert_eq!(redact_db_url("sqlite::memory:"), "sqlite::memory:");
    }
}
