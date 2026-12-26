//! Hardware shapes: receipt printer + cash drawer (Phase 1, v0.2).
//!
//! Re-exports of the real [`rp_hw`] crate: the placeholder copies
//! that used to live here were deleted in the Phase 1 integration and
//! `rp-edge` now depends on `rp-hw` directly. Receipts render through
//! `rp-hw`'s ESC/POS [`ReceiptBuilder`]; receipt payments are
//! [`PaymentSummary`] values (tender label + amount — `rp-hw` does
//! not depend on `rp-payments`, so callers map a [`PaymentResult`]
//! into a summary; see `payment_summary` in [`crate::edge`]).
//!
//! Post-v1.2.9 roadmap item 4 (Live Store Hardware & Payment
//! Terminal) adds [`run_hardware_diagnostics`]: the edge's
//! diagnostic entry point for the store hardware. It runs the
//! `rp-hw` self-tests against the edge's configured printer, resolves
//! each supplied scanner sample against the real `product_barcodes`
//! table (via `rp-db::get_product_by_barcode`), validates a ZPL
//! shelf tag for the first product that resolves, and reports the
//! configured payment provider's readiness — all as per-check
//! pass/fail in a [`HardwareDiagnosticsReport`].
//!
//! Honesty boundary: the printer checks prove the ESC/POS bytes are
//! correct and the driver accepted them; the scanner checks prove
//! the parsing + catalog lookup path works; the label checks prove
//! the ZPL is well-formed. None of them proves paper came out, a
//! drawer opened, a physical scanner read a printed UPC, or a ZPL
//! printer produced a scannable tag — the report says so on the
//! checks that need the physical step (notably
//! `shelf_tag_printed_on_label_printer`, which fails when no ZPL
//! label printer is configured, and passes — "bytes accepted, check
//! the tag" — when one is). Reachable as
//! `POST /pos/hardware/diagnostics` (see `http/hardware.rs`).

use std::sync::Arc;

use rp_db::{AnyPool, get_product_by_barcode};
use rp_domain::{Currency, Money};
use rp_payments::PaymentProvider;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use rp_hw::{
    BarcodeEntry, DiagnosticCheck, DiagnosticReport, ExpectedScan, HwError, MockDrawer,
    MockPrinter, PaymentSummary, Printer, ReceiptBuilder, ReceiptData, ReceiptLine,
    ScannerTestCase, TcpPrinter, can_label_self_test, drawer_kick_bytes, format_money,
    parse_quantity_prefix, parse_scanner_input, printer_self_test, scanner_self_test,
    shelf_tag_self_test, verify_mock_printer_captured,
};

/// One diagnostic check, in the edge's serializable shape (the
/// `rp-hw` [`DiagnosticCheck`] converted 1:1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareCheckView {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

impl From<&DiagnosticCheck> for HardwareCheckView {
    fn from(check: &DiagnosticCheck) -> Self {
        Self {
            name: check.name.clone(),
            passed: check.passed,
            detail: check.detail.clone(),
        }
    }
}

/// The outcome of [`run_hardware_diagnostics`]: per-section checks
/// plus a one-line summary. `all_passed` is false whenever any
/// section has a failing check — including the checks that can only
/// pass on real store hardware.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareDiagnosticsReport {
    pub printer: Vec<HardwareCheckView>,
    pub scanner: Vec<HardwareCheckView>,
    pub labels: Vec<HardwareCheckView>,
    pub terminal: HardwareCheckView,
    pub summary: String,
}

impl HardwareDiagnosticsReport {
    pub fn all_passed(&self) -> bool {
        self.printer.iter().all(|check| check.passed)
            && self.scanner.iter().all(|check| check.passed)
            && self.labels.iter().all(|check| check.passed)
            && self.terminal.passed
    }

    pub fn failed(&self) -> Vec<&HardwareCheckView> {
        self.printer
            .iter()
            .chain(self.scanner.iter())
            .chain(self.labels.iter())
            .chain(std::iter::once(&self.terminal))
            .filter(|check| !check.passed)
            .collect()
    }
}

fn views(checks: &[DiagnosticCheck]) -> Vec<HardwareCheckView> {
    checks.iter().map(HardwareCheckView::from).collect()
}

/// The sample receipt the printer self-test prints: one $10.00
/// line, no tax, cash tendered exactly. It is a diagnostics
/// artifact, never a sale.
fn single_line_receipt(
    currency: Currency,
    store_name: &str,
    doc_number: &str,
    description: &str,
    amount: Money,
    payment_label: Option<&str>,
) -> ReceiptData {
    let zero = Money::zero(currency);
    ReceiptData {
        store_name: store_name.to_string(),
        doc_number: doc_number.to_string(),
        lines: vec![ReceiptLine {
            description: description.to_string(),
            qty: Decimal::ONE,
            unit_price: amount,
            line_total: amount,
            notes: Vec::new(),
        }],
        subtotal: amount,
        tax_total: zero,
        eco_fee_total: zero,
        pos_fee_total: zero,
        grand_total: amount,
        payments: payment_label
            .map(|label| {
                vec![PaymentSummary {
                    tender_label: label.to_string(),
                    amount,
                }]
            })
            .unwrap_or_default(),
        change_due: zero,
        discount_card: None,
    }
}

fn diagnostics_receipt(currency: Currency) -> ReceiptData {
    single_line_receipt(
        currency,
        "Hardware diagnostics",
        "DIAG-000001",
        "Diagnostics test line",
        Money::from_units(10, currency),
        Some("Cash"),
    )
}

/// A clearly-labelled test page for Settings > Hardware: zero totals,
/// no payment, never mistakable for a sale receipt.
fn test_print_receipt(currency: Currency) -> ReceiptData {
    single_line_receipt(
        currency,
        "Hardware test print",
        "TEST PRINT - NOT A SALE",
        "Printer test page - not a sale",
        Money::zero(currency),
        None,
    )
}

/// Honest status of a test-print request. `Queued` is reserved for a
/// future asynchronous spooler; the current receipt path is
/// synchronous, so it reports only `Printed` or `Error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TestPrintStatus {
    Queued,
    Printed,
    Error,
}

/// The outcome of [`run_hardware_test_print`]: what reached the
/// receipt printer, plus the individual byte-shape/handoff checks
/// from [`printer_self_test`]. A `Printed` status means the driver
/// accepted the bytes — it does not prove paper came out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareTestPrintReport {
    pub status: TestPrintStatus,
    pub detail: String,
    pub printer: Option<String>,
    pub checks: Vec<HardwareCheckView>,
}

/// Print a labelled test page through the configured receipt printer.
/// Reuses [`printer_self_test`] + [`test_print_receipt`] (the same
/// receipt builder and checks as diagnostics, without a drawer kick)
/// so there is no second printer path to drift. No printer configured
/// or a refused print is an honest `Error`, never a pretend success.
pub async fn run_hardware_test_print(
    printer: Option<Arc<dyn Printer>>,
    currency: Currency,
) -> HardwareTestPrintReport {
    let Some(printer) = printer else {
        return HardwareTestPrintReport {
            status: TestPrintStatus::Error,
            detail: "no receipt printer is configured on this edge — attach a USB/network ESC/POS printer and save Hardware settings".to_string(),
            printer: None,
            checks: Vec::new(),
        };
    };
    let receipt = test_print_receipt(currency);
    // Printer I/O on the blocking pool (audit P3).
    let printer_name = printer.name().to_string();
    let checks =
        tokio::task::spawn_blocking(move || printer_self_test(printer.as_ref(), &receipt, false))
            .await
            .unwrap_or_default();
    let failed = checks.iter().find(|check| !check.passed);
    let print_detail = checks
        .iter()
        .find(|check| check.name == "printer_accepts_receipt")
        .map(|check| check.detail.clone())
        .unwrap_or_else(|| "printer self-test did not report a print result".to_string());
    HardwareTestPrintReport {
        status: if failed.is_none() {
            TestPrintStatus::Printed
        } else {
            TestPrintStatus::Error
        },
        detail: failed.map_or(print_detail, |check| check.detail.clone()),
        printer: Some(printer_name),
        checks: views(&checks),
    }
}

/// Run the store-hardware diagnostics.
///
/// * `printer` — the edge's configured receipt printer (`None`
///   when no printer is attached: the printer section fails with a
///   single "no printer configured" check).
/// * `provider` — the edge's configured payment provider (`None`
///   when none is configured). Only its [`PaymentProvider::provider_info`]
///   is consulted — no payment is attempted, and no amount is ever
///   authorized as part of diagnostics.
/// * `zpl_printer` — the edge's configured ZPL label printer
///   (`None` when none is configured: the shelf-tag print check
///   fails honestly, as before). When present, the generated
///   shelf-tag ZPL is actually sent to it — the check passes iff
///   the driver accepted the bytes. That still proves only the
///   handoff, not that paper came out or the tag scans.
/// * `scanner_samples` — raw HID scanner strings (as typed, e.g.
///   `"012345678905\r\n"` or `"2*112345678902"`). Each is resolved
///   against `product_barcodes` / `products.upc` / `products.sku`
///   for this org; the first product that resolves also supplies
///   the shelf tag validated in the labels section.
///
/// The report's `labels` section contains the
/// `shelf_tag_printed_on_label_printer` check: ZPL is generated and
/// validated here, and sent to the label printer when one is
/// configured (a separate device from the receipt printer — the ZPL
/// is deliberately never sent to the receipt printer).
pub async fn run_hardware_diagnostics(
    pool: &AnyPool,
    org_id: Uuid,
    currency: Currency,
    printer: Option<Arc<dyn Printer>>,
    provider: Option<&dyn PaymentProvider>,
    zpl_printer: Option<Arc<dyn Printer>>,
    scanner_samples: &[String],
) -> HardwareDiagnosticsReport {
    // --- printer ------------------------------------------------------
    // Printer I/O on the blocking pool (audit P3).
    let printer_checks: Vec<DiagnosticCheck> = match printer {
        Some(printer) => {
            let receipt = diagnostics_receipt(currency);
            tokio::task::spawn_blocking(move || printer_self_test(printer.as_ref(), &receipt, true))
                .await
                .unwrap_or_default()
        }
        None => vec![DiagnosticCheck::fail(
            "printer_configured",
            "no receipt printer is configured on this edge — attach a USB/network ESC/POS printer and re-run",
        )],
    };

    // --- scanner ------------------------------------------------------
    // Resolve each sample against the real barcode tables first, so
    // the parse check runs against the catalog the store actually
    // sells from — not a fixture catalog.
    let mut scanner_checks: Vec<DiagnosticCheck> = Vec::new();
    let mut first_resolved: Option<rp_db::models::Product> = None;
    for sample in scanner_samples {
        let (_qty_prefix, barcode) = parse_quantity_prefix(sample);
        let barcode = barcode.trim();
        let check_name = format!("scanner_sample_{barcode}");
        if barcode.is_empty() {
            scanner_checks.push(DiagnosticCheck::fail(
                &check_name,
                "scanner sample is empty after trimming — nothing scannable",
            ));
            continue;
        }
        match get_product_by_barcode(pool, org_id, barcode).await {
            Ok(product) => {
                let catalog = vec![BarcodeEntry {
                    barcode: barcode.to_string(),
                    uom_code: product.base_uom.clone(),
                    qty_multiplier: Decimal::ONE,
                }];
                match parse_scanner_input(sample, &catalog) {
                    Ok(scan) => {
                        scanner_checks.push(DiagnosticCheck::pass(
                            &check_name,
                            &format!(
                                "barcode {barcode} resolves to {} (SKU {}) and parses as {} base units ({}) — parsing + lookup path OK; a physical scanner read of the printed label is still unverified",
                                product.name, product.sku, scan.qty, scan.uom_code
                            ),
                        ));
                        if first_resolved.is_none() {
                            first_resolved = Some(product);
                        }
                    }
                    Err(err) => scanner_checks.push(DiagnosticCheck::fail(
                        &check_name,
                        &format!(
                            "barcode {barcode} resolves to {} but parsing failed: {err}",
                            product.name
                        ),
                    )),
                }
            }
            Err(_) => scanner_checks.push(DiagnosticCheck::fail(
                &check_name,
                &format!(
                    "barcode {barcode} is not in product_barcodes / products.upc / products.sku for this org — import the product (with its UPC) first, or check the printed label"
                ),
            )),
        }
    }
    if scanner_samples.is_empty() {
        scanner_checks.push(DiagnosticCheck::fail(
            "scanner_samples_supplied",
            "no scanner samples were supplied — scan at least one real product UPC (e.g. a BM or Bennett label) to exercise the scanner path",
        ));
    }

    // --- labels -------------------------------------------------------
    let label_checks: Vec<DiagnosticCheck> = match first_resolved {
        Some(product) => {
            let barcode = product
                .upc
                .clone()
                .filter(|upc| !upc.trim().is_empty())
                .unwrap_or_else(|| product.sku.clone());
            let price = Money::new(product.list_price, currency);
            let mut checks = shelf_tag_self_test(
                &product.sku,
                &product.name,
                price,
                &barcode,
                zpl_printer.as_deref(),
            );
            // The can label is formula tracking only (never a tint
            // machine): validate its ZPL shape too, with the
            // product's own fields.
            checks.extend(can_label_self_test(
                &product.name,
                "",
                product.color_name.as_deref().unwrap_or(""),
                product.sheen.as_deref().unwrap_or(""),
                product.paint_base_code.as_deref().unwrap_or(""),
                "",
                &barcode,
            ));
            checks
        }
        None => vec![DiagnosticCheck::fail(
            "shelf_tag_no_product",
            "no scanner sample resolved to a product, so no shelf tag could be generated — supply a sample for a known product first",
        )],
    };

    // --- terminal -----------------------------------------------------
    let terminal_check = match provider {
        Some(provider) => {
            let info = provider.provider_info();
            HardwareCheckView {
                name: "terminal_provider_ready".to_string(),
                passed: info.ready,
                detail: format!(
                    "provider {} (live terminal: {}): {}",
                    info.name, info.live, info.detail
                ),
            }
        }
        None => HardwareCheckView {
            name: "terminal_provider_ready".to_string(),
            passed: false,
            detail:
                "no payment provider is configured on this edge — card tenders cannot authorize"
                    .to_string(),
        },
    };

    let report = HardwareDiagnosticsReport {
        printer: views(&printer_checks),
        scanner: views(&scanner_checks),
        labels: views(&label_checks),
        terminal: terminal_check,
        summary: String::new(),
    };
    let total = report.printer.len() + report.scanner.len() + report.labels.len() + 1;
    let passed = report.printer.iter().filter(|check| check.passed).count()
        + report.scanner.iter().filter(|check| check.passed).count()
        + report.labels.iter().filter(|check| check.passed).count()
        + usize::from(report.terminal.passed);
    let mut report = report;
    report.summary = format!(
        "hardware diagnostics: {passed} passed, {} failed",
        total - passed
    );
    report
}
