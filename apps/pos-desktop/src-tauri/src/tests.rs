use super::*;
use rp_domain::{Currency, Money};
use rp_edge::CreateTintFormulaRequest;
use rust_decimal::Decimal;

fn test_config() -> EdgeConfig {
    EdgeConfig {
        store_id: Uuid::from_u128(0xA000),
        org_id: Uuid::from_u128(0xB000),
        db_url: "sqlite::memory:".to_string(),
        store_name: "Test Paint Co".to_string(),
        currency: Currency::Usd,
        surcharge_rules: EdgeConfig::default_surcharge_rules(Currency::Usd),
    }
}

#[tokio::test]
async fn pos_app_opens_switches_provider_and_scans() {
    let app = PosApp::open(test_config()).await.unwrap();
    assert_eq!(app.store_name(), "Test Paint Co");
    assert_eq!(app.provider_name(), "mock");
    assert!(app.set_provider("standalone").is_ok());
    assert_eq!(app.provider_name(), "standalone");
    assert!(app.set_provider("stripe_terminal").is_err());
    assert_eq!(app.provider_name(), "standalone");

    // Scanner parsing is the real rp-hw logic, via the app.
    let catalog = vec![ScanCatalogEntry {
        barcode: "012345678905".to_string(),
        uom_code: "ea".to_string(),
        qty_multiplier: "1".to_string(),
    }];
    let scan = app.scan_barcode("2*012345678905\r\n", &catalog).unwrap();
    assert_eq!(scan.barcode, "012345678905");
    assert_eq!(scan.qty, "2");
    assert_eq!(scan.uom_code, "ea");
    assert!(app.scan_barcode("999999999999", &catalog).is_err());
    assert_eq!(app.receipt_count(), 0);
    assert_eq!(app.last_receipt_text(), "");
}

#[tokio::test]
async fn pos_app_orders_transfers_accounts_methods() {
    let app = PosApp::open(test_config()).await.unwrap();
    let store_id = Uuid::from_u128(0xA000);

    // One store is seeded on first boot; nothing else exists yet.
    let stores = app.list_stores().await.unwrap();
    assert_eq!(stores.len(), 1);
    assert_eq!(stores[0].id, store_id);

    assert!(app.list_purchase_orders(store_id).await.unwrap().is_empty());
    assert!(app.list_transfers(store_id).await.unwrap().is_empty());
    assert!(app.inventory_balances(store_id).await.unwrap().is_empty());
    assert!(
        app.suggest_replenishment(Some(store_id), None, None)
            .await
            .unwrap()
            .is_empty()
    );
    let aging = app.ar_aging(store_id, None).await.unwrap();
    assert!(aging.customers.is_empty());
    let collections = app.ar_collections(store_id, None).await.unwrap();
    assert!(collections.customers.is_empty());

    // Unknown ids are errors, not empty values.
    let missing = Uuid::now_v7();
    assert!(
        app.post_ar_payment(
            missing,
            Money::new(Decimal::from(10), Currency::Usd),
            "Cash".into(),
            None
        )
        .await
        .is_err()
    );
    assert!(app.set_customer_price_level(missing, None).await.is_err());
    assert!(app.ship_transfer(missing).await.is_err());
    assert!(app.receive_transfer(missing).await.is_err());
    assert!(app.three_way_match(missing).await.is_err());
}

#[tokio::test]
async fn pos_app_vendors_dashboard_import_reorder_methods() {
    let app = PosApp::open(test_config()).await.unwrap();
    let store_id = Uuid::from_u128(0xA000);
    let today = chrono::Utc::now().date_naive();

    // Vendors: empty on a fresh edge; create / duplicate /
    // update / unknown-id behaviour.
    assert!(app.list_vendors().await.unwrap().is_empty());
    let vendor = app
        .create_vendor(
            "Benjamin Moore".to_string(),
            Some("Benjamin Moore".to_string()),
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(vendor.name, "Benjamin Moore");
    assert_eq!(vendor.po_count, 0);
    assert_eq!(vendor.open_po_count, 0);
    assert!(vendor.last_po_at.is_none());
    assert!(!vendor.edi_enabled);
    assert!(
        app.create_vendor("Benjamin Moore".to_string(), None, None, None, None, None)
            .await
            .is_err()
    );
    assert!(
        app.create_vendor("   ".to_string(), None, None, None, None, None)
            .await
            .is_err()
    );
    let updated = app
        .update_vendor(
            vendor.id,
            Some("BM".to_string()),
            Some("Pat".to_string()),
            None,
            None,
            Some(true),
        )
        .await
        .unwrap();
    assert_eq!(updated.name, "Benjamin Moore");
    assert_eq!(updated.display_name.as_deref(), Some("BM"));
    assert_eq!(updated.contact_name.as_deref(), Some("Pat"));
    assert!(updated.edi_enabled);
    let detail = app.get_vendor(vendor.id).await.unwrap();
    assert_eq!(detail.vendor.id, vendor.id);
    assert!(detail.purchase_orders.is_empty());
    assert!(app.get_vendor(Uuid::now_v7()).await.is_err());

    // Import: one real row creates one product.
    let imported = app
        .import_products(
            Some(store_id),
            vec![rp_db::ImportProductRow {
                row: 2,
                sku: "BM-REGAL-1G".to_string(),
                name: "Regal Select Interior Gallon".to_string(),
                category: String::new(),
                line: String::new(),
                color: String::new(),
                size: "1 gal".to_string(),
                upc: String::new(),
                msrp: String::new(),
                map: String::new(),
                net_price: "50.00".to_string(),
                list_price: "100.00".to_string(),
                brand_code: "BM".to_string(),
                source_metadata: None,
            }],
        )
        .await
        .unwrap();
    assert_eq!(imported.created, 1);
    assert_eq!(imported.failed, 0);
    let products = app
        .search_products(None, Some("BM-REGAL-1G".to_string()), None, None)
        .await
        .unwrap();
    assert_eq!(products.len(), 1);
    let product_id = products[0].product_id;

    // Reorder points: set then list.
    assert!(app.list_reorder_points(store_id).await.unwrap().is_empty());
    let point = app
        .set_reorder_point(
            store_id,
            product_id,
            Decimal::from(2),
            Decimal::from(10),
            Decimal::from(5),
        )
        .await
        .unwrap();
    assert_eq!(point.min_qty, Decimal::from(2));
    let points = app.list_reorder_points(store_id).await.unwrap();
    assert_eq!(points.len(), 1);

    // Dashboards on an empty day: zeros, one daily row. The
    // imported product is low-stock: its reorder point is min 2
    // and nothing is on hand yet.
    let dashboard = app.get_dashboard(store_id, today, today).await.unwrap();
    assert_eq!(dashboard.sales.sale_count, 0);
    assert!(dashboard.sales.avg_ticket.is_none());
    assert_eq!(dashboard.daily.len(), 1);
    assert!(dashboard.by_category.is_empty());
    assert!(dashboard.tenders.is_empty());
    assert_eq!(dashboard.low_stock.len(), 1);
    assert_eq!(dashboard.low_stock[0].sku, "BM-REGAL-1G");
    assert_eq!(dashboard.low_stock[0].on_hand, Decimal::ZERO);
    assert_eq!(dashboard.low_stock[0].min_qty, Some(Decimal::from(2)));
    let kpi = app
        .get_kpi_dashboard(store_id, today, today, today)
        .await
        .unwrap();
    assert_eq!(kpi.sales.sale_count, 0);

    // Transport audit trail: no records for this vendor yet.
    assert!(
        app.list_transport_records("Benjamin Moore")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn pos_app_counter_reads_and_tint_formula_validation() {
    let app = PosApp::open(test_config()).await.unwrap();

    // The four price levels are seeded by `Edge::open`.
    let levels = app.list_price_levels().await.unwrap();
    assert_eq!(levels.len(), 4);
    assert!(levels.iter().any(|l| l.code == "gold"));

    // Empty catalog / customer book on a fresh edge.
    assert!(
        app.search_products(Some("regal".to_string()), None, None, None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        app.search_customers(Some("nobody".to_string()))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(app.search_tint_colors("", "").await.unwrap().is_empty());
    assert!(app.tint_colorants().await.unwrap().is_empty());
    assert!(
        app.search_tint_formulas(Some("oc-1".to_string()), None, None)
            .await
            .unwrap()
            .is_empty()
    );

    // Unknown ids are errors, not empty values.
    let missing = Uuid::now_v7();
    assert!(app.customer_summary(missing).await.is_err());
    assert!(app.transaction_view(missing).await.is_err());
    assert!(app.invoice(missing).await.is_err());
    assert!(app.customer_transactions(missing, None).await.is_err());

    // Formula creation validates before storing: an unknown
    // colorant code is rejected (no colorant rows seeded here).
    let bad_formula = CreateTintFormulaRequest {
        customer_id: None,
        job_id: None,
        color_code: "OC-1".to_string(),
        color_name: "Test White".to_string(),
        base_product_id: Uuid::now_v7(),
        container_volume_ml: 3785,
        sheen: None,
        colorants: vec![rp_edge::CreateFormulaColorant {
            code: "S1".to_string(),
            oz: Decimal::from_str("1.5").unwrap(),
            shots: 0,
        }],
        external_formula_ref: None,
        tint_system: None,
        shots_per_fl_oz: None,
    };
    assert!(app.create_tint_formula(bad_formula).await.is_err());
}

#[tokio::test]
async fn pos_app_embedded_loopback_http_parity() {
    let app = PosApp::open(test_config()).await.unwrap();
    let base = app.start_loopback_server().await.unwrap();
    assert!(base.starts_with("http://127.0.0.1:"));
    // Idempotent second call returns the exact same loopback URL.
    assert_eq!(app.start_loopback_server().await.unwrap(), base);

    let client = reqwest::Client::new();

    // 1. CORS preflight for both Linux/macOS (`tauri://localhost`)
    //    and Windows WebView2 (`http://tauri.localhost`) origins.
    for origin in ["tauri://localhost", "http://tauri.localhost"] {
        let preflight = client
            .request(reqwest::Method::OPTIONS, format!("{base}/admin/store"))
            .header("Origin", origin)
            .header("Access-Control-Request-Method", "POST")
            .send()
            .await
            .unwrap();
        assert_eq!(preflight.status(), reqwest::StatusCode::NO_CONTENT);
        assert_eq!(
            preflight
                .headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some(origin)
        );
    }

    // Unlisted external origin gets no Allow-Origin header.
    let evil = client
        .get(format!("{base}/health"))
        .header("Origin", "https://evil.example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(evil.status(), reqwest::StatusCode::OK);
    assert!(evil.headers().get("access-control-allow-origin").is_none());

    // 2. First-run setup over loopback issues a real Admin `rsp_` session.
    let status_json: serde_json::Value = client
        .get(format!("{base}/pos/auth/setup-status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status_json["needs_setup"], true);

    let setup_res = client
        .post(format!("{base}/pos/auth/setup"))
        .json(&serde_json::json!({
            "email": "desktop-admin@store.test",
            "display_name": "Desktop Admin",
            "password": "desktop-password-123"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(setup_res.status(), reqwest::StatusCode::CREATED);
    let setup_json: serde_json::Value = setup_res.json().await.unwrap();
    let token = setup_json["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("rsp_"));

    // 3. Real RBAC enforcement over loopback: unauthenticated -> 401.
    let unauth = client
        .get(format!("{base}/admin/users"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 4. All consolidated back-office, Sync, and Admin routes answer 200
    //    with the real Admin Bearer token on the embedded loopback server.
    let today = chrono::Utc::now().date_naive().to_string();
    let store_id = Uuid::from_u128(0xA000);
    for path in [
        "/admin/store".to_string(),
        "/admin/users".to_string(),
        "/admin/service-tokens".to_string(),
        "/pos/sync/state".to_string(),
        "/pos/sync/dead-letters".to_string(),
        format!("/inventory/counts?store_id={store_id}"),
        "/pricing/rules".to_string(),
        "/crm/activities".to_string(),
        "/deliveries/dispatch".to_string(),
        "/scheduling/templates".to_string(),
        format!("/scheduling/shifts?date={today}"),
        format!("/pos/reports/daily-usage?date={today}"),
    ] {
        let res = client
            .get(format!("{base}{path}"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK, "GET {path}");
    }

    // 5. `POST /pos/sync/run` works out of the box via the shared in-process MemoryHq.
    let sync_res = client
        .post(format!("{base}/pos/sync/run"))
        .bearer_auth(&token)
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(sync_res.status(), reqwest::StatusCode::OK);
}
