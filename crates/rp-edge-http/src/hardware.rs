//! Store-hardware diagnostics (post-v1.2.9 roadmap item #4).
//!
//! `POST /pos/hardware/diagnostics` — run the ESC/POS printer +
//! drawer, barcode-scanner, ZPL shelf-tag, and payment-provider
//! readiness checks from [`rp_edge::hw::run_hardware_diagnostics`]
//! against this edge's own configured printer and provider.
//! Body: `{"scanner_samples": ["<raw scanner input>", ...]}`
//! (optional; defaults to no samples). The report is per-check
//! pass/fail — the checks that need a physical step (paper out,
//! drawer open, a printed UPC read, a tag printed) say so and
//! fail without real hardware attached, by design.
//!
//! `POST /pos/hardware/test-print` — print a clearly-labelled test
//! page through the edge's configured receipt printer via the same
//! [`rp_edge::hw::run_hardware_test_print`] path as diagnostics,
//! returning an honest `printed` / `error` status plus the per-check
//! evidence.
//!
//! Route registration lives in `http/mod.rs`.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use super::HandlerResult;
use rp_edge::edge::Edge;
use rp_edge::hw::{HardwareDiagnosticsReport, HardwareTestPrintReport};

/// `{"scanner_samples": [...]}` — raw scanner inputs to resolve
/// against the real barcode tables (e.g. `"2*012345678905"`).
/// Empty means "printer + provider + label checks only".
#[derive(Debug, Default, Deserialize)]
pub struct HardwareDiagnosticsRequest {
    #[serde(default)]
    pub scanner_samples: Vec<String>,
}

pub(super) async fn run_hardware_diagnostics(
    State(edge): State<Arc<Edge>>,
    Json(body): Json<HardwareDiagnosticsRequest>,
) -> HandlerResult<HardwareDiagnosticsReport> {
    Ok(Json(edge.hardware_diagnostics(body.scanner_samples).await))
}

/// `POST /pos/hardware/test-print` — no body required; prints a
/// labelled test page through the configured receipt printer and
/// returns `{status: "printed"|"error", detail, printer, checks}`.
/// Missing printer/driver refusal is reported in that body (never a
/// fake success).
pub(super) async fn test_print_hardware(
    State(edge): State<Arc<Edge>>,
) -> HandlerResult<HardwareTestPrintReport> {
    Ok(Json(edge.hardware_test_print().await))
}
