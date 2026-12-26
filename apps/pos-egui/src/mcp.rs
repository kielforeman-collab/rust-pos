//! MCP stdio clients (ColorX colorx-mcp / Sansin tint-mcp).
//! Modular split step 3 (slice 14, see MODULAR-SPLIT.md): moved
//! verbatim from main.rs, pub(crate) visibility only.

use crate::config::config_get;

/// MCP stdio get_formula. Returns (code, oz, shots) strings exactly
/// as reported (fractional shots preserved as text).
/// Resolve MCP command: env > config file (colorx_mcp/sansin_mcp) >
/// auto-discovered install (ColorX colorx-mcp / Sansin tint-mcp).
/// Audit S4: a GUI-saved MCP command must name the expected tint
/// binary (`colorx-mcp` / `tint-mcp`, optional `.exe`) — never an
/// arbitrary program. Arguments are passed exec-style (no shell),
/// but shell metacharacters are refused anyway. The env-var form
/// is operator/OS-level configuration and is not gated here;
/// autodiscovery only ever returns the expected binaries.
pub(crate) fn validate_mcp_command(system: &str, cmd: &str) -> Result<(), String> {
    let sansin = system.to_lowercase().contains("sansin");
    let expected = if sansin { "tint-mcp" } else { "colorx-mcp" };
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().unwrap_or("");
    if prog.is_empty() {
        return Ok(()); // blank = autodiscover
    }
    let base = prog.rsplit(['/', '\\']).next().unwrap_or(prog);
    let base = base.strip_suffix(".exe").unwrap_or(base);
    if base != expected {
        return Err(format!(
            "{system} MCP command must run {expected} (got {prog}) — arbitrary commands are not allowed"
        ));
    }
    if cmd.chars().any(|c| ";|&$`<>\n\r".contains(c)) {
        return Err(format!(
            "{system} MCP command contains shell characters — refused"
        ));
    }
    Ok(())
}

pub(crate) fn mcp_cmd(system: &str) -> Result<String, String> {
    let sansin = system.to_lowercase().contains("sansin");
    let var = if sansin {
        "RP_SANSIN_MCP_CMD"
    } else {
        "RP_COLORX_MCP_CMD"
    };
    if let Ok(v) = std::env::var(var) {
        if !v.trim().is_empty() {
            return Ok(v);
        }
    }
    // GUI-saved command (Settings -> Tint MCP) beats autodiscovery;
    // the env var above still overrides both.
    let key = if sansin { "sansin_mcp" } else { "colorx_mcp" };
    if let Some(v) = config_get(key) {
        // Defense in depth (S4): even a hand-edited config file
        // cannot point the till at an arbitrary program.
        validate_mcp_command(system, &v)?;
        return Ok(v);
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let cands: Vec<String> = if sansin {
        vec![
            format!("{home}/workspace/open-sansin-tint/target/release/tint-mcp"),
            format!("{home}/workspace/tint-mcp"),
            format!("{home}/.local/bin/tint-mcp"),
            "/usr/bin/tint-mcp".to_string(),
        ]
    } else {
        vec![
            format!("{home}/workspace/colorx7-rust/target/release/colorx-mcp"),
            format!("{home}/.local/bin/colorx-mcp"),
            "/usr/bin/colorx-mcp".to_string(),
        ]
    };
    for cand in cands {
        if std::path::Path::new(&cand).exists() {
            return Ok(cand);
        }
    }
    if sansin {
        Err("Sansin tint-mcp not found — install Open Sansin Tint tint-mcp, or set its command in Settings -> Tint MCP".into())
    } else {
        Err(
            "ColorX MCP not found — install colorx-mcp, or set its command in Settings -> Tint MCP"
                .into(),
        )
    }
}
/// One-shot MCP tools/call over stdio (spawn per selection, never
/// per keystroke). Returns structuredContent; isError -> Err(text).
pub(crate) fn mcp_call(
    system: &str,
    tool: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    use std::io::{BufRead, BufReader, Write};
    let cmd = mcp_cmd(system)?;
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().ok_or("empty MCP command")?;
    let mut child = std::process::Command::new(prog)
        .args(parts)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("MCP spawn {prog}: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("MCP stdin")?;
    let stdout = child.stdout.take().ok_or("MCP stdout")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let send = |stdin: &mut std::process::ChildStdin, v: serde_json::Value| -> Result<(), String> {
        writeln!(stdin, "{v}")
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("MCP write: {e}"))
    };
    let result = (|| {
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":1,
            "method":"initialize","params":{"protocolVersion":"2024-11-05",
            "capabilities":{},"clientInfo":{"name":"rust-pos-egui","version":env!("CARGO_PKG_VERSION")}}}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":2,
            "method":"tools/call","params":{"name":tool,"arguments":args}}),
        )?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(format!("MCP {tool} timed out (3s)"));
            }
            let line = rx
                .recv_timeout(left)
                .map_err(|_| "MCP closed / timed out".to_string())?;
            let v: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if v["id"].as_i64() != Some(2) {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(format!("MCP error: {err}"));
            }
            if v["result"]["isError"].as_bool() == Some(true) {
                let text = v["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or("MCP tool error");
                return Err(text.to_string());
            }
            if !v["result"]["structuredContent"].is_null() {
                return Ok(v["result"]["structuredContent"].clone());
            }
            if let Some(text) = v["result"]["content"][0]["text"].as_str() {
                return Ok(serde_json::from_str(text).unwrap_or(serde_json::json!({"text": text})));
            }
            return Ok(v["result"].clone());
        }
    })();
    let _ = child.kill();
    let _ = child.wait(); // reap: no zombie (audit P5)
    result
}

/// Sansin size code for a POS can label. Stored formulas only —
/// quart has no Sansin stored size (0=8oz, 0.25=litre, 1=gal, 5=5gal),
/// so it errors honestly instead of silently using the litre formula.
pub(crate) fn sansin_size_oz(can: &str) -> Result<f64, String> {
    match can {
        "gallon" => Ok(1.0),
        "5gallon" => Ok(5.0),
        "8oz" => Ok(0.0),
        "litre" => Ok(0.25),
        other => Err(format!(
            "Sansin has no stored {other} formula size (8oz/litre/gallon/5gallon only) — pick the colour in Open Sansin Tint for exact scaling"
        )),
    }
}

pub(crate) fn sansin_formula_lines(
    payload: &serde_json::Value,
) -> Result<Vec<(String, String, String)>, String> {
    if payload["shots_per_fl_oz"].as_i64() != Some(48) {
        return Err(format!(
            "Sansin MCP payload shots_per_fl_oz={} (expected 48) — refusing, no conversion",
            payload["shots_per_fl_oz"]
        ));
    }
    parse_formula_colorants(payload)
        .ok_or_else(|| format!("Sansin MCP formula had no lines: {payload}"))
}

/// Sansin get_formula for an exact identity tuple (48 shots/fl oz).
pub(crate) fn sansin_get_formula_identity(
    interior: bool,
    product: &str,
    family: &str,
    code: &str,
    colour: &str,
    can: &str,
) -> Result<Vec<(String, String, String)>, String> {
    let size_oz = sansin_size_oz(can)?;
    let payload = mcp_call(
        "Sansin",
        "get_formula",
        serde_json::json!({"interior": interior, "product": product,
            "family": family, "code": code, "colour": colour,
            "size_oz": size_oz, "tint_system": "Sansin", "shots_per_fl_oz": 48}),
    )?;
    sansin_formula_lines(&payload)
}

/// Long-lived Sansin tint-mcp child (spawn once, search per settled
/// query — never spawn per keystroke). Read-only, no listener.
pub(crate) struct SansinMcp {
    pub(crate) child: std::process::Child,
    pub(crate) stdin: std::process::ChildStdin,
    pub(crate) rx: std::sync::mpsc::Receiver<String>,
    pub(crate) next_id: i64,
}
impl SansinMcp {
    pub(crate) fn spawn() -> Result<Self, String> {
        use std::io::{BufRead, BufReader, Write};
        let cmd = mcp_cmd("Sansin")?;
        let mut parts = cmd.split_whitespace();
        let prog = parts.next().ok_or("empty MCP command")?.to_string();
        let mut child = std::process::Command::new(&prog)
            .args(parts)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("MCP spawn {prog}: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("MCP stdin")?;
        let stdout = child.stdout.take().ok_or("MCP stdout")?;
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        writeln!(stdin, "{}", serde_json::json!({"jsonrpc":"2.0","id":1,
            "method":"initialize","params":{"protocolVersion":"2024-11-05",
            "capabilities":{},"clientInfo":{"name":"rust-pos-egui","version":env!("CARGO_PKG_VERSION")}}}))
            .and_then(|_| writeln!(stdin, "{}", serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"})))
            .and_then(|_| stdin.flush())
            .map_err(|e| {
                // Reap on the spawn-failure path too (audit P5).
                let _ = child.kill();
                let _ = child.wait();
                format!("MCP write: {e}")
            })?;
        Ok(Self {
            child,
            stdin,
            rx,
            next_id: 2,
        })
    }
    pub(crate) fn call(
        &mut self,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        use std::io::Write;
        let id = self.next_id;
        self.next_id += 1;
        writeln!(
            self.stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":id,
            "method":"tools/call","params":{"name":tool,"arguments":args}})
        )
        .and_then(|_| self.stdin.flush())
        .map_err(|e| format!("MCP write: {e}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(format!("Sansin MCP {tool} timed out (2s)"));
            }
            let line = self
                .rx
                .recv_timeout(left)
                .map_err(|_| "Sansin MCP closed / timed out".to_string())?;
            let v: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if v["id"].as_i64() != Some(id) {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(format!("MCP error: {err}"));
            }
            if v["result"]["isError"].as_bool() == Some(true) {
                let text = v["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or("MCP tool error");
                return Err(text.to_string());
            }
            if !v["result"]["structuredContent"].is_null() {
                return Ok(v["result"]["structuredContent"].clone());
            }
            return Ok(v["result"].clone());
        }
    }
}
impl Drop for SansinMcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait(); // reap: no zombie (audit P5)
    }
}

pub(crate) fn mcp_get_formula(
    system: &str,
    code: &str,
    product: &str,
    can: &str,
) -> Result<Vec<(String, String, String)>, String> {
    if system.to_lowercase().contains("sansin") {
        // No identity tuple here: search, require a single exact-code
        // identity (never auto-pick among products/families).
        let payload = mcp_call(
            "Sansin",
            "search_colours",
            serde_json::json!({"query": code, "limit": 25}),
        )?;
        let hits: Vec<&serde_json::Value> = payload["results"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|h| {
                        h["code"]
                            .as_str()
                            .map(|c| c.eq_ignore_ascii_case(code))
                            .unwrap_or(false)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let hit = match hits.len() {
            0 => return Err(format!("no Sansin colour with code {code} in tint-mcp")),
            1 => hits[0],
            _ => {
                let list = hits
                    .iter()
                    .map(|h| {
                        format!(
                            "{} {} {} {}",
                            if h["interior"].as_bool() == Some(true) {
                                "Interior"
                            } else {
                                "Exterior"
                            },
                            h["product"].as_str().unwrap_or(""),
                            h["family"].as_str().unwrap_or(""),
                            h["colour"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                return Err(format!(
                    "Sansin code {code} has {} identities ({list}) — search by name in the Till and pick the exact product/family row",
                    hits.len()
                ));
            }
        };
        return sansin_get_formula_identity(
            hit["interior"].as_bool().unwrap_or(false),
            hit["product"].as_str().unwrap_or(""),
            hit["family"].as_str().unwrap_or(""),
            hit["code"].as_str().unwrap_or(code),
            hit["colour"].as_str().unwrap_or(""),
            can,
        );
    }
    use std::io::{BufRead, BufReader, Write};
    let cmd = mcp_cmd(system)?;
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().ok_or("empty MCP command")?;
    let mut child = std::process::Command::new(prog)
        .args(parts)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("MCP spawn {prog}: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("MCP stdin")?;
    let stdout = child.stdout.take().ok_or("MCP stdout")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let send = |stdin: &mut std::process::ChildStdin, v: serde_json::Value| -> Result<(), String> {
        writeln!(stdin, "{v}")
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("MCP write: {e}"))
    };
    let result = (|| {
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":1,
            "method":"initialize","params":{"protocolVersion":"2024-11-05",
            "capabilities":{},"clientInfo":{"name":"rust-pos-egui","version":"0.9.0"}}}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0",
            "method":"notifications/initialized"}),
        )?;
        send(
            &mut stdin,
            serde_json::json!({"jsonrpc":"2.0","id":2,
            "method":"tools/call","params":{"name":"get_formula",
            "arguments":{"color":code,"code":code,"color_code":code,"product":product,"can":can}}}),
        )?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err("MCP get_formula timed out (3s)".into());
            }
            let line = rx
                .recv_timeout(left)
                .map_err(|_| "MCP closed / timed out".to_string())?;
            let v: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if v["id"].as_i64() != Some(2) {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(format!("MCP error: {err}"));
            }
            let payload = if !v["result"]["structuredContent"].is_null() {
                v["result"]["structuredContent"].clone()
            } else if let Some(text) = v["result"]["content"][0]["text"].as_str() {
                serde_json::from_str(text).unwrap_or(serde_json::json!({"text": text}))
            } else {
                v["result"].clone()
            };
            return parse_formula_colorants(&payload)
                .ok_or_else(|| format!("MCP formula had no colorants: {payload}"));
        }
    })();
    let _ = child.kill();
    let _ = child.wait(); // reap: no zombie (audit P5)
    result
}

pub(crate) fn parse_formula_colorants(
    v: &serde_json::Value,
) -> Option<Vec<(String, String, String)>> {
    if let Some(arr) = v.get("lines").and_then(|x| x.as_array()) {
        let out: Vec<_> = arr
            .iter()
            .filter_map(|c| {
                let code = c.get("code")?.as_str()?.to_string();
                // Sansin lines: ounces + shots (48/fl oz) exact strings.
                if let (Some(oz), Some(sh)) = (
                    c.get("ounces").and_then(|x| x.as_str()),
                    c.get("shots").and_then(|x| x.as_str()),
                ) {
                    return Some((code, oz.to_string(), sh.to_string()));
                }
                // amount "0 x 2.5000" = oz x shots; fallback gallon_shots.
                if let Some(amt) = c.get("amount").and_then(|a| a.as_str()) {
                    let parts: Vec<&str> = amt.split('x').map(|x| x.trim()).collect();
                    if parts.len() == 2 {
                        let shots = parts[1].trim_end_matches('0').trim_end_matches('.');
                        return Some((
                            code,
                            parts[0].to_string(),
                            if shots.is_empty() {
                                "0".into()
                            } else {
                                shots.to_string()
                            },
                        ));
                    }
                }
                let shots = c
                    .get("gallon_shots")
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| "0".into());
                Some((code, "0".into(), shots))
            })
            .collect();
        if !out.is_empty() {
            return Some(out);
        }
    }
    if let Some(arr) = v.get("colorants").and_then(|x| x.as_array()) {
        let out: Vec<_> = arr
            .iter()
            .filter_map(|c| {
                let code = c
                    .get("code")
                    .or_else(|| c.get("colorant"))?
                    .as_str()?
                    .to_string();
                let num = |k: &[&str]| {
                    k.iter()
                        .find_map(|k| c.get(k))
                        .map(|x| {
                            x.as_str()
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| x.to_string())
                        })
                        .unwrap_or_else(|| "0".into())
                };
                Some((code, num(&["oz", "ounces"]), num(&["shots"])))
            })
            .collect();
        if !out.is_empty() {
            return Some(out);
        }
    }
    for key in ["formula", "result", "data"] {
        if let Some(inner) = v.get(key) {
            if let Some(out) = parse_formula_colorants(inner) {
                return Some(out);
            }
        }
    }
    None
}

#[cfg(test)]
mod mcp_validation_tests {
    use super::validate_mcp_command;

    #[test]
    fn allows_blank_and_expected_binaries() {
        assert!(validate_mcp_command("ColorX", "").is_ok());
        assert!(validate_mcp_command("ColorX", "   ").is_ok());
        assert!(validate_mcp_command("ColorX", "/usr/local/bin/colorx-mcp --stdio").is_ok());
        assert!(validate_mcp_command("Sansin", "tint-mcp.exe").is_ok());
        assert!(validate_mcp_command("Sansin", r"C:\tools\tint-mcp.exe").is_ok());
    }

    #[test]
    fn rejects_arbitrary_binaries_and_shell_metacharacters() {
        assert!(validate_mcp_command("ColorX", "/bin/sh -c id").is_err());
        assert!(validate_mcp_command("ColorX", "tint-mcp").is_err());
        assert!(validate_mcp_command("Sansin", "colorx-mcp").is_err());
        assert!(validate_mcp_command("Sansin", "tint-mcp; rm -rf /").is_err());
        assert!(validate_mcp_command("ColorX", "colorx-mcp $(whoami)").is_err());
        assert!(validate_mcp_command("ColorX", "colorx-mcp\nid").is_err());
    }
}
