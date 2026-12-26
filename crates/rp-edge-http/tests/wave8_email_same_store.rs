//! Wave 8 slice 3: #19 in-app email + #29 same-store /
//! new accounts.
//!
//! #19: composing on the invoice/customer screens queues a
//! sent-log row (`0039`); with no SMTP configured it stays
//! `queued` with the not-configured note (never a fake
//! `sent`), queue + log work without credentials, and a
//! loopback SMTP server proves the real `sent` transition
//! (statement PDF attached, invoice body-only). RBAC is
//! `CustomerManage` or `ArView`; queue/send are audited.
//!
//! #29: YoY same-store net sales with missing prior year as
//! `null`/`N/A` (never zero, never divide-by-zero), new
//! accounts opened + prior 12 months from the
//! `customer_create` audit record, JSON + CSV, `ReportView`.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{Datelike, TimeZone, Utc};
use rp_auth_http::test_support::{SeededUsers, seed_test_users};
use rp_db::models::{Customer, Organization, StatementRow, Store, Transaction};
use rp_domain::Currency;
use rp_edge::{Edge, EdgeConfig};
use rust_decimal::Decimal;
use std::str::FromStr;
use tower::ServiceExt;
use uuid::Uuid;

const STORE_ID: u128 = 0x1000;
const ORG_ID: u128 = 0x2000;
const CUSTOMER_ID: u128 = 0x4000;
const TX_ID: u128 = 0x5000;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

async fn seeded_edge() -> (Edge, SeededUsers) {
    let config = EdgeConfig {
        store_id: Uuid::from_u128(STORE_ID),
        org_id: Uuid::from_u128(ORG_ID),
        db_url: "sqlite::memory:".to_string(),
        store_name: "Test Paint Co".to_string(),
        currency: Currency::Cad,
        surcharge_rules: EdgeConfig::default_surcharge_rules(Currency::Cad),
    };
    let edge = Edge::open(config).await.unwrap();
    let pool = edge.pool();
    rp_db::insert_organization(
        pool,
        &Organization {
            id: Uuid::from_u128(ORG_ID),
            name: "Test Paint Co".to_string(),
            default_currency: "CAD".to_string(),
            enabled_modules: serde_json::json!({}),
            settings_json: serde_json::json!({}),
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    rp_db::insert_store(
        pool,
        &Store {
            id: Uuid::from_u128(STORE_ID),
            org_id: Uuid::from_u128(ORG_ID),
            code: "MAIN".to_string(),
            name: "Main Store".to_string(),
            country_code: "CA".to_string(),
            region_code: "BC".to_string(),
            postal_code: "V0V 0V0".to_string(),
            currency: "CAD".to_string(),
            tax_zone_id: Uuid::now_v7(),
            timezone: "America/Vancouver".to_string(),
            is_warehouse: false,
        },
    )
    .await
    .unwrap();
    rp_db::insert_customer(
        pool,
        &Customer {
            id: Uuid::from_u128(CUSTOMER_ID),
            org_id: Uuid::from_u128(ORG_ID),
            account_number: "CUST-1".to_string(),
            customer_type: "contractor".to_string(),
            company_name: Some("Harbourview Painting".to_string()),
            first_name: None,
            last_name: None,
            email: Some("accounts@harbourview.example.com".to_string()),
            phone: None,
            price_level_id: None,
            salesperson_id: None,
            tax_exempt_cert: None,
            tax_exempt_expires: None,
            charge_enabled: true,
            credit_limit: dec("5000.0000"),
            payment_terms: "NET30".to_string(),
            terms_days: Some(30),
            finance_rate_pct_monthly: None,
            credit_hold: false,
            require_po_number: false,
            require_job_name: false,
            portal_enabled: false,
            address_line1: None,
            address_line2: None,
            city: None,
            province: None,
            postal_code: None,
            notes: None,
            ship_to_name: None,
            ship_to_address_line1: None,
            ship_to_address_line2: None,
            ship_to_city: None,
            ship_to_province: None,
            ship_to_postal_code: None,
            ship_to_phone: None,
            ship_to_instructions: None,
            tax_exempt_group_id: None,
            merged_into: None,
            merged_at: None,
        },
    )
    .await
    .unwrap();
    let users = seed_test_users(pool, Uuid::from_u128(ORG_ID)).await;
    (edge, users)
}

async fn seed_tx(edge: &Edge, id: Uuid, doc: &str, day: chrono::NaiveDate, subtotal: &str) {
    let created = Utc
        .with_ymd_and_hms(day.year(), day.month(), day.day(), 10, 0, 0)
        .unwrap();
    rp_db::insert_transaction(
        edge.pool(),
        &Transaction {
            id,
            org_id: Uuid::from_u128(ORG_ID),
            store_id: Uuid::from_u128(STORE_ID),
            till_session_id: None,
            doc_number: doc.to_string(),
            doc_type: "sale".to_string(),
            status: "completed".to_string(),
            customer_id: Some(Uuid::from_u128(CUSTOMER_ID)),
            job_id: None,
            po_number: None,
            job_name: None,
            salesperson_id: None,
            cashier_id: None,
            currency: "CAD".to_string(),
            subtotal: dec(subtotal),
            tax_total: Decimal::ZERO,
            eco_fee_total: Decimal::ZERO,
            pos_fee_total: Decimal::ZERO,
            grand_total: dec(subtotal),
            deposit_paid: Decimal::ZERO,
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: Some(created),
            created_at: created,
        },
    )
    .await
    .unwrap();
}

async fn call(
    edge: &Edge,
    method: Method,
    uri: &str,
    body: serde_json::Value,
    token: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .uri(uri)
        .method(method)
        .header("content-type", "application/json");
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = rp_edge_http::router(edge.clone())
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let value = if text.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))
    };
    (status, value)
}

/// Loopback SMTP server recording DATA payloads (same shape
/// as the http tests' fake): proves a real transport accept.
async fn fake_smtp_server() -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let received_clone = received.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let received = received_clone.clone();
            tokio::spawn(async move {
                let (reader, mut writer) = socket.into_split();
                let mut lines = BufReader::new(reader).lines();
                writer.write_all(b"220 fake-smtp ESMTP\r\n").await.unwrap();
                let mut in_data = false;
                let mut message = String::new();
                while let Ok(Some(line)) = lines.next_line().await {
                    if in_data {
                        if line == "." {
                            received.lock().unwrap().push(message.clone());
                            message.clear();
                            in_data = false;
                            writer.write_all(b"250 OK queued\r\n").await.unwrap();
                        } else {
                            message.push_str(&line);
                            message.push('\n');
                        }
                        continue;
                    }
                    let upper = line.to_ascii_uppercase();
                    if upper.starts_with("EHLO") || upper.starts_with("HELO") {
                        writer
                            .write_all(b"250-fake-smtp\r\n250 8BITMIME\r\n")
                            .await
                            .unwrap();
                    } else if upper == "DATA" {
                        in_data = true;
                        writer
                            .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                            .await
                            .unwrap();
                    } else if upper == "QUIT" {
                        writer.write_all(b"221 Bye\r\n").await.unwrap();
                        break;
                    } else {
                        writer.write_all(b"250 OK\r\n").await.unwrap();
                    }
                }
            });
        }
    });
    (addr, received)
}

#[tokio::test]
async fn in_app_email_queues_honestly_and_sends_when_configured() {
    let (edge, users) = seeded_edge().await;
    let cashier = users.cashier.token.as_str();
    let sales = users.sales.token.as_str();
    let warehouse = users.warehouse.token.as_str();
    let driver = users.driver.token.as_str();
    let manager = users.manager.token.as_str();
    let today = Utc::now().date_naive();
    seed_tx(&edge, Uuid::from_u128(TX_ID), "INV-100", today, "100.0000").await;

    let invoice_body = serde_json::json!({
        "subject": "Invoice INV-100 — Test Paint Co",
        "body": "Invoice INV-100\nTotal due: $100.00",
        "transaction_id": Uuid::from_u128(TX_ID).to_string(),
        "attachment_type": "invoice",
        "attachment_ref": "INV-100",
    });

    // RBAC: Warehouse / Driver hold neither CustomerManage
    // nor ArView; no token is 401.
    for token in [warehouse, driver] {
        let (status, _) = call(
            &edge,
            Method::POST,
            "/pos/email/queue",
            invoice_body.clone(),
            Some(token),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(
            &edge,
            Method::GET,
            "/pos/email/log",
            serde_json::json!({}),
            Some(token),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = call(
        &edge,
        Method::POST,
        "/pos/email/queue",
        invoice_body.clone(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Validation queues nothing: bad recipient, blank
    // subject, invoice without transaction, statement
    // without a frozen row, ref/type mismatch.
    for body in [
        serde_json::json!({"recipient": "not-an-email", "subject": "Hi", "body": "x", "customer_id": Uuid::from_u128(CUSTOMER_ID).to_string()}),
        serde_json::json!({"subject": "  ", "body": "x", "customer_id": Uuid::from_u128(CUSTOMER_ID).to_string()}),
        serde_json::json!({"subject": "Hi", "body": "x", "attachment_type": "invoice"}),
        serde_json::json!({"subject": "Hi", "body": "x", "customer_id": Uuid::from_u128(CUSTOMER_ID).to_string(), "attachment_type": "statement", "attachment_ref": "2026-11"}),
        serde_json::json!({"subject": "Hi", "body": "x", "transaction_id": Uuid::from_u128(TX_ID).to_string(), "attachment_type": "invoice", "attachment_ref": "INV-999"}),
        serde_json::json!({"subject": "Hi", "body": "x", "customer_id": Uuid::from_u128(CUSTOMER_ID).to_string(), "attachment_type": "carrier-pigeon"}),
    ] {
        let (status, resp) =
            call(&edge, Method::POST, "/pos/email/queue", body, Some(cashier)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{resp}");
    }
    let (status, log) = call(
        &edge,
        Method::GET,
        "/pos/email/log",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(log.as_array().unwrap().len(), 0);

    // Queue the invoice email as cashier: recipient defaults
    // to the email on file, customer filled from the
    // transaction, and with no SMTP configured the row is
    // queued with the note — explicitly not sent.
    let (status, entry) = call(
        &edge,
        Method::POST,
        "/pos/email/queue",
        invoice_body.clone(),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{entry}");
    assert_eq!(entry["status"], "queued");
    assert_eq!(entry["recipient"], "accounts@harbourview.example.com");
    assert_eq!(
        entry["customer_id"],
        Uuid::from_u128(CUSTOMER_ID).to_string()
    );
    assert_eq!(entry["attachment_type"], "invoice");
    assert_eq!(entry["attachment_ref"], "INV-100");
    assert_eq!(entry["attachment_file_name"], serde_json::Value::Null);
    assert_eq!(entry["attempts"], 0);
    assert_eq!(entry["sent_at"], serde_json::Value::Null);
    assert!(
        entry["error"].as_str().unwrap().contains("not sent"),
        "{entry}"
    );
    let invoice_entry_id = entry["id"].as_str().unwrap().to_string();

    // Send-queued without SMTP: succeeds, queue untouched.
    let (status, summary) = call(
        &edge,
        Method::POST,
        "/pos/email/send-queued",
        serde_json::json!({}),
        Some(sales),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["smtp_configured"], false);
    assert_eq!(summary["total"], 1);
    assert_eq!(summary["sent"], 0);

    // Freeze a statement, queue its email as sales
    // (ArView): also queued while SMTP is unconfigured.
    rp_db::insert_statement(
        edge.pool(),
        &StatementRow {
            id: Uuid::now_v7(),
            customer_id: Uuid::from_u128(CUSTOMER_ID),
            period_start: chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            period_end: chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
            opening_balance: dec("0.0000"),
            charges_total: dec("100.0000"),
            payments_total: dec("0.0000"),
            finance_charge_total: dec("0.0000"),
            closing_balance: dec("100.0000"),
            aging_json: serde_json::json!({
                "current": "100.0000", "31-60": "0", "61-90": "0",
                "91-120": "0", "120+": "0"
            }),
            pdf_sha256: None,
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    let (status, entry) = call(
        &edge,
        Method::POST,
        "/pos/email/queue",
        serde_json::json!({
            "subject": "Statement 2026-11 — CUST-1",
            "body": "Closing balance: $100.00\nThe statement PDF is attached.",
            "customer_id": Uuid::from_u128(CUSTOMER_ID).to_string(),
            "attachment_type": "statement",
            "attachment_ref": "2026-11",
        }),
        Some(sales),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{entry}");
    assert_eq!(entry["status"], "queued");
    let statement_entry_id = entry["id"].as_str().unwrap().to_string();

    // Point SMTP at an unreachable server: send-queued marks
    // both failed with the real reason, attempts counted.
    edge.set_smtp_config(Some(rp_mail::SmtpConfig {
        host: "127.0.0.1".to_string(),
        port: 1,
        username: None,
        password: None,
        tls: rp_mail::SmtpTls::Off,
        from: "pos@example.com".to_string(),
    }));
    let (status, summary) = call(
        &edge,
        Method::POST,
        "/pos/email/send-queued",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["smtp_configured"], true);
    assert_eq!(summary["sent"], 0);
    assert_eq!(summary["failed"].as_array().unwrap().len(), 2);
    let (status, log) = call(
        &edge,
        Method::GET,
        &format!(
            "/pos/email/log?customer_id={}",
            Uuid::from_u128(CUSTOMER_ID)
        ),
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rows = log.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r["status"] == "failed" && r["attempts"] == 1)
    );
    assert!(
        rows.iter()
            .all(|r| r["error"].as_str().unwrap().contains("SMTP send failed"))
    );

    // Loopback SMTP accepts: both send for real; the
    // statement row names its attached PDF, the invoice row
    // attaches nothing (no invoice PDF renderer).
    let (addr, received) = fake_smtp_server().await;
    edge.set_smtp_config(Some(rp_mail::SmtpConfig {
        host: "127.0.0.1".to_string(),
        port: addr.port(),
        username: None,
        password: None,
        tls: rp_mail::SmtpTls::Off,
        from: "pos@example.com".to_string(),
    }));
    let (status, summary) = call(
        &edge,
        Method::POST,
        "/pos/email/send-queued",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["sent"], 2);
    assert!(summary["failed"].as_array().unwrap().is_empty());
    let invoice_row =
        rp_db::get_email_log(edge.pool(), Uuid::parse_str(&invoice_entry_id).unwrap())
            .await
            .unwrap();
    assert_eq!(invoice_row.status, "sent");
    assert!(invoice_row.sent_at.is_some());
    assert_eq!(invoice_row.error, None);
    assert_eq!(invoice_row.attachment_file_name, None);
    let statement_row =
        rp_db::get_email_log(edge.pool(), Uuid::parse_str(&statement_entry_id).unwrap())
            .await
            .unwrap();
    assert_eq!(statement_row.status, "sent");
    assert_eq!(
        statement_row.attachment_file_name.as_deref(),
        Some("CUST-1-2026-11.pdf")
    );
    {
        let received = received.lock().unwrap();
        assert_eq!(received.len(), 2);
        assert!(
            received
                .iter()
                .any(|m| m.contains("accounts@harbourview.example.com") && m.contains("INV-100")),
            "{received:?}"
        );
        assert!(
            received.iter().any(|m| m.contains("CUST-1-2026-11.pdf")),
            "{received:?}"
        );
    }

    // Audit: queue + send-queued rows with the session actor.
    let audit = rp_db::list_audit_logs(
        edge.pool(),
        Uuid::from_u128(ORG_ID),
        &rp_db::AuditLogFilter {
            action: Some("email_queued".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(audit.len(), 2);
    assert!(
        audit
            .iter()
            .all(|a| a.after_json.as_ref().unwrap()["status"] == "queued")
    );
    let audit = rp_db::list_audit_logs(
        edge.pool(),
        Uuid::from_u128(ORG_ID),
        &rp_db::AuditLogFilter {
            action: Some("email_send_queued".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(audit.len(), 3);
}

#[tokio::test]
async fn same_store_report_over_http_json_and_csv() {
    let (edge, users) = seeded_edge().await;
    let cashier = users.cashier.token.as_str();
    let manager = users.manager.token.as_str();
    let dec_date = |y: i32, d: u32| chrono::NaiveDate::from_ymd_opt(y, 12, d).unwrap();
    // Prior Dec net 200, current Dec net 300 (+50%).
    seed_tx(&edge, Uuid::now_v7(), "P1", dec_date(2025, 5), "200.0000").await;
    seed_tx(&edge, Uuid::now_v7(), "C1", dec_date(2026, 5), "300.0000").await;
    // Opened-date audit row for CUST-1 in the period; the
    // seeded portal customers have none (unknown).
    sqlx::query(
        "INSERT INTO audit_logs (id, org_id, store_id, actor_user_id, approver_user_id, action, entity_type, entity_id, reason_code, before_json, after_json, created_at) VALUES ($1, $2, NULL, $3, NULL, 'customer_create', 'customer', $4, NULL, NULL, NULL, $5)",
    )
    .bind(Uuid::now_v7().to_string())
    .bind(Uuid::from_u128(ORG_ID).to_string())
    .bind(Uuid::from_u128(0x9000).to_string())
    .bind(Uuid::from_u128(CUSTOMER_ID).to_string())
    .bind("2026-12-02T09:00:00+00:00")
    .execute(edge.pool())
    .await
    .unwrap();

    // ReportView only: cashier 403.
    let (status, _) = call(
        &edge,
        Method::GET,
        "/bi/same-store?from=2026-12-01&to=2026-12-31",
        serde_json::json!({}),
        Some(cashier),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, report) = call(
        &edge,
        Method::GET,
        "/bi/same-store?from=2026-12-01&to=2026-12-31",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["prior_from"], "2025-12-01");
    assert_eq!(report["comparable_store_count"], 1);
    assert_eq!(report["rows"][0]["current_net_sales"]["amount"], "300.0000");
    assert_eq!(report["rows"][0]["prior_net_sales"]["amount"], "200.0000");
    assert_eq!(report["rows"][0]["change_pct"], "50");
    assert_eq!(report["new_accounts"].as_array().unwrap().len(), 1);
    assert_eq!(report["new_accounts"][0]["account_number"], "CUST-1");
    assert_eq!(
        report["new_accounts_prior_12_months"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        report["new_accounts_by_month"].as_array().unwrap().len(),
        12
    );
    assert!(report["unknown_opened_count"].as_u64().unwrap() >= 1);

    // A period with no prior year: prior is null (N/A),
    // never zero; CSV spells N/A.
    let (status, report) = call(
        &edge,
        Method::GET,
        "/bi/same-store?from=2025-12-01&to=2025-12-31",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(
        report["rows"][0]["prior_net_sales"],
        serde_json::Value::Null
    );
    assert_eq!(report["rows"][0]["change_pct"], serde_json::Value::Null);
    assert_eq!(report["same_store_prior"], serde_json::Value::Null);
    let (status, csv) = call(
        &edge,
        Method::GET,
        "/bi/same-store?from=2025-12-01&to=2025-12-31&format=csv",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let csv = csv.as_str().unwrap();
    assert!(
        csv.contains("same_store,MAIN,Main Store,false,200.0000,1,0,N/A"),
        "{csv}"
    );
    assert!(csv.contains("new_accounts_by_month"), "{csv}");

    // Reversed range is a 400.
    let (status, _) = call(
        &edge,
        Method::GET,
        "/bi/same-store?from=2026-12-31&to=2026-12-01",
        serde_json::json!({}),
        Some(manager),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
