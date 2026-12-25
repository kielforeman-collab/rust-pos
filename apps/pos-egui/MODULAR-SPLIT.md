# pos-egui modular split plan

`src/main.rs` was 9,991 lines at slice 11 (v0.13.0) and 12,344
after slice 12 Settings/first-run. It works, but every slice
edits the same file, reviews are hard, and merge conflicts with
parallel work are guaranteed. This is the extraction map.
Rule for every step: **move code verbatim, `pub(crate)`
visibility only, no behaviour change, build + `--selftest-checkout`
identical pass, fmt/clippy no new warnings.** One module (or one
screen) per commit, stacked like the slices. Do not split `App`
state until the screens are out — `App` is the shared context
every screen method borrows.

## Done in slice 12 (step 1, safest first)

| Module | Contents | Was (main.rs, pre-split) | Lines |
|---|---|---|---|
| `src/theme.rs` | `Theme` tokens, Clean/Expanse/LCARS consts, `theme_by_name`, `load_theme`, `save_theme`, `style`, `card`, `nav_item`, `col_text`, `col_text_center` | 73–243 + 4333–4485 | 337 |
| `src/config.rs` | `config_path`, `config_get_at/get`, `config_set_at/set`, `load_nav_top`, `save_nav_top` | 2675–2725 + 2733–2758 | 86 |
| `src/edge_client.rs` | `start_edge` (embedded rp-edge on 127.0.0.1), `http_post`, `http_get`, `edge_error`, `plain_edge_error` | 2760–2944 + 2962–2987 | 217 |

`main.rs`: 12,344 → **11,741** lines. Dependencies created:
`theme -> config` (`config_path` only). `config` and
`edge_client` depend on nothing in the crate. `main.rs` does
`mod config; mod edge_client; mod theme; use config::*; use
edge_client::*; use theme::*;` so no call site changed.

## Remaining map (line ranges in main.rs after step 1)

| Proposed module | Contents (main.rs lines) | Depends on | Risk |
|---|---|---|---|
| `src/format.rs` | `fmt_dec_money` 672, `fmt_dec_qty` 701, `parse_milli` 878, `parse_cents` 1416, `money` 1441, `qty_str` 1447, `money_cents` 2522, `flatten_json` 2544 | nothing (serde_json values) | **Lowest — do next.** Pure functions. |
| `src/mcp.rs` | `mcp_cmd` 907, `mcp_call` 956, `sansin_size_oz` 1049, `sansin_formula_lines` 1061, `sansin_get_formula_identity` 1075, `SansinMcp` 1096–1193, `mcp_get_formula` 1194, `parse_formula_colorants` 1340 | `config` (GUI MCP commands), `format::parse_milli` | Low. Self-contained stdio clients; Gennex 32 / Sansin 48 labels travel with it. |
| `src/model.rs` | `Product` 85, `Colour` 120, `QueueRow`/`DailyWork` 138–175, `Customer` 176, `CartLine` 201, `Screen` 208, settings row types 219–267, `PRICE_LEVELS` 464 + helpers, `SplitTender` 493, `split_tender_check` 502, `guardrail_blocker` 541, `LastTxn`/`DocView` 589–610 | nothing | Low, but touches every screen's imports — do before screens so screens import from `model`. |
| `src/draft.rs` | `DraftLine`/`DraftTicket` 611–631, `draft_path`/`save_draft_to`/`load_draft_from`/`clear_draft_file` 632–671, `render_doc_text` 717–877 (invoice/packing text) | `format` | Low. |
| `src/db_load.rs` | `load_override_users` 1459, `load_db` 1501–1832, `open_ro` 1833, `load_colours` 1846, `load_daily_work` 1944–2085, `db_user_count` 2517 | `model` | Medium: read-only rusqlite loaders, no `App` borrow. Fresh-DB first-run path lives in `load_db` — keep its tests (selftest) green. |
| `src/selftest.rs` | `selftest_checkout` 2582–3881 (~1,300 lines) | `edge_client`, `config`, `db_load`, `draft`, `mcp` fakes | Low-medium: one big function, only called from `main`. Extract whole, unchanged. |
| `src/app.rs` | `App` struct 268–463, `App::new` + refilters/totals 2086–2516, shell `impl eframe::App` 3882–4114, `header`/`enable_live_mode`/`do_login`/`edge_auth` 4116–4231 + 5153, `app_icon`/`main` 11550–end | everything | Medium. This is the shell that stays; screens become `impl App` blocks in their own files. |
| `src/screens/daily_work.rs` | `daily_work_screen` 6101, row actions 5257–6100 (holds/quotes/layaway pay/fulfil/receive), `slice11_modals` 4986 | `app`, `model`, `edge_client` | Medium: methods on `App`, fields must become `pub(crate)`. |
| `src/screens/till.rs` | `till` 6520–7687, `sale_body` 4232, draft autosave 4337–4449, doc/email/void 4450–4652, modals 4653–4985, preview/holds/reasons 5170–5256, returns 5633–5860, deposit/override/complete 5861–6100, colour attach/search 6271–6519 | `app`, `model`, `mcp`, `draft`, `format` | **Highest** — the till is the money path. Extract last among screens, in sub-steps (returns, then modals, then till body). |
| `src/screens/customers.rs` | `customers_screen` 10521–11031, form/save/tabs/statements/jobs 7734–8065 | `app`, `model` | Medium. |
| `src/screens/inventory.rs` | `inventory` 11032–11549, `save_product_edit` 7688 | `app`, `model` | Medium. |
| `src/screens/purchasing.rs` | `purchasing_screen` 8066, `po_refresh/create/receive` 8234–8346 | `app`, `model` | Medium-low. |
| `src/screens/reports.rs` | `reports_screen` 8347, `run_report` 8531 | `app`, `format::flatten_json` | Low-medium. |
| `src/screens/settings.rs` | `settings_screen` 8567–9455, users/hardware/pricing/MCP/data/audit/sync fetch+save 9456–10123, first-run `check_setup_status`/`setup_screen`/`do_setup` 10124–10356, demo rows 10357, store fetch/save 10433–10520 | `app`, `config`, `mcp`, `edge_client` | Medium. First-run could split further as `screens/firstrun.rs`. |

## Order of extraction (safest first)

1. ✅ `theme`, `config`, `edge_client` (slice 12).
2. ✅ `format` — pure helpers, zero state (slice 13; also gained
   report table/CSV helpers `cell_text`/`report_table`/`table_to_csv`).
3. `mcp` — self-contained; only `config` + `format` deps. ✅ done slice 14 (519 lines).
4. `model` — types every screen shares; do before screens. ✅ done slice 15 (Product/Colour/QueueRow/DailyWork/Customer/CartLine).
5. ✅ `draft` (+ `render_doc_text`) — slice 16.
6. ✅ `db_load` — read-only loaders — slice 16.
7. ✅ `selftest` — verbatim move — slice 16.
8. ✅ Screens — slice 16, all in one verbatim pass (mechanical
   extraction, methods only): `screens/{till,till_ops,
   till_ticket,modals,colour,daily_work,customers,inventory,
   purchasing,reports,settings}.rs` + `app_common.rs`.
   `main.rs` 12,786 → ~1,450 lines (App struct/new/shell/main).
   App fields stayed private: screen modules are descendants
   of the crate root, so no field visibility change was needed.
9. Remaining: `app.rs` shell extraction is optional now;
   settings (1,962) and till (1,389) are the largest files.

Each step: verbatim move, `cargo fmt`, clippy (no new
warnings), release build, `--selftest-checkout` identical,
one screenshot of an affected screen at 1366×768 if UI code
moved. If a step needs a logic edit to compile, stop and
re-scope — that is a refactor, not a move.
