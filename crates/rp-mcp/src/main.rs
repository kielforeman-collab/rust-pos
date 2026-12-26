//! `rp-mcp` — read-only Rust POS MCP server over stdio.
//!
//! Usage: `rp-mcp --db <url> --token <rss_…>` (or `DATABASE_URL` /
//! `RP_MCP_TOKEN`). The token must hold the `mcp:read` scope and
//! binds every query to its store. No network listener is opened;
//! stop by closing stdin / killing the child process.

use std::io::{BufRead, Write};

#[tokio::main]
async fn main() {
    let mut db: Option<String> = None;
    let mut token: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db" => db = args.next(),
            "--token" => token = args.next(),
            "--help" | "-h" => {
                eprintln!(
                    "usage: rp-mcp --db <url> --token <rss_…>  (env: DATABASE_URL, RP_MCP_TOKEN)"
                );
                return;
            }
            other => {
                eprintln!("rp-mcp: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let db = db
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|v| !v.is_empty());
    let token = token
        .or_else(|| std::env::var("RP_MCP_TOKEN").ok())
        .filter(|v| !v.is_empty());
    let (Some(db), Some(token)) = (db, token) else {
        eprintln!("rp-mcp: --db and --token are required (or DATABASE_URL / RP_MCP_TOKEN)");
        std::process::exit(2);
    };
    let pool = match rp_db_core::connect(&db).await {
        Ok(pool) => pool,
        Err(err) => {
            eprintln!("rp-mcp: database connect failed: {err}");
            std::process::exit(1);
        }
    };
    let server = match rp_mcp::McpServer::authenticate(pool, &token).await {
        Ok(server) => server,
        Err(err) => {
            eprintln!("rp-mcp: {err}");
            std::process::exit(1);
        }
    };

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(req) => server.handle(&req).await,
            Err(_) => Some(serde_json::json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": "parse error" }
            })),
        };
        if let Some(reply) = reply {
            if writeln!(stdout, "{reply}").is_err() || stdout.flush().is_err() {
                break;
            }
        }
    }
}
