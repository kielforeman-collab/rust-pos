# Rust POS — Project Plan

**Last updated:** Dec 19, 2026  
**Full changelog & phase archive (v0.1 → v1.6.0):** [`docs/plan-history.md`](docs/plan-history.md)  
**Security review:** [`docs/security-review-v1.0.md`](docs/security-review-v1.0.md)

---

## Current Snapshot

| Field | Value |
|---|---|
| **Repository** | <https://github.com/kielforeman-collab/rust-pos> (`main`, public) |
| **Current release** | `v1.6.0` (Dec 17, 2026, PR #17) |
| **Workspace** | 22 `rp-*` crates, Rust `1.85+` (2024 edition), Apache-2.0 OR MIT |
| **Frontends** | `pos-desktop` (absorbed `web-backoffice`), `mobile-pwa`, `web-portal`, `web-storefront`, plus `shared-themes` |
| **Database migrations** | `0001`–`0035` (`0008` unused) in `crates/rp-db/migrations/{sqlite,postgres}/` — **next free: `0036`** |
| **Feature parity** | **23 done / 2 partial (`#19`, `#23`) / 4 not started (`#12`, `#15`, `#28`, `#29`)** (6 remaining of 29 Decor Enterprise ideas; Wave 7 done locally Dec 19, 2026 — PR pending) |
| **Remote branches** | `origin/main` (`4b44890`, Wave 6 merged PR #19) + `muse/wave-7` (Wave 7, PR pending Kiel's merge) |

### Standing Scope Decisions
- **Benjamin Moore COLORx** is deferred post-v1.0 — no COLORx code in any wave.
- **Tinting is formula tracking only** (Nov 26 rescope): the POS tracks formulas and customer colour history; it never drives a tint machine (no dispense, no colorant inventory).
- **Money invariant:** `rust_decimal::Decimal` only — zero `f32`/`f64` in non-test Rust (enforced by CI).

### Standing Verification Caveats
- **PostgreSQL:** `0030`–`0035` and Wave 4/5/6/7 search & report SQL have not been run against a live PG server; PG columns remain `TEXT` (native UUID/NUMERIC/TIMESTAMPTZ deferred).
- **Hardware:** Physical ESC/POS printer, cash drawer kick, USB HID barcode scanner, ZPL label printer, Stripe Terminal live sale/refund, and Moneris live terminal still need counter-PC sign-off.
- **Native desktop shell:** Verified via CI builds/releases (`v1.6.0`); local headless Linux dev path uses `rp-server edge :8080` + `npm run dev :1420`.
- **Tax / eco-fee presets:** Sample values (e.g., BC `$1.00`/gal) must be verified against official provincial/state schedules before live filing.

---

## Immediate Actions — `v1.6.1` Stabilization & Loose Ends

Do these before or alongside Wave 6 so shipped features don't accumulate drift.

| Priority | Item | Status | Owner / Notes |
|---|---|---|---|
| P0 | **RPM upgrade packaging** | ⬜ Open | Add `Obsoletes: decor-pos` (and `Conflicts: decor-pos`) so upgrading from Decor POS v1.4.x doesn't hit a file-conflict error on `/usr/bin/pos-desktop`. Check Tauri bundler support or post-process RPM in release workflow; ship in `v1.6.1`. |
| P0 | **Live PostgreSQL check (`0030`–`0035`)** | ⬜ Open | Run `rp-server migrate schema` and smoke-test Wave 4/5/6/7 search + report SQL (`promotions`, `invoice_notes`, `price_exceptions`, `sales_reports`, return reason codes, fulfilment queue, ship-to) against a live PG instance. |
| P1 | **Mobile PWA `#18` audit parity** | ⬜ Open | Send `list_unit_price` + `manual_discount_pct` in `apps/mobile-pwa`'s `SaleLineInput` so manually discounted mobile sales record price exceptions. |
| P1 | **Fedora desktop install (`v1.6.0`)** | ⬜ Open | Remove `decor-pos-1.4.3` first, then install `Rust.POS-1.6.0-1.x86_64.rpm` (Dell laptop already on `v1.6.0`). |
| P1 | **Live UI smoke check (Wave 4 & 5)** | ⬜ Open | Visually exercise Promotions, Invoice History + Notes, Credit Hold, Min/Max Levels, Price Exceptions, and Sales Reports in a running app (build/types verified only). |
| P2 | **Counter hardware sign-off** | ⬜ Open | Verify ESC/POS receipt + drawer kick, HID scan of real BM/Bennett UPCs, ZPL shelf-tag print/scan, and live Stripe Terminal sale + refund (Moneris needs creds + terminal). |
| P2 | **GitHub `v1.6.0` release notes** | ⬜ Open | Replace auto-generated release notes with breaking-changes-first summary (rename `df-*` → `rp-*`, `DF_*` → `RP_*`, re-login & re-mint `rss_` tokens). |

---

## Security & Production Readiness

Synced with [`docs/security-review-v1.0.md`](docs/security-review-v1.0.md) (fixes stale `plan.md` notes that still listed F8/F10 as open).

| ID / Area | Status | Summary |
|---|---|---|
| **F1–F7** | ✅ Fixed | Auth on `rp-api` + `rp-edge`, RBAC enforcement, portal contractor login, DB URL redaction, partial sync fix, per-entry conflict isolation. |
| **F8** | ✅ Fixed (Nov 28) | Conflicting / max-retried outbox entries quarantine into a dead-letter queue with edge & HQ triage endpoints. |
| **F10** | ✅ Fixed (Nov 28) | Strict CORS allowlist, per-IP auth rate limiting (`429`), 4 MiB body cap, security headers, bounded outbox retries. |
| **F9** | ⬜ **Open (Infra)** | Terminate TLS/mTLS at the reverse proxy (Caddy/nginx/Traefik) in front of `rp-server hq` / `edge`. App already authenticates edge sync with store-scoped `rss_` tokens. |
| **Session storage** | ⬜ Deferred | Frontends store `rp-pos-token` in `localStorage`; move to `httpOnly` cookies before exposing beyond a trusted store LAN. |
| **SMTP creds** | ⬜ Blocked | `rp-mail` + `rp-jobs` queue exist; live delivery needs production SMTP credentials. |

---

## Sequenced Roadmap — 6 Remaining Features (Waves 6–7 done)

Ordered by **dependency, risk, and operational payoff** rather than legacy decompile ID. Each wave should end with: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, targeted + neighbour tests green, `pos-desktop` `npm run build` clean, and live PG verification if a migration is added.

### Wave 6 — Trust the Numbers — ✅ DONE Dec 19, 2026 (merged PR #19)
**Theme:** Read-mostly ledger visibility + audit trail foundation. Zero/minimal migration risk; `#22` unblocks safe `#12` merges and `#27` void-actor tracking. **All three items implemented locally Dec 19, 2026 with no migration (next free is still `0033`); merged as PR #19 — see Detailed progress below.**

#### 1. `#20` Inventory transaction history — ✅ Done (Wave 6, PR #19) · Effort: S · Risk: Low · Migration: None
- **Legacy:** `frmInventoryTransaction`, `FrmReportingInventoryTransaction`
- **Gap:** Append-only inventory ledger and balances exist, but no per-product movement API or UI screen.
- **Scope:** Read-only endpoint + CSV over the ledger filtered by product/store/date/movement type; add Product Drawer tab and Reports view showing receipt, sale, transfer, adjustment, clerk, date, and reason.
- **Exit criteria:** Sale, receipt, transfer, and count adjustment all appear chronologically with exact running/net deltas; CSV matches JSON; RBAC gated (`InventoryView` / `ReportView`).

#### 2. `#22` User log / audit trail — ✅ Done (Wave 6, PR #19) · Effort: M · Risk: Low · Migration: None (existing `audit_logs` schema sufficed)
- **Legacy:** `frmPosUserLog`, `frmSysLog`
- **Gap:** `audit_logs` table has existed since `0001`, but writer coverage and an admin viewer are missing (`#18` only covers manual discounts).
- **Scope:** Central audit writer hooked into login/logout, override, void, refund, till open/close, price edit, and customer/product edits; admin-only filterable viewer (actor, action, entity, date range).
- **Exit criteria:** Every listed choke point writes an append-only row with session-derived actor ID (never request body); Cashier gets `403` on the viewer.

#### 3. `#25` Inventory valuation + stock status — ✅ Done (Wave 6, PR #19) · Effort: S · Risk: Low · Migration: None
- **Legacy:** `FrmReportInvValuation`, `FrmReportInvStockStatus`
- **Gap:** Dashboards show sales and turns, not total stock value on hand.
- **Scope:** Read-only report over balances × cost and × list price, grouped by category/vendor; negative-stock flags; summary totals; CSV export.
- **Exit criteria:** Hand-checked fixture reconciles unit qty, extended cost, and extended retail to the cent; negative-stock lines are flagged; CSV includes a `TOTAL` row.

#### Wave 6 — Detailed progress (Dec 19, 2026)

- **`#20` Inventory transaction history — done.** `GET /inventory/history` (JSON + CSV) over the append-only `inventory_ledger`, filtered by store/product/date range/movement type (receipt/sale/return/transfer/adjustment/order/migration/other, raw `reason_type` aliases accepted), exact running on-hand balance per (store, product) including the opening balance before the range, clerk/reason best-effort joins. Product Drawer tab + Reports view in `pos-desktop`. Gated `InventoryView` **or** `ReportView` (Cashier 403). No migration.
- **`#22` User log / audit trail — done.** Central append-only audit writer over the existing `audit_logs` table (since `0001`; no schema extension, no migration) hooked into login/logout, manager override, void, refund, till open/close, price edits, and customer/product create/update/import. Actor always from the authenticated session (or credential-verified user for login/override), never a request body. Admin-only filterable viewer `GET /admin/audit-logs` (actor/action/entity/date range; Cashier and Manager 403) + Admin screen panel in `pos-desktop`.
- **`#25` Inventory valuation + stock status — done.** `GET /bi/inventory-valuation` (JSON + CSV with `TOTAL` row): one store's ledger-derived balances valued at on-hand × `avg_cost` and × `list_price`, grouped by category and by primary vendor (`Uncategorized` / `No vendor` buckets), summary totals + potential margin, per-line stock status (`in_stock` / `out_of_stock` / `negative`) with negative-stock flags valued with their sign, never clamped. Rows list products with a non-zero balance component; summary status counts cover the whole catalog. Reports tab in `pos-desktop` (summary, category/vendor tables, status-filterable stock-status table, CSV download). Gated `ReportView` (valuation exposes cost; Warehouse/Cashier 403). No migration.
- **Feature-parity recount (honest):** the pre-Wave-6 snapshot line said 16 done / 5 partial / 8 not started, but the tracker rows themselves counted 16 / 6 / 7 (partials were `#19`, `#20`, `#21`, `#22`, `#23`, `#24`). With `#20`/`#22`/`#25` done: **19 done / 4 partial (`#19`, `#21`, `#23`, `#24`) / 6 not started (`#12`, `#15`, `#26`, `#27`, `#28`, `#29`)** — 10 remaining of 29.
- **Verification (Dec 19, 2026, local):** `cargo fmt --all -- --check` clean; `cargo clippy -p rp-reports -p rp-edge --all-targets -- -D warnings` clean; `cargo check --workspace --all-targets` clean; `cargo test -p rp-reports` 41/41 (incl. the `#25` hand-checked fixture: qty 9.5, extended cost 448.3250, extended retail 877.7750, negative line flagged, category/vendor group totals and CSV `TOTAL` row reconciling with the JSON summary); Wave 6 edge integration tests 3/3 (`wave6_inventory_history`, `wave6_audit_log`, `wave6_inventory_valuation` — RBAC, filters, CSV); neighbour BI HTTP tests 3/3; `pos-desktop` `npm run build` clean (tsc + Vite); float grep (`f32`/`f64`, comments included) clean in the new/touched report files. The fmt/clippy/check runs cover the whole current tree, steps 1–2 (`#20`, `#22`) included.
- **Unverified:** live PostgreSQL (no PG server in the VM — Wave 6 report/audit SQL is SQLite-verified only, same standing caveat as Waves 4/5); live UI (build/types verified, not visually exercised in a running app); `#20` clerk/reason are `null` where the schema records no actor/note (receipts, transfers) — never invented; `#22` audit rows are edge-local (written and viewed on the edge; no sync to HQ / HQ viewer yet).
- **Migrations:** none added in Wave 6 — **next free is still `0033`**.

---

### Wave 7 — Compliance & Operations — ✅ DONE Dec 19, 2026 (PR pending)
**Theme:** Filing readiness and daily counter/warehouse execution. Pairs naturally once Wave 6's audit trail is in place. **All four items implemented locally Dec 19, 2026 (migrations `0033`–`0035`, both dialects; next free `0036`); push/PR pending — see Detailed progress below.**

#### 4. `#24` Eco-fee & tax remittance reports — ✅ Done (Wave 7, PR pending) · Effort: S · Risk: Low · Migration: None
- **Legacy:** `FrmReportingEcoFeeRemittance`, `FrmReportingTaxRemittance`
- **Gap:** Eco remittance report + CSV exist (`rp-reports/src/eco.rs`). Tax remittance report is missing, and BC eco-fee preset (`$1.00`/gal) still needs confirmation against the official schedule.
- **Scope:** Tax collected by jurisdiction/code/period mirroring `eco.rs`, JSON + CSV with `TOTAL` row. Verify sample eco-fee rate before declaring filing-ready.
- **Exit criteria:** Tax totals match completed sales less returns over the period; exempt customers show `$0.00` tax; CSV matches JSON.

#### 5. `#27` Return reason codes + voided/duplicate reports — ✅ Done (Wave 7, PR pending) · Effort: M · Risk: Medium · Migration: `0033`
- **Legacy:** `FrmMiscellaneousReturnCodeGroups`, `FrmReportingVoidedOrders`, `FrmReportingInvoiceDuplicates`
- **Gap:** Returns are uncoded; no voided-orders or duplicate-invoice reports exist. (`reason_code` in auth is unrelated override metadata.)
- **Dependencies:** `#22` for reliable void actor attribution.
- **Scope:** Reason-code table + required pick on returns; read-only voided-orders report and duplicate-invoice detector (same customer/date/amount or duplicate doc).
- **Exit criteria:** Return rejects missing/inactive reason code; voided report shows actor from audit trail; duplicate report catches seeded duplicates without false positives on distinct orders.

#### 6. `#21` Order fulfilment queue — ✅ Done (Wave 7, PR pending) · Effort: M · Risk: Medium · Migration: `0034`
- **Legacy:** `FrmReportingDailyOrderFulFillment`
- **Gap:** Till has fulfilment mode dropdown (`Take now` / `Will call` / `Delivery`) only — no required-by date or queue view.
- **Dependencies:** Pairs directly with `#26` ship-to addresses.
- **Scope:** Add `required_by` date and fulfilment state on orders; queue screen sorted by required date with `Mark fulfilled` action.
- **Exit criteria:** Overdue/due-today orders sort to the top; marking fulfilled removes from open queue without altering financial totals.

#### 7. `#26` Delivery directions + ship-to addresses — ✅ Done (Wave 7, PR pending) · Effort: M · Risk: Low · Migration: `0035`
- **Legacy:** `frmTempShipTo`, `frmMapQuest`
- **Gap:** Delivery fulfilment + fee exist, but zero alternate ship-to fields exist on orders or customers.
- **Dependencies:** Pairs with `#21`.
- **Scope:** Per-order temporary ship-to + saved customer ship-to fields; print on delivery packing slips/paperwork; external map directions link-out (no embedded maps SDK dependency).
- **Exit criteria:** Order with alternate ship-to prints the alternate address on packing slip while preserving customer billing address on invoices/AR.


#### Wave 7 — Detailed progress (Dec 19, 2026)

- **`#24` Eco-fee & tax remittance reports — done.** New `rp-reports/src/tax_remittance.rs` mirroring `eco.rs`; `GET /bi/tax-remittance` (JSON + CSV with `TOTAL` row, `ReportView`-gated). Completed sales less returns over `[start, end]`, grouped by store jurisdiction `(country_code, region_code)` and tax code: each line's stored `tax_amount` (authoritative, one blended amount per line — no per-component column exists) is split across the jurisdiction preset's components (GST/PST, HST, SALES, …) proportionally to preset rates, last component taking the remainder so rows sum back to stored tax exactly. No-preset jurisdictions report under `UNSPECIFIED`, zero-component presets under `NONE`, and valid-cert tax-exempt customers under `EXEMPT` with their actual stored tax shown, never zeroed. Every report carries `preset_rates_unverified` + notes: preset tax rates and the BC eco-fee preset (`$1.00`/gal) are sample values, still unverified against official schedules — verify before filing. No migration. Reports screen tab in `pos-desktop`.
- **`#27` Return reason codes + voided/duplicate reports — done.** Migration `0033_return_reason_codes` (both dialects): org-scoped `return_reason_codes` (unique `(org_id, code)`, `active` retire flag, no delete) + `transactions.return_reason_code_id`. Generic defaults seeded per org on first use only when the org has no codes (retiring every default sticks). Returns must name an existing, org-owned, active code or are rejected before any refund; `GET /pos/return-reason-codes` (till pick list) + admin management `POST /admin/return-reason-codes`, `POST /admin/return-reason-codes/{id}` (`PricingManage`). Read-only `GET /bi/voided-orders` (void actor from the Wave 6 audit trail) and `GET /bi/duplicate-invoices` (same customer/date/amount or duplicate doc detector). Admin `ReturnReasonCodesPanel` + Reports `VoidedDuplicatesPanel` in `pos-desktop`; till return flow requires the pick.
- **`#21` Order fulfilment queue — done.** Migration `0034_order_fulfilment_queue` (both dialects): `transactions.required_by` (YYYY-MM-DD, NULL = no date promised), `fulfilment_state` (`open`/`fulfilled`, default `open`; new take-now sales stamped `fulfilled` at checkout), `fulfilled_at`. `GET /pos/fulfilment-queue` (will-call/delivery/pickup open orders, overdue/due-today first, undated last), `POST /pos/orders/{id}/mark-fulfilled` (flips state + timestamp only — financial totals, status, and AR untouched), `POST /pos/orders/{id}/fulfilment` (set required-by/state). `FulfilmentQueueScreen` in `pos-desktop`; checkout accepts `required_by`.
- **`#26` Delivery directions + ship-to addresses — done.** Migration `0035_ship_to_addresses` (both dialects): per-order temporary `ship_to_*` on `transactions` + saved `ship_to_*` on `customers`, distinct from billing/mailing address. Effective destination = order temp ship-to, else saved customer ship-to, else billing; packing slips / delivery paperwork print the effective ship-to while invoices and AR always use billing. `GET/POST /pos/customers/{id}/ship-to`, `GET /pos/orders/{id}/packing-slip`; checkout accepts a per-order ship-to; delivery view carries `ship_to`, `ship_to_source`, and an external map directions link-out built from address text (no maps SDK, no stored coordinates). Customer form + Deliveries screen + till ship-to entry in `pos-desktop`.
- **Feature-parity recount:** **23 done / 2 partial (`#19` in-app email, `#23` tax-exempt groups) / 4 not started (`#12`, `#15`, `#28`, `#29`)** — 6 remaining of 29. Waves 8–9 not started; their migration labels renumbered `0033+` → `0036+`.
- **Verification (Dec 19, 2026, local, integrated tree):** `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo check --workspace --all-targets` clean; `cargo test -p rp-reports` 46/46; Wave 7 edge integration tests 3/3 (`wave7_tax_remittance`, `wave7_return_reason_codes`, `wave7_fulfilment_ship_to` — RBAC, JSON/CSV reconciliation, reason-code rejection, voided/duplicate detection, queue ordering, mark-fulfilled, ship-to precedence); `pos-desktop` `npm run build` clean (tsc + Vite); float grep (`f32`/`f64`, comments included) clean across all `crates/*/src` except the pre-existing non-money `share_pct: f64` percentage in `rp-reports/src/dashboard.rs` (unchanged by Wave 7).
- **Unverified:** live PostgreSQL (no PG server in the VM — migrations `0033`–`0035` and Wave 7 SQL are SQLite-verified only, same standing caveat as Waves 4–6); live UI (build/types verified, not visually exercised in a running app); **checkout does not honour customer tax exemption at the till** — `crates/rp-edge/src/pricing.rs` calls `compute_tax(rule, taxable, false)` unconditionally, so an exempt customer is still charged tax; the `#24` report surfaces this on its `EXEMPT` row rather than hiding it, but honouring exemption at checkout (and the `#23` group/expiry work) is a follow-up still needed; saved customer ship-to is not included in reference-snapshot sync (per-order ship-to syncs via the transaction payload; a saved customer ship-to edited on one node does not propagate by snapshot).
- **Migrations:** `0033` return reason codes, `0034` order fulfilment queue, `0035` ship-to addresses (sqlite + postgres) — **next free is `0036`**.

---

### Wave 8 — Customer & Merchandising
**Theme:** Revenue/UX enhancements with clear business decisions needed before implementation.

#### 8. `#23` Tax-exempt groups — 🔄 Partial · Effort: M · Risk: Medium · Migration: Yes (`0036+`)
- **Legacy:** `FrmMiscellaneousTaxExemptGroups`
- **Gap:** Per-customer `tax_exempt_cert` + `tax_exempt_expires` and tax-skip logic exist in `rp-domain`; no group entity or expiry warning report.
- **Scope:** Exempt-group table + membership, cert/expiry inherited or overridden per customer, upcoming-expiry warning report.
- **Exit criteria:** Group member skips tax at till when cert is valid and resumes taxing (or warns) when expired.

#### 9. `#15` Discount / loyalty cards — ⬜ Not started · Effort: M · Risk: Medium · Migration: Yes (`0036+`)
- **Legacy:** `FrmMiscellaneousDiscountCard`
- **Gap:** Nothing exists. Must define stacking rules with price levels and promotions (`#5`).
- **Open decisions (confirm before coding):**
  1. Stacking rule vs customer price level & promo price (`min(level, promo, card)` vs additive vs card-only off list).
  2. Does a card discount log a `#18` price exception (recommended: **no**, card discounts are non-manual).
- **Scope:** Card table (`number`, `discount_pct`, optional `customer_id`, `active`), till scan/type entry, discount named on invoice.
- **Exit criteria:** Active card applies deterministically through `price_lines`; inactive/expired card rejected; invoice names applied card discount.

#### 10. `#28` Item prompts at the till — ⬜ Not started · Effort: M · Risk: Low · Migration: Yes (`0036+`)
- **Legacy:** `FrmMiscellaneousPromptGroups`
- **Gap:** Formulas exist, but nothing prompts at moment of sale (e.g., colour/formula prompt on tintable bases, note prompt on special items).
- **Scope:** Prompt groups assigned to products/categories, till modal on add-to-cart, response persisted on line/invoice note.
- **Exit criteria:** Adding a prompted SKU triggers modal; required prompt blocks completion until answered; answer displays on invoice/ticket.

#### 11. `#19` In-app email — 🔄 Partial · Effort: S · Risk: Low · Migration: Maybe (sent log)
- **Legacy:** `FrmEmailDialog`
- **Gap:** `rp-mail` SMTP + `rp-jobs` queue exist; statement button is `mailto:` only; no invoice email dialog.
- **Blocked on:** Live SMTP credentials for end-to-end verification.
- **Scope:** Compose dialog on invoice/customer screens, queue via `rp-jobs`, persistent sent-log with status (`queued` / `sent` / `failed` — never fake `sent`).
- **Exit criteria:** Queued email records recipient, attachment/type, and real status; live send verified once SMTP creds are supplied.

#### 12. `#29` Same-store sales + new accounts — ⬜ Not started · Effort: S · Risk: Low · Migration: None
- **Legacy:** `FrmReportingSameStoreSales`, `FrmReportingNewAccountsOpened`, `FrmReportingNewAccountsPrior12Months`
- **Gap:** Dashboards are current-period only.
- **Scope:** Read-only YoY same-store sales report and new-accounts-opened / prior-12-months reports. Low urgency until a full year of live history accumulates.
- **Exit criteria:** Handles missing prior-year data cleanly (shows `N/A` / `—`, never divide-by-zero or invented numbers).

---

### Wave 9 — High-Risk Maintenance
**Theme:** Isolated separately because it mutates historical ledger references.

#### 13. `#12` Merge customers / merge inventory — ⬜ Not started · Effort: L · Risk: **High** · Migration: Yes (`merged_into` / merge log)
- **Legacy:** `FrmMergeCustomers`, `FrmMergeInventory`
- **Gap:** No merge endpoints exist.
- **Dependencies:** **`#22` audit trail strongly recommended first.** Perform a complete FK inventory across all 32+ migrations before writing code.
- **Scope:** Admin-only two-step flow (preview exact row counts moving → confirm). One DB transaction folds invoices, AR entries, notes, formula history / stock ledger, pricing, and reorder points into survivor; duplicate is soft-deleted with `merged_into` pointer and full audit record.
- **Exit criteria:** AR balance, invoice count, and on-hand stock of survivor equal `survivor + duplicate` to the cent/unit; duplicate cannot be transacted against; re-merging fails cleanly; rollback leaves both untouched.

---

## Feature Parity Tracker (All 29 Decor Enterprise Ideas)

| # | Idea | Status | Wave / PR / Migration |
|---|---|---|---|
| 1 | Spiffs and commission | ✅ Done | Wave 2 · PR #6 · `0026` |
| 2 | Finance charges | ✅ Done | Wave 2 · PR #7 · `0027` |
| 3 | Order deposits | ✅ Done | Wave 3 · PR #10 · `0029` |
| 4 | Real till close-out | ✅ Done | Wave 3 · PR #9 · `0028` |
| 5 | Promotional pricing | ✅ Done | Wave 4 · PR #15 · `0030` |
| 6 | Signature capture | ✅ Done | Wave 2 · PR #8 · `0025` |
| 7 | Invoice history search + technical notes | ✅ Done | Wave 4 · PR #15 · `0031` |
| 8 | Physical inventory count | ✅ Done | Wave 1 · PR #3 · `0024` |
| 9 | Min/max levels | ✅ Done | Pre-existing + Wave 5 · PR #16 |
| 10 | Barcode labels | ✅ Done | Wave 1 · PR #5 |
| 11 | Bulk cost and price updates | ✅ Done | Pre-existing (verified Dec 17) |
| 12 | Merge customers / merge inventory | ⬜ Not started | **Wave 9** (High risk) |
| 13 | Slow-moving stock + turns | ✅ Done | Wave 3 · PR #11 |
| 14 | Sales by rep/time, top 50, lapsed | ✅ Done | Wave 5 · PR #16 |
| 15 | Discount / loyalty cards | ⬜ Not started | **Wave 8** |
| 16 | Credit hold | ✅ Done | Pre-existing + Wave 4 · PR #15 |
| 17 | Price-list matrix | ✅ Done | Wave 1 · PR #2 |
| 18 | Daily price exception report | ✅ Done | Wave 5 · PR #16 · `0032` |
| 19 | In-app email | 🔄 Partial | **Wave 8** (needs SMTP creds) |
| 20 | Inventory transaction history | ✅ Done | Wave 6 · PR #19 |
| 21 | Order fulfilment queue | ✅ Done | Wave 7 · PR pending · `0034` |
| 22 | User log / audit trail | ✅ Done | Wave 6 · PR #19 |
| 23 | Tax-exempt groups | 🔄 Partial | **Wave 8** |
| 24 | Eco-fee + tax remittance reports | ✅ Done | Wave 7 · PR pending |
| 25 | Inventory valuation + stock status | ✅ Done | Wave 6 · PR #19 |
| 26 | Delivery directions + ship-to | ✅ Done | Wave 7 · PR pending · `0035` |
| 27 | Return reason codes + voided/duplicate reports | ✅ Done | Wave 7 · PR pending · `0033` |
| 28 | Item prompts at the till | ⬜ Not started | **Wave 8** |
| 29 | Same-store sales + new accounts | ⬜ Not started | **Wave 8** |

---

## Shipped Release Summary (`v0.1` → `v1.6.0`)

Detailed scope, test counts, verification notes, and commit hashes are preserved verbatim in [`docs/plan-history.md`](docs/plan-history.md).

- **`v0.1`–`v0.6` (Phases 0–5):** Core engine, offline counter POS + sync + hardware, formula tracking & EDI, contractor AR & inventory back-office, CRM & delivery POD, mobile PWA / contractor portal / BOPIS storefront.
- **`v1.0`–`v1.2.1` (Phases 6–8 + Setup):** BI dashboards & scheduling, legacy CSV migrator, chaos sync testing, security review, auth/RBAC enforcement, PostgreSQL HQ + HTTP sync ingest, GUI first-run admin setup.
- **`v1.2.2`–`v1.4.4`:** CI installers, `pos-desktop` consolidation (absorbed `web-backoffice`), machine-tinting cleanup, dead-letter & CORS/rate-limiting hardening (F8/F10), embedded loopback Tauri server, customer setup, Bennett catalog import, oldest/specific invoice AR payment, HQ easy setup, shared themes across all apps.
- **`v1.5.0` (Waves 1–3, Dec 3):** Price-list matrix, physical count snapshots, barcode labels, spiffs & commission, finance charges, signature capture, real till close-out, order deposits, slow-moving stock & turns (`0024`–`0029`).
- **`v1.6.0` (Rename + Waves 4–5, Dec 17):** Full rename Decor POS → Rust POS (`df-*` → `rp-*`, `rp-server`), promotional pricing (`0030`), invoice search + technical notes (`0031`), credit-hold report, min/max bulk grid, daily price exception report (`0032`), sales reports set.
