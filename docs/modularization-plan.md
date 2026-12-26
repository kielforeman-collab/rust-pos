# Rust POS — Crate & Module Modularization Plan

**Created:** Dec 25, 2026  
**Baseline commit:** `a3a09b0` (`main`, workspace `v1.6.2`, `pos-egui v0.29.0`)  
**Companion docs:** [`docs/gemini-security-audit.md`](gemini-security-audit.md), [`plan.md`](../plan.md)

---

## Executive Summary

Across **25 Cargo workspace members** (**139,016 src LOC** + **37,780 test LOC**), **19 crates are already lean and well-scoped** (`334`–`5,292` LOC each). Code bloat and compile-time drag are sharply concentrated in **4 members (67.5% of all Rust source code)** plus one monolithic Tauri entry file:

| Member | Src LOC | Test LOC | Src Files | Internal Deps | Downstream Dependents | Primary Issue |
|---|---:|---:|---:|---:|---:|---|
| `crates/rp-edge` | **36,473** | 24,622 | 74 | 16 | 3 (`rp-server`, `pos-egui`, `src-tauri`) | God crate mixing domain orchestration, backup/S3 replication, the entire Axum HTTP layer (`13.9k` LOC), and a `3,858`-line `http/tests.rs` inside `src/`. |
| `apps/pos-egui` | **24,226** | 0 | 25 | 5 | 0 (binary) | 6 monolithic files >1,100 LOC, led by `selftest.rs` (`3,142` LOC compiled into release builds), `screens/settings.rs` (`2,897`), and `main.rs` (`2,370`). |
| `crates/rp-db` | **18,021** | 6,105 | 35 | 5 | **13** | Compile-time choke point: 13 crates depend on it, so editing `merge.rs` (`2,318` LOC) or `repos.rs` (`1,602` LOC) triggers a workspace-wide rebuild cascade. |
| `crates/rp-reports` | **15,094** | 0 | 20 | 4 | 4 | Mixes pure SQL reports, 8 duplicated `csv_field` helpers, Typst PDF subprocess rendering, and `standard.rs` (`1,866` LOC holding 6 reports). |
| `apps/pos-desktop/src-tauri` | **2,259** | 0 | 3 | 8 | 0 (binary) | 93% of the crate (`2,091` LOC) lives in a single `src/lib.rs`. |

### Refactoring Guardrails
- **Pure structural refactors:** Each phase/PR changes zero runtime behavior, HTTP routes, JSON wire shapes, or SQL schemas.
- **Keep PRs small & bisectable:** Split each phase into 1–2 focused PRs rather than one giant move.
- **No circular dependencies:** Maintain a strict DAG:
  `rp-domain` / `rp-auth` → `rp-db-core` → `rp-db` / `rp-merge` / `rp-backup` / `rp-reports` → `rp-edge` → `rp-edge-http` → binaries (`rp-server`, `pos-egui`, `pos-desktop/src-tauri`).
- **Mandatory verification gate per PR:**
  1. `cargo fmt --all -- --check`
  2. `cargo clippy --workspace --all-targets -- -D warnings`
  3. `cargo test --workspace` (plus `pos-egui --selftest-checkout` where applicable)
  4. Verify `crates/*/src` float-money CI gate remains green.

---

## Phase 1 — Split `rp-edge` into `rp-backup`, `rp-edge-http`, and Lean `rp-edge`

**Current state:** `36,473` src LOC across 74 files, 16 internal `rp-*` dependencies.  
**Target state:** Three focused crates (`rp-backup` ~1.3k, `rp-edge-http` ~10k src + external `tests/`, `rp-edge` ~21k organized by domain).

### 1A. Extract `crates/rp-backup` (~1,320 LOC)
- **Move out of `rp-edge`:**
  - `crates/rp-edge/src/backup.rs` (`498` LOC) → `crates/rp-backup/src/lib.rs` (or `snapshot.rs`)
  - `crates/rp-edge/src/backup_replica.rs` (`822` LOC) → `crates/rp-backup/src/replica.rs`
  - `crates/rp-edge/tests/{backup_restore.rs, backup_replication.rs, backup_replication_env.rs}` → `crates/rp-backup/tests/`
- **Dependencies:** Only `rp-db`, `sqlx`, `chrono`, `sha2`, `uuid`, `serde`, `serde_json`, `thiserror`, and the minimal S3 HTTP client — zero dependency on Axum, payments, hardware, or checkout.
- **External callers to update (only 2 non-test locations):**
  - `crates/rp-server/src/edge.rs:73-74` (`db_path_for_url`, `apply_pending_restore`)
  - `crates/rp-server/src/ops.rs:120-137` (`BACKUP_JOB_NAME`, `run_scheduled_backup`, `sqlite_db_path`, `backups_dir_for_db`, `replica_summary`)
  - `apps/pos-desktop/src-tauri/src/lib.rs:111-112` (`db_path_for_url`, `apply_pending_restore`)
  - `crates/rp-edge/src/http/admin.rs` (calls into `rp_backup::*`)

### 1B. Extract `crates/rp-edge-http` (~10k src LOC + external `tests/`)
- **Move out of `rp-edge`:**
  - `crates/rp-edge/src/http/` (`29` files, `13,893` LOC total) → `crates/rp-edge-http/src/`
  - Relocate `http/tests.rs` (`3,858` LOC) **out of `src/`** into domain-grouped integration test files under `crates/rp-edge-http/tests/` (e.g., `auth_http.rs`, `checkout_http.rs`, `inventory_http.rs`, `reports_http.rs`, `admin_http.rs`).
  - Move HTTP-only integration tests from `crates/rp-edge/tests/` (`cookie_auth.rs`, `csrf_protection.rs`, `admin_sync_http.rs`, `pod_photo_http.rs`, `sync_conflicts_http.rs`, `phase7_http_auth.rs`, etc.) to `crates/rp-edge-http/tests/`.
- **Dependencies:** `rp-edge-http` depends on `rp-edge`, `rp-backup`, `rp-auth-http`, `rp-auth`, `rp-db`, `axum`, `tower`, `futures-util`. `rp-edge` drops `axum`, `rp-auth-http`, and `futures-util` entirely!
- **External callers to update (only 3 non-test locations):**
  - `crates/rp-server/src/edge.rs` (calls `rp_edge_http::router_with_hardening`)
  - `apps/pos-desktop/src-tauri/src/lib.rs:195` (`rp_edge_http::router_from_arc`)
  - `apps/pos-egui/src/edge_client.rs:48` (`rp_edge_http::router`)
- **Transition note:** Keep `crates/rp-edge/src/http/mod.rs` (`1,594` LOC) split into `router.rs` (route assembly by domain group) + `helpers.rs` (`err_response`, `csv_response`, `ws_handler`) + `mod.rs` (exports). Also split `admin.rs` (`1,219` LOC) into `admin/{mod,store,hardware,users,backups}.rs`.

### 1C. Group `rp-edge` Root Feature Files into Submodules
Organize the 30 flat root `.rs` files in `crates/rp-edge/src/` into clear subdirectories (keeping `pub use` re-exports in `lib.rs` so external callers stay source-compatible):
- `sales/` — `counter.rs`, `pricing.rs`, `invoice.rs`, `spiffs.rs`, `discount_cards.rs`, `item_prompts.rs`, `return_reason_codes.rs`, `till_closeout.rs`
- `customers/` — `customers.rs`, `ar.rs`, `crm.rs`, `tax_exempt_groups.rs`, `portal.rs`
- `ops/` — `delivery.rs`, `fulfilment.rs`, `edi.rs`, `email.rs`, `scheduling.rs`, `hw.rs`, `bi.rs`, `merge.rs`

### Phase 1 Exit Criteria
- `rp-edge` no longer depends on `axum` or `rp-auth-http`.
- Editing an HTTP handler in `rp-edge-http` no longer recompiles `rp-edge`.
- Zero `tests.rs` files >1,000 LOC inside `src/`.
- Full workspace tests, clippy, and fmt pass.

---

## Phase 2 — De-bottleneck `rp-db` (`rp-db-core`, `rp-merge`, Entity Repos)

**Current state:** `18,021` src LOC across 35 flat files, depended on by **13 workspace crates**. Any edit to `merge.rs` (`2,318` LOC) or `product_import.rs` (`976` LOC) forces Cargo to recompile almost the entire workspace.

### 2A. Extract `crates/rp-db-core` (~2,800 LOC)
Move foundational, slow-changing primitives into `crates/rp-db-core`:
- Pool & migrations: `connect`, `migrate`, `Dialect`, `DbError`, `redact_db_url`, `migrations/{sqlite,postgres}/`
- Row-decoding helpers (`uuid_str`, `opt_text_col`, `dec_col`, `bool_col`, etc.)
- Domain-split model structs (breaking up the `1,130`-line `models.rs` into `models/{mod,org,catalog,customer,sales,inventory,ar,auth,ops}.rs`)
- Core auth/session repos (`auth.rs` `1,129` LOC → split into `auth/{users,sessions,service_tokens,setup}.rs`)

**Immediate compile-time win:** `rp-auth-http`, `rp-mcp`, and `rp-migrator` can depend on `rp-db-core` (plus narrow repo traits/functions) instead of the entire 18k-line `rp-db`.

### 2B. Extract `crates/rp-merge` (~2,318 LOC)
- Move `crates/rp-db/src/merge.rs` (`2,318` LOC) into a dedicated crate `crates/rp-merge` split cleanly into:
  - `src/inventory_fk.rs` (authoritative FK table lists)
  - `src/preview.rs` (count & total preview engine)
  - `src/customer.rs` (customer merge + collision rules)
  - `src/product.rs` (product merge + collision rules)
  - `src/remote.rs` (`apply_remote_merge` for sync)
- **Dependents:** Only `rp-edge`, `rp-sync`, and `rp-edge-http` need `rp-merge`. The other 10 `rp-db` consumers stop compiling 2.3k lines of merge code entirely.

### 2C. Split `rp-db/src/repos.rs` (`1,602` LOC) and Group Repos
- Break `repos.rs` into entity-focused modules:
  - `repos/org_store.rs`
  - `repos/products.rs`
  - `repos/customers.rs`
  - `repos/pricing.rs`
  - `repos/ar_entries.rs`
- Re-export all existing public functions from `rp-db/src/lib.rs` so existing `rp_db::*` call sites remain untouched during migration.
- Consider moving CSV/spreadsheet import validation out of `rp-db/src/product_import.rs` (`976` LOC) into `rp-edge` (or `rp-migrator`) so `rp-db` stays focused on persistence.

### Phase 2 Exit Criteria
- `rp-db` split cleanly into `rp-db-core`, `rp-merge`, and entity-organized `rp-db` (no single file >800 LOC).
- `rp-auth-http` depends on `rp-db-core`, not full `rp-db`.
- All 49 SQLite + Postgres migrations continue to run identically (`migrate_schema` and `postgres_hq_round_trip` green).

---

## Phase 3 — Modularize `apps/pos-egui` (`24,226` LOC)

**Current state:** 25 files, 6 of them >1,100 LOC, with `3,142`-line `selftest.rs` compiled unconditionally into the release binary.

### 3A. Cargo Feature-Gate `selftest.rs` (`3,142` LOC)
- Add `[features]` in `apps/pos-egui/Cargo.toml`:
  ```toml
  [features]
  default = []
  selftest = []
  ```
- Guard `#[cfg(feature = "selftest")] mod selftest;` and the `"--selftest-checkout"` CLI arm in `apps/pos-egui/src/main.rs:232,2245` (when disabled, print a clear message instructing `--features selftest`).
- Split `selftest.rs` itself into `selftest/{mod,till,pricing,settings,drafts,uoms}.rs` so adding new slice assertions doesn't grow one 3k-line function.
- **Payoff:** Removes 3,142 LOC (13% of the crate) from production binaries and speeds up every normal `cargo build -p pos-egui`.

### 3B. Split `screens/settings.rs` (`2,897` LOC) by Tab
`settings.rs` already dispatches cleanly on `self.settings_tab` (`0..=7`). Convert it into `apps/pos-egui/src/screens/settings/`:
- `mod.rs` — tab bar + lazy-load dispatch (`SETTINGS_TABS`)
- `store.rs` — Tab 0 (Store profile & currency)
- `tax_eco.rs` — Tab 1 (Tax & eco-fee rates)
- `users.rs` — Tab 2 (Users, roles, PINs, service tokens)
- `hardware.rs` — Tab 3 (Printers, terminal provider, diagnostics)
- `pricing.rs` — Tab 4 (Price levels, rules, promotions, prompts, discount cards)
- `tint_mcp.rs` — Tab 5 (ColorX / Sansin MCP commands — natural place to add Admin role gate from audit `S4`)
- `ops_admin.rs` — Tab 6 (Backups, audit log viewer, sync conflicts, SMTP settings)
- `about.rs` — Tab 7 (Theme, version, diagnostics info)

### 3C. Split Remaining Large `pos-egui` Files
- **`main.rs` (`2,370` LOC):** Extract `App` struct definition + initialization into `state.rs`, pure pricing/tender/validation helpers (lines `725–1020`) into `till_math.rs`, and CLI arg / screenshot harness handling into `cli.rs`. Keep `main.rs` <400 LOC (`main()` + `eframe::App::ui` shell).
- **`screens/till.rs` (`1,944` LOC):** Split into `screens/till/{mod,catalog_pane,tender_modal,discounts,customer_bar}.rs` alongside existing `till_ticket.rs` and `till_ops.rs`.
- **`screens/price_ops.rs` (`1,668` LOC):** Split into `price_ops/{mod,matrix,promotions,import}.rs`.
- **`screens/modals.rs` (`1,304` LOC):** Split into `modals/{mod,doc_preview,login,override_pin,prompts}.rs`.

### Phase 3 Exit Criteria
- No file in `apps/pos-egui/src/` exceeds ~700 LOC.
- Release build (`cargo build --release -p pos-egui`) excludes `selftest`.
- `cargo run -p pos-egui --features selftest -- --selftest-checkout` passes end-to-end.

---

## Phase 4 — Modularize `crates/rp-reports` (`15,094` LOC)

**Current state:** 20 flat root files; `standard.rs` is `1,866` LOC; `csv_field` is duplicated in 8 files; Typst PDF subprocess rendering is mixed into query crates.

### 4A. Shared `csv.rs` & `tz.rs` Utilities
- Extract `store_timezone`, `parse_timezone`, `local_date`, `local_hour`, `local_today` from `standard.rs:66-105` into `crates/rp-reports/src/tz.rs`.
- Extract a single formula-safe `csv_field` into `crates/rp-reports/src/csv.rs` and delete all 8 duplicated private copies (`credit_hold.rs`, `inventory_history.rs`, `inventory_valuation.rs`, `price_exceptions.rs`, `sales_reports.rs`, `same_store.rs`, `slow_stock.rs`, `voided_duplicates.rs`) — also closes security audit finding **S6**.

### 4B. Split `standard.rs` (`1,866` LOC) into Per-Report Modules
Convert `standard.rs` into `crates/rp-reports/src/standard/`:
- `mod.rs` (re-exports)
- `sales_breakdown.rs` (`sales_breakdown_report` + CSV)
- `gross_margin.rs` (`gross_margin_report` + CSV)
- `returns_by_reason.rs` (`returns_by_reason_report` + CSV)
- `open_documents.rs` (`open_documents_aging_report` + CSV)
- `shrinkage.rs` (`shrinkage_report` + CSV)

### 4C. Isolate Typst PDF Rendering Behind a `pdf` Module / Feature
- Move Typst binary discovery, escaping (`escape_typst`), and subprocess execution from `statement.rs` (`1,180` LOC) and `kpi.rs` (`1,339` LOC) into `crates/rp-reports/src/pdf/` (`mod.rs`, `typst.rs`, `statement_pdf.rs`, `kpi_pdf.rs`) gated by a default-on Cargo feature `pdf` (allowing pure-data callers to opt out of subprocess/temp-dir PDF machinery).
- Keep `statement.rs` and `kpi.rs` focused on pure `Decimal` aggregation and data assembly.

### Phase 4 Exit Criteria
- Single canonical `csv_field` across the entire crate.
- No file in `crates/rp-reports/src/` exceeds ~800 LOC.
- `cargo test -p rp-reports` (both default features and `--no-default-features`) passes cleanly.

---

## Phase 5 — Modularize `apps/pos-desktop/src-tauri` (`2,259` LOC)

**Current state:** `2,091` of `2,259` LOC (93%) live in `apps/pos-desktop/src-tauri/src/lib.rs`, combining embedded edge bootstrap, backup restore hooks, hardware bridges, and ~40 `#[tauri::command]` wrappers.

### Target Layout (`apps/pos-desktop/src-tauri/src/`)
- `lib.rs` (~150 LOC) — Tauri builder, `invoke_handler!` registration, module wiring
- `app_state.rs` — `PosApp` struct, embedded `Edge` startup (`127.0.0.1:0`), pending backup restore hook, auth token state
- `commands/mod.rs` — shared error conversion + re-exports
- `commands/auth.rs` — login, counter-switch, override-verify, logout, status
- `commands/checkout.rs` — `price_preview`, `checkout`, `park_hold`/`list_holds`/`resume_hold`, `record_quote`, `record_layaway`, `record_return`, `void_transaction`, `open_till`, `close_till`
- `commands/catalog.rs` — `search_products`, `list_price_levels`, customer & AR IPC commands
- `commands/hardware.rs` — `set_provider`, `scan_barcode`, `last_receipt_text`, printer/drawer bridges
- `commands/sync.rs` — `sync_state`, `sync_now`

### Phase 5 Exit Criteria
- `src-tauri/src/lib.rs` drops from `2,091` LOC to ~150 LOC.
- Zero IPC command signature or JS-side `@tauri-apps/api` invoke name changes.
- `cargo check -p pos-desktop` / Tauri CI build green (Linux + Windows).

---

## Target Outcome & PR Sequencing

| Order | PR Scope | Key Metric Win | Risk |
|---|---|---|---|
| **PR 1** | Phase 1A (`rp-backup`) | Isolates `1,320` LOC backup/S3 code from `rp-edge` | Low |
| **PR 2** | Phase 1B (`rp-edge-http` + external `tests/`) | Cuts `rp-edge` by ~14k LOC; removes `axum` from `rp-edge` | Medium |
| **PR 3** | Phase 1C (`rp-edge` root grouping) | Replaces 30 flat files with 3 domain dirs | Low |
| **PR 4** | Phase 2A–B (`rp-db-core` + `rp-merge`) | Breaks 13-crate rebuild cascade on `rp-db` edits | Medium |
| **PR 5** | Phase 2C (`rp-db/src/repos/` split) | Eliminates `1,602`-line `repos.rs` monolith | Low |
| **PR 6** | Phase 3A–B (`pos-egui` `selftest` feature + `settings/` split) | Drops `3,142` LOC from release binary; splits `2,897`-line settings | Low |
| **PR 7** | Phase 3C (`pos-egui` `main.rs`, `till/`, `price_ops/`, `modals/`) | Every `pos-egui` file <700 LOC | Low |
| **PR 8** | Phase 4 (`rp-reports` `csv.rs`, `standard/`, `pdf/`) | Eliminates 8× CSV duplication (fixes `S6`); splits `1,866`-line `standard.rs` | Low |
| **PR 9** | Phase 5 (`pos-desktop/src-tauri` `commands/` split) | Shrinks `lib.rs` from `2,091` LOC to ~150 LOC | Low |

**Secondary follow-ups (optional, after Phases 1–5):**
- Split `crates/rp-sync/src/reference.rs` (`1,392` LOC) and `db.rs` (`1,202` LOC) into sub-modules.
- Split `crates/rp-payments/src/stripe.rs` (`1,173` LOC) and `moneris.rs` (`1,172` LOC) into client / protocol / tests modules.
