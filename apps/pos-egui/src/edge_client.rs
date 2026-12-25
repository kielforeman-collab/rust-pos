//! Embedded rp-edge loopback client: start the edge on a DB
//! copy / fresh DB and talk HTTP/1.1 JSON to it. Extracted
//! verbatim from main.rs in slice 12 (modular split step 1,
//! see ../MODULAR-SPLIT.md); no behaviour change.

// ---------- embedded rp-edge checkout client (DB copy only) ----------
// Same shape as Tauri: Edge + router on 127.0.0.1:0, bearer session.
// Edge::open migrates/seeds (writes), so callers must pass a COPY.
pub(crate) fn start_edge(
    copy_path: &str,
    store_id: &str,
    org_id: &str,
    store_name: &str,
) -> Result<String, String> {
    use std::sync::mpsc;
    let store_uuid: uuid::Uuid = store_id.parse().map_err(|e| format!("store id: {e}"))?;
    let org_uuid: uuid::Uuid = org_id.parse().map_err(|e| format!("org id: {e}"))?;
    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let db_url = format!("sqlite:{copy_path}");
    let name = store_name.to_string();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            let config = rp_edge::EdgeConfig {
                store_id: store_uuid,
                org_id: org_uuid,
                db_url,
                store_name: name,
                currency: rp_domain::Currency::Cad,
                surcharge_rules: rp_edge::EdgeConfig::default_surcharge_rules(
                    rp_domain::Currency::Cad,
                ),
            };
            let edge = match rp_edge::Edge::open(config).await {
                Ok(e) => e,
                Err(e) => {
                    let _ = tx.send(Err(format!("Edge::open: {e}")));
                    return;
                }
            };
            if let Err(e) = edge.ensure_configured_store(Some("CA"), Some("BC")).await {
                let _ = tx.send(Err(format!("ensure store: {e}")));
                return;
            }
            // Standalone terminal: cashier keys card amount on the
            // external terminal. Never a mock-approve provider here.
            edge.set_payment_provider(std::sync::Arc::new(rp_payments::StandaloneTerminal::new()));
            let router = rp_edge::http::router(edge);
            let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
                Ok(l) => l,
                Err(e) => {
                    let _ = tx.send(Err(format!("bind: {e}")));
                    return;
                }
            };
            let addr = listener.local_addr().unwrap();
            let _ = tx.send(Ok(format!("http://127.0.0.1:{}", addr.port())));
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });
    });
    rx.recv_timeout(std::time::Duration::from_secs(30))
        .map_err(|e| format!("edge start timeout: {e}"))?
}

/// Minimal HTTP/1.1 JSON POST to the loopback edge (no extra client dep).
pub(crate) fn http_post(
    base: &str,
    path: &str,
    body: &serde_json::Value,
    token: Option<&str>,
) -> Result<(u16, serde_json::Value), String> {
    use std::io::{Read, Write};
    let host = base.strip_prefix("http://").unwrap_or(base);
    let mut stream =
        std::net::TcpStream::connect(host).map_err(|e| format!("connect edge: {e}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(20)))
        .ok();
    let payload = body.to_string();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\n{auth}Connection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    let status: u16 = raw
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body_text = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    // De-chunk if needed.
    let decoded;
    let body_text = if raw.to_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body_text;
        loop {
            let Some((size_line, after)) = rest.split_once("\r\n") else {
                break;
            };
            let Ok(size) = usize::from_str_radix(size_line.trim(), 16) else {
                break;
            };
            if size == 0 {
                break;
            }
            out.push_str(&after[..size.min(after.len())]);
            rest = &after[size.min(after.len())..];
            rest = rest.strip_prefix("\r\n").unwrap_or(rest);
        }
        decoded = out;
        &decoded
    } else {
        body_text
    };
    let value =
        serde_json::from_str(body_text).unwrap_or_else(|_| serde_json::json!({"raw": body_text}));
    Ok((status, value))
}

pub(crate) fn http_get(
    base: &str,
    path: &str,
    token: Option<&str>,
) -> Result<(u16, serde_json::Value), String> {
    use std::io::{Read, Write};
    let host = base.strip_prefix("http://").unwrap_or(base);
    let mut stream =
        std::net::TcpStream::connect(host).map_err(|e| format!("connect edge: {e}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(20)))
        .ok();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{auth}Connection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    let status: u16 = raw
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body_text = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    let decoded;
    let body_text = if raw.to_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body_text;
        loop {
            let Some((size_line, after)) = rest.split_once("\r\n") else {
                break;
            };
            let Ok(size) = usize::from_str_radix(size_line.trim(), 16) else {
                break;
            };
            if size == 0 {
                break;
            }
            out.push_str(&after[..size.min(after.len())]);
            rest = &after[size.min(after.len())..];
            rest = rest.strip_prefix("\r\n").unwrap_or(rest);
        }
        decoded = out;
        &decoded
    } else {
        body_text
    };
    Ok((
        status,
        serde_json::from_str(body_text).unwrap_or_else(|_| serde_json::json!({"raw": body_text})),
    ))
}

pub(crate) fn edge_error(status: u16, v: &serde_json::Value) -> String {
    v.get("error")
        .and_then(|e| e.as_str())
        .map(|e| format!("HTTP {status}: {e}"))
        .unwrap_or_else(|| format!("HTTP {status}: {v}"))
}

/// Counter-plain version of an edge refusal (slice 11): the
/// edge's own message without the HTTP / "invalid input:"
/// plumbing, for dialogs and Daily Work actions.
pub(crate) fn plain_edge_error(status: u16, v: &serde_json::Value) -> String {
    let raw = v
        .get("error")
        .and_then(|e| e.as_str())
        .unwrap_or("the edge refused that");
    let msg = raw
        .strip_prefix("invalid input: ")
        .or_else(|| raw.strip_prefix("not found: "))
        .or_else(|| raw.strip_prefix("payment declined: "))
        .unwrap_or(raw);
    let mut chars = msg.chars();
    match chars.next() {
        Some(first) => format!("{}{} (HTTP {status})", first.to_uppercase(), chars.as_str()),
        None => format!("The edge refused that (HTTP {status})"),
    }
}

/// Binary GET (statement PDF). Returns status + raw body bytes,
/// de-chunked. Error bodies stay readable as lossy text by caller.
pub(crate) fn http_get_bytes(
    base: &str,
    path: &str,
    token: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    use std::io::{Read, Write};
    let host = base.strip_prefix("http://").unwrap_or(base);
    let mut stream =
        std::net::TcpStream::connect(host).map_err(|e| format!("connect edge: {e}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(30)))
        .ok();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{auth}Connection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = &raw[split..];
    if !head.contains("transfer-encoding: chunked") {
        return Ok((status, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let Some(nl) = rest.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let Ok(size) = usize::from_str_radix(String::from_utf8_lossy(&rest[..nl]).trim(), 16)
        else {
            break;
        };
        if size == 0 {
            break;
        }
        let start = nl + 2;
        let end = (start + size).min(rest.len());
        out.extend_from_slice(&rest[start..end]);
        rest = &rest[(end + 2).min(rest.len())..];
    }
    Ok((status, out))
}
