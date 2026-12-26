//! Merge-sync propagation (post-roadmap): a merge on edge A
//! reaches HQ and then edge B — duplicate stamped, referencing
//! rows repointed, till rejection on B — plus the Wave 7/8
//! reference tables (tax-exempt groups, discount cards, item
//! prompts, email sent log, saved ship-to) riding the same
//! sweep/baseline/newest-wins/pull mechanism, prompt-assignment
//! hard-delete tombstones, idempotent replay, and late
//! transaction/ledger entries against a merged-away id
//! repointing at HQ ingest (rule 4 in `rp_sync::resolve`).

use std::str::FromStr;

use chrono::Utc;
use rp_db::models::{
    ArLedgerEntry, Customer, InventoryLedgerEntry, Organization, Product, Store, Transaction,
};
use rp_db::{Dialect, ShipToAddress, connect, migrate};
use rp_sync::reference::{customer_snapshot, with_version};
use rp_sync::{
    DbHq, DeltaBatch, HqSink, MemoryHq, Outbox, OutboxEntry, PullReport, REFERENCE_TYPES,
    ReferenceSnapshot, ReferenceSource, apply_reference_pull, enqueue_reference_changes,
};
use rust_decimal::Decimal;
use sqlx::AnyPool;
use uuid::Uuid;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

#[derive(Clone)]
struct Ids {
    org: Uuid,
    store_a: Uuid,
    store_b: Uuid,
    actor: Uuid,
    cust_s: Uuid,
    cust_d: Uuid,
    prod_s: Uuid,
    prod_d: Uuid,
    group: Uuid,
    card: Uuid,
    prompt_group: Uuid,
    prompt: Uuid,
    assignment: Uuid,
    email: Uuid,
    tx_ref: Uuid,
    ar_ref: Uuid,
    inv_ref: Uuid,
    line_ref: Uuid,
}

impl Ids {
    fn new() -> Self {
        Self {
            org: Uuid::now_v7(),
            store_a: Uuid::now_v7(),
            store_b: Uuid::now_v7(),
            actor: Uuid::now_v7(),
            cust_s: Uuid::now_v7(),
            cust_d: Uuid::now_v7(),
            prod_s: Uuid::now_v7(),
            prod_d: Uuid::now_v7(),
            group: Uuid::now_v7(),
            card: Uuid::now_v7(),
            prompt_group: Uuid::now_v7(),
            prompt: Uuid::now_v7(),
            assignment: Uuid::now_v7(),
            email: Uuid::now_v7(),
            tx_ref: Uuid::now_v7(),
            ar_ref: Uuid::now_v7(),
            inv_ref: Uuid::now_v7(),
            line_ref: Uuid::now_v7(),
        }
    }
}

fn customer(ids: &Ids, id: Uuid, account: &str, company: &str) -> Customer {
    Customer {
        id,
        org_id: ids.org,
        account_number: account.to_string(),
        customer_type: "contractor".to_string(),
        company_name: Some(company.to_string()),
        first_name: None,
        last_name: None,
        email: None,
        phone: None,
        price_level_id: None,
        salesperson_id: None,
        tax_exempt_cert: None,
        tax_exempt_expires: None,
        charge_enabled: true,
        credit_limit: dec("1000.0000"),
        payment_terms: "NET30".to_string(),
        terms_days: None,
        finance_rate_pct_monthly: None,
        credit_hold: false,
        require_po_number: false,
        require_job_name: false,
        portal_enabled: true,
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
    }
}

fn product(ids: &Ids, id: Uuid, sku: &str, name: &str) -> Product {
    Product {
        id,
        org_id: ids.org,
        sku: sku.to_string(),
        manufacturer_code: None,
        name: name.to_string(),
        department_id: Uuid::from_u128(0xde17),
        class_id: None,
        product_line_id: None,
        primary_vendor_id: None,
        product_type: "paint_base".to_string(),
        base_uom: "gal".to_string(),
        list_price: dec("100.0000"),
        standard_cost: dec("50.0000"),
        avg_cost: dec("50.0000"),
        msrp: None,
        map: None,
        min_margin_pct: None,
        sheen: None,
        paint_base_code: None,
        container_volume_ml: None,
        eco_fee_category: None,
        tax_class_id: Uuid::from_u128(0x7a11),
        prompt_template_id: None,
        upc: None,
        category: Some("INTERIOR".to_string()),
        line_code: None,
        color_name: None,
        size_code: None,
        source_metadata: None,
        is_active: true,
        merged_into: None,
        merged_at: None,
    }
}

async fn pool() -> AnyPool {
    let pool = connect("sqlite::memory:").await.unwrap();
    migrate(&pool, Dialect::Sqlite).await.unwrap();
    pool
}

async fn seed_base(pool: &AnyPool, ids: &Ids) {
    rp_db::insert_organization(
        pool,
        &Organization {
            id: ids.org,
            name: "Test Paint Co".to_string(),
            default_currency: "CAD".to_string(),
            enabled_modules: serde_json::json!({}),
            settings_json: serde_json::json!({}),
            created_at: Utc::now(),
        },
    )
    .await
    .unwrap();
    for (store_id, code) in [(ids.store_a, "A"), (ids.store_b, "B")] {
        rp_db::insert_store(
            pool,
            &Store {
                id: store_id,
                org_id: ids.org,
                code: code.to_string(),
                name: format!("Store {code}"),
                country_code: "CA".to_string(),
                region_code: "BC".to_string(),
                postal_code: "V6B1A1".to_string(),
                currency: "CAD".to_string(),
                tax_zone_id: Uuid::now_v7(),
                timezone: "America/Vancouver".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
    }
    rp_db::insert_customer(pool, &customer(ids, ids.cust_s, "C-100", "Acme Painting"))
        .await
        .unwrap();
    rp_db::insert_customer(pool, &customer(ids, ids.cust_d, "C-101", "Acme Paintng"))
        .await
        .unwrap();
    rp_db::insert_product(pool, &product(ids, ids.prod_s, "BM-1G", "Regal Gallon"))
        .await
        .unwrap();
    rp_db::insert_product(
        pool,
        &product(ids, ids.prod_d, "BM-1G-DUP", "Regal Gallon (dup)"),
    )
    .await
    .unwrap();
}

/// Rows referencing the duplicates, as they exist on HQ and on
/// edge B before the merge arrives: a transaction + line, an
/// AR entry and an inventory entry.
async fn seed_referencing(pool: &AnyPool, ids: &Ids) {
    let now = Utc::now();
    rp_db::insert_transaction(
        pool,
        &Transaction {
            id: ids.tx_ref,
            org_id: ids.org,
            store_id: ids.store_b,
            till_session_id: None,
            doc_number: "INV-REF".to_string(),
            doc_type: "sale".to_string(),
            status: "completed".to_string(),
            customer_id: Some(ids.cust_d),
            job_id: None,
            po_number: None,
            job_name: None,
            salesperson_id: None,
            cashier_id: None,
            currency: "CAD".to_string(),
            subtotal: dec("100.0000"),
            tax_total: dec("12.0000"),
            eco_fee_total: dec("1.0000"),
            pos_fee_total: dec("0.0000"),
            grand_total: dec("113.0000"),
            deposit_paid: dec("0.0000"),
            fulfillment_mode: "counter".to_string(),
            scheduled_at: None,
            completed_at: Some(now),
            created_at: now,
        },
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO transaction_lines (id, transaction_id, line_no, product_id, description, qty, uom_code, unit_price, base_unit_cost, line_total) VALUES ($1, $2, 1, $3, 'Regal Gallon (dup)', '1', 'gal', '100', '50', '100')",
    )
    .bind(ids.line_ref.to_string())
    .bind(ids.tx_ref.to_string())
    .bind(ids.prod_d.to_string())
    .execute(pool)
    .await
    .unwrap();
    rp_db::insert_ar_entry(
        pool,
        &ArLedgerEntry {
            id: ids.ar_ref,
            org_id: ids.org,
            store_id: ids.store_b,
            customer_id: ids.cust_d,
            job_id: None,
            entry_type: "charge".to_string(),
            reference_type: "transaction".to_string(),
            reference_id: ids.tx_ref,
            amount: dec("113.0000"),
            due_date: None,
            statement_id: None,
            created_at: now,
        },
    )
    .await
    .unwrap();
    rp_db::insert_inventory_delta(
        pool,
        &InventoryLedgerEntry {
            id: ids.inv_ref,
            org_id: ids.org,
            store_id: ids.store_b,
            product_id: ids.prod_d,
            lot_number: None,
            delta_on_hand: dec("-1"),
            delta_committed: dec("0"),
            delta_on_order: dec("0"),
            delta_in_transit: dec("0"),
            unit_cost: dec("50.0000"),
            reason_type: "sale".to_string(),
            reference_id: ids.tx_ref,
            created_at: now,
        },
    )
    .await
    .unwrap();
}

async fn exec(pool: &AnyPool, sql: String) {
    sqlx::query(&sql).execute(pool).await.unwrap();
}

async fn scalar(pool: &AnyPool, sql: String) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>(&sql)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &AnyPool, sql: String) -> i64 {
    sqlx::query_scalar::<_, i64>(&sql)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Sweep + drain one edge pool into a batch (not yet applied).
async fn sweep_batch(pool: &AnyPool, ids: &Ids, store_id: Uuid) -> DeltaBatch {
    enqueue_reference_changes(pool, ids.org, store_id)
        .await
        .unwrap();
    let entries = Outbox::pending(pool, store_id, 1000).await.unwrap();
    DeltaBatch::new(store_id, entries)
}

async fn push(pool: &AnyPool, ids: &Ids, store_id: Uuid, hq: &DbHq) -> DeltaBatch {
    let batch = sweep_batch(pool, ids, store_id).await;
    let report = hq.apply_batch(&batch).await.unwrap();
    assert_eq!(report.conflicts, 0, "push conflicts: {report:?}");
    Outbox::mark_synced(pool, &report.applied_ids)
        .await
        .unwrap();
    batch
}

async fn pull_all(pool: &AnyPool, ids: &Ids, store_id: Uuid, hq: &DbHq) -> PullReport {
    let mut total = PullReport::empty();
    for aggregate_type in REFERENCE_TYPES {
        let snapshots = hq.list_reference(aggregate_type).await.unwrap();
        let part = apply_reference_pull(pool, ids.org, store_id, &snapshots)
            .await
            .unwrap();
        total.applied += part.applied;
        total.identical += part.identical;
        total.skipped_dirty += part.skipped_dirty;
        total.conflicts += part.conflicts;
    }
    total
}

/// The Wave 7/8 reference rows created on edge A: tax-exempt
/// group (duplicate is a member), discount card bound to the
/// duplicate, prompt group/prompt/assignment on the duplicate
/// product, a queued email to the duplicate, and a saved
/// ship-to on the survivor.
async fn seed_edge_a_extras(pool: &AnyPool, ids: &Ids) {
    let now = Utc::now().to_rfc3339();
    exec(
        pool,
        format!(
            "INSERT INTO tax_exempt_groups (id, org_id, name, cert_number, expires_on, active, created_at) VALUES ('{}', '{}', 'First Nations', 'CERT-1', NULL, 1, '{now}')",
            ids.group, ids.org
        ),
    )
    .await;
    rp_db::set_customer_tax_exempt_group(pool, ids.cust_d, Some(ids.group))
        .await
        .unwrap();
    exec(
        pool,
        format!(
            "INSERT INTO discount_cards (id, org_id, number, name, discount_pct, customer_id, active, expires_on, created_at) VALUES ('{}', '{}', 'CARD-1', 'Contractor loyalty', '10', '{}', 1, NULL, '{now}')",
            ids.card, ids.org, ids.cust_d
        ),
    )
    .await;
    exec(
        pool,
        format!(
            "INSERT INTO prompt_groups (id, org_id, name, active, created_at) VALUES ('{}', '{}', 'Tintable bases', 1, '{now}')",
            ids.prompt_group, ids.org
        ),
    )
    .await;
    exec(
        pool,
        format!(
            "INSERT INTO item_prompts (id, org_id, group_id, text, required, sort_order, active, created_at) VALUES ('{}', '{}', '{}', 'Colour name?', 1, 1, 1, '{now}')",
            ids.prompt, ids.org, ids.prompt_group
        ),
    )
    .await;
    exec(
        pool,
        format!(
            "INSERT INTO prompt_assignments (id, org_id, group_id, product_id, category, created_at) VALUES ('{}', '{}', '{}', '{}', NULL, '{now}')",
            ids.assignment, ids.org, ids.prompt_group, ids.prod_d
        ),
    )
    .await;
    exec(
        pool,
        format!(
            "INSERT INTO email_sent_log (id, org_id, store_id, customer_id, transaction_id, recipient, subject, body, attachment_type, status, attempts, queued_by, created_at) VALUES ('{}', '{}', '{}', '{}', NULL, 'acme@example.com', 'Invoice', 'body', 'invoice', 'queued', 0, '{}', '{now}')",
            ids.email, ids.org, ids.store_a, ids.cust_d, ids.actor
        ),
    )
    .await;
    rp_db::set_customer_ship_to(
        pool,
        ids.cust_s,
        Some(&ShipToAddress {
            name: Some("Acme Site".to_string()),
            address_line1: Some("123 Main St".to_string()),
            address_line2: None,
            city: Some("Vancouver".to_string()),
            province: Some("BC".to_string()),
            postal_code: Some("V6B1A1".to_string()),
            phone: Some("604-555-0100".to_string()),
            instructions: Some("Gate code 42".to_string()),
        }),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn merge_propagates_edge_hq_edge_with_reference_tables() {
    let ids = Ids::new();
    let edge_a = pool().await;
    let hq_pool = pool().await;
    let edge_b = pool().await;
    for p in [&edge_a, &hq_pool, &edge_b] {
        seed_base(p, &ids).await;
    }
    seed_referencing(&hq_pool, &ids).await;
    seed_referencing(&edge_b, &ids).await;
    // Edge B also holds the prompt assignment (pulled earlier,
    // still pointing at the duplicate product).
    let now = Utc::now().to_rfc3339();
    exec(
        &edge_b,
        format!(
            "INSERT INTO prompt_assignments (id, org_id, group_id, product_id, category, created_at) VALUES ('{}', '{}', '{}', '{}', NULL, '{now}')",
            ids.assignment, ids.org, ids.prompt_group, ids.prod_d
        ),
    )
    .await;
    // Initial sync: A pushes the base catalog, B pulls it —
    // B's rows are clean with a recorded baseline before the
    // merge exists (the realistic sequence; a row seeded on B
    // with no baseline is dirty-by-absence and pull-safe).
    let hq = DbHq::with_org(hq_pool.clone(), ids.org);
    push(&edge_a, &ids, ids.store_a, &hq).await;
    let initial = pull_all(&edge_b, &ids, ids.store_b, &hq).await;
    assert_eq!(initial.conflicts, 0, "initial pull: {initial:?}");

    seed_edge_a_extras(&edge_a, &ids).await;

    // Merge both duplicates on edge A, then the email send
    // lands (status update after the merge repointed it).
    rp_merge::merge_customers(
        &edge_a,
        ids.org,
        Some(ids.store_a),
        ids.actor,
        ids.cust_s,
        ids.cust_d,
    )
    .await
    .unwrap();
    rp_merge::merge_products(
        &edge_a,
        ids.org,
        Some(ids.store_a),
        ids.actor,
        ids.prod_s,
        ids.prod_d,
    )
    .await
    .unwrap();
    exec(
        &edge_a,
        format!(
            "UPDATE email_sent_log SET status = 'sent', attempts = 1, sent_at = '{now}' WHERE id = '{}'",
            ids.email
        ),
    )
    .await;

    // Push A -> HQ.
    let batch = push(&edge_a, &ids, ids.store_a, &hq).await;
    // merge_log entries apply last in the batch.
    let types: Vec<&str> = batch
        .entries
        .iter()
        .map(|e| e.aggregate_type.as_str())
        .collect();
    assert_eq!(types.last(), Some(&"merge_log"), "batch order: {types:?}");
    assert_eq!(
        types.iter().filter(|t| **t == "merge_log").count(),
        2,
        "batch order: {types:?}"
    );

    // HQ state: duplicates stamped, referencing rows repointed,
    // Wave 7/8 rows present with survivor references, ship-to
    // and inherited tax group on the survivor, email sent.
    let dup = rp_db::get_customer(&hq_pool, ids.cust_d).await.unwrap();
    assert_eq!(dup.merged_into, Some(ids.cust_s));
    assert!(dup.merged_at.is_some());
    assert!(!dup.charge_enabled && !dup.portal_enabled);
    let surv = rp_db::get_customer(&hq_pool, ids.cust_s).await.unwrap();
    assert_eq!(surv.ship_to_name.as_deref(), Some("Acme Site"));
    assert_eq!(surv.ship_to_city.as_deref(), Some("Vancouver"));
    assert_eq!(surv.ship_to_instructions.as_deref(), Some("Gate code 42"));
    assert_eq!(surv.tax_exempt_group_id, Some(ids.group));
    let dup_prod = rp_db::get_product(&hq_pool, ids.prod_d).await.unwrap();
    assert_eq!(dup_prod.merged_into, Some(ids.prod_s));
    assert!(!dup_prod.is_active);
    for (table, column, want) in [
        ("transactions", "customer_id", ids.cust_s),
        ("transaction_lines", "product_id", ids.prod_s),
        ("ar_ledger", "customer_id", ids.cust_s),
        ("inventory_ledger", "product_id", ids.prod_s),
        ("discount_cards", "customer_id", ids.cust_s),
        ("prompt_assignments", "product_id", ids.prod_s),
        ("email_sent_log", "customer_id", ids.cust_s),
    ] {
        assert_eq!(
            scalar(&hq_pool, format!("SELECT {column} FROM {table} LIMIT 1"),)
                .await
                .as_deref(),
            Some(want.to_string().as_str()),
            "HQ {table}.{column}"
        );
    }
    assert_eq!(
        scalar(
            &hq_pool,
            format!(
                "SELECT status FROM email_sent_log WHERE id = '{}'",
                ids.email
            ),
        )
        .await
        .as_deref(),
        Some("sent")
    );
    assert_eq!(
        count(
            &hq_pool,
            "SELECT COUNT(*) FROM tax_exempt_groups".to_string()
        )
        .await,
        1
    );
    assert_eq!(
        count(&hq_pool, "SELECT COUNT(*) FROM prompt_groups".to_string()).await,
        1
    );
    assert_eq!(
        count(&hq_pool, "SELECT COUNT(*) FROM item_prompts".to_string()).await,
        1
    );
    assert_eq!(
        count(&hq_pool, "SELECT COUNT(*) FROM merge_log".to_string()).await,
        2
    );
    // Audit rows on the receiving node (HQ), remote_merge reason.
    assert_eq!(
        count(
            &hq_pool,
            "SELECT COUNT(*) FROM audit_logs WHERE reason_code = 'remote_merge'".to_string(),
        )
        .await,
        2
    );

    // Pull HQ -> edge B.
    let pull = pull_all(&edge_b, &ids, ids.store_b, &hq).await;
    assert_eq!(pull.conflicts, 0, "pull report: {pull:?}");
    let dup_b = rp_db::get_customer(&edge_b, ids.cust_d).await.unwrap();
    assert_eq!(dup_b.merged_into, Some(ids.cust_s));
    let surv_b = rp_db::get_customer(&edge_b, ids.cust_s).await.unwrap();
    assert_eq!(surv_b.ship_to_address_line1.as_deref(), Some("123 Main St"));
    assert_eq!(surv_b.tax_exempt_group_id, Some(ids.group));
    assert_eq!(
        rp_db::get_product(&edge_b, ids.prod_d)
            .await
            .unwrap()
            .merged_into,
        Some(ids.prod_s)
    );
    // Till rejection on B for both merged-away ids.
    assert!(
        rp_merge::ensure_customer_not_merged(&edge_b, Some(ids.cust_d))
            .await
            .is_err()
    );
    assert!(
        rp_merge::ensure_products_not_merged(&edge_b, &[ids.prod_d])
            .await
            .is_err()
    );
    assert!(
        rp_merge::ensure_customer_not_merged(&edge_b, Some(ids.cust_s))
            .await
            .is_ok()
    );
    for (table, column, want) in [
        ("transactions", "customer_id", ids.cust_s),
        ("transaction_lines", "product_id", ids.prod_s),
        ("ar_ledger", "customer_id", ids.cust_s),
        ("inventory_ledger", "product_id", ids.prod_s),
        ("discount_cards", "customer_id", ids.cust_s),
        ("prompt_assignments", "product_id", ids.prod_s),
        ("email_sent_log", "customer_id", ids.cust_s),
    ] {
        assert_eq!(
            scalar(&edge_b, format!("SELECT {column} FROM {table} LIMIT 1"),)
                .await
                .as_deref(),
            Some(want.to_string().as_str()),
            "edge B {table}.{column}"
        );
    }
    assert_eq!(
        scalar(
            &edge_b,
            format!(
                "SELECT status FROM email_sent_log WHERE id = '{}'",
                ids.email
            ),
        )
        .await
        .as_deref(),
        Some("sent")
    );
    assert_eq!(
        count(&edge_b, "SELECT COUNT(*) FROM merge_log".to_string()).await,
        2
    );
    assert_eq!(
        count(
            &edge_b,
            "SELECT COUNT(*) FROM audit_logs WHERE reason_code = 'remote_merge'".to_string(),
        )
        .await,
        2
    );

    // Idempotent replay: same batch to HQ again, same pull to
    // B again — nothing changes, no second audit rows.
    let replay = hq.apply_batch(&batch).await.unwrap();
    assert_eq!(replay.applied, 0, "replay: {replay:?}");
    assert_eq!(replay.duplicates, batch.entries.len());
    assert_eq!(replay.conflicts, 0);
    let pull2 = pull_all(&edge_b, &ids, ids.store_b, &hq).await;
    assert_eq!(pull2.applied, 0, "second pull: {pull2:?}");
    assert_eq!(pull2.conflicts, 0, "second pull: {pull2:?}");
    assert_eq!(
        count(
            &edge_b,
            "SELECT COUNT(*) FROM audit_logs WHERE reason_code = 'remote_merge'".to_string(),
        )
        .await,
        2
    );
    // A sweep on B after the pull echoes only the assignment
    // B seeded locally (no baseline; the merge repointed it,
    // so the sweep offers the repointed row — same content HQ
    // already holds, converging on push). Every pulled row is
    // baselined and does not echo.
    let echoed = enqueue_reference_changes(&edge_b, ids.org, ids.store_b)
        .await
        .unwrap();
    assert_eq!(echoed, 1, "sweep echo count");
    let pending = Outbox::pending(&edge_b, ids.store_b, 100).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].aggregate_type, "prompt_assignment");
    assert_eq!(pending[0].aggregate_id, ids.assignment);
    // Push the echo so B's outbox is clean for the delete.
    let echo_batch = DeltaBatch::new(ids.store_b, pending);
    let echo_report = hq.apply_batch(&echo_batch).await.unwrap();
    assert_eq!(echo_report.conflicts, 0);
    Outbox::mark_synced(&edge_b, &echo_report.applied_ids)
        .await
        .unwrap();

    // Assignment hard-delete on A propagates A -> HQ -> B as a
    // tombstone.
    rp_db::delete_prompt_assignment(&edge_a, ids.assignment)
        .await
        .unwrap();
    push(&edge_a, &ids, ids.store_a, &hq).await;
    assert_eq!(
        count(
            &hq_pool,
            "SELECT COUNT(*) FROM prompt_assignments".to_string()
        )
        .await,
        0
    );
    let pull3 = pull_all(&edge_b, &ids, ids.store_b, &hq).await;
    assert_eq!(pull3.conflicts, 0, "tombstone pull: {pull3:?}");
    assert_eq!(
        count(
            &edge_b,
            "SELECT COUNT(*) FROM prompt_assignments".to_string()
        )
        .await,
        0
    );
    // And the delete does not resurrect on the next cycle.
    let pull4 = pull_all(&edge_b, &ids, ids.store_b, &hq).await;
    assert_eq!(pull4.applied, 0, "post-delete pull: {pull4:?}");
    assert_eq!(
        enqueue_reference_changes(&edge_b, ids.org, ids.store_b)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn late_sale_against_duplicate_repoints_at_hq() {
    let ids = Ids::new();
    let edge_a = pool().await;
    let hq_pool = pool().await;
    for p in [&edge_a, &hq_pool] {
        seed_base(p, &ids).await;
    }
    rp_merge::merge_customers(
        &edge_a,
        ids.org,
        Some(ids.store_a),
        ids.actor,
        ids.cust_s,
        ids.cust_d,
    )
    .await
    .unwrap();
    rp_merge::merge_products(
        &edge_a,
        ids.org,
        Some(ids.store_a),
        ids.actor,
        ids.prod_s,
        ids.prod_d,
    )
    .await
    .unwrap();
    let hq = DbHq::with_org(hq_pool.clone(), ids.org);
    push(&edge_a, &ids, ids.store_a, &hq).await;

    // Edge B had not pulled the merge and sold to the
    // duplicate: transaction + inventory + AR entries naming
    // the merged-away ids arrive at HQ late.
    let tx_id = Uuid::now_v7();
    let entries = vec![
        OutboxEntry::new(
            ids.store_b,
            "transaction",
            tx_id,
            serde_json::json!({
                "id": tx_id.to_string(),
                "doc_number": "INV-LATE",
                "doc_type": "sale",
                "status": "completed",
                "customer_id": ids.cust_d.to_string(),
                "lines": [{"product_id": ids.prod_d.to_string(), "qty": "1"}],
                "subtotal": "100.0000",
                "tax_total": "12.0000",
                "eco_fee_total": "1.0000",
                "pos_fee_total": "0.0000",
                "grand_total": "113.0000",
            }),
        ),
        OutboxEntry::new(
            ids.store_b,
            "inventory_ledger",
            Uuid::now_v7(),
            serde_json::json!({
                "product_id": ids.prod_d.to_string(),
                "delta_on_hand": "-1",
                "unit_cost": "50.0000",
                "reason_type": "sale",
                "reference_id": tx_id.to_string(),
            }),
        ),
        OutboxEntry::new(
            ids.store_b,
            "ar_ledger",
            Uuid::now_v7(),
            serde_json::json!({
                "customer_id": ids.cust_d.to_string(),
                "amount": "113.0000",
                "entry_type": "charge",
                "reference_type": "transaction",
                "reference_id": tx_id.to_string(),
            }),
        ),
    ];
    let batch = DeltaBatch::new(ids.store_b, entries);
    let report = hq.apply_batch(&batch).await.unwrap();
    // Applied, never quarantined.
    assert_eq!(report.applied, 3, "late batch: {report:?}");
    assert_eq!(report.conflicts, 0);
    assert!(report.conflict_ids.is_empty());
    assert_eq!(report.applied_ids.len(), 3);

    let stored = rp_db::get_transaction_exec(&hq_pool, tx_id)
        .await
        .unwrap()
        .expect("late transaction stored");
    assert_eq!(stored.customer_id, Some(ids.cust_s));
    assert_eq!(stored.grand_total, dec("113.0000"));
    assert_eq!(
        scalar(
            &hq_pool,
            "SELECT product_id FROM inventory_ledger LIMIT 1".to_string()
        )
        .await
        .as_deref(),
        Some(ids.prod_s.to_string().as_str())
    );
    assert_eq!(
        scalar(
            &hq_pool,
            "SELECT customer_id FROM ar_ledger LIMIT 1".to_string()
        )
        .await
        .as_deref(),
        Some(ids.cust_s.to_string().as_str())
    );
    // Resolved audit notes, one per repointed entry.
    assert_eq!(
        count(
            &hq_pool,
            "SELECT COUNT(*) FROM sync_conflicts WHERE reason LIKE 'merge repointed%' AND resolved_at IS NOT NULL"
                .to_string(),
        )
        .await,
        3
    );
    // (Reference loser-audit rows from the merge push are
    // unresolved by design; the repoint notes are not.)
    assert_eq!(
        count(
            &hq_pool,
            "SELECT COUNT(*) FROM sync_conflicts WHERE reason LIKE 'merge repointed%' AND resolved_at IS NULL"
                .to_string(),
        )
        .await,
        0
    );
    // Replay is duplicates, no second notes.
    let replay = hq.apply_batch(&batch).await.unwrap();
    assert_eq!(replay.duplicates, 3);
    assert_eq!(
        count(
            &hq_pool,
            "SELECT COUNT(*) FROM sync_conflicts WHERE reason LIKE 'merge repointed%'".to_string(),
        )
        .await,
        3
    );
}

#[tokio::test]
async fn snapshot_before_merge_log_and_log_before_snapshot_both_repoint() {
    let ids = Ids::new();
    // Origin merge facts, crafted as snapshots.
    let merged_at = Utc::now();
    let mut dup = customer(&ids, ids.cust_d, "C-101", "Acme Paintng");
    dup.merged_into = Some(ids.cust_s);
    dup.merged_at = Some(merged_at);
    dup.charge_enabled = false;
    dup.portal_enabled = false;
    // Version after the baseline sweeps below, so the stamped
    // snapshot is strictly newer than the local baseline.
    let version = Utc::now() + chrono::Duration::days(1);
    let customer_snap = ReferenceSnapshot {
        aggregate_type: "customer".to_string(),
        aggregate_id: ids.cust_d,
        version: Some(version),
        payload: with_version(customer_snapshot(&dup), version),
    };
    let log_id = Uuid::now_v7();
    let log_snap = ReferenceSnapshot {
        aggregate_type: "merge_log".to_string(),
        aggregate_id: log_id,
        version: Some(version),
        payload: with_version(
            serde_json::json!({
                "id": log_id.to_string(),
                "org_id": ids.org.to_string(),
                "kind": "customer",
                "survivor_id": ids.cust_s.to_string(),
                "duplicate_id": ids.cust_d.to_string(),
                "actor_user_id": ids.actor.to_string(),
                "counts_json": "{}",
                "created_at": merged_at.to_rfc3339(),
            }),
            version,
        ),
    };

    // Order 1: stamped duplicate snapshot first (till rejects,
    // referencing rows not yet repointed), merge_log second.
    let node = pool().await;
    seed_base(&node, &ids).await;
    seed_referencing(&node, &ids).await;
    enqueue_reference_changes(&node, ids.org, ids.store_b)
        .await
        .unwrap();
    let report = apply_reference_pull(
        &node,
        ids.org,
        ids.store_b,
        std::slice::from_ref(&customer_snap),
    )
    .await
    .unwrap();
    assert_eq!(report.applied, 1, "snapshot first: {report:?}");
    assert!(
        rp_merge::ensure_customer_not_merged(&node, Some(ids.cust_d))
            .await
            .is_err()
    );
    assert_eq!(
        scalar(
            &node,
            "SELECT customer_id FROM transactions LIMIT 1".to_string()
        )
        .await
        .as_deref(),
        Some(ids.cust_d.to_string().as_str()),
        "not repointed until the merge_log lands"
    );
    let report = apply_reference_pull(&node, ids.org, ids.store_b, std::slice::from_ref(&log_snap))
        .await
        .unwrap();
    assert_eq!(report.applied, 1, "log second: {report:?}");
    assert_eq!(
        scalar(
            &node,
            "SELECT customer_id FROM transactions LIMIT 1".to_string()
        )
        .await
        .as_deref(),
        Some(ids.cust_s.to_string().as_str())
    );
    assert_eq!(
        scalar(
            &node,
            "SELECT customer_id FROM ar_ledger LIMIT 1".to_string()
        )
        .await
        .as_deref(),
        Some(ids.cust_s.to_string().as_str())
    );

    // Order 2: merge_log first, stamped snapshot second.
    let node2 = pool().await;
    seed_base(&node2, &ids).await;
    seed_referencing(&node2, &ids).await;
    enqueue_reference_changes(&node2, ids.org, ids.store_b)
        .await
        .unwrap();
    let report = apply_reference_pull(
        &node2,
        ids.org,
        ids.store_b,
        std::slice::from_ref(&log_snap),
    )
    .await
    .unwrap();
    assert_eq!(report.applied, 1, "log first: {report:?}");
    let report = apply_reference_pull(
        &node2,
        ids.org,
        ids.store_b,
        std::slice::from_ref(&customer_snap),
    )
    .await
    .unwrap();
    assert_eq!(report.conflicts, 0, "snapshot second: {report:?}");
    assert_eq!(
        rp_db::get_customer(&node2, ids.cust_d)
            .await
            .unwrap()
            .merged_into,
        Some(ids.cust_s)
    );
    assert_eq!(
        scalar(
            &node2,
            "SELECT customer_id FROM transactions LIMIT 1".to_string()
        )
        .await
        .as_deref(),
        Some(ids.cust_s.to_string().as_str())
    );
}

#[tokio::test]
async fn merge_conflict_different_survivor_never_overwrites() {
    let ids = Ids::new();
    let node = pool().await;
    seed_base(&node, &ids).await;
    // This node merged the duplicate into a third customer.
    let other = Uuid::now_v7();
    rp_db::insert_customer(&node, &customer(&ids, other, "C-102", "Other Co"))
        .await
        .unwrap();
    rp_merge::merge_customers(
        &node,
        ids.org,
        Some(ids.store_b),
        ids.actor,
        other,
        ids.cust_d,
    )
    .await
    .unwrap();

    // A remote merge of the same duplicate into cust_s arrives.
    let log_id = Uuid::now_v7();
    let version = Utc::now();
    let snap = ReferenceSnapshot {
        aggregate_type: "merge_log".to_string(),
        aggregate_id: log_id,
        version: Some(version),
        payload: with_version(
            serde_json::json!({
                "id": log_id.to_string(),
                "org_id": ids.org.to_string(),
                "kind": "customer",
                "survivor_id": ids.cust_s.to_string(),
                "duplicate_id": ids.cust_d.to_string(),
                "actor_user_id": ids.actor.to_string(),
                "counts_json": "{}",
                "created_at": version.to_rfc3339(),
            }),
            version,
        ),
    };
    let report = apply_reference_pull(&node, ids.org, ids.store_b, std::slice::from_ref(&snap))
        .await
        .unwrap();
    assert_eq!(report.applied, 0, "conflict pull: {report:?}");
    assert_eq!(report.conflicts, 1);
    // Local merge stands; the remote log row was not planted;
    // the conflict is on record.
    assert_eq!(
        rp_db::get_customer(&node, ids.cust_d)
            .await
            .unwrap()
            .merged_into,
        Some(other)
    );
    assert_eq!(
        count(
            &node,
            format!("SELECT COUNT(*) FROM merge_log WHERE id = '{log_id}'")
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &node,
            "SELECT COUNT(*) FROM sync_conflicts WHERE aggregate_type = 'merge_log'".to_string(),
        )
        .await,
        1
    );
}

#[tokio::test]
async fn memory_hq_generic_merge_and_late_repoint_parity() {
    let ids = Ids::new();
    let edge_a = pool().await;
    seed_base(&edge_a, &ids).await;
    seed_edge_a_extras(&edge_a, &ids).await;
    rp_merge::merge_customers(
        &edge_a,
        ids.org,
        Some(ids.store_a),
        ids.actor,
        ids.cust_s,
        ids.cust_d,
    )
    .await
    .unwrap();
    let batch = sweep_batch(&edge_a, &ids, ids.store_a).await;

    let hq = MemoryHq::new();
    let report = hq.apply_batch(&batch).await.unwrap();
    assert_eq!(report.conflicts, 0, "memory push: {report:?}");
    // Generic rows and the merge are held and listable for pull.
    for aggregate_type in REFERENCE_TYPES {
        let listed = hq.list_reference(aggregate_type).await.unwrap();
        assert!(
            !listed.is_empty() || aggregate_type == "product",
            "{aggregate_type} listed: {}",
            listed.len()
        );
    }
    let group = hq
        .reference_generic("tax_exempt_group", ids.group)
        .expect("group held");
    assert_eq!(group.1["name"].as_str(), Some("First Nations"));
    let dup = hq.reference_customer(ids.cust_d).expect("duplicate held");
    assert_eq!(
        dup.1["merged_into"].as_str(),
        Some(ids.cust_s.to_string().as_str())
    );

    // Late sale against the duplicate repoints in memory.
    let tx_id = Uuid::now_v7();
    let late = DeltaBatch::new(
        ids.store_b,
        vec![
            OutboxEntry::new(
                ids.store_b,
                "transaction",
                tx_id,
                serde_json::json!({
                    "id": tx_id.to_string(),
                    "customer_id": ids.cust_d.to_string(),
                    "grand_total": "113.0000",
                }),
            ),
            OutboxEntry::new(
                ids.store_b,
                "ar_ledger",
                Uuid::now_v7(),
                serde_json::json!({
                    "customer_id": ids.cust_d.to_string(),
                    "amount": "113.0000",
                }),
            ),
        ],
    );
    let report = hq.apply_batch(&late).await.unwrap();
    assert_eq!(report.applied, 2);
    assert_eq!(report.conflicts, 0);
    assert_eq!(
        hq.transaction(tx_id).unwrap()["customer_id"].as_str(),
        Some(ids.cust_s.to_string().as_str())
    );
    assert_eq!(hq.ar_balance(ids.cust_s), dec("113.0000"));
    assert_eq!(hq.ar_balance(ids.cust_d), Decimal::ZERO);
    assert!(
        hq.reference_audit()
            .iter()
            .any(|note| note.contains("merge repointed late transaction")),
        "audit: {:?}",
        hq.reference_audit()
    );
}

#[tokio::test]
async fn merge_log_first_in_batch_still_applies_after_snapshots() {
    // A customer created and merged on an edge before its first
    // sync: the batch carries the duplicate snapshot and the
    // merge_log together, and entry-id order is not mint order
    // within a millisecond. HQ must apply merge_log last or
    // the merge conflicts on a missing duplicate.
    let ids = Ids::new();
    let hq_pool = pool().await;
    seed_base(&hq_pool, &ids).await;
    // HQ has never seen the duplicate.
    exec(
        &hq_pool,
        format!("DELETE FROM customers WHERE id = '{}'", ids.cust_d),
    )
    .await;
    let merged_at = Utc::now();
    let mut dup = customer(&ids, ids.cust_d, "C-101", "Acme Paintng");
    dup.merged_into = Some(ids.cust_s);
    dup.merged_at = Some(merged_at);
    dup.charge_enabled = false;
    dup.portal_enabled = false;
    let version = Utc::now();
    let log_id = Uuid::now_v7();
    let merge_entry = OutboxEntry::new(
        ids.store_a,
        "merge_log",
        log_id,
        with_version(
            serde_json::json!({
                "id": log_id.to_string(),
                "org_id": ids.org.to_string(),
                "kind": "customer",
                "survivor_id": ids.cust_s.to_string(),
                "duplicate_id": ids.cust_d.to_string(),
                "actor_user_id": ids.actor.to_string(),
                "counts_json": "{}",
                "created_at": merged_at.to_rfc3339(),
            }),
            version,
        ),
    );
    let customer_entry = OutboxEntry::new(
        ids.store_a,
        "customer",
        ids.cust_d,
        with_version(customer_snapshot(&dup), version),
    );
    // Deliberately merge first in the batch.
    let batch = DeltaBatch::new(ids.store_a, vec![merge_entry, customer_entry]);
    let hq = DbHq::with_org(hq_pool.clone(), ids.org);
    let report = hq.apply_batch(&batch).await.unwrap();
    assert_eq!(report.applied, 2, "batch: {report:?}");
    assert_eq!(report.conflicts, 0);
    assert_eq!(
        rp_db::get_customer(&hq_pool, ids.cust_d)
            .await
            .unwrap()
            .merged_into,
        Some(ids.cust_s)
    );
    assert_eq!(
        count(&hq_pool, "SELECT COUNT(*) FROM merge_log".to_string()).await,
        1
    );
}
