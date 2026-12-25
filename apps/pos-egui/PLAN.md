# Rust POS — egui interface plan

Approved by Kiel Dec 24, 2026. Prototype v0.2.0 (Till + Inventory,
read-only) verdict: minimally acceptable, good start. This plan is the
full interface built slice by slice on that prototype.

## Design direction (Kiel, Dec 24)

- Keep our interface **pretty close to the egui prototype** — navy nav
  rail on the left, clean counter-POS panels. **Not a Decor Fusion
  clone, and not their menu bar** (Kiel doesn't like it).
- Take elements from Decor Fusion where they earn their place:
  - **Order Entry grid entry** — customer/job strip on top, line grid
    in the centre (Item / Description / Quantity / UM / List Price /
    Discount / Unit Price / Total), entry row under the lines.
  - **F-key rail** on the right (Help F1, Search F2, Misc F3,
    Complete F4, Save F5, Void F6, Packing Slip F7, Print F8,
    Map F10, Deposit F11, Email F12) — real F-keys wired to the same
    actions.
  - **Stock panel** bottom-left (On Hand / Available / Allocated /
    On Order for the selected line) and **totals placement**
    bottom-right (SubTotal / tax / Total), tender under totals.
  - **Item detail layout** (item-record reference) for inventory
    detail: identity fields top-left (Number, Description,
    Department, Class, Fine Line), stocking fields top-centre (UPC,
    Unit of Measure, Stocked, Type, Pricing Method), big price block
    top-right (list/preferred + standard cost), tab strip
    (Properties / Pricing and Costs / Purchasing And Stocking /
    Store Availability / Sales - Summary / Sales - Detail / History),
    price-level table + costs table (Standard / PO Cost / Average /
    Last), alternate UOMs, OK/Cancel footer.
  - Customer record structure for Customers detail (account, type,
    company/contact, address, phone/email, price level, credit
    terms, tabs: Properties / Contacts / Jobs / History / Credit /
    Special Pricing / Sales) — structure only, our styling.
  - Purchase Order Entry structure for Purchasing (vendor + ship-to
    top, line grid Order/Recv/B-O/UM/Req Date/Std Cost/Discount/
    Unit Cost/Extension, stock strip bottom-left, totals
    bottom-right, F-key rail with Receive F4).
- Reference images: `~/workspace/your_files/decor-fusion-reference/`
  (layout structure only — no proprietary code or assets copied).

## Standing rules

- Backend/DB untouched: `rp-*` crates are reused as-is; the egui app
  is a new front end, not a backend change.
- Money is `Decimal`/integer cents, never float.
- **No-scroll 1366×768**: every screen fits; only lists/grids scroll
  internally. Totals and actions never leave the screen.
- Version shown in the GUI (nav rail + window title); bumped every
  build.
- Tint labels per line, never converted: BM Gennex **32 shots/fl oz**,
  Sansin **48 shots/fl oz**.
- Never write Kiel's real DB from a prototype slice. Checkout is
  exercised against a **copy**, clearly labelled COPY MODE, until
  Kiel approves live use.

## Architecture decision

**Pick: embedded `rp-edge` HTTP on 127.0.0.1 (ephemeral port), egui
as HTTP client — the same shape Tauri uses.**

- Tauri already embeds `Edge` + `router_from_arc` on
  `127.0.0.1:0` because the webview needs HTTP. egui is native and
  *could* call `Edge` methods directly, but the HTTP layer is where
  the RBAC gate lives (`rp-auth-http` role→route matrix, session
  validation, CSRF for cookie clients). Direct `Edge` calls would
  bypass permission checks unless we re-implement the gate in the
  GUI — a second, drifting copy of the security boundary.
- Direct `rp-db` was rejected outright: it skips checkout pricing,
  tax/eco, surcharge, credit checks, inventory deltas, outbox/sync
  and audit — all of which live in `rp-edge`.
- Cost of HTTP: JSON (de)serialisation of the same `SaleInput` types
  (shared Rust types from `rp-edge`, so no wire-format drift), and a
  loopback listener bound strictly to `127.0.0.1:0` (never LAN).
  Bearer-token auth (no cookies) means no CSRF surface.
- Read-only catalog browsing (Till search, Inventory, Customers
  list) still reads SQLite `mode=ro` in-process for speed
  (3,515 products in memory, ~0.01 ms filter). Writes go through
  the edge API only. When the edge is running it owns the DB file;
  the read-only connection coexists (WAL) — to be re-verified at
  live-cutover slice.
- Eventual home: new crate **`apps/pos-egui`** in
  `kielforeman-collab/rust-pos`, workspace member, depending on
  `rp-edge`/`rp-domain` by path. First slice lands it on branch
  `muse/egui-interface` for Kiel's review; no merge without him.

### Auth

Reuse the existing session/token approach verbatim:
`POST /pos/auth/login` (email + password) → bearer token held in
memory only → `Authorization: Bearer …` on checkout. Cashier
attribution comes from the session, exactly like the Tauri till.
No new credential store, no invented users. First-run setup
(`POST /pos/auth/setup`) is the existing GUI flow, Kiel's step.

### Checkout safety in this slice

`Edge::open` runs migrations and seeds price levels — i.e. it
*writes*. So the egui app only starts the embedded edge when given
an explicit `--checkout-db <path>` pointing at a **copy** of the
store DB, and shows a COPY MODE banner naming that path. Default
launch (HP binary, real `~/pos-desktop.db`) stays read-only with
checkout disabled and the reason on screen. Live-DB edge startup is
a later, explicitly approved cutover step (it is what Tauri does
today, but egui doesn't get that trust by default).

## Screens, in build order

1. **Till complete** *(this slice)* — Order Entry grid, customer/job
   strip, fixed search panel, stock panel, totals + tender
   (Cash/Card/Charge, denominations, change), F-key rail, sign-in,
   real checkout via `POST /pos/transactions` against a DB copy.
   Follow-ups in later Till slices: holds/quotes (Save F5), returns,
   discount/coupon lines, tint formula attach, receipt print /
   packing slip / email (F7/F8/F12), drawer, price-preview totals
   from the edge instead of local GST/PST estimate.
2. **Inventory + detail/edit** — list/search/vendor filter (done in
   prototype), double-click detail in item-record layout *(detail
   layout lands this slice, read-only)*; edit + save via edge
   inventory API, price-level/cost editing, purchasing-and-stocking
   fields, store availability, sales history tabs.
3. **Customers** — list/search/detail read-only *(this slice)*,
   attach customer to till sale; then create/edit, jobs, credit/
   collections, special pricing, sales history via edge API.
   Note: the current store DB has **0 customers** — screen shows an
   honest empty state against the real DB; screenshot proof uses
   clearly-labelled demo rows seeded into the scratch copy only.
4. **Purchasing / PO** — PO entry in purchase-order-entry structure:
   vendor/ship-to, line grid, receive (F4), suggested orders,
   vendor records. Via existing edge inventory/PO routes.
5. **Reports** — **awaiting Kiel's day-end cash summary + GL ledger
   screenshots; do not invent those templates.** Existing edge
   report routes (X/Z closeout, daily usage, low stock, BI) get
   screens once the day-end/GL formats are pinned by his examples.
6. **Settings** — store/hardware/users/theme via existing admin
   routes; GUI-only setup (no CLI password/UUID steps, per standing
   rule).

## Slice 1 (v0.3.0) — what lands

- Till reworked to Order Entry elements (grid columns, customer/job
  strip, stock panel, totals bottom-right, right F-key rail with
  real F-key handling) while staying prototype-close.
- Sign-in + tender + Complete wired to embedded rp-edge checkout
  against a DB copy (COPY MODE); sale recorded in the copy only.
- Customers screen (list/search/detail read-only, attach to till).
- Inventory double-click detail in item-record layout (read-only).
- Screenshots at 1366×768 per screen; binary replaced on HP
  (`~/workspace/rust-pos-egui`), version bumped, RAM measured.
- Branch `muse/egui-interface` with `apps/pos-egui` pushed for
  review. **No merge.**

## Verification notes

- Checkout end-to-end is verified against a disposable DB (fresh
  file, first-admin setup there, one seeded product, cash sale via
  the same HTTP path the GUI uses) plus the GUI flow against a copy
  of the real DB. Kiel's real DB is never written.
- Known slice limits, stated plainly: totals on screen are a local
  GST 5% + PST 7% estimate until price-preview is wired (checkout
  response totals are authoritative and shown after completion);
  card tender uses the standalone-terminal provider (cashier keys
  the amount on the external terminal); allocated/on-order stock
  figures are placeholders until the inventory API slice; F-keys
  without a backend action yet say so on screen.

## Customer detail tabs (Kiel-approved, Dec 24)

Properties / Contacts / Jobs / History / Aging / Credit /
Special Pricing / Sales Summary / Sales Detail / Email History.
Slice 1 shows the full tab strip with Properties live and the rest
marked "(pending)" — no faked data. Backend support mapped against
`rp-edge` routes:

| Tab | Backend today | Gap |
|---|---|---|
| Properties | `GET /pos/customers/{id}` + edit | none |
| Contacts | single contact fields on customer row; CRM activities exist | no multi-contact table/route — backend addition needed |
| Jobs | `GET/POST /pos/customers/{id}/jobs`, update/delete | none |
| History | `GET /pos/customers/{id}/transactions` | none |
| Aging | `GET /ar/aging`, `GET /ar/customers/{id}/summary` | per-customer aging buckets to confirm in AR summary shape |
| Credit | AR customer summary (balance + credit controls), credit-hold/terms fields | none known |
| Special Pricing | price level per customer, discount cards, matrix pricing | no per-customer contract-price list — confirm if needed vs price levels |
| Sales Summary | BI top-customers / dashboard aggregates | no per-customer summary endpoint — aggregate client-side from transactions or add route |
| Sales Detail | customer transactions endpoint | none |
| Email History | mail outbox (`rp-mail`) exists | no per-customer email-history route — backend addition needed |

Adapt layout to backend where routes exist; backend additions
(Contacts, Email History, possibly Sales Summary) are scoped when
the Customers write slice is approved — not invented in the GUI.

## Nav orientation (Kiel, Dec 24)

Nav is switchable **top or left, default left**, toggle in the GUI
("Nav: Left" / "Nav: Top"), persisted in
`~/.config/rust-pos-egui/config.toml` (`nav = "left"|"top"`),
survives restart. `--nav top|left` overrides for one run
(screenshots) without persisting.

## Theming (Kiel, Dec 24 — architecture now, variants later)

Token-based from the start: a `Theme` struct of colour / spacing /
radius / font-size tokens; screens read tokens, no hardcoded colours
in screen code. This slice ships only the **clean default theme**
(the prototype look). Later variants map to the existing five
shared themes (`apps/shared-themes`: Expanse Ops default, Mono
Document B/W, Dark W/B, LCARS TNG, TOS) — LCARS/Expanse explicitly
deferred by Kiel; start clean, add variants once screens settle.
Theme choice will persist alongside nav orientation in
`~/.config/rust-pos-egui/config.toml`, and eventually follow the
account preference like the web frontends (`/pos/auth/me/theme`).
