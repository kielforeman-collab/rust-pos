# Rust POS — Gemini Security & Performance Audit (`v1.6.2` / `pos-egui v0.29.0`)

**Audit date:** Dec 25, 2026  
**Audited commit:** `7117ead` (`main`, post-PR #62 / Slice 27 egui `v0.29.0`)  
**Scope:** Workspace crates (`23 rp-*` crates incl. `rp-edge`, `rp-api`, `rp-auth`, `rp-auth-http`, `rp-db`, `rp-reports`, `rp-mcp`, `rp-mail`, `rp-hw`, `rp-sync`), native desktop client (`apps/pos-egui`), and web frontends (`apps/pos-desktop`, `apps/mobile-pwa`, `apps/web-portal`, `apps/web-storefront`).  
**Companion document:** [`docs/security-review-v1.0.md`](security-review-v1.0.md)

---

## Executive Summary

The codebase maintains strong baseline engineering hygiene: SQL queries across production crates are parameterized, no `unsafe` blocks exist in production code (test-only env helpers only), web frontends avoid `dangerouslySetInnerHTML`/`eval`, `httpOnly` + double-submit CSRF cookies are implemented, Typst statement rendering escapes markup characters (`escape_typst`), and backup restore enforces strict filename validation.

The audit identified **6 security findings** (1 High, 4 Medium, 1 Low, plus standing infra finding F9) and **5 performance/reliability findings** (1 Critical, 2 High, 2 Medium). The highest-priority issues are:

1. **Public wholesale cost and margin disclosure** on unauthenticated storefront/BOPIS endpoints (`GET /catalog/products`, `GET /bopis/orders/{id}`), plus unthrottled public `POST /bopis/orders`.
2. **Quadratic $O(P \times L)$ inventory balance aggregation** in `rp-db::inventory_balances`, triggered on every counter product search (`GET /pos/products/search`).
3. **Blocking CPU, disk, subprocess, and TCP I/O directly on Tokio async worker threads** (zero `tokio::task::spawn_blocking` across the workspace).
4. **Full-history table scans** across 15+ BI report and edge paths that load every historical transaction/ledger row and filter dates in Rust.

---

## Verified Controls (What Passed)

- **Parameterized SQL:** All runtime database queries use bound parameters (`$1..$N`); `format!` in SQL is limited to static table/column allowlists or generated placeholder lists.
- **Memory safety:** Zero `unsafe` blocks in non-test production Rust (`crates/*/src`, `apps/pos-egui/src`).
- **Money representation:** `rust_decimal::Decimal` is enforced across financial paths (the only `f64` in `crates/*/src` is non-money `share_pct` in `rp-reports/src/dashboard.rs`).
- **Cookie & CSRF hardening:** Browser sessions use `httpOnly` + `SameSite=Lax` cookies paired with double-submit `X-CSRF-Token` validation on cookie-authenticated mutations (`crates/rp-auth-http/src/csrf.rs`), and leftover `localStorage` tokens are actively scrubbed.
- **XSS posture:** No `dangerouslySetInnerHTML`, `innerHTML`, or `eval(` calls in `apps/{pos-desktop,mobile-pwa,web-portal,web-storefront}/src`.
- **Typst escaping:** `crates/rp-reports/src/statement.rs:125-137` (`escape_typst`) escapes `\`, `#`, `$`, `*`, `_`, `` ` ``, `<`, `>`, `@`, `[`, `]`, `{`, `}` before interpolating customer/org strings into `.typ` templates.
- **Backup path validation:** `crates/rp-edge/src/backup.rs:174-180` (`is_backup_file_name`) restricts restore names to `rust-pos-backup-*.db` with no path separators or `..`.
- **ConnectInfo wiring:** Production `axum::serve` call sites (`rp-edge`, `rp-api`, `rp-server`, `pos-desktop/src-tauri`, `pos-egui`) all use `.into_make_service_with_connect_info::<SocketAddr>()`.

---

## Security Findings

### S1 — High: Public Wholesale Cost & Margin Disclosure + Unthrottled BOPIS Writes

- **Locations:**
  - `crates/rp-edge/src/http/mod.rs:850-855` (public router)
  - `crates/rp-edge/src/http/portal.rs:124-146` (`catalog_products`, `bopis_order_create`, `bopis_order_get`)
  - `crates/rp-db/src/models.rs:182-217` (`Product`), `crates/rp-db/src/models.rs:746-766` (`TransactionLine`)
- **Details:**
  - `GET /catalog/products` is unauthenticated and serializes full `Vec<rp_db::models::Product>` records directly, exposing internal wholesale `standard_cost`, `avg_cost`, `min_margin_pct`, `primary_vendor_id`, and `department_id` to any unauthenticated caller. It also has no pagination or row cap, returning the entire catalog per request.
  - `GET /bopis/orders/{id}` is unauthenticated and returns `BopisOrderView` containing full `TransactionLine` structs (including `base_unit_cost` and `tint_unit_cost`) alongside guest PII (`pickup_name`, `contact`).
  - `POST /bopis/orders` is unauthenticated and outside `rate_limited_auth`, permitting unbounded order creation, stock commitment, and payment-provider calls.
- **Recommended fix:**
  - Introduce a stripped `PublicCatalogProduct` DTO (SKU, name, list price, UOM, category, sheen, volume, active flag — zero cost/margin/vendor fields) with `limit`/`offset` pagination.
  - Strip cost fields from `BopisOrderView` and require a signed pickup lookup token (or order code + contact verification) on `GET /bopis/orders/{id}`.
  - Apply per-IP rate limiting to `POST /bopis/orders` and `GET /catalog/products`.

---

### S2 — Medium: Reusable, Unscoped 15-Minute Manager Override Window

- **Location:** `crates/rp-edge/src/edge/checkout.rs:190-218` (`Edge::enforce_below_cost_manual_discounts`)
- **Details:**
  - Below-cost manual discounts accept a client-supplied `price_override_approver_id` whenever that user holds `PosPriceOverride` **and** *any* `override` audit row exists for that approver within the past 15 minutes (`rp_db::recent_override_approval`).
  - The approval is not single-use, not bound to the requesting cashier/session, and not bound to a specific ticket, product, or discount threshold. One manager PIN entry at any register allows unlimited below-cost sales for 15 minutes by any cashier who supplies that manager's UUID.
- **Recommended fix:**
  - Have `POST /pos/auth/override-verify` mint a short-lived, single-use override token stored server-side and bound to `(requesting_session_id, action, optional_scope)`.
  - Require checkout (and future cashier-void flows) to present that token and atomically mark it consumed inside the transaction.

---

### S3 — Medium: Unbounded Rate-Limiter Bucket Growth & Mutex Scan Under >1,024 IPs

- **Location:** `crates/rp-auth-http/src/hardening.rs:189-215` (`AuthRateLimiter::check`)
- **Details:**
  - When `map.len() > MAX_RATE_LIMIT_BUCKETS` (`1024`), `check()` runs `map.retain(|_, b| now.duration_since(b.window_start) < window)` and then inserts the new `client_key` unconditionally.
  - If more than 1,024 distinct IPs hit auth routes within one 60-second window (or spoofed `X-Forwarded-For` headers arrive when `RP_TRUST_PROXY_HEADERS=true`), none are expired, so the `HashMap` grows without bound while running an $O(N)$ `retain()` pass under a `std::sync::Mutex` on every request.
- **Recommended fix:**
  - Enforce a hard upper bound on bucket count (LRU or oldest-entry eviction when full, or a bounded LRU/ring structure), and document that `RP_TRUST_PROXY_HEADERS=true` must only be enabled when a reverse proxy strictly overwrites `X-Forwarded-For`.

---

### S4 — Medium: Un-gated Arbitrary Command Execution in `pos-egui` Tint MCP Settings

- **Locations:**
  - `apps/pos-egui/src/screens/settings.rs:919-965` (Settings tab 5 UI + "Test Sansin" button)
  - `apps/pos-egui/src/screens/settings.rs:1965-1999` (`save_mcp_commands`)
  - `apps/pos-egui/src/mcp.rs:60-75`, `207-218`, `366-375` (`Command::new(prog).args(parts)`)
- **Details:**
  - Any signed-in user in `pos-egui` (including non-admin counter roles) can enter an arbitrary command and arguments into `ColorX MCP command` / `Sansin MCP command`, persist it to the local GUI config file, and immediately execute it as the POS OS user via the **Test Sansin** button or subsequent tint lookups.
- **Recommended fix:**
  - Gate viewing/editing Tint MCP commands in `pos-egui` to `SystemAdmin` (or `Admin`/`Manager`), and validate the executable against an allowlisted binary name (`colorx-mcp`, `tint-mcp`) or reject arbitrary flags/paths outside approved directories.

---

### S5 — Medium: Plaintext SMTP Credentials in SQLite and Backups

- **Locations:**
  - `crates/rp-db/src/store_settings.rs:164-174` (`upsert_store_smtp_settings`)
  - `crates/rp-edge/src/backup.rs:260-315`, `crates/rp-edge/src/backup_replica.rs:360-415`
- **Details:**
  - Although `store_smtp_settings.password` is properly omitted from HTTP responses, `Debug` output, and audit logs, it is stored as plaintext `TEXT` in the SQLite database. Every local backup (`backups/rust-pos-backup-*.db`) and off-machine directory/S3 replica inherits the plaintext SMTP password.
- **Recommended fix:**
  - Prefer `RP_SMTP_*` environment variables or OS keychain storage for SMTP secrets; if DB storage is required, encrypt the credential at rest using a key stored outside the database file (so backups alone do not disclose it).

---

### S6 — Low: CSV Formula Injection & Fallible Header Construction

- **Locations:**
  - `crates/rp-reports/src/standard.rs:112-118` (`csv_field`, duplicated across `credit_hold.rs`, `inventory_history.rs`, `inventory_valuation.rs`, `price_exceptions.rs`, `sales_reports.rs`, `same_store.rs`, `slow_stock.rs`, `voided_duplicates.rs`)
  - `crates/rp-edge/src/http/mod.rs:623-632` (`csv_response`)
- **Details:**
  - `csv_field` quotes `,`, `"`, `\r`, and `\n` but does not neutralize spreadsheet formula prefixes (`=`, `+`, `-`, `@`, `\t`) in user-supplied fields (customer names, product descriptions, invoice notes). When opened in Excel or LibreOffice Calc, crafted values can evaluate as formulas.
  - `csv_response` builds `Content-Disposition` with `.unwrap()`, which would panic if any caller passes an invalid HTTP header character in a filename.
- **Recommended fix:**
  - Consolidate into one shared `csv_field` helper that prefixes leading `=`, `+`, `-`, `@`, `\t`, `\r` (except plain numeric values) with a single quote `'` before quoting.
  - Sanitize filenames (alphanumeric, `-`, `_`, `.`) and avoid `.unwrap()` in `csv_response`.

---

### Standing Infrastructure Item (Open from `security-review-v1.0.md`)

- **F9 — TLS/mTLS & `RP_COOKIE_SECURE=true`:** `rp-edge` and `rp-api` serve plain HTTP by default with `Secure` disabled on session/CSRF cookies (`crates/rp-auth-http/src/lib.rs:241-247`). Terminate TLS at a reverse proxy (Caddy/nginx/Traefik) and set `RP_COOKIE_SECURE=true` before any non-LAN exposure.

---

## Performance & Reliability Findings

### P1 — Critical: Quadratic $O(P \times L)$ Scan in `inventory_balances` Triggered on Every Counter Search

- **Locations:**
  - `crates/rp-db/src/inventory.rs:208-252` (`inventory_balances`)
  - `crates/rp-edge/src/counter.rs:86-168` (`Edge::search_products`)
- **Details:**
  - `inventory_balances` loads all products for the org (`list_products_for_org`) and **all** historical `inventory_ledger` rows for the store (`SELECT * FROM inventory_ledger WHERE store_id = $1 ORDER BY created_at ASC`), then loops over every ledger entry and performs a linear `.iter_mut().find(|b| b.product_id == entry.product_id)` across the entire product vector.
  - Complexity is $O(P \times L)$: with 3,515 products and 100,000 ledger rows (~1 year of store activity), a single call performs ~350 million UUID comparisons.
  - `Edge::search_products` calls both `list_products_for_org` and `inventory_balances` on every `GET /pos/products/search` call — even exact `sku=` or `barcode=` scans that return 1 product.
- **Recommended fix:**
  - Replace the linear `.find()` in `inventory_balances` with a `HashMap<Uuid, usize>` index ($O(P \times L) \to O(P + L)$), or aggregate balances directly in SQL (`GROUP BY product_id`).
  - Push `search_products` text/SKU/UPC filtering and `LIMIT 50` into SQL, and fetch ledger sums only for the ≤50 matched `product_id`s (mirroring the existing `inventory_balances_page` pattern).

---

### P2 — High: Full-History Table Scans Across BI Reports & Endpoints

- **Locations:**
  - `crates/rp-db/src/transactions.rs:226` (`list_transactions_for_store`), `crates/rp-db/src/repos.rs:1576` (`list_ar_entries_for_store`)
  - Callers: `rp-reports/src/{kpi.rs:234,458, dashboard.rs:272, sales_reports.rs:297, standard.rs:339,620,865, slow_stock.rs:292, tax_remittance.rs:291, eco.rs:112,157, same_store.rs:359}`, `rp-edge/src/{spiffs.rs:596, portal.rs:664, scheduling.rs:330, edge/order_deposits.rs:133,201, inventory/ar_reads.rs:140}`
- **Details:**
  - Over 15 report and edge endpoints load the entire all-time transaction or AR ledger table for a store into Rust memory and filter by date range or status in-process, even though `idx_transactions_store (store_id, created_at)` already exists.
  - As a store accumulates multi-year sales history, dashboard loads, daily reports, mobile KPIs, and spiff reports will degrade linearly in both RAM usage and response latency.
- **Recommended fix:**
  - Add date-range and status-filtered SQL queries (`WHERE store_id = $1 AND created_at >= $2 AND created_at < $3`) and migrate report/KPI loaders to fetch only the requested window.

---

### P3 — High: Blocking CPU, Disk, Subprocess & TCP I/O on Tokio Worker Threads

- **Locations:**
  - **Argon2id:** `crates/rp-db/src/auth.rs:378,811`, `crates/rp-edge/src/http/admin.rs:715,847`
  - **Full-DB RAM reads in backup/validate/replication:** `crates/rp-edge/src/backup.rs:218,280`, `crates/rp-edge/src/backup_replica.rs:367,403`
  - **Synchronous Typst subprocesses:** `crates/rp-reports/src/statement.rs:326`, `crates/rp-reports/src/kpi.rs:648`
  - **Blocking TCP printer connect:** `crates/rp-hw/src/printer.rs:129` (`std::net::TcpStream::connect_timeout`)
- **Details:**
  - There are zero `tokio::task::spawn_blocking` calls anywhere in the workspace.
  - Concurrent logins/PIN checks (Argon2id), PDF generation (`typst compile`), backup copies/checks, or an unreachable receipt printer TCP timeout directly stall Tokio worker threads serving live checkout and sync requests.
  - In addition, `validate_backup_file` (`backup.rs:218`) calls `std::fs::read(path)` — reading the entire SQLite database file into heap memory solely to check its 16-byte header (`b"SQLite format 3\0"`).
- **Recommended fix:**
  - Wrap Argon2id hashing/verification, Typst invocations, backup filesystem ops, and TCP printer writes in `tokio::task::spawn_blocking`.
  - Read only the first 16 bytes for SQLite magic validation, and stream file bytes in chunks (e.g., 64 KiB buffer) into `Sha256` instead of `std::fs::read`.

---

### P4 — Medium: `rp-mcp` N+1 Full-Ledger Queries & Non-Indexed Date Filter

- **Locations:**
  - `crates/rp-mcp/src/lib.rs:136-138` (`search_products` loop), `293-295` (`low_stock` loop), `348-359` (`on_hand`)
  - `crates/rp-mcp/src/lib.rs:242-246` (`sales_summary`)
- **Details:**
  - `search_products` calls `self.on_hand()` per matched product (up to 25 queries), and `low_stock` calls `self.on_hand()` for every reorder point in the store. Each `on_hand()` call executes `SELECT delta_on_hand FROM inventory_ledger WHERE store_id = $1 AND product_id = $2` and sums every historical row in Rust.
  - `sales_summary` filters with `substr(COALESCE(completed_at, created_at), 1, 10) = $3`, which prevents index usage on `idx_transactions_store` and forces a full scan.
- **Recommended fix:**
  - Batch `on_hand` lookups in one query over the matched `product_id`s (or a single SQL `SUM`/`GROUP BY` query).
  - Replace the `substr(...)` predicate in `sales_summary` with an index-friendly ISO-8601 range (`>= '{date}T00:00:00'` and `< '{next_date}T00:00:00'`).

---

### P5 — Medium: `pos-egui` Zombie Process Leak & Main-Thread Blocking I/O

- **Locations:**
  - `apps/pos-egui/src/mcp.rs:146,298,369` (`child.kill()` without `child.wait()`)
  - `apps/pos-egui/src/edge_client.rs:70-190` (synchronous `TcpStream` HTTP with 20s read timeout)
  - `apps/pos-egui/src/screens/modals.rs:219-231` (synchronous `lp` subprocess `wait_with_output()`)
- **Details:**
  - `mcp_call`, `SansinMcp::drop`, and `mcp_get_formula` call `let _ = child.kill();` without reaping the child via `child.wait()`, accumulating zombie (`<defunct>`) processes on Linux over long store shifts.
  - All HTTP calls to the embedded edge (`edge_client.rs`), MCP calls (`mcp_call` up to 3s), and system print calls (`lp`) execute synchronously on the egui render thread, causing UI freezes on slow reports, backups, or stalled print queues.
- **Recommended fix:**
  - Call `let _ = child.wait();` immediately after `let _ = child.kill();` in all three MCP paths.
  - Move HTTP, MCP, and `lp` operations onto a background worker thread communicating via `mpsc` channels + `ctx.request_repaint()`.

---

## Recommended Remediation Plan

1. **PR 1 — High-Impact Security Hardening:**
   - Fix **S1** (public DTOs for `/catalog/products` and `/bopis/orders/{id}`, paginate catalog, rate-limit `POST /bopis/orders`).
   - Fix **S3** (bounded `AuthRateLimiter` buckets).
   - Fix **S4** (role-gate & validate Tint MCP commands in `pos-egui`).
   - Fix **S6** (centralized formula-safe `csv_field` + safe `csv_response`).
2. **PR 2 — High-Impact Performance & Reliability:**
   - Fix **P1** (`HashMap` in `inventory_balances` + SQL-pushed `Edge::search_products`).
   - Fix **P3** (`spawn_blocking` for Argon2id, backup I/O, Typst, printer TCP; streaming SHA-256 & 16-byte magic check).
   - Fix **P4** (`rp-mcp` batched `on_hand` + indexed date range).
   - Fix **P5** (reap MCP child processes with `child.wait()`).
3. **PR 3 — Deeper Architectural Hardening:**
   - Fix **S2** (single-use scoped manager override tokens).
   - Fix **S5** (encrypt or externalize SMTP credentials out of DB backups).
   - Fix **P2** (date-bounded SQL queries for BI reports) + background I/O worker in `pos-egui` (**P5** part 2).

---

## Remediation status — Group A (S1, S3, S6, F9)

Implemented in the Group A patch (local commit on top of `a3a09b0`;
not yet merged at time of writing):

- **S1 — fixed.** `GET /catalog/products` returns stripped
  `PublicCatalogProduct` DTOs (no cost/margin/vendor/org/
  `source_metadata`), paginated via `?limit=&offset=` (default
  500, max 1000; storefront pages through). `GET
  /bopis/orders/{id}` requires `?contact=` matching the checkout
  contact (wrong/missing contact is indistinguishable from an
  unknown id) and returns a stripped view with no line costs and
  no guest PII; the staff-gated complete-pickup flow keeps the
  full view. All three public routes are per-IP rate-limited
  (`RP_PUBLIC_RATE_LIMIT_MAX`, default 120/min catalog, 10/min
  order creation, 30/min lookup). A signed pickup token remains
  a possible future strengthening; contact verification is the
  audit's accepted alternative.
- **S3 — fixed.** Rate-limiter buckets are hard-capped at 1,024
  (expired first, then oldest-window eviction); `X-Forwarded-For`
  only keys a bucket when it parses as an IP. Proxy-header trust
  requirements are documented in `docs/self-hosting.md`.
- **S6 — fixed.** One shared formula-safe `csv_field` in
  `rp-reports` (all duplicated/local copies removed; accounting
  and EDI writers mirror it), prefixing `= + - @ \t \r | %`
  fields with `'` except plain numbers. `csv_response` sanitizes
  download filenames and no longer `unwrap()`s header
  construction (BI handlers share the same helpers).
- **F9 — partially fixed (feasible app-side parts).**
  `RP_COOKIE_SECURE=true` now also emits HSTS, and edge/HQ/`rp-api`
  print a startup warning when bound beyond loopback without it;
  `docs/self-hosting.md` documents the Caddy reverse-proxy shape.
  Native in-process TLS/mTLS remains deferred — the reverse
  proxy owns certificates.
