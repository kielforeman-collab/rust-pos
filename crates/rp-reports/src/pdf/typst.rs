//! Shared Typst escaping, binary discovery, and subprocess compilation.

use std::path::{Path, PathBuf};
use std::process::Command;

use uuid::Uuid;

use crate::error::ReportError;

/// Escape text for Typst markup: every character that would start
/// markup, code, math or a comment gets a backslash. Shared with
/// the KPI dashboard PDF (Phase 6).
pub(crate) fn escape_typst(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' | '#' | '$' | '*' | '_' | '`' | '<' | '>' | '@' | '[' | ']' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Resolve the `typst` binary: an explicit path first, then the
/// `RP_TYPST_BIN` environment variable, then `typst` on `PATH`,
/// then the developer install this VM carries at
/// `~/workspace/tools/typst/`. Returns `None` when no usable binary
/// is found.
pub fn resolve_typst_binary(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
        return None;
    }
    if let Ok(path) = std::env::var("RP_TYPST_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if Command::new("typst").arg("--version").output().is_ok() {
        return Some(PathBuf::from("typst"));
    }
    if let Ok(home) = std::env::var("HOME") {
        let path =
            PathBuf::from(home).join("workspace/tools/typst/typst-x86_64-unknown-linux-musl/typst");
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// Compile Typst markup to PDF bytes in a temporary directory and always
/// remove the temp directory before returning.
pub(super) fn compile_typst_pdf(
    prefix: &str,
    stem: &str,
    source: &str,
    typst_bin: Option<&Path>,
) -> Result<Vec<u8>, ReportError> {
    let typst = resolve_typst_binary(typst_bin).ok_or_else(|| {
        ReportError::Typst(
            "no typst binary found: pass --typst-bin, set RP_TYPST_BIN, or install typst (see rp-reports statement docs)".to_string(),
        )
    })?;
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir)?;
    let input = dir.join(format!("{stem}.typ"));
    let output = dir.join(format!("{stem}.pdf"));
    std::fs::write(&input, source)?;
    let status = Command::new(&typst)
        .arg("compile")
        .arg(&input)
        .arg(&output)
        .output()
        .map_err(|e| ReportError::Typst(format!("failed to run typst ({typst:?}): {e}")))?;
    let result = (|| -> Result<Vec<u8>, ReportError> {
        if !status.status.success() {
            return Err(ReportError::Typst(format!(
                "typst compile failed: {}",
                String::from_utf8_lossy(&status.stderr)
            )));
        }
        let bytes = std::fs::read(&output)?;
        if !bytes.starts_with(b"%PDF") {
            return Err(ReportError::Typst(
                "typst produced output that is not a PDF".to_string(),
            ));
        }
        Ok(bytes)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}
