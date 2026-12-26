//! `rp-db` — sqlx repositories & migrations (Phase 1, v0.2).
//!
//! Two dialects, one repository implementation, one SQL text:
//!
//! * PostgreSQL HQ — `migrations/postgres/` (same tables as SQLite;
//!   ids, money, timestamps, dates and JSON are stored as TEXT, the
//!   same encoding SQLite uses).
//! * SQLite edge — `migrations/sqlite/` (same tables; UUID/JSON as TEXT,
//!   timestamps as RFC 3339 text, booleans as INTEGER 0/1).
//!
//! Repositories run over [`sqlx::AnyPool`] with `$N` placeholders.
//! sqlx's `Any` driver does NOT rewrite `?` placeholders — they reach
//! PostgreSQL literally, where `?` is the JSONB operator, so every
//! query syntax-errors there (proven live 2026-11-26). `$N` works on
//! both dialects: natively on PostgreSQL, and as named parameters
//! bound positionally on SQLite. No `query!` macros are
//! used, so the workspace builds with `SQLX_OFFLINE=true` and no live
//! database (see `.cargo/config.toml`).
//!
//! Why TEXT columns on PostgreSQL? The `Any` driver can only decode
//! Bool, integers, floats, Bytea and Text from Postgres, and it sends
//! text binds typed as TEXT, which Postgres refuses to assign into
//! uuid / numeric / timestamptz / date / jsonb columns. Native PG
//! types would need per-parameter `CAST`s and per-column CAST reads,
//! which SQLite destroys (`CAST(uuid-text AS UUID)` yields 0).
//! TEXT keeps one SQL text for both dialects; money stays exact
//! (decimal strings), UUIDs stay hyphenated, timestamps stay
//! RFC 3339. Native PG types are a future data-layer phase, not a
//! Phase 8 item.
//!
//! Phase 0 tests exercise the SQLite path end-to-end. The PostgreSQL
//! path is covered live since Phase 8 (`tests/pg_repos.rs`, gated on
//! a running PG 16+ via `RUST_POS_TEST_PG_URL` or
//! `/tmp/rust-pos-pg-url.txt`).
//! See `repos.rs` for why ids/money/timestamps cross the driver as text.
//!
//! Phase 1 adds the spec §5.5 tables (`transactions`,
//! `transaction_lines`, `inventory_ledger`, `till_sessions`,
//! `payments`, `sync_outbox`, `sync_state`) in migration `0002_phase1`
//! and the repositories in [`transactions`] and [`inventory`]. Write
//! functions there are generic over any sqlx executor, so a caller can
//! run them inside one transaction (`&mut *tx`) or standalone
//! (`&pool`).
//!
//! Phase 2 adds the repositories in [`tint`]: color search, colorant
//! catalog CRUD, and formula lookup by id / color / customer history
//! (formula tracking only — machine tinting was dropped Nov 26, 2026;
//! legacy `0003_phase2` migration stays intact for existing schemas).
//!
//! Phase 3 adds the contractor AR repositories in [`ar`]:
//! charge-account credit fields, customer jobs, AR allocations,
//! statements, inventory transfers, physical counts and reorder
//! points (migration `0005_phase3`).
//!
//! Phase 4 adds the CRM + delivery repositories in [`crm`]:
//! activity log, appointments, saved views, deliveries and
//! proof-of-delivery rows (migration `0006_phase4`), plus the
//! domain-rule repositories in [`delivery`] (validated
//! transitions with an audit trail, POD-gated close-out,
//! dispatch board, packing slips) and [`crm_reports`]
//! (reminder tickler, overlap-checked appointments,
//! lapsed-contractor report, saved-view evaluation) on migration
//! `0007_phase4_crm_delivery` (delivery events, packing slips,
//! dispatch priority / vehicle, POD photo time).
//!
//! Phase 6 adds the Scheduling+ repositories in [`scheduling`]:
//! shift templates, staff shifts and timeclock entries
//! (migration `0011_phase6`).
//!
//! Phase 7 adds the auth-core repositories in [`auth`]: users
//! (create / lookup / credential-hash setters / portal-customer
//! link) and sessions (insert / lookup by token hash / revoke /
//! list), plus the DB-backed login services (`login_with_password`,
//! `login_with_pin`, `login_with_badge`, `login_portal`,
//! `verify_manager_override`, `validate_session_token`) built on
//! the pure verification in `rp-auth` (migration `0012_phase7`:
//! `roles` seed, `users.portal_customer_id`, `sessions`).
//!
//! SQLite (edge) FK note: the edge schema deliberately omits FOREIGN
//! KEY references to HQ reference data (stores, users, customers,
//! jobs, products) — the edge must keep selling when that data has
//! not synced down yet (sqlx enables SQLite FK enforcement by
//! default, so a reference would block the sale). PostgreSQL (HQ)
//! enforces the full FK graph from spec §5. Edge-owned chains
//! (`transaction_lines` / `payments` → `transactions`,
//! `transfer_lines` → `inventory_transfers`, `count_lines` →
//! `physical_counts`) are still enforced in SQLite.

pub mod ar;
pub mod crm;
pub mod crm_reports;
pub mod delivery;
pub mod discount_cards;
pub mod email_log;
pub mod fulfilment;
pub mod inventory;
pub mod item_prompts;
pub mod job_runs;
pub mod mobile_idempotency;
pub mod order_deposits;
pub mod portal;
pub mod product_import;
pub mod product_uoms;
pub mod promotions;
pub mod purchase_orders;
pub mod repos;
pub mod return_reason_codes;
pub mod scheduling;
pub mod spiffs;
pub mod store_settings;
pub mod tax_exempt_groups;
pub mod till_closeout;
pub mod tint;
pub mod transactions;
pub mod vendors;
pub mod voided_duplicates;

pub use ar::*;
pub use crm::*;
pub use crm_reports::*;
pub use delivery::*;
pub use discount_cards::*;
pub use email_log::*;
pub use fulfilment::*;
pub use inventory::*;
pub use item_prompts::*;
pub use job_runs::*;
pub use mobile_idempotency::*;
pub use order_deposits::*;
pub use portal::*;
pub use product_import::*;
pub use product_uoms::*;
pub use promotions::*;
pub use purchase_orders::*;
pub use repos::*;
pub use return_reason_codes::*;
pub use rp_db_core::auth::*;
pub use rp_db_core::models::*;
pub use rp_db_core::{
    AnyPool, Dialect, audit, auth, codec, connect, error, install_drivers, migrate, models,
    org_store, redact_db_url,
};
pub use rp_db_core::{
    AuditLogEntry, AuditLogFilter, DbError, NewAuditLog, OVERRIDE_ACTION_BELOW_COST,
    OVERRIDE_TOKEN_TTL_MINUTES, OverrideRedemption, OverrideTokenScope,
    consume_override_token_exec, customer_opened_dates, insert_audit_log_exec, list_audit_logs,
    mint_override_token, peek_override_token, record_audit_log,
};
pub use scheduling::*;
pub use spiffs::*;
pub use store_settings::*;
pub use tax_exempt_groups::*;
pub use till_closeout::*;
pub use tint::*;
pub use transactions::*;
pub use vendors::*;
pub use voided_duplicates::*;
