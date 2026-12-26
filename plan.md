# Rust POS — Project Plan

**Last updated:** Dec 24, 2026  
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
| **Database migrations** | `0001`–`0042` (`0008` unused) in `crates/rp-db/migrations/{sqlite,postgres}/` — **next free: `0043`** (parity-tighten `0041` return link, `0042` job_runs) |
| **Feature parity** | **29 tracker items done, parity audit Dec 24 found real gaps beyond tracker** — see Parity + Rough-Edges Audit section at end; fixes in `muse/parity-tighten` PR |
| **Remote branches** | `origin/main` (`2a110cd`; merge-sync merged PR #23 Dec 20, 2026) + `muse/parity-tighten` |

### Standing Scope Decisions
- **Benjamin Moore COLORx** is deferred post-v1.0 — no COLORx code in any wave.
- **Tinting is formula tracking only** (Nov 26 rescope): the POS tracks formulas and customer colour history; it never drives a tint machine (no dispense, no colorant inventory).
- **Money invariant:** `rust_decimal::Decimal` only — zero `f32`/`f64` in non-test Rust (enforced by CI).

### Standing Verification Caveats
- **PostgreSQL:** `0030`–`0040` and Wave 4/5/6/7/8/9 search, report, email-log & merge SQL have not been run against a live PG server; PG columns remain `TEXT` (native UUID/NUMERIC/TIMESTAMPTZ deferred).
- **Hardware:** Physical ESC/POS printer, cash drawer kick, USB HID barcode scanner, ZPL label printer, Stripe Terminal live sale/refund, and Moneris live terminal still need counter-PC sign-off.
- **Native desktop shell:** Verified via CI builds/releases (`v1.6.0`); local headless Linux dev path uses `rp-server edge :8080` + `npm run dev :1420`.
- **Tax / eco-fee presets:** Sample values (e.g., BC `$1.00`/gal) must be verified against official provincial/state schedules before live filing.

---

## Immediate Actions — `v1.6.1` Stabilization & Loose Ends

Do these after the roadmap (all 29 parity items done, Wave 9 merged PR #22) so shipped features don't accumulate drift.

| Priority | Item | Status | Owner / Notes |
|---|---|---|---|
| P0 | **RPM upgrade packaging** | ⬜ Open | Add `Obsoletes: decor-pos` (and `Conflicts: decor-pos`) so upgrading from Decor POS v1.4.x doesn't hit a file-conflict error on `/usr/bin/pos-desktop`. Check Tauri bundler support or post-process RPM in release workflow; ship in `v1.6.1`. |
| P0 | **Live PostgreSQL check (`0030`–`0040`)** | ⬜ Open | Run `rp-server migrate schema` and smoke-test Wave 4/5/6/7/8/9 search + report SQL (`promotions`, `invoice_notes`, `price_exceptions`, `sales_reports`, return reason codes, fulfilment queue, ship-to, tax-exempt groups, discount cards, item prompts, email sent log, same-store, merge `0040`) against a live PG instance. |
| P1 | **Mobile PWA `#18` audit parity** | ⬜ Open | Send `list_unit_price` + `manual_discount_pct` in `apps/mobile-pwa`'s `SaleLineInput` so manually discounted mobile sales record price exceptions. |
| P1 | **Fedora desktop install (`v1.6.0`)** | ⬜ Open | Remove `decor-pos-1.4.3` first, then install `Rust.POS-1.6.0-1.x86_64.rpm` (Dell laptop already on `v1.6.0`). |
| P1 | **Live UI smoke check (Waves 4–9)** | ⬜ Open | Visually exercise Promotions, Invoice History + Notes, Credit Hold, Min/Max Levels, Price Exceptions, Sales Reports (Waves 4–5); Inventory History/Valuation, Audit Log viewer (Wave 6); Tax Remittance, Fulfilment Queue, Ship-to, Return Reasons, Voided & Duplicates (Wave 7); Tax-exempt Groups/Expiry, Discount Cards, Item Prompts, Email compose + sent log, Same-store + New Accounts (Wave 8); Admin → Merge preview → confirm for customers and products (Wave 9) in a running app (build/types verified only). |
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
| **SMTP creds** | ⬜ Blocked | In-app email queue + sent log done (Wave 8 #19): rows stay `queued` with the not-configured note until production SMTP credentials (`RP_SMTP_*`) are supplied, then send via the compose/send-queued endpoints or the daily `send-queued-mail` job. Live delivery unverified until then. |

---

## Sequenced Roadmap — Complete (Waves 6–9 merged PRs #19/#20/#21/#22)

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

### Wave 7 — Compliance & Operations — ✅ DONE Dec 19, 2026 (merged PR #20)
**Theme:** Filing readiness and daily counter/warehouse execution. Pairs naturally once Wave 6's audit trail is in place. **All four items implemented locally Dec 19, 2026 (migrations `0033`–`0035`, both dialects; next free `0036`); merged PR #20 — see Detailed progress below.**

#### 4. `#24` Eco-fee & tax remittance reports — ✅ Done (Wave 7, PR #20) · Effort: S · Risk: Low · Migration: None
- **Legacy:** `FrmReportingEcoFeeRemittance`, `FrmReportingTaxRemittance`
- **Gap:** Eco remittance report + CSV exist (`rp-reports/src/eco.rs`). Tax remittance report is missing, and BC eco-fee preset (`$1.00`/gal) still needs confirmation against the official schedule.
- **Scope:** Tax collected by jurisdiction/code/period mirroring `eco.rs`, JSON + CSV with `TOTAL` row. Verify sample eco-fee rate before declaring filing-ready.
- **Exit criteria:** Tax totals match completed sales less returns over the period; exempt customers show `$0.00` tax; CSV matches JSON.

#### 5. `#27` Return reason codes + voided/duplicate reports — ✅ Done (Wave 7, PR #20) · Effort: M · Risk: Medium · Migration: `0033`
- **Legacy:** `FrmMiscellaneousReturnCodeGroups`, `FrmReportingVoidedOrders`, `FrmReportingInvoiceDuplicates`
- **Gap:** Returns are uncoded; no voided-orders or duplicate-invoice reports exist. (`reason_code` in auth is unrelated override metadata.)
- **Dependencies:** `#22` for reliable void actor attribution.
- **Scope:** Reason-code table + required pick on returns; read-only voided-orders report and duplicate-invoice detector (same customer/date/amount or duplicate doc).
- **Exit criteria:** Return rejects missing/inactive reason code; voided report shows actor from audit trail; duplicate report catches seeded duplicates without false positives on distinct orders.

#### 6. `#21` Order fulfilment queue — ✅ Done (Wave 7, PR #20) · Effort: M · Risk: Medium · Migration: `0034`
- **Legacy:** `FrmReportingDailyOrderFulFillment`
- **Gap:** Till has fulfilment mode dropdown (`Take now` / `Will call` / `Delivery`) only — no required-by date or queue view.
- **Dependencies:** Pairs directly with `#26` ship-to addresses.
- **Scope:** Add `required_by` date and fulfilment state on orders; queue screen sorted by required date with `Mark fulfilled` action.
- **Exit criteria:** Overdue/due-today orders sort to the top; marking fulfilled removes from open queue without altering financial totals.

#### 7. `#26` Delivery directions + ship-to addresses — ✅ Done (Wave 7, PR #20) · Effort: M · Risk: Low · Migration: `0035`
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
- **Unverified:** live PostgreSQL (no PG server in the VM — migrations `0033`–`0035` and Wave 7 SQL are SQLite-verified only, same standing caveat as Waves 4–6); live UI (build/types verified, not visually exercised in a running app); **checkout did not honour customer tax exemption at the till** — fixed in Wave 8 slice 1 (`#23`, below): pricing resolves the effective cert (own override, else group inheritance), valid = $0 tax, expired = taxed + till warning; saved customer ship-to was not included in reference-snapshot sync as shipped (superseded by post-roadmap merge-sync propagation below — saved ship-to now syncs in the customer snapshot).
- **Migrations:** `0033` return reason codes, `0034` order fulfilment queue, `0035` ship-to addresses (sqlite + postgres) — **next free is `0036`**.

---

### Wave 8 — Customer & Merchandising — ✅ DONE Dec 19, 2026 (merged PR #21)
**Theme:** Revenue/UX enhancements with clear business decisions needed before implementation. Slices in order: 1. `#23` tax-exempt groups ✅ · 2. `#15` discount/loyalty cards (migration `0037`) + `#28` item prompts (migration `0038`) ✅ · 3. `#19` in-app email (migration `0039`) + `#29` same-store/new accounts ✅. Merged as PR #21.

#### 8. `#23` Tax-exempt groups — ✅ Done (Wave 8 slice 1, PR #21) · Effort: M · Risk: Medium · Migration: `0036`
- **Legacy:** `FrmMiscellaneousTaxExemptGroups`
- **Gap:** Per-customer `tax_exempt_cert` + `tax_exempt_expires` and tax-skip logic exist in `rp-domain`; no group entity or expiry warning report.
- **Scope:** Exempt-group table + membership, cert/expiry inherited or overridden per customer, upcoming-expiry warning report.
- **Exit criteria:** Group member skips tax at till when cert is valid and resumes taxing (or warns) when expired.

##### Wave 8 slice 1 — Detailed progress (Dec 19, 2026, local; merged PR #21)

- **CI fmt fix:** `cargo fmt` on main `b404233` changed only `crates/rp-server/tests/migrate_schema.rs` (one rewrap, formatting-only); kept.
- **`#23` + checkout exemption bug — done.** Migration `0036_tax_exempt_groups` (both dialects): org-scoped `tax_exempt_groups` (name unique per org, cert, expiry, `active` retire flag, no delete) + membership `customers.tax_exempt_group_id` (one group per customer, no FK per edge reference rule). Effective exemption lives in one resolver (`rp-db::effective_exemption`): customer's own cert pair **overrides** the group (expired own cert taxes even if the group cert is valid; own cert with no expiry never expires), no own cert **inherits** the active group's cert/expiry, expired/retired/dangling = taxed. `price_lines` resolves it for checkout, price preview, quotes/holds and portal; returns resolve from the original customer; eco fees still apply to exempt sales. Preview + completed sale carry `tax_exempt` / cert / warning, shown in the till totals (expired cert and retired group warn by name). Tax remittance `EXEMPT` classification is group-aware via the same resolver.
- **API/RBAC:** `GET /pos/tax-exempt-groups` (`PosCheckout`), `POST /admin/tax-exempt-groups` + `POST /admin/tax-exempt-groups/{id}` (`PricingManage`, audited), `POST /pos/customers/{id}/tax-exempt-group` + `GET /pos/customers/{id}/tax-exemption` (`CustomerManage`), `GET /bi/tax-exempt-expiry?as_of=&within_days=&format=json|csv` (`ReportView`; expired always listed, default window 90 days; group rows with member counts + customer rows on effective cert). Customer create/update accept `tax_exempt_group_id` (absent = leave membership, explicit `null` = clear; assigning into a retired/unknown group is rejected) and customer JSON now carries `tax_exempt_group_id`.
- **UI (`pos-desktop`):** Admin → Tax-exempt groups panel (create/edit/retire/reactivate, member counts), customer form group picker with override note, Reports → Tax-exempt expiry tab (window, CSV), till exempt badge + warning. Build/types verified; not visually exercised.
- **Verification (local):** new `wave8_tax_exempt_groups` integration test (own valid $0 tax, own expired taxed+warned, group inheritance $0, expired-override taxed, expiry report + RBAC 403s, retire → taxed+warned, membership clear) plus `rp-db` resolver unit test and `rp-reports` expiry unit test; neighbours green (`rp-reports` 47, `rp-db` lib 19, pricing 3, `wave7_tax_remittance`, `wave7_return_reason_codes`, `customer_setup` 3, `edge_checkout` 10); `pos-desktop` `npm run build` clean. Final fmt/clippy/check + float-grep results are in the slice handoff report.
- **Unverified / limits:** live PostgreSQL (migration `0036` + group SQL SQLite-verified only, standing caveat); live UI; group rows/membership did not propagate in reference-snapshot sync as shipped (superseded by post-roadmap merge-sync propagation below); one group per customer by design; return tax resolves exemption at return time, not the original sale date.
- **Migrations:** `0036` tax-exempt groups — **next free is `0037`** (slice 2 `#15` cards).

#### 9. `#15` Discount / loyalty cards — ✅ Done (Wave 8 slice 2, PR #21) · Effort: M · Risk: Medium · Migration: `0037`
- **Legacy:** `FrmMiscellaneousDiscountCard`
- **Gap:** Nothing exists. Must define stacking rules with price levels and promotions (`#5`).
- **Decisions (taken in slice 2):** stacking is `min(level, promo, card)` — never stacked, never raised; a card discount does **not** log a `#18` price exception (non-manual).
- **Scope:** Card table (`number`, `discount_pct`, optional `customer_id`, `active`), till scan/type entry, discount named on invoice.
- **Exit criteria:** Active card applies deterministically through `price_lines`; inactive/expired card rejected; invoice names applied card discount.

#### 10. `#28` Item prompts at the till — ✅ Done (Wave 8 slice 2, PR #21) · Effort: M · Risk: Low · Migration: `0038`
- **Legacy:** `FrmMiscellaneousPromptGroups`
- **Gap:** Formulas exist, but nothing prompts at moment of sale (e.g., colour/formula prompt on tintable bases, note prompt on special items).
- **Scope:** Prompt groups assigned to products/categories, till modal on add-to-cart, response persisted on line/invoice note.
- **Exit criteria:** Adding a prompted SKU triggers modal; required prompt blocks completion until answered; answer displays on invoice/ticket.

##### Wave 8 slice 2 — Detailed progress (Dec 19, 2026, local; merged PR #21)

- **`#15` Discount / loyalty cards — done.** Migration `0037_discount_cards` (both dialects): org-scoped `discount_cards` (`number` unique per org, case-insensitive lookup/duplicate check, optional `name`, `discount_pct`, optional bound `customer_id`, `active` retire flag, optional `expires_on`, no delete) + `transactions.discount_card_*` snapshot columns. `SaleInput.discount_card_number` (scan/type at the till) is validated before pricing at preview/checkout/quote/layaway — unknown, inactive, expired or bound-to-another-customer cards reject with a clear error, never silently ignored — and priced in `price_lines` as one more candidate off the entered unit price: `min(level, promo, card)`, strictly-lowest wins, ties leave the level/promo naming the line. The card is named on the preview whenever presented (`discount_card_applied` says whether it set any line) and stamped on the transaction / named on the invoice + receipt only when it set at least one line's price. Card discounts never write a `#18` price exception; a clerk's manual discount on the same line still logs exactly one, with the card-priced final price. Holds carry the card number in the parked payload; quotes/layaways price and stamp it like a sale; returns/portal/BOPIS present no card.
- **`#15` API/RBAC/UI:** `GET /pos/discount-cards/lookup?number=&customer_id=` (`PosCheckout`), `GET/POST /admin/discount-cards` + `POST /admin/discount-cards/{id}` (`PricingManage`, audited; the management list is not a till pick list). Admin → Discount cards panel (create/edit/retire, optional customer binding via search); till card entry with Apply (server-validated) / Clear, applied-card naming in totals, card-price tag on ticket lines, card named on the invoice.
- **`#28` Item prompts — done.** Migration `0038_item_prompts` (both dialects): org-scoped `prompt_groups` (name unique per org, `active` retire, no delete), `item_prompts` definitions (`text`, `required`, `sort_order`, `active`), `prompt_assignments` to exactly one product or free-text category (trimmed, case-insensitive like promotions; a group assigned both ways fires each prompt once). Answers ride `SaleLineInput.prompt_answers` and snapshot onto the line's existing `prompts_json` as `{prompt_id, group_id, group_name, text, required, answer}`; displayed on the invoice, ticket and receipt. Required prompts block checkout and layaway server-side (clear error naming prompt + line, before pricing/authorization) and in the till (modal on add-to-cart; Complete re-checks and reopens the modal on the first gap). Preview never blocks. Holds park answers in the payload — resumed holds do not re-prompt answered lines, and a required prompt added while parked still blocks completion; quotes store answers but may record with required prompts open. Stale answers (prompt retired/unassigned since parking) are dropped, blank = unanswered, answers capped at 500 chars.
- **`#28` API/RBAC/UI:** `GET /pos/item-prompts?product_id=` (`PosCheckout`); `GET/POST /admin/item-prompt-groups`, `POST /admin/item-prompt-groups/{id}`, `POST /admin/item-prompt-groups/{id}/prompts`, `POST /admin/item-prompts/{id}`, `POST /admin/item-prompt-groups/{id}/assignments`, `POST /admin/item-prompt-assignments/{id}/delete` (`PricingManage`, audited). Admin → Item prompts panel (groups/prompts/assignments by category or product SKU); till modal on add-to-cart (merged qty bumps do not re-prompt), answers shown on ticket lines.
- **Verification (local):** new `wave8_discount_cards` integration test (RBAC, duplicate/pct/bound-customer validation, lookup, preview/checkout/invoice naming, promo-beats-card and card-beats-promo min pricing, manual+card single price exception, unknown/inactive/expired rejection selling nothing, bound-card enforcement, hold/quote carry) and `wave8_item_prompts` (RBAC, assignment XOR/duplicate, product+category dedupe, required blocks checkout/layaway, answer persistence + invoice display, hold/quote behaviour, retire/unassign). Neighbour, fmt/clippy/check, `pos-desktop` build and float-grep results are in the slice handoff report.
- **Unverified / limits:** live PostgreSQL (migrations `0037`/`0038` + card/prompt SQL SQLite-verified only, standing caveat); live UI (build/types verified, not visually exercised); cards, prompt groups and assignments did not propagate in reference-snapshot sync as shipped (superseded by post-roadmap merge-sync propagation below, assignment hard-delete tombstones included); manual-entry lines with a synthetic product id have no category on file, so category prompts cannot fire for them; portal/BOPIS orders answer no prompts and present no card.
- **Migrations:** `0037` discount cards, `0038` item prompts — **next free is `0039`** (slice 3 `#19` email).

#### 11. `#19` In-app email — ✅ Done (Wave 8 slice 3, PR #21) · Effort: S · Risk: Low · Migration: `0039`
- **Legacy:** `FrmEmailDialog`
- **Gap (closed):** `rp-mail` SMTP + `rp-jobs` queue existed; statement button was `mailto:` only; no invoice email dialog. Compose dialog + sent log now in-app (slice 3 below); `mailto:` is gone from both screens.
- **Still blocked on:** Live SMTP credentials for end-to-end delivery verification — queue + log work without them (rows stay `queued` with the reason, never fake `sent`).
- **Scope:** Compose dialog on invoice/customer screens, queue via `rp-jobs`, persistent sent-log with status (`queued` / `sent` / `failed` — never fake `sent`).
- **Exit criteria:** Queued email records recipient, attachment/type, and real status; live send verified once SMTP creds are supplied.

#### 12. `#29` Same-store sales + new accounts — ✅ Done (Wave 8 slice 3, PR #21) · Effort: S · Risk: Low · Migration: None
- **Legacy:** `FrmReportingSameStoreSales`, `FrmReportingNewAccountsOpened`, `FrmReportingNewAccountsPrior12Months`
- **Gap (closed):** Dashboards were current-period only; YoY same-store + new-accounts report added (slice 3 below).
- **Scope:** Read-only YoY same-store sales report and new-accounts-opened / prior-12-months reports. Low urgency until a full year of live history accumulates.
- **Exit criteria:** Handles missing prior-year data cleanly (shows `N/A` / `—`, never divide-by-zero or invented numbers).

### Wave 8 slice 3 — Detailed progress (Dec 19, 2026, local; merged PR #21)

**#19 In-app email (migration `0039`).**
- **Schema:** `email_sent_log` (sqlite + postgres): org/store/customer/transaction ids (TEXT, no FKs, house style), recipient, subject, body, `attachment_type` (`invoice`/`statement`/`none`, CHECK), `attachment_ref` (invoice doc number / statement `YYYY-MM`), `attachment_file_name`, `status` (`queued`/`sent`/`failed`, CHECK), `error`, `attempts`, `queued_by`, `created_at`, `last_attempt_at`, `sent_at`; org/customer/transaction/status indexes.
- **Endpoints** (`crates/rp-edge/src/http/email.rs`, RBAC `CustomerManage` **or** `ArView` — Cashier/Sales/Manager/Admin pass, Warehouse/Driver/portal 403; audited `email_queued` / `email_send_queued` with recipient/attachment/real status): `POST /pos/email/queue`, `GET /pos/email/log` (customer/transaction filters, limit clamped 1–500), `POST /pos/email/send-queued`. Recipient defaults to the customer's email on file (filled from the transaction's customer for invoice mail), shape-validated server-side; subject 1–200 chars, body 1–10000. Invoice attachment requires a transaction in the org whose doc number matches the ref (and customer, when supplied); statement attachment requires customer + `YYYY-MM` period with a frozen statement row already run (checked at queue time, not send time); `none` rejects an attachment ref. Validation failures queue nothing.
- **Real status, never fake sent:** queueing attempts an immediate send only when SMTP is configured (`RP_SMTP_*`). Unconfigured → the row stays `queued` carrying `SMTP not configured (RP_SMTP_HOST unset) — queued, not sent`, and the UI says exactly that. Transport/attachment failure → `failed` with the real reason, `attempts` incremented, retryable. `sent` is written only after the transport accepts the message. Live delivery is **unverified** — no production SMTP credentials (standing block); verified against a loopback fake SMTP server and a stub transport only.
- **Attachments:** statement → the frozen statement PDF is rendered at send time (existing Typst infra; reconstruction moved to `rp-reports::frozen_statement_pdf`, shared with the statement preview/PDF endpoints, whose 400/404 mapping is preserved) and actually attached, file name recorded. Invoice → type + doc number recorded, **no file attached** (no invoice PDF renderer exists; the body carries the invoice details) — labelled in the compose dialog, not hidden. `none` → plain message.
- **Queue draining:** one shared sender in `rp-mail` (`send_queued_email_log`) backs both the send-queued endpoint and the daily `send-queued-mail` job, which now drains **both** the file outbox (scheduled reports) and the DB sent log; it fails only when there is no outbox directory **and** no deliverable log rows, and succeeds with per-queue queued counts while SMTP is unconfigured.
- **UI:** `EmailComposeModal` on the invoice screen (Email button; auto-open after a sale when the customer has an email on file — the old `mailto:` is gone) and the customer/Accounts screen (statement email with PDF attachment + plain "Email customer"), with recipient/subject/body, attachment label, SMTP-unconfigured honesty note, real result status, Send-queued-now, and the recent sent log for that customer/invoice. Reports → Email outbox tab gains the in-app sent-log section (status/attempts/error + send-queued button), loaded independently so a missing file outbox doesn't hide it.

**#29 Same-store sales + new accounts (no migration).**
- **Report** (`crates/rp-reports/src/same_store.rs`, `GET /bi/same-store?from=&to=&store_id=&format=`, `ReportView`; defaults month-to-date, all stores; JSON + CSV download): per-store current vs prior-year net sales — completed `sale` + `return` subtotals netted (returns stored negative, the KPI net-sales basis), UTC calendar days inclusive, prior period = `[from − 12mo, to − 12mo]`. A store is **comparable** (same-store) when it had ≥1 completed sale/return in the prior period (no store-opened date exists in the schema; labelled as that proxy in the UI). No prior activity → prior/change/% are `N/A` (JSON `null`, CSV/UI literal `N/A`), never an invented zero; prior net exactly zero → real `0`, change shown, % `N/A` (no divide-by-zero). Same-store totals sum comparable stores only; current all-stores total is reported separately. Unknown `store_id` → 400. `change_pct` is an exact `Decimal` (4 dp), serialized as a string.
- **New accounts:** `customers` has no `created_at`, and UUIDv7 mint time was rejected as a source (the legacy migrator mints fresh ids at import, which would invent history). Opened date = earliest `customer_create` audit row (`rp_db::customer_opened_dates`). Sections: opened in `[from, to]`, opened in the trailing 12 months `(to − 12mo, to]`, and 12 by-month buckets ending with `to`'s month. Accounts with no creation audit row (imported / pre-audit) are counted in `unknown_opened_count` and listed nowhere — their opened date is unknown, not guessed.
- **UI:** Reports → "Same-store + new accounts" tab (`SameStorePanel`): from/to + all-stores/this-store, per-store table with `N/A` rendering, same-store totals, new-accounts period + prior-12-months lists, by-month counts, unknown-opened note, CSV download. CSV carries a `section` column (`same_store`, `same_store_total`, `new_account`, `new_account_prior_12_months`, `new_accounts_by_month`, `summary`).

**Verification (Dec 19, 2026, local):** new tests: `rp-db` email-log unit, `rp-reports` same-store ×2, `rp-mail` email-log ×2 (stub transport), `rp-jobs` sent-log job, `rp-edge` `wave8_email_same_store` ×2 (RBAC 403/401, validation 400s queue nothing, unconfigured-SMTP queued + note, unreachable-SMTP failed with attempts, loopback-SMTP sent with statement PDF attached and invoice body-only, audit rows; same-store JSON/CSV with `N/A` prior year, new accounts, reversed-range 400). Neighbours green: `rp-db --lib` 21, `rp-reports` 49, `rp-mail` 10, `rp-jobs` 15, `rp-edge` `customer_jobs_statements` 7, `customer_setup` 3, `wave6_audit_log` 1, `wave8_tax_exempt_groups` 1, `wave8_discount_cards` 1, `wave8_item_prompts` 1. `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo check --workspace --all-targets` clean; `pos-desktop` `npm run build` clean (tsc + Vite); float grep over `crates/*/src` — only the pre-existing `share_pct: f64` in `rp-reports` dashboard.

**Unverified / limits:** live SMTP delivery (no credentials — loopback/stub only; queued rows will send once `RP_SMTP_*` is set); live PostgreSQL (migration `0039` + email-log/same-store SQL are SQLite-verified only, standing caveat); live UI (build/types only, added to the Waves 4–8 smoke check); invoice email has no PDF attachment (no invoice renderer — labelled); new-account opened dates are unknown for imported/pre-audit accounts (counted, not listed); "comparable store" is a prior-activity proxy, not a store-opened date; the email sent log was node-local as shipped (superseded by post-roadmap merge-sync propagation below — log rows and status updates now sync).

**Migrations:** `0039` email sent log (sqlite + postgres) — **next free is `0040`**.

---

### Wave 9 — High-Risk Maintenance — ✅ DONE Dec 19, 2026 (merged PR #22, main `3f7938e`)
**Theme:** Isolated separately because it mutates historical ledger references.

#### 13. `#12` Merge customers / merge inventory — ✅ Done (Wave 9, merged PR #22) · Effort: L · Risk: **High** · Migration: `0040`
- **Legacy:** `FrmMergeCustomers`, `FrmMergeInventory`
- **Dependencies:** `#22` audit trail (Wave 6, merged) + complete FK inventory (below) before code.
- **Scope:** Admin-only two-step flow (preview exact row counts moving → confirm). One DB transaction folds invoices, AR entries, notes, formula history / stock ledger, pricing, and reorder points into survivor; duplicate is soft-deleted with `merged_into` pointer and full audit record.
- **Exit criteria — met:** AR balance, invoice count, and on-hand stock of survivor equal `survivor + duplicate` to the cent/unit (reconciliation tests); duplicate cannot be transacted against (checkout/return guards); re-merging fails cleanly; rollback leaves both untouched (forced-failure test).

##### Wave 9 — Detailed progress (Dec 19, 2026; merged PR #22, main `3f7938e`)

- **FK inventory (re-derived by applying migrations `0001`–`0039`, 87 tables, both dialects):** customer references **15** — `appointments.customer_id`, `ar_ledger.customer_id`, `crm_activities.customer_id`, `customer_jobs.customer_id` (UNIQUE with `job_code`), `deliveries.customer_id`, `discount_cards.customer_id`, `email_sent_log.customer_id`, `order_deposits.customer_id`, `portal_payments.customer_id`, `pricing_rules.customer_id`, `sessions.customer_id`, `statements.customer_id` (UNIQUE with period start/end), `tint_formulas.customer_id`, `transactions.customer_id`, `users.portal_customer_id`. Product references **16** — `count_lines.product_id` (no unique constraint), `count_snapshots.product_id` (UNIQUE with `count_id`), `inventory_ledger.product_id`, `price_exceptions.product_id`, `pricing_rules.product_id`, `product_barcodes.product_id`, `product_uoms.product_id` (UNIQUE with `uom_code`), `promotions.product_id`, `prompt_assignments.product_id`, `purchase_order_lines.product_id`, `reorder_points.product_id` (UNIQUE with `store_id`), `spiffs.product_id`, `tint_formulas.base_product_id`, `transaction_lines.product_id`, `transfer_lines.product_id`, `wallpaper_book_index.product_id`. Job ids never change, so `job_id` references stay valid. JSON/text references decided explicitly: live `pos_holds.payload_json` parked carts are **rewritten** to the survivor in the merge transaction (counted as a `pos_holds` preview row); historical `audit_logs` entity/before-after JSON and sync payloads (`sync_outbox`/`sync_applied_entries`/`sync_conflicts`) **stay history**, never rewritten — the merge appends its own `merge_log` + audit rows naming both ids.
- **Schema (`0040_merge_customers_inventory`, sqlite + postgres):** `customers.merged_into`/`merged_at`, `products.merged_into`/`merged_at` (self-references, indexed) + `merge_log` (org, `kind` customer/product CHECK, survivor, duplicate, actor, `counts_json`, `created_at`). Duplicate row is kept: product `is_active` cleared, customer charge/portal disabled.
- **Engine (`crates/rp-db/src/merge.rs`):** preview = exact per-table survivor/duplicate counts (15/16 referencing tables + `pos_holds`) plus both sides' and combined totals (customer: signed AR balance + invoice count; product: on-hand across stores + distinct invoiced transactions), all `Decimal`. Execute re-runs the preview inside **one transaction**, repoints every referencing row, verifies moved counts equal preview duplicate counts table-by-table before commit (mismatch rolls back), stamps the duplicate, and writes `merge_log` + audit (`customer_merge`/`product_merge`, actor = session Admin) in the same transaction. Self-merge, either side already merged, cross-org and unknown ids fail before any write.
- **Collision rules (deterministic, previewed in `collisions`, tested):** `customer_jobs` job-code clash → duplicate's job renamed `<code>-MERGED-<n>` (smallest free `n ≥ 2`, id kept); `statements` same period → totals + aging buckets fold into the survivor's frozen statement, `pdf_sha256` cleared, duplicate row deleted; `count_snapshots` same count → quantities sum, unit cost quantity-weighted, duplicate deleted (`count_lines` just repoints); `product_uoms` same UOM → survivor's conversion wins, duplicate deleted; `reorder_points` same store → min/max/reorder sum, duplicate deleted; `prompt_assignments` same group → duplicate assignment deleted; `product_barcodes` cannot clash (barcode unique per org) and repoints, so scanning the duplicate's barcode finds the survivor. Survivor fields win, with one inheritance: a survivor customer with no `tax_exempt_group_id` inherits the duplicate's (never silently start charging tax); credit limit/price level/product price+cost stay the survivor's.
- **API/RBAC (`crates/rp-edge/src/http/merge.rs`):** `POST /admin/merge/customers/preview`, `POST /admin/merge/customers`, `POST /admin/merge/products/preview`, `POST /admin/merge/products` — **Admin only** (`SystemAdmin`, like backups/audit viewer; Manager and Cashier 403 on preview and execute, unauthenticated 401). Body `{survivor_id, duplicate_id}`; actor from the session, never the body.
- **Merged-away rejection:** checkout, price preview, holds, quotes and layaways reject a merged customer or merged product line before pricing/authorization, naming the survivor; returns reject a merged customer on the original transaction or a merged product line before any refund (post-merge originals name the survivor, so survivor returns work); counter customer/product search hides merged rows (duplicate barcodes resolve to the survivor).
- **UI (`pos-desktop`):** Admin → Merge tab (Admin only; other roles see the requires-Admin note): Customers/Products toggle, survivor + duplicate search pickers, Preview (combined AR/invoice or on-hand totals, per-table moving counts, collision notes in plain language) → Confirm (disabled until a current preview exists), merged outcome with rows moved + merge log id. Build/types verified; not visually exercised.
- **Verification (Dec 19, 2026, local):** new tests: `rp-db` merge unit ×4 (customer reconciliation AR 100.10 + 49.90 = 150.00 / invoices 3, job rename, statement fold, tax-group inheritance, hold rewrite, no referencing row left on the duplicate, preview counts = moved counts; product on-hand 3.5 + 1.5 = 5.0, snapshot weighted cost, UOM drop, reorder sum, prompt dedupe, barcode repoint; forced-failure rollback leaves both sides untouched with no `merge_log`/audit row; cross-org/unknown/self/re-merge refusals) and `rp-edge` `wave9_merge` ×1 (Manager/Cashier 403 + unauthenticated 401 on all four endpoints, preview totals, execute both kinds, till rejects merged customer/product, returns reject merged product and merged-customer originals while the survivor return succeeds, counter search hides merged rows, survivor on-hand reconciles). Neighbours green: `rp-db --lib` 25, `rp-edge --lib` 40, `edge_checkout` 10, `customer_setup` 3, `wave7_return_reason_codes` 1, `wave8_discount_cards` 1. `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo check --workspace --all-targets` clean; `pos-desktop` `npm run build` clean (tsc + Vite); float grep over `crates/*/src` — only the pre-existing `share_pct: f64` in `rp-reports` dashboard, zero in merge/financial code.
- **Unverified / limits:** live PostgreSQL (migration `0040` + merge SQL are SQLite-verified only, standing caveat — added to the P0 live-PG check); live UI (build/types only, added to the Waves 4–9 smoke check); **sync** (as shipped in Wave 9; superseded by post-roadmap merge-sync propagation below): `merged_into`/`merge_log` did not propagate in reference-snapshot sync and historical sync payloads are not rewritten, so a merge was node-local until merge-sync landed; survivor-field inheritance is tax-exempt group only (notes/address/credit stay the survivor's, duplicate row kept for reference); no un-merge.
- **Migrations:** `0040` merge customers/inventory (sqlite + postgres) — **next free is `0041`**. **Roadmap complete: 29/29 parity items done** (Wave 9 merged PR #22, main `3f7938e`).


---

### Post-roadmap — Merge-sync propagation — ✅ DONE locally (Dec 19, 2026, pending branch/PR)

**Theme:** a merge on one edge reaches HQ and every other edge, and the Wave 7/8 reference rows that never synced ride the same mechanism. No migration (next free stays `0041`).

#### Detailed progress (Dec 19, 2026, local)

- **Models carry the whole row:** `Customer` gains saved `ship_to_*` (8 fields, `0035`), `tax_exempt_group_id` (`0036`) and `merged_into`/`merged_at` (`0040`); `Product` gains `merged_into`/`merged_at` — all `#[serde(default)]` so pre-existing payloads still parse. Repo row mapping + inserts wire every column; reference upserts replace the whole row. Update-path audit: `rp_db::update_customer` deliberately does **not** touch ship-to/group/merged columns (dedicated setters own ship-to/group; an edit must never un-merge), `update_imported_product` and the single-product update never clear `merged_into`, and creation paths construct the new fields as `None`. All ~90 `Customer`/`Product` literal constructors across the workspace gained explicit `None` defaults.
- **Generic table-driven reference sync** (`crates/rp-sync/src/reference.rs`): `tax_exempt_groups`, `discount_cards`, `prompt_groups`, `item_prompts`, `prompt_assignments`, `email_sent_log` and `merge_log` sync on the existing sweep/baseline/newest-wins/pull dirty-safe mechanism, payload = row JSON from explicit column lists (`GENERIC_REFERENCE_TABLES`, org-scoped, type-checked on apply). `REFERENCE_TYPES` is now 9 types in apply order — groups/cards/prompts, customers, products, email log, `merge_log` **last** so the rows a merge names exist before it applies; the edge pull loop and the HQ `GET /api/v1/sync/reference` validation both use that list. Email status updates propagate as ordinary row changes; `merge_log` is append-only. Because the sent log now reaches every store, deliverable selection is store-scoped (`list_deliverable_email_log` / `send_queued_email_log` take the sender's store; only the composing store sends its rows, `store_id IS NULL` legacy rows only to a store-less sender) so two stores cannot both mail the same queued row. Pull-apply now records a synced baseline entry for every applied/identical versioned snapshot, so pulled rows don't echo back on the next sweep and deleting a pulled assignment is detectable.
- **Prompt-assignment hard delete:** the sweep detects a baseline assignment gone locally and enqueues a tombstone (`_deleted` payload); HQ deletes the row and keeps serving the tombstone on pull, so edges that pulled the assignment learn the delete. A tombstone pull deletes the local row unless it holds an unpushed dirty edit (dirty-safe) or a newer clean baseline (re-created/re-asserted after the delete — kept and re-asserted as a conflict).
- **Merge apply on the receiving node** (`rp_db::apply_remote_merge` / `apply_remote_merge_exec`, same engine as a local merge, one transaction): the `merge_log` row lands verbatim under its origin id, every referencing row repoints to the survivor (collision rules included), the duplicate is stamped, and an audit row (`customer_merge`/`product_merge`, `reason_code = remote_merge`, origin actor) is written on the receiving node. Idempotent: a fully-applied replay is a no-op success with no second audit row; a duplicate already stamped into the same survivor still gets its referencing rows repointed, so a stamped snapshot arriving before its `merge_log` (or the reverse) ends fully merged either way. A survivor later merged away repoints referencing rows to the end of its chain while the stamp keeps naming the recorded survivor. A duplicate already merged into a **different** survivor, a missing survivor/duplicate, a cross-org side, or a log id naming a different merge is a recorded conflict, never an overwrite: HQ ingest records `sync_conflicts` and does not mark the entry applied (edge quarantines it, the transaction-conflict handling); edge pull records `sync_conflicts`, counts a pull conflict, and retries next cycle (a missing survivor may arrive by then).
- **Late entries against a merged-away id (new rule 4, `crates/rp-sync/src/resolve.rs`):** a transaction / inventory-ledger / AR-ledger entry naming a duplicate (sold on an edge that had not pulled the merge) repoints through the `merged_into` chain to the final survivor before insert at HQ ingest — customer id, product line ids, inventory product, AR customer — totals unchanged, entry **applied** with a resolved `merge repointed …` audit note in `sync_conflicts`, never quarantined. `MemoryHq` has parity: generic tables, merge apply (stamp + balance move + stored-transaction rewrite; missing snapshots are not a conflict in memory — the receiving edge enforces that on pull — but a known different survivor is), and late-entry repoint with audit notes.
- **Verification (Dec 19, 2026, local):** new `crates/rp-sync/tests/merge_sync.rs` ×6 (two-node edge A merge → DbHq → edge B pull incl. groups/cards/prompts/ship-to/email-log, till rejection, idempotent batch+pull replay, assignment-delete tombstone; late sale/inventory/AR against duplicates repointed at HQ with resolved audit notes; snapshot-before-log and log-before-snapshot both end repointed; different-survivor conflict never overwrites; MemoryHq parity; merge_log-first-in-batch applies after snapshots) plus `rp-mail` store-scoped sender test. Per-crate: `rp-sync` 40, `rp-db` 94, `rp-edge` 209 (+1 ignored doc), `rp-mail` 11, `rp-jobs` 15 — all green. `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo check --workspace --all-targets` clean; float grep over `crates/**/*.rs` (comments included) — only the pre-existing `share_pct: f64` in `rp-reports` dashboard. Existing-test adjustments: `bidirectional_reference` seeded-row loser now audited (2 conflicts, was 1 — ingest reads the live row inside its transaction); `two_edge_burn_in` pulled rows no longer echo back (enqueued counts 2→1, conflict audit unchanged at 3).
- **Unverified / limits:** live PostgreSQL (generic-sync/merge-apply/late-repoint SQL is SQLite-verified only, standing caveat — the P0 live-PG check now also covers merge-sync); live UI (no UI change in this slice; the Waves 4–9 smoke check stands); HQ-seeded (unversioned) generic rows edited on HQ still don't pull over a clean edge row (same seeded-row limit as customers/products — newest-wins needs a version); same-name tax-exempt/prompt groups or same-number discount cards created independently on two edges collide on the org-unique constraint at ingest (ids differ, newest-wins cannot merge them — operator resolves by retiring one side; pre-existing shape, same as customer account numbers); historical sync payloads stay history (never rewritten). Reference-snapshot sync itself (merges/ship-to/groups/cards/prompts/email-log) is now covered by the two-node tests below, so it leaves the unverified list; live PG and live UI remain.
- **Migrations:** none — **next free is still `0041`**.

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
| 12 | Merge customers / merge inventory | ✅ Done | **Wave 9** · PR #22 · `0040` (High risk) |
| 13 | Slow-moving stock + turns | ✅ Done | Wave 3 · PR #11 |
| 14 | Sales by rep/time, top 50, lapsed | ✅ Done | Wave 5 · PR #16 |
| 15 | Discount / loyalty cards | ✅ Done | **Wave 8 slice 2** · PR #21 · `0037` |
| 16 | Credit hold | ✅ Done | Pre-existing + Wave 4 · PR #15 |
| 17 | Price-list matrix | ✅ Done | Wave 1 · PR #2 |
| 18 | Daily price exception report | ✅ Done | Wave 5 · PR #16 · `0032` |
| 19 | In-app email | ✅ Done | **Wave 8 slice 3** · PR #21 · `0039` (live send needs SMTP creds) |
| 20 | Inventory transaction history | ✅ Done | Wave 6 · PR #19 |
| 21 | Order fulfilment queue | ✅ Done | Wave 7 · PR #20 · `0034` |
| 22 | User log / audit trail | ✅ Done | Wave 6 · PR #19 |
| 23 | Tax-exempt groups | ✅ Done | **Wave 8 slice 1** · PR #21 · `0036` |
| 24 | Eco-fee + tax remittance reports | ✅ Done | Wave 7 · PR #20 |
| 25 | Inventory valuation + stock status | ✅ Done | Wave 6 · PR #19 |
| 26 | Delivery directions + ship-to | ✅ Done | Wave 7 · PR #20 · `0035` |
| 27 | Return reason codes + voided/duplicate reports | ✅ Done | Wave 7 · PR #20 · `0033` |
| 28 | Item prompts at the till | ✅ Done | **Wave 8 slice 2** · PR #21 · `0038` |
| 29 | Same-store sales + new accounts | ✅ Done | **Wave 8 slice 3** · PR #21 |

---

## Shipped Release Summary (`v0.1` → `v1.6.0`)

Detailed scope, test counts, verification notes, and commit hashes are preserved verbatim in [`docs/plan-history.md`](docs/plan-history.md).

- **`v0.1`–`v0.6` (Phases 0–5):** Core engine, offline counter POS + sync + hardware, formula tracking & EDI, contractor AR & inventory back-office, CRM & delivery POD, mobile PWA / contractor portal / BOPIS storefront.
- **`v1.0`–`v1.2.1` (Phases 6–8 + Setup):** BI dashboards & scheduling, legacy CSV migrator, chaos sync testing, security review, auth/RBAC enforcement, PostgreSQL HQ + HTTP sync ingest, GUI first-run admin setup.
- **`v1.2.2`–`v1.4.4`:** CI installers, `pos-desktop` consolidation (absorbed `web-backoffice`), machine-tinting cleanup, dead-letter & CORS/rate-limiting hardening (F8/F10), embedded loopback Tauri server, customer setup, Bennett catalog import, oldest/specific invoice AR payment, HQ easy setup, shared themes across all apps.
- **`v1.5.0` (Waves 1–3, Dec 3):** Price-list matrix, physical count snapshots, barcode labels, spiffs & commission, finance charges, signature capture, real till close-out, order deposits, slow-moving stock & turns (`0024`–`0029`).
- **`v1.6.0` (Rename + Waves 4–5, Dec 17):** Full rename Decor POS → Rust POS (`df-*` → `rp-*`, `rp-server`), promotional pricing (`0030`), invoice search + technical notes (`0031`), credit-hold report, min/max bulk grid, daily price exception report (`0032`), sales reports set.

---

## Parity + Rough-Edges Audit (Dec 24, 2026) — Kiel: "still doesn't have feature parity… tighten up everything"

Three evidence-based audits (29 tracker items end-to-end; legacy forms beyond the 29, filenames only; standard POS reports + rough edges). **Verdict: tracker 29/29 is real in backend, but parity was overstated** — role-broken screens, demo-seeded mobile, missing classic reports, and money-path holes the tracker never covered. Fixed in this PR (`muse/parity-tighten`); remainder ranked below.

### Fixed in this PR
- **P0 money:** repeat returns netted (migration `0041` return→original link, cumulative qty + per-payment refund caps, sync carries link; pre-0041 returns can't net); bill-pay authorize/post atomic + void on failure + cross-customer key replay rejected; BOPIS same void fix; **gift-card tender rejected server-side** (was auto-approve any amount, no ledger) in checkout/layaway/order-deposit + removed from deposits UI; failed auto-voids write `void_failed` audit rows; below-cost manual discount requires Manager/Admin server-side.
- **P0 screens:** Cashier Till close-out / Deposits / Products no longer blanked by secondary 403s (`allSettled` + permission notes); sidebar + Products tabs role-gated to backend permissions; 403 no longer masquerades as empty.
- **P0 mobile:** demo catalog/customer/USD gone — real product/customer/store search, currency from `/health`, `list_unit_price`/`manual_discount_pct`/`prompt_answers` sent, 320–448px table guards.
- **P0 packaging:** RPM `Obsoletes:`/`Conflicts: decor-pos` in `tauri.conf.json` (bundler support verified; bundle itself not built here).
- **Standard reports built:** X report (non-resetting, all tenders), sales by department/vendor/clerk/category, gross margin by category/vendor, returns-by-reason, layaway/holds/quotes aging with balances, shrinkage summary — all JSON+CSV+UI. CSV added: AR aging, commission, finance journal, audit log, Z/deposit, count sheet. Daily/low-stock formatted tables (was raw JSON). Inquiry quote/layaway always-empty fixed. **Store-timezone bucketing** (sales-by-hour/daily/dashboard/KPI/mobile today; UTC fallback labelled). Report print CSS fixed (packing slip no longer blank).
- **Rough edges:** Return button on Invoice History (no UUID typing); ship-to form race fixed; desktop POD real SignaturePad; import cancel between batches; `job_runs` persistence (migration `0042`, retention 90d/500); stale labels (Moneris, tint, drawer/location honest-unavailable, storefront demo text, hardcoded store name); `phase5_portal_exit` date time-bomb fixed.
- Migrations `0041`–`0042` both dialects — **next free `0043`**. Live PG/UI/hardware still unverified (standing caveats).

### Still missing — ranked, decision/hardware/creds gated
- **P0:** F9 TLS + Secure cookies before non-LAN exposure (infra/Kiel); live PG check `0030`–`0042`; tax/eco preset rates unverified for filing; gift-card ledger if gift cards wanted (tender disabled until then).
- **P1:** accounts payable/vouchers (biggest missing legacy subsystem, L — scope vs accounting package is Kiel's call); order-deposit completion (collect balance/convert order→sale; till special-order creation); invoice PDF renderer + attach; signature + audit-log HQ sync; cashier void-with-manager-PIN needs scoped override authorization design; same-name sync collisions + HQ-seeded unversioned rows (merge-rule decision); period close/lock (month/year, back-dating prevention); cross-store availability (multi-store only); Helm chart refresh or mark unsupported; SFTP/AS2 real transport (vendor/creds); portal/BOPIS cards/prompts/ship-to parity; spiff/promotion/prompt edit UI + pickers (backend exists).
- **P2:** legacy reports (daily sales summary formatted, customer detailed sales, name-and-address/mailing, vendor receiving, units sold, rep×customer); classification maintenance + hazard/SDS field; receipt/invoice message customization; tax-code/tender/terms maintenance; record locking; bin locations; credit-hold since/reason; department names (ID-labelled in breakdown until a name table exists); portal invoice detail/PDF.
- Already-fixed since older notes (plan was stale): portal login, POD photo upload, session token httpOnly cookie (localStorage line above superseded), provider refunds, auto-void on failed commit.

## Slice 27 egui v0.29.0 (Dec 25, 2026, draft — not merged)

Alternate UOMs real backend+GUI (migration `0049`
`product_uoms.list_price`, exact Decimal, server-authoritative
pricing, stock/eco/spiff in base units, org-scoped audited
CRUD), Kiel tender corrections (Select Tender dropdown, two
parallel payment columns, Amount Owing > Amount Tendered >
Select Tender > Complete Sale), F10 Map removed, F-key rail
replaced by hamburger menu (shortcuts kept), Job Name +
Customer PO fields, 1100x700 Find/Discount clipping fix.
OpenCode DeepSeek/Hy free limits blocked both workers at
launch; Muse implemented the whole slice. Tauri/mobile
alternate-UOM parity owed (edge API ready). Next free
migration after this slice: `0050`.
