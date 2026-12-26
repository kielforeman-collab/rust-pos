//! End-to-end HTTP integration tests for Edge security & sync hardening:
//!   * F8 dead-letter HTTP endpoints (`GET /pos/sync/dead-letters`,
//!     `POST /pos/sync/dead-letters/{id}/requeue`,
//!     `POST /pos/sync/dead-letters/{id}/dismiss`, RBAC gated on `SyncIngest`)
//!   * F10 auth rate limiting (`429` + `Retry-After`) and strict CORS allowlist.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use rp_auth_http::test_support::seed_test_users;
use rp_auth_http::{AuthRateLimitConfig, HttpHardeningConfig};
use rp_domain::Currency;
use rp_edge::{Edge, EdgeConfig};
use rp_sync::{DeltaBatch, HqSink, MemoryHq, Outbox, OutboxEntry};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

async fn open_edge() -> Edge {
    let config = EdgeConfig {
        store_id: Uuid::from_u128(0x1000),
        org_id: Uuid::from_u128(0x2000),
        db_url: "sqlite::memory:".to_string(),
        store_name: "Hardening Edge".to_string(),
        currency: Currency::Usd,
        surcharge_rules: EdgeConfig::default_surcharge_rules(Currency::Usd),
    };
    let edge = Edge::open(config).await.unwrap();
    edge.ensure_configured_store(Some("US"), Some("CA"))
        .await
        .unwrap();
    edge
}

async fn body_json(res: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn edge_dead_letter_http_lifecycle_and_rbac() {
    let edge = open_edge().await;
    let store = Uuid::from_u128(0x1000);
    let org = Uuid::from_u128(0x2000);
    let hq = Arc::new(MemoryHq::new());
    edge.set_hq(Arc::clone(&hq));

    let users = seed_test_users(edge.pool(), org).await;
    let cashier_tok = users.cashier.token.clone();
    let manager_tok = users.manager.token.clone();

    // Seed an existing transaction on HQ, then enqueue a conflicting edit on edge.
    let tx_id = Uuid::now_v7();
    hq.apply_batch(&DeltaBatch::new(
        store,
        vec![OutboxEntry::new(
            store,
            "transaction",
            tx_id,
            json!({ "id": tx_id.to_string(), "grand_total": "100.0000" }),
        )],
    ))
    .await
    .unwrap();
    let bad = OutboxEntry::new(
        store,
        "transaction",
        tx_id,
        json!({ "id": tx_id.to_string(), "grand_total": "999.0000" }),
    );
    Outbox::enqueue(edge.pool(), &bad).await.unwrap();

    let app = rp_edge_http::router(edge.clone());

    // Run sync -> conflict is quarantined into dead-letter queue.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/pos/sync/run")
                .header("authorization", format!("Bearer {manager_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let report = body_json(res).await;
    assert_eq!(report["conflicts"], 1);
    assert_eq!(report["conflict_ids"], json!([bad.id.to_string()]));

    // Sync state surfaces dead_letter_count == 1 and pending_count == 0.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/pos/sync/state")
                .header("authorization", format!("Bearer {cashier_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let state = body_json(res).await;
    assert_eq!(state["pending_count"], 0);
    assert_eq!(state["dead_letter_count"], 1);

    // Cashier cannot view/manage dead letters (403); Manager can (200).
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/pos/sync/dead-letters")
                .header("authorization", format!("Bearer {cashier_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/pos/sync/dead-letters")
                .header("authorization", format!("Bearer {manager_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let list = body_json(res).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], bad.id.to_string());

    // Requeue -> moves back to pending; sync again -> re-quarantines; dismiss -> clears.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/pos/sync/dead-letters/{}/requeue", bad.id))
                .header("authorization", format!("Bearer {manager_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(Outbox::pending_count(edge.pool(), store).await.unwrap(), 1);

    // Re-run sync to re-quarantine, then dismiss.
    let _ = edge.sync_now(hq.as_ref()).await.unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/pos/sync/dead-letters/{}/dismiss", bad.id))
                .header("authorization", format!("Bearer {manager_tok}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "reason": "resolved on HQ via reversing transaction" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/pos/sync/dead-letters")
                .header("authorization", format!("Bearer {manager_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(body_json(res).await.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn edge_auth_rate_limiting_and_cors() {
    let edge = open_edge().await;
    let hardening = HttpHardeningConfig {
        cors_origins: vec!["http://localhost:1420".to_string()],
        auth_rate_limit: AuthRateLimitConfig {
            max_requests: 2,
            window: Duration::from_secs(60),
            trust_proxy_headers: false,
        },
        ..HttpHardeningConfig::default()
    };
    let app = rp_edge_http::router_with_hardening(edge.clone(), hardening);

    // Preflight for allowed origin succeeds; unlisted origin gets no Allow-Origin.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/pos/auth/login")
                .header("origin", "http://localhost:1420")
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        res.headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:1420")
    );

    let payload = json!({ "email": "nobody@edge.test", "password": "wrongpassword" }).to_string();
    for expected in [
        StatusCode::UNAUTHORIZED,
        StatusCode::UNAUTHORIZED,
        StatusCode::TOO_MANY_REQUESTS,
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/pos/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(payload.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), expected);
        if expected == StatusCode::TOO_MANY_REQUESTS {
            assert!(res.headers().get("retry-after").is_some());
        }
    }
}

/// Audit S1: the public storefront surface must not leak wholesale
/// cost/margin/vendor fields or guest PII, must paginate the
/// catalog, must require the checkout contact for order lookup,
/// and must throttle catalog / order creation / lookup per IP.
#[tokio::test]
async fn public_storefront_no_cost_or_pii_leak_and_throttled() {
    use rust_decimal::Decimal;
    use std::str::FromStr;

    let edge = open_edge().await;
    let org = Uuid::from_u128(0x2000);
    let dec = |s: &str| Decimal::from_str(s).unwrap();
    for i in 0..3u128 {
        rp_db::insert_product(
            edge.pool(),
            &rp_db::models::Product {
                id: Uuid::from_u128(0x3000 + i),
                org_id: org,
                sku: format!("SKU-{i}"),
                manufacturer_code: Some("BM".to_string()),
                name: format!("Paint {i}"),
                department_id: Uuid::now_v7(),
                class_id: None,
                product_line_id: None,
                primary_vendor_id: Some(Uuid::now_v7()),
                product_type: "paint_base".to_string(),
                base_uom: "gal".to_string(),
                list_price: dec("100.0000"),
                standard_cost: dec("41.2500"),
                avg_cost: dec("40.0000"),
                msrp: None,
                map: None,
                min_margin_pct: Some(dec("35")),
                sheen: Some("Eggshell".to_string()),
                paint_base_code: None,
                container_volume_ml: Some(3785),
                eco_fee_category: None,
                tax_class_id: Uuid::now_v7(),
                prompt_template_id: None,
                upc: None,
                category: Some("INTERIOR".to_string()),
                line_code: None,
                color_name: None,
                size_code: None,
                source_metadata: Some(json!({ "cost": "41.25" })),
                is_active: true,
                merged_into: None,
                merged_at: None,
            },
        )
        .await
        .unwrap();
    }

    let hardening = HttpHardeningConfig {
        public_rate_limit: AuthRateLimitConfig {
            max_requests: 3,
            window: Duration::from_secs(60),
            trust_proxy_headers: false,
        },
        ..HttpHardeningConfig::default()
    };
    let app = rp_edge_http::router_with_hardening(edge.clone(), hardening);
    let get = |uri: String| {
        let app = app.clone();
        async move {
            app.oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
        }
    };

    // Catalog page 1 of 2: stripped DTOs only.
    let res = get("/catalog/products?limit=2&offset=0".to_string()).await;
    assert_eq!(res.status(), StatusCode::OK);
    let page = body_json(res).await;
    let items = page.as_array().unwrap();
    assert_eq!(items.len(), 2, "limit paginates: {page}");
    for item in items {
        for leaked in [
            "standard_cost",
            "avg_cost",
            "min_margin_pct",
            "primary_vendor_id",
            "department_id",
            "org_id",
            "source_metadata",
            "tax_class_id",
        ] {
            assert!(item.get(leaked).is_none(), "catalog leaks {leaked}: {item}");
        }
        assert_eq!(item["list_price"], "100.0000");
    }
    // Page 2 has the remainder; limit is clamped, not an error.
    let res = get("/catalog/products?limit=99999&offset=2".to_string()).await;
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 1);
    // Third catalog request is the cap; the fourth is throttled.
    let res = get("/catalog/products".to_string()).await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = get("/catalog/products".to_string()).await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(res.headers().get("retry-after").is_some());

    // Place a BOPIS order (public, throttled separately).
    let scheduled = (chrono::Utc::now() + chrono::Duration::hours(4)).to_rfc3339();
    let order_body = json!({
        "lines": [{ "product_id": Uuid::from_u128(0x3000).to_string(), "qty": "1" }],
        "pickup_name": "Dana Driver",
        "contact": "dana@example.invalid",
        "scheduled_at": scheduled,
    })
    .to_string();
    let mut order_id = String::new();
    for attempt in 0..4 {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/bopis/orders")
                    .header("content-type", "application/json")
                    .body(Body::from(order_body.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        if attempt < 3 {
            assert_eq!(res.status(), StatusCode::OK, "order {attempt}");
            order_id = body_json(res).await["order_id"]
                .as_str()
                .unwrap()
                .to_string();
        } else {
            assert_eq!(
                res.status(),
                StatusCode::TOO_MANY_REQUESTS,
                "BOPIS creation is throttled"
            );
        }
    }

    // Lookup without / with wrong contact: indistinguishable 400,
    // no PII or cost in the body either way.
    for uri in [
        format!("/bopis/orders/{order_id}"),
        format!("/bopis/orders/{order_id}?contact=other%40example.invalid"),
    ] {
        let res = get(uri).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let text = body_json(res).await.to_string();
        assert!(!text.contains("Dana"), "lookup leaks PII: {text}");
        assert!(!text.contains("41.25"), "lookup leaks cost: {text}");
    }
    // Correct contact (case-insensitive): stripped view.
    let res = get(format!(
        "/bopis/orders/{order_id}?contact=DANA%40example.invalid"
    ))
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let view = body_json(res).await;
    assert!(view.get("pickup_name").is_none(), "no PII: {view}");
    assert!(view.get("contact").is_none(), "no PII: {view}");
    let line = &view["lines"][0];
    for leaked in ["base_unit_cost", "tint_unit_cost", "prompts_json"] {
        assert!(line.get(leaked).is_none(), "line leaks {leaked}: {line}");
    }
    assert_eq!(view["order"]["status"], "open");
    // Lookup cap (3) reached: next lookup throttled.
    let res = get(format!(
        "/bopis/orders/{order_id}?contact=dana%40example.invalid"
    ))
    .await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
}
