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
