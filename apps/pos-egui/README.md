# pos-egui — Rust POS egui interface

Native egui front end for Rust POS, built slice by slice. See
[PLAN.md](PLAN.md) for design direction, architecture (embedded
rp-edge HTTP on 127.0.0.1, same shape as Tauri), screen order, and
safety rules.

Slice 1 (v0.3.3): Till with Order Entry grid + F-key rail + stock
panel + sign-in/tender/checkout against a DB **copy** only
(`--checkout-db <copy>`, COPY MODE banner; default launch is
read-only against the real DB), Inventory with item-record detail,
Customers list/search/detail (Properties live, other tabs pending),
inventory edit save via edge (copy + sign-in), token-based theme
(clean default; variants later), nav top/left persisted.

```bash
cargo run -p pos-egui --release            # Till, read-only, ~/pos-desktop.db
cargo run -p pos-egui --release -- --screen customers
cargo run -p pos-egui --release -- --checkout-db /path/to/copy.db
cargo run -p pos-egui --release --features selftest -- --selftest-checkout
```

Nav switchable top/left (default left), persisted in
`~/.config/rust-pos-egui/config.toml`. Money is Decimal/integer
cents, never float. Layout target 1366x768, no page scroll.

Slice 2 (v0.4.0): larger fonts, edge price-preview totals,
holds/quotes/returns on Till.
Slice 3 (v0.5.0): Customers create/edit + live tabs, Purchasing/PO
create+receive, store-local daily-usage date fix, CI draft-skip.
Slice 4 (v0.6.0): Reports screen (16 standard edge reports; day-end
cash summary + GL ledger labelled pending Kiel's screenshots, not
invented), Settings screen (store setup via `/admin/store`,
appearance/nav, about/version), Inventory stock filters + on-hand
column + vendor summary, obvious "+ New Customer" with plain-language
read-only banner and explicit in-GUI "Enable live mode" (default
launch stays read-only; live writes need enable + sign-in), smallest
font tier up again (small 15, body 16, version footer 15).
Slice 5 (v0.7.0): Daily Work queues (holds/quotes/layaways/
will-call-delivery-pickup/purchase orders, nav count badge),
real allocated/on-order/available stock states (ledger committed
+ open layaways; open PO remaining), customer Contacts/Special
Pricing/Email History from crm_activities/pricing_rules/
email_sent_log, unified colour search stub in the Till field
(local color_catalog + formula-history index, (system, code)
rows, Gennex 32 / Sansin 48, sub-5 ms target shown; ColorX/Sansin
MCP formula fetch labelled pending, not faked).
Slice 9 (v0.11.0) "Hand over the ticket": F8 invoice / F7 packing
slip preview + system-printer (`lp`) / Save .txt from the last
completed transaction, rendered from the edge
`GET /pos/transactions/{id}/invoice` (packing slip carries no
prices; tint formula rides under its line); F12 emails that invoice
via `POST /pos/email/queue` and reports the row's real
queued/sent/failed status (no SMTP = queued, never fake-sent; no
customer email = plain refusal). Ticket autosaves to
`~/.config/rust-pos-egui/ticket-draft.json` on every mutation
(write-then-rename; `RP_EGUI_DRAFT_PATH` overrides) and offers
"Recover unsaved ticket?" on launch; clears on Complete/Void/Hold/
Quote. F6 Void asks confirm + reason (return-reason codes when
loaded, presets otherwise). Price-reason fix: the real fixed
`price_level_id` rides the sale and the entered unit price is list
(the edge matrix rule applies the level), so level discounts are no
longer mislabelled `manual_discount_pct`; attaching a customer
auto-applies their price level (Clear resets to Retail).
Guardrails at Complete: require-PO / require-job block with
plain-language prompts; credit hold / charge-not-enabled / sale
alone over credit limit block Charge only (cash/card still work).
Demo/screenshot harness: `--demo-doc invoice|packing`, `--demo-void`
(labelled DEMO).
Slice 10 (v0.12.0): split tender (Cash/Card/Charge rows on one
sale, add/remove/fill-remaining, paid/change/short shown; only
cash may overpay, card portion may carry the card surcharge —
edge total final), F11 Deposit (layaway deposit on the current
ticket via `POST /pos/layaways`, 25%/50% shortcuts, balance
owing shown, no stock moves), and manager override PIN
(approver picked from Manager/Admin users loaded read-only,
`POST /pos/auth/override-verify`, PIN never stored, approval is
one-shot for this ticket and bypasses the require-PO/job /
credit-hold guardrail block; edge audit-logs it). Payment now
sits above sign-in in the tender card so split rows are visible
at 1366x768 with Complete pinned.
Slice 11 (v0.13.0) "Daily Work actions act on the row": every
Daily Work row carries its id and acts on that item — Resume
that hold into the Till cart (customer/job/PO loaded), Convert
that quote via `POST /pos/quotes/{id}/convert` (edge closes it
`converted`, returns lines/customer/job/PO; abandoning the
ticket loses the quote, like a resumed hold), Pay that layaway
via `POST /pos/layaways/{id}/payment` (dialog prefilled with
the balance owing, Cash/Card/Charge; overpay and gift-card
refused, payoff completes the layaway and posts the stock
movement creation held back), Will-Call/Pickup and Deliveries
split queues with Picked up / Delivered
(`POST /pos/orders/{id}/mark-fulfilled`), Receive opens
Purchasing with that PO preselected (never auto-receives).
Actions need edge + sign-in like every write; read-only clicks
say so plainly. F1 Help overlay (F-keys + screens; F3/F10
labelled not wired) and a cart-line BACKORDER warning when qty
exceeds available fold in.
Slice 12 (v0.14.0) "Settings depth + first-run setup": Settings
is nine tabs (Store, Tax & eco, Users & roles, Hardware,
Pricing, Tint MCP, Data/backup, Appearance, About) replacing
the "More sections" placeholder, wired to the real edge admin
endpoints: users list/create/edit/deactivate/counter-PIN/revoke
sessions (hashes never shown), hardware printer/terminal config
save + diagnostics + labelled test print (honest printed/error),
price levels from the backend + pricing-rule edit (level
percentages are GET-only — labelled), backups + back-up-now +
staged restore behind a confirm (applies on restart, never
live), audit-log viewer, sync/email status lines. Tint MCP
commands are GUI-editable in Settings and persist to
`~/.config/rust-pos-egui/config.toml` (env still overrides, GUI
beats autodiscovery; missing path refused plainly). Tax/eco
rates are backend presets with no edit endpoint — shown with
components/eco counts and labelled unverified (BC EHF table
unverified), never invented. First run: a fresh DB path, or a
COPY/live edge reporting `needs_setup` (users table empty),
shows a GUI setup screen (store name/code, CA/BC/CAD/
America/Vancouver defaults editable, first admin name/email/
password+confirm typed by the user; password hashed by the
edge, never logged/stored in plaintext), then signs the admin
in and saves the store via `POST /admin/store`. A DB with users
never triggers it; read-only launch with no edge only shows a
banner and never blocks browsing. Writes still need COPY
MODE/live mode + Admin sign-in; default launch is read-only
against the real DB.
Slice 13 (v0.15.0) "Reports tables/CSV + till closeout":
Reports gains sub-tabs. Reports render as real tables when the
edge returns rows (array-of-objects detection, money cells as
amounts, 200-row display cap) with Save CSV to Downloads
(proper quoting); non-tabular reports keep flattened lines
(15px). Till closeout (X/Z) tab: load current till, open till
with opening float, X report (non-resetting), bank deposit
report, close till (Z) behind a confirm with counted cash /
retained float / notes, recent closeouts list, and Save CSV
using the backend `?format=csv` for X/Z/deposit. Day-end cash
summary + GL ledger still await Kiel's screenshots (labelled,
not invented); period close/lock has no endpoint yet.
Modular split step 2: `src/format.rs` extracted verbatim.
Slice 14 (v0.16.0) "Inventory tabs depth + partial receive":
item-record tabs are real (Properties, Purchasing & Stocking
with editable min/max reorder point, Store Availability,
Sales Summary/Detail from local transaction lines, History
ledger movements). Purchasing receive loads PO lines and posts
entered quantities only — partial receives leave the remainder
on backorder. Modular split step 3: `src/mcp.rs` verbatim.
Slice 15 (v0.17.0) "Colour-first Till": picking a colour with
no base selected parks it as pending and suggests matching
bases (Sansin colour -> Sansin base 48, Gennex -> Benjamin
Moore base 32, recommended base first); adding a base attaches
the MCP formula automatically. Customers appear in the same
Till search field and attach on click with their price level.
Colour rows show rgb_hex swatches; Colour history modal lists
stored formulas (edge signed-in, local read-only otherwise)
and parks the picked (system, code). Modular split step 4:
`src/model.rs` verbatim.
Slice 16 (v0.18.0) modular screens split: `main.rs` 12,786 ->
~1,450 lines. Screens are `impl App` blocks under
`src/screens/` (till, till_ops, till_ticket, modals, colour,
daily_work, customers, inventory, purchasing, reports,
settings) plus `draft.rs`, `db_load.rs`, `selftest.rs`,
`app_common.rs` — verbatim moves, `pub(crate)` only. Audit gap:
paid-in-full layaway ($0 balance) completes from Daily Work
(stock posts, no payment row; $0 card refused).
Slice 21 (v0.23.0) counter/audit: per-line discount/price
override on the selected cart line (percent off list or set
unit price, reason required; the manual price is the final
price — level/contract/promo do not stack; below cost needs a
manager override PIN, enforced in the GUI and by the edge,
which validates the named approver against the recent
override audit and stamps reason + approver on the price
exception, migration 0046), contract/special pricing visible
at Till (customer job picker sends `job_id`; edge preview
line prices with contract/manual labels; tender and split
checks run against the preview total), cash denominations +
Complete pinned visible at 1366x768 (only split/sign-in
scroll), and store-local date defaults in rp-jobs, the
rp-server CLI, BI handlers and HQ low-stock/AR-aging.
Slice 22 (v0.24.0) closes slice-21 gaps: the F-key rail is
fully on-screen at 1366x768 (exact width budget — tender 252 +
rail 104 + gaps reserved, grid columns and stock row sized to
fit their allocation instead of expanding it and pushing the
rail off the right edge; rail buttons widened so F11 Deposit /
F4 Complete no longer clip, fonts unchanged). Tauri desktop
and mobile PWA now match the egui till on manual discounts:
reason required, list in `unit_price`, discounted price as
`manual_unit_price` (final — level/contract/promo/card do not
stack), below-cost discount asks for a manager PIN and names
the approver on the sale (edge validates + stamps the price
exception); holds restore reason (and derive % for set-price
holds). Migration 0046 is verified upgrading a pre-0046
database with existing price-exception data
(`crates/rp-db/tests/sqlite_migration_0046_upgrade.rs`), not
just a fresh DB.
Slice 23 (v0.25.0, stacked on slice 22) integrates the
parallel OpenCode worktrees, reviewed and fixed in
integration: price-level percentages are now editable
(Settings > Pricing, `POST /pricing/levels/{id}`,
PricingManage, 0-90%): the save syncs the level's unscoped
matrix rule in the same transaction, so preview/checkout
pricing actually moves (scoped rules still override) —
built with OpenCode (DeepSeek) and reviewed/fixed in
integration, as were the new `format.rs` unit tests
(OpenCode Hy), which caught integer trailing-zero quantity
formatting ("10" -> "1") and exact-cap report truncation
labelling. Still blocked/labelled, not faked: day-end
cash + GL (Kiel screenshots), integrated payments / CCP
submit / EDI transport / autopay / gift-card ledger
(credentials/decisions), BC EHF rates unverified.
Slice 24 (v0.26.0): Tender moves into a
Complete Sale / F4 modal on a Sale (Amount Owing, Select Tender,
Amount Tendered) instead of a permanent right pane — C Cash,
V Visa, M Mastercard, A Amex, D Debit, E Interac e-Transfer,
O On Account (never "Charge"), with letter keys only when no text
field has focus, Enter to complete when valid, Esc to cancel back
to the ticket untouched, and split tender rows inside the modal
(denomination shortcut buttons removed). Card amounts are keyed
manually into the Moneris terminal — no card data in POS; On
Account keeps credit hold / not-enabled / limit guardrails and the
below-cost manager override PIN. Compact Till layout: invoice
number in the header (last completed invoice, or "Invoice # assigned
on Complete" — never invented), visible totals block, narrower
full-height F-key rail with drawn icons, capped search field, and
only the main sale list scrolls. Keyboard-only sale: F2 search →
type code + Enter adds the top match → Tab through fields → F4 →
letter + Enter. Ticket draft version bumps 1→2 (v1 0 Cash / 1
Card→Visa / 2 Charge→On Account maps on load).

Slice 25 (v0.27.0, draft slice — not merged): Till customer strip
wraps below ~1150px so Salesperson never clips; keyboard audit of
the rest of the screens (Esc/Enter in modals, Tab locked to modal
layer, F-keys gated behind modals/text fields);
Settings > Hardware gains a labelled test print
(POST /pos/hardware/test-print, honest printed/error status, never
a fake success); editing a price level's unscoped pct_off_list
matrix rule now syncs back to the level fraction (scoped rules do
not); parked draft.rs unit tests integrated against draft v2.

Slice 26 (v0.28.0, draft slice — not merged): Settings > Tax & eco
becomes an editable rate editor over `GET /admin/tax-rates`
with per-row `POST /admin/tax-rates/{id}` /
`POST /admin/eco-fee-rates/{id}` for changed rows only — tax components as exact Decimal fraction
strings (0.05 = 5%, QST 0.09975 preserved) and eco-fee bands as
exact Decimal amounts, validated client-side (no float, no
percent/exponent input), Tab through tax fields then eco fields
then Save, eco list scrolls internally so the tab fits 1366 with
no page scroll. The BC EHF (eco handling fee) table stays
labelled **UNVERIFIED** prominently, including any backend-sent
label; editing a rate does not verify it against an official
schedule. Settings > Data / backup gains an Email / SMTP editor
beside sync/email status (audit list shortened, scrolls
internally) over GET+POST `/admin/smtp-settings`: host, port
(blank = TLS-mode default), TLS Off/STARTTLS/TLS, username,
password, from address, in that Tab order. The password is
write-only — masked, blank = keep the saved one, never displayed
back or logged; only `password_set`/`configured` status is shown.
Queued mail is labelled queued, never claimed sent, and saving
SMTP settings does not mark anything sent — the sent-log status
is the truth. Strict validation and queued-honest wording follow
the desktop Hy audit (opencode-slice26), adapted to Decimal
strings. F1 help mentions both editors.

Slice 27 (v0.29.0, draft slice — not merged): Kiel live
corrections + alternate UOMs. Select Tender is a dropdown like
Decor Express; split tender is two parallel payment columns
side by side in the modal (e.g. Mastercard + Visa, mixed
cash/credit), each column Amount Tendered above its Select
Tender dropdown, Amount Owing on top, Complete Sale last, no
tendered summary below; letter keys C/V/M/A/D/E/O act on the
focused column, Tab/Enter flow, change/still-due exact cents,
second column optional (blank = remainder/exact rules). F10
Map is removed entirely (F9/F10 do nothing, labelled nowhere);
the visible F-key rail is replaced by a hamburger Menu at the
top of the Till with the same actions labelled by F shortcut
(F1-F8/F11/F12 still work, Esc closes, disabled states honest),
reclaiming the rail width. Till strip fields are Job Name and
Customer PO (the customer's purchase-order number), wired
through draft autosave, checkout, invoice print/email payload
and the require-PO guardrail. Alternate UOMs are real backend
+ GUI: `product_uoms` conversion factor to base plus optional
explicit list price (migration 0049, SQLite + Postgres),
exact Decimal everywhere (no float): derived alternate list =
base list x factor at scale 4 (round-half-away), stock/eco/
spiff move in exact base units (qty x factor, unrounded),
server-authoritative pricing (unknown/non-sellable UOM
refused), org-scoped audited CRUD over
`/pos/inventory/products/{id}/uoms`, item-record editor with
base + alternate-equivalent stock, Till UM dropdown per line
(keyboard friendly). Example: ea $10.00, case = 12, sell 2
cases = $240.00, stock -24. 1100x700 Till Find/Discount
clipping fixed: holds/returns bar wraps, grid columns compress
to floors before Description shrinks, fonts unchanged.
Tauri/mobile alternate-UOM parity is not in this slice (gap
labelled in the PR); the edge API is ready for it.
