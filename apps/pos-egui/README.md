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
cargo run -p pos-egui --release -- --selftest-checkout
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
