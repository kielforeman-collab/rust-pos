//! Shared UI state types, constants, and `App` struct (Phase 3C, moved verbatim from main.rs).

use crate::*;

#[derive(PartialEq, Clone, Copy)]
pub(crate) enum Screen {
    DailyWork,
    Till,
    Inventory,
    Customers,
    Purchasing,
    Reports,
    Settings,
}

/// Slice 12 Settings tabs, in display order.
pub(crate) const SETTINGS_TABS: [&str; 9] = [
    "Store",
    "Tax & eco",
    "Users & roles",
    "Hardware",
    "Pricing",
    "Tint MCP",
    "Data / backup",
    "Appearance",
    "About",
];
pub(crate) const USER_ROLES: [&str; 6] = [
    "Cashier",
    "SalesAssociate",
    "Warehouse",
    "Driver",
    "Manager",
    "Admin",
];

/// One `/admin/users` row as shown — id/label/role/active only,
/// never any hash (the endpoint does not return hashes).
#[derive(Clone)]
pub(crate) struct AdminUserRow {
    pub(crate) id: String,
    pub(crate) email: String,
    pub(crate) name: String,
    pub(crate) role: String,
    pub(crate) active: bool,
    pub(crate) has_password: bool,
    pub(crate) has_pin: bool,
}

#[derive(Clone)]
pub(crate) struct BackupRow {
    pub(crate) name: String,
    pub(crate) created: String,
    pub(crate) size_bytes: u64,
}

#[derive(Clone)]
pub(crate) struct PricingRuleLite {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) calc_method: String,
    pub(crate) calc_value: String,
    pub(crate) min_margin: String,
}

/// Slice 26: one editable tax component from
/// `GET /admin/tax-rates` (`rate` is an exact Decimal
/// fraction string, e.g. "0.05" = 5%, kept as text for editing).
#[derive(Clone)]
pub(crate) struct TaxRateEdit {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) rate_text: String,
    pub(crate) orig_text: String, // as loaded; Save posts only changed rows
}

/// Slice 26: one editable eco-fee band from the same endpoint
/// (`fee` is an exact Decimal amount string).
#[derive(Clone)]
pub(crate) struct EcoRateEdit {
    pub(crate) id: String,
    pub(crate) category: String,
    pub(crate) min_volume_ml: i64,
    pub(crate) max_volume_ml: i64,
    pub(crate) fee_text: String,
    pub(crate) orig_text: String,
}

pub(crate) type ArCache = (String, Option<(i64, i64, i64)>);

pub(crate) type SuggLine = (
    String,
    String,
    String,
    String,
    String,
    i64,
    String,
    String,
    String,
    String,
    String,
);

pub(crate) type SuggGroup = (String, String, Vec<SuggLine>);

pub(crate) type VendorRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    bool,
    i64,
    i64,
);

pub(crate) struct App {
    pub(crate) products: Vec<Product>,
    pub(crate) customers: Vec<Customer>,
    pub(crate) vendors: Vec<String>,
    #[allow(dead_code)]
    pub(crate) db_path: String,
    pub(crate) db_load_ms: f64,
    pub(crate) store_name: String,
    pub(crate) screen: Screen,
    // till
    pub(crate) till_search: String,
    pub(crate) cart: Vec<CartLine>,
    pub(crate) price_level: usize, // 0 retail, 1 gold, 2 ws, 3 platinum
    pub(crate) till_customer: Option<usize>,
    pub(crate) job_name: String,
    pub(crate) po_number: String,
    pub(crate) selected_line: Option<usize>,
    pub(crate) tender_kind: usize, // slice 24: index into PAYMENT_KINDS (0 Cash..6 On Account)
    /// Tender column 1 amount text (blank = exact / remainder).
    pub(crate) cash_text: String,
    /// Slice 27 Decor Express two-column tender: column 2 is
    /// the optional parallel payment (blank amount = single
    /// payment). `tender_focus_col` is which column the
    /// single-letter keys act on (last focused/clicked).
    pub(crate) tender2_kind: usize,
    pub(crate) tender2_text: String,
    pub(crate) tender_focus_col: usize,
    /// Slice 24: Complete Sale tender modal is open.
    pub(crate) tender_open: bool,
    /// Slice 24: one-shot focus setup when the tender modal opens
    /// (cash amount field, else no text field so letters work).
    pub(crate) tender_focus_pending: bool,
    // slice 20: order type, salesperson, F3 dialog, AR callout
    pub(crate) order_type: usize, // 0 Sale, 1 Quote, 2 Hold
    pub(crate) salespeople: Vec<(String, String)>, // (salespeople.id, label)
    pub(crate) salesperson_pick: Option<usize>, // None = cashier fallback
    pub(crate) misc_open: bool,
    pub(crate) misc_desc: String,
    pub(crate) misc_qty: String,
    pub(crate) misc_price: String,
    pub(crate) ar_cache: Option<ArCache>, // customer_id -> (balance, overdue, open) cents
    // slice 21: line discount dialog, customer job pick
    // (contract pricing), preview line prices
    pub(crate) disc_open: bool,
    pub(crate) disc_mode: usize, // 0 percent off list, 1 set unit price
    pub(crate) disc_pct_text: String,
    pub(crate) disc_price_text: String,
    pub(crate) disc_reason: String,
    pub(crate) job_pick: Option<String>, // customer_jobs.id
    pub(crate) job_cache: Option<(String, Vec<(String, String)>)>, // customer_id -> (job_id, label)
    pub(crate) preview_lines: Vec<(i64, bool, bool)>, // (unit cents, rule won, manual) per cart line
    pub(crate) status_msg: Option<(bool, String)>,    // (is_error, text)
    // price-preview from edge (authoritative totals when present)
    pub(crate) preview: Option<(i64, i64, i64, i64, i64)>, // subtotal, tax, eco, pos fee, grand
    pub(crate) preview_sig: String,
    // holds / quotes / returns
    pub(crate) hold_ids: Vec<String>,
    pub(crate) hold_pick: usize,
    pub(crate) return_doc: String,
    pub(crate) return_hits: Vec<(String, String, String)>, // id, doc, total
    pub(crate) return_tx: Option<(String, String)>,        // (transaction id, doc number)
    pub(crate) reason_codes: Vec<(String, String)>,        // id, label
    pub(crate) reason_pick: usize,
    // embedded edge checkout (DB copy only)
    pub(crate) edge_base: Option<String>,
    pub(crate) checkout_db_label: Option<String>,
    pub(crate) store_id: String,
    pub(crate) org_id: String,
    pub(crate) live_mode: bool,
    pub(crate) login_email: String,
    pub(crate) login_password: String,
    pub(crate) session: Option<(String, String)>, // (bearer token, display name)
    // inventory
    pub(crate) inv_search: String,
    pub(crate) inv_vendor: String, // "All vendors" or a vendor name
    pub(crate) inv_filtered: Vec<usize>,
    pub(crate) inv_filter_ms: f64,
    pub(crate) inv_dirty: bool,
    pub(crate) inv_detail: Option<usize>,
    // slice 14: item-record tabs + reorder point buffers
    pub(crate) inv_tab: usize,
    pub(crate) inv_tab_lines: Vec<String>,
    pub(crate) reorder_min: String,
    pub(crate) reorder_max: String,
    pub(crate) reorder_qty: String,
    // customers
    pub(crate) cust_search: String,
    pub(crate) cust_filtered: Vec<usize>,
    pub(crate) cust_dirty: bool,
    pub(crate) cust_detail: Option<usize>,
    pub(crate) cust_tab: usize,
    pub(crate) cust_tab_lines: Vec<String>,
    pub(crate) cust_form: Option<Option<usize>>, // Some(None)=new, Some(Some(i))=edit
    pub(crate) cf_name: String,
    pub(crate) cf_contact: String,
    pub(crate) cf_type: String,
    pub(crate) cf_phone: String,
    pub(crate) cf_email: String,
    pub(crate) cf_address: String,
    pub(crate) cf_city: String,
    pub(crate) cf_province: String,
    pub(crate) cf_postal: String,
    pub(crate) cf_terms: String,
    pub(crate) cf_notes: String,
    pub(crate) job_code: String,
    pub(crate) job_name_new: String,
    // slice 17 contractor: multi-contacts + post-sale CRM note
    pub(crate) contact_rows: Vec<(String, String, String, String, String, bool)>, // id,name,role,email,phone,primary
    pub(crate) contact_edit_id: String,
    pub(crate) ct_name: String,
    pub(crate) ct_role: String,
    pub(crate) ct_email: String,
    pub(crate) ct_phone: String,
    pub(crate) ct_primary: bool,
    pub(crate) crm_note_open: bool,
    pub(crate) crm_note_text: String,
    // purchasing
    pub(crate) po_vendor: String,
    pub(crate) po_search: String,
    pub(crate) po_lines: Vec<(usize, i64)>,
    pub(crate) po_list: Vec<(String, String, String, String)>, // id, number, vendor/status, total
    pub(crate) po_pick: usize,
    // slice 14: partial receive rows (line_id, product_id, label,
    // ordered, already received, entered qty text)
    pub(crate) po_recv_lines: Vec<(String, String, String, i64, i64, String)>,
    pub(crate) po_recv_for: String,
    // slice 18: suggested orders / vendors / counts
    pub(crate) po_tab: usize,
    pub(crate) sugg_days: String,
    pub(crate) sugg_lead: String,
    pub(crate) sugg_groups: Vec<SuggGroup>,
    pub(crate) minmax_lines: Vec<String>,
    pub(crate) vendor_rows: Vec<VendorRow>,
    pub(crate) vendor_edit_id: String,
    pub(crate) vf_name: String,
    pub(crate) vf_contact: String,
    pub(crate) vf_email: String,
    pub(crate) vf_phone: String,
    pub(crate) inv_mode: usize,
    pub(crate) count_name: String,
    pub(crate) count_id: String,
    pub(crate) count_status: String,
    pub(crate) count_search: String,
    pub(crate) count_qty: String,
    pub(crate) count_pick: Option<usize>,
    pub(crate) count_lines: Vec<String>,
    pub(crate) count_confirm: bool,
    // slice 19: price import / labels / EDI
    pub(crate) imp_path: String,
    pub(crate) imp_refresh_type_uom: bool,
    pub(crate) imp_rows: Vec<crate::screens::price_ops::ImportPreviewRow>,
    pub(crate) imp_result_lines: Vec<String>,
    pub(crate) label_search: String,
    pub(crate) label_queue: Vec<crate::screens::price_ops::LabelQueueRow>,
    pub(crate) label_host: String,
    pub(crate) label_port: String,
    pub(crate) edi_vendor: String,
    pub(crate) edi_out_dir: String,
    pub(crate) edi_doc_type: usize,
    pub(crate) edi_intake_path: String,
    pub(crate) edi_intake_text: String,
    pub(crate) edi_price_app_id: String,
    pub(crate) edi_reviewed_by: String,
    pub(crate) edi_catalog_path: String,
    pub(crate) edi_lines: Vec<String>,
    // inventory stock filter: 0 all, 1 on hand, 2 zero, 3 negative, 4 no UPC, 5 no cost
    pub(crate) inv_stock_filter: usize,
    // reports
    pub(crate) report_pick: usize,
    pub(crate) report_from: String,
    pub(crate) report_to: String,
    pub(crate) report_title: String,
    pub(crate) report_lines: Vec<String>,
    // slice 13: report tables/CSV + till closeout X/Z
    pub(crate) report_tab: usize, // 0 reports, 1 till closeout
    pub(crate) report_table: Option<(Vec<String>, Vec<Vec<String>>)>,
    pub(crate) session_user_id: String,
    /// Signed-in role name from the login response (audit S4:
    /// gates Tint MCP command editing to Manager/Admin).
    pub(crate) session_role: String,
    /// Background status jobs (audit P5): lp print + MCP test
    /// buttons run off the render thread and report here.
    pub(crate) bg_status_rx: Option<std::sync::mpsc::Receiver<(bool, String)>>,
    pub(crate) bg_status_label: String,
    pub(crate) till_id: String,
    pub(crate) till_line: String,
    pub(crate) opening_float_text: String,
    pub(crate) counted_text: String,
    pub(crate) retained_text: String,
    pub(crate) close_notes: String,
    pub(crate) closeout_lines: Vec<String>,
    pub(crate) closeout_csv: Option<(String, String)>, // (file name, content)
    pub(crate) close_confirm: bool,
    // settings buffers (store row; saved via POST /admin/store in COPY MODE)
    pub(crate) sf_code: String,
    pub(crate) sf_name: String,
    pub(crate) sf_country: String,
    pub(crate) sf_region: String,
    pub(crate) sf_postal: String,
    pub(crate) sf_currency: String,
    pub(crate) sf_timezone: String,
    pub(crate) settings_tax_line: String,
    // inventory edit buffers (detail item index they belong to)
    pub(crate) inv_edit_for: Option<usize>,
    pub(crate) inv_edit_name: String,
    pub(crate) inv_edit_list: String,
    pub(crate) inv_edit_cost: String,
    pub(crate) inv_edit_upc: String,
    pub(crate) inv_edit_category: String,
    pub(crate) inv_edit_uom: String,
    /// Slice 27 alternate-UOM editor buffers (item record).
    pub(crate) alt_uom_code: String,
    pub(crate) alt_uom_factor: String,
    pub(crate) alt_uom_price: String,
    pub(crate) alt_uom_sellable: bool,
    pub(crate) alt_uom_purchasable: bool,
    /// Screenshot harness: render hamburger menu open.
    pub(crate) demo_menu_open: bool,
    pub(crate) nav_top: bool,
    pub(crate) theme: Theme,
    // slice 5: Daily Work + unified colour index
    pub(crate) daily: DailyWork,
    pub(crate) colours: Vec<Colour>,
    pub(crate) colour_query_cached: String,
    pub(crate) colour_hits: Vec<usize>,
    // slice 15: colour-first pending colour + history modal
    pub(crate) pending_colour: Option<Colour>,
    pub(crate) colour_history_open: bool,
    pub(crate) colour_history_lines: Vec<(String, String, String)>, // label, system, code
    pub(crate) colour_ms: f64,
    pub(crate) sansin_mcp: Option<SansinMcp>,
    pub(crate) sansin_mcp_failed: bool,
    pub(crate) sansin_queried: Vec<String>,
    // slice 9: last completed txn (F7/F8/F12), doc preview,
    // void confirm, ticket autosave/recovery
    pub(crate) last_txn: Option<LastTxn>,
    pub(crate) doc_view: Option<DocView>,
    pub(crate) void_open: bool,
    pub(crate) void_reason: String,
    pub(crate) draft_prompt: Option<DraftTicket>,
    pub(crate) draft_sig: String,
    // F11 deposit, manager override PIN (split tender is the
    // two-column tender modal state above, slice 27)
    pub(crate) deposit_open: bool,
    pub(crate) deposit_text: String,
    pub(crate) deposit_kind: usize, // 0 cash, 1 card
    pub(crate) override_open: bool,
    pub(crate) override_users: Vec<(String, String)>, // (user_id, label)
    pub(crate) override_pick: usize,
    pub(crate) override_pin: String,
    pub(crate) override_reason: String,
    pub(crate) override_approved: Option<String>, // approver label, one-shot
    pub(crate) override_approver_id: Option<String>, // approver user id (slice 21)
    /// Single-use override token for this ticket (audit S2);
    /// memory only, never persisted in drafts/holds/config.
    pub(crate) override_token: Option<String>,
    pub(crate) guardrail_blocked: Option<String>,
    // slice 11: Daily Work row actions, F1 help
    pub(crate) help_open: bool,
    pub(crate) layaway_pay: Option<QueueRow>, // layaway being paid (dialog)
    pub(crate) layaway_pay_text: String,
    pub(crate) layaway_pay_kind: usize, // 0 cash, 1 card, 2 On Account
    pub(crate) layaway_pay_error: Option<String>,
    // slice 12: Settings tabs + first-run setup
    pub(crate) settings_tab: usize,
    pub(crate) settings_fetched: [bool; 9],
    pub(crate) tax_lines: Vec<String>,
    pub(crate) admin_users: Vec<AdminUserRow>,
    pub(crate) user_sel: Option<usize>,
    pub(crate) uf_email: String,
    pub(crate) uf_name: String,
    pub(crate) uf_role: usize,
    pub(crate) uf_active: bool,
    pub(crate) uf_password: String,
    pub(crate) uf_pin: String,
    pub(crate) hw_receipt_host: String,
    pub(crate) hw_receipt_port: String,
    pub(crate) hw_zpl_host: String,
    pub(crate) hw_zpl_port: String,
    pub(crate) hw_provider: String,
    pub(crate) hw_reader: String,
    pub(crate) hw_location: String,
    pub(crate) hw_lines: Vec<String>,
    pub(crate) price_level_lines: Vec<String>,
    /// Editable `(id, label, percent text)` rows from
    /// `GET /pricing/levels`; edited percent is converted to the
    /// fraction string the edge expects on save.
    pub(crate) price_level_edits: Vec<(String, String, String)>,
    pub(crate) pricing_rules: Vec<PricingRuleLite>,
    pub(crate) rule_sel: Option<usize>,
    pub(crate) rule_method: String,
    pub(crate) rule_value: String,
    pub(crate) rule_margin: String,
    pub(crate) mcp_colorx_text: String,
    pub(crate) mcp_sansin_text: String,
    pub(crate) backups: Vec<BackupRow>,
    pub(crate) backups_dir: String,
    pub(crate) pending_restore: String,
    pub(crate) restore_confirm: Option<String>,
    pub(crate) audit_lines: Vec<String>,
    pub(crate) sync_line: String,
    pub(crate) email_line: String,
    // slice 26: editable tax/eco rates + SMTP settings
    pub(crate) tax_rate_edits: Vec<TaxRateEdit>,
    pub(crate) eco_rate_edits: Vec<EcoRateEdit>,
    pub(crate) tax_eco_unverified: String,
    pub(crate) smtp_host: String,
    pub(crate) smtp_port: String,
    pub(crate) smtp_tls: String, // canonical: off | starttls | tls
    pub(crate) smtp_username: String,
    pub(crate) smtp_password: String, // write-only; blank = keep saved
    pub(crate) smtp_from: String,
    pub(crate) smtp_password_set: bool,
    pub(crate) smtp_configured: bool,
    pub(crate) smtp_status: String,
    pub(crate) needs_setup: bool,
    pub(crate) setup_banner: bool,
    pub(crate) setup_dismissed: bool,
    pub(crate) setup_demo: bool,
    pub(crate) su_store_name: String,
    pub(crate) su_store_code: String,
    pub(crate) su_country: String,
    pub(crate) su_region: String,
    pub(crate) su_currency: String,
    pub(crate) su_timezone: String,
    pub(crate) su_admin_name: String,
    pub(crate) su_admin_email: String,
    pub(crate) su_password: String,
    pub(crate) su_password2: String,
    // screenshot / bench
    pub(crate) screenshot_out: Option<String>,
    pub(crate) frames: u64,
    pub(crate) started: Instant,
    pub(crate) first_frame_ms: Option<f64>,
}

/// Last completed transaction, kept so F7/F8/F12 act on it after
/// the cart has cleared. Customer email/name are snapshotted at
/// completion (the till customer may change before F12).
#[derive(Clone)]
pub(crate) struct LastTxn {
    pub(crate) id: String,
    pub(crate) doc: String,
    pub(crate) customer_id: Option<String>,
    pub(crate) customer_name: String,
    pub(crate) customer_email: String,
}

/// Invoice / packing-slip preview (letter text rendered from the
/// edge InvoiceView). Print goes through the system printer (`lp`)
/// when present; Save writes a .txt — both honest, neither faked.
#[derive(Clone)]
pub(crate) struct DocView {
    pub(crate) title: String,
    pub(crate) file_stem: String,
    pub(crate) text: String,
}
