//! Sales reports set (Wave 5 #14): four read-only aggregations
//! over one store's completed sales, in one report.
//!
//! * **By rep** — completed sales grouped by
//!   `transactions.salesperson_id`, named from the `salespeople`
//!   table; sales with no rep land in one unassigned bucket
//!   (`salesperson_id: None`, name `"Unassigned"`), never dropped.
//!   A rep id with no `salespeople` row (not synced yet) keeps its
//!   id and reads `"Unknown rep"`.
//! * **By time of day** — 24 hour buckets (0–23) in the store's
//!   local timezone (the store row's IANA `timezone`; the report
//!   carries the zone it bucketed by), always all 24, zero hours
//!   included. Range/lapsed dates are store-local days too.
//! * **Top customers** — the 50 customers with the largest sales
//!   total in the range. Walk-ins (`customer_id` NULL) are
//!   excluded — there is no customer to rank.
//! * **Lapsed customers** — org customers whose last completed
//!   sale at this store is at least `months` before the range end
//!   (`to`), plus customers who have never purchased at this
//!   store, flagged `never_purchased`. Purchases after `to` do
//!   not count — the report is as of `to`.
//!
//! Basis, stated plainly: **completed `sale` documents only**.
//! Returns are excluded, not netted — a return is not a negative
//! sale in any section (the KPI/dashboard reports net them; this
//! set answers "who sold / bought what", so it does not). Totals
//! are the transaction `subtotal` (merchandise, before tax and
//! fees), the same sales figure the dashboard calls net sales.
//! Empty sections come back as `[]` / zeros, never `null`. All
//! money is [`rp_domain::Money`] — never floats.

use std::collections::{BTreeMap, HashMap};

use chrono::{Months, NaiveDate};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;
use crate::standard::csv_field;

/// How many customers the top-customers section carries.
pub const TOP_CUSTOMERS_LIMIT: usize = 50;

/// One rep's completed sales in the range. The unassigned bucket
/// has `salesperson_id: None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SalesByRepRow {
    pub salesperson_id: Option<Uuid>,
    pub salesperson_name: String,
    pub sale_count: u32,
    /// Sum of sale subtotals (before tax/fees; returns excluded).
    pub total_sales: Money,
}

/// One store-local hour bucket of completed sales in the range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SalesByHourRow {
    /// Hour of day, 0–23 store-local.
    pub hour: u32,
    pub sale_count: u32,
    pub total_sales: Money,
}

/// One ranked customer by completed-sales total in the range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopCustomerSalesRow {
    pub customer_id: Uuid,
    pub account_number: String,
    /// Company name, else first + last, else the account number.
    pub customer_name: String,
    pub sale_count: u32,
    pub total_sales: Money,
}

/// One customer with no completed sale at the store in the
/// lapsed window (or ever).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LapsedCustomerRow {
    pub customer_id: Uuid,
    pub account_number: String,
    pub customer_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Last completed sale date at this store on or before the
    /// report's `to`; `None` when never purchased.
    pub last_purchase_date: Option<NaiveDate>,
    pub never_purchased: bool,
    /// Days from the last purchase to `to`; `None` when never
    /// purchased.
    pub days_since_last_purchase: Option<i64>,
}

/// The four sales-report sections for one store over `[from, to]`
/// (store-local calendar days, inclusive), lapsed window `months`
/// ending at `to`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SalesReports {
    pub org_id: Uuid,
    pub store_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Lapsed window in months, ending at `to`.
    pub months: u32,
    /// IANA timezone the days/hours were bucketed by.
    #[serde(default = "default_timezone")]
    pub timezone: String,
    /// By rep, largest total first (unassigned included).
    pub by_rep: Vec<SalesByRepRow>,
    /// All 24 store-local hour buckets, 0–23.
    pub by_hour: Vec<SalesByHourRow>,
    /// Top [`TOP_CUSTOMERS_LIMIT`] customers, largest total
    /// first; walk-ins excluded.
    pub top_customers: Vec<TopCustomerSalesRow>,
    /// Never-purchased first, then longest-lapsed first, then
    /// account number.
    pub lapsed_customers: Vec<LapsedCustomerRow>,
}

fn default_timezone() -> String {
    "UTC".to_string()
}

impl SalesReports {
    /// Plain-text rendering.
    pub fn render_text(&self) -> String {
        let mut out = format!(
            "Sales reports — store {} — {} to {} (lapsed window {} month(s))\n",
            self.store_id, self.from, self.to, self.months
        );
        out.push_str("By rep (completed sales, returns excluded):\n");
        if self.by_rep.is_empty() {
            out.push_str("  (none)\n");
        }
        for row in &self.by_rep {
            out.push_str(&format!(
                "  {}: {} sale(s), {}\n",
                row.salesperson_name,
                row.sale_count,
                row.total_sales.amount()
            ));
        }
        out.push_str(&format!("By hour ({}):\n", self.timezone));
        for row in &self.by_hour {
            out.push_str(&format!(
                "  {:02}:00: {} sale(s), {}\n",
                row.hour,
                row.sale_count,
                row.total_sales.amount()
            ));
        }
        out.push_str("Top customers (walk-ins excluded):\n");
        if self.top_customers.is_empty() {
            out.push_str("  (none)\n");
        }
        for row in &self.top_customers {
            out.push_str(&format!(
                "  {} ({}): {} sale(s), {}\n",
                row.account_number,
                row.customer_name,
                row.sale_count,
                row.total_sales.amount()
            ));
        }
        out.push_str("Lapsed customers:\n");
        if self.lapsed_customers.is_empty() {
            out.push_str("  (none)\n");
        }
        for row in &self.lapsed_customers {
            out.push_str(&format!(
                "  {} ({}): {}\n",
                row.account_number,
                row.customer_name,
                match row.last_purchase_date {
                    Some(date) => format!("last purchase {date}"),
                    None => "never purchased".to_string(),
                }
            ));
        }
        out
    }
}

/// One CSV field: quote when it contains a comma, quote, or newline.

/// The four sections as one CSV: a `section` column says which
/// aggregation each row belongs to (`by_rep`, `by_hour`,
/// `top_customers`, `lapsed_customers`); columns a section does
/// not use stay empty.
pub fn render_sales_reports_csv(report: &SalesReports) -> String {
    let mut out = String::from(
        "section,salesperson_id,salesperson_name,hour,customer_id,account_number,customer_name,sale_count,total_sales,last_purchase_date,never_purchased,days_since_last_purchase\n",
    );
    for row in &report.by_rep {
        out.push_str(&format!(
            "by_rep,{},{},,,,,{},{},,,\n",
            row.salesperson_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            csv_field(&row.salesperson_name),
            row.sale_count,
            row.total_sales.amount(),
        ));
    }
    for row in &report.by_hour {
        out.push_str(&format!(
            "by_hour,,,{hour},,,,{count},{total},,,\n",
            hour = row.hour,
            count = row.sale_count,
            total = row.total_sales.amount(),
        ));
    }
    for row in &report.top_customers {
        out.push_str(&format!(
            "top_customers,,,,{},{},{},{},{},,,\n",
            row.customer_id,
            csv_field(&row.account_number),
            csv_field(&row.customer_name),
            row.sale_count,
            row.total_sales.amount(),
        ));
    }
    for row in &report.lapsed_customers {
        out.push_str(&format!(
            "lapsed_customers,,,,{},{},{},,,{},{},{}\n",
            row.customer_id,
            csv_field(&row.account_number),
            csv_field(&row.customer_name),
            match row.last_purchase_date {
                Some(date) => date.to_string(),
                None => String::new(),
            },
            row.never_purchased,
            match row.days_since_last_purchase {
                Some(days) => days.to_string(),
                None => String::new(),
            },
        ));
    }
    out
}

/// Customer display name: company when present, else the person's
/// name, else the account number.
fn customer_display_name(customer: &rp_db::models::Customer) -> String {
    if let Some(company) = customer.company_name.as_deref().filter(|s| !s.is_empty()) {
        return company.to_string();
    }
    let person = [
        customer.first_name.as_deref(),
        customer.last_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if person.is_empty() {
        customer.account_number.clone()
    } else {
        person
    }
}

/// Compute the sales reports set for one store over `[from, to]`
/// (store-local calendar days, inclusive); the lapsed window is `months`
/// ending at `to`. Completed `sale` documents only — returns are
/// excluded, not netted (see module docs). A reversed range or a
/// zero-month lapsed window is refused, not reported empty.
pub async fn sales_reports(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    months: u32,
    currency: Currency,
) -> Result<SalesReports, ReportError> {
    if from > to {
        return Err(ReportError::InvalidInput(format!(
            "from {from} is after to {to}"
        )));
    }
    if months == 0 || months > 120 {
        return Err(ReportError::InvalidInput(format!(
            "months must be between 1 and 120: {months}"
        )));
    }
    let (timezone, tz) = crate::standard::store_timezone(pool, store_id).await?;
    // Lapsed-customer last-purchase facts need all history up
    // to `to`, so this is an upper bound + status/doc filter
    // in SQL, not just the [from, to] window (audit P2).
    let (_, window_to) = crate::standard::local_date_range_utc(to, to, tz);
    let transactions = rp_db::list_transactions_for_store_filtered(
        pool,
        store_id,
        &rp_db::TransactionFilter {
            created_to: Some(window_to),
            status: Some("completed"),
            doc_types: &["sale"],
            ..Default::default()
        },
    )
    .await?;
    let completed_sales: Vec<&rp_db::models::Transaction> = transactions
        .iter()
        .filter(|tx| tx.doc_type == "sale" && tx.status == "completed")
        .collect();
    let in_range: Vec<&rp_db::models::Transaction> = completed_sales
        .iter()
        .copied()
        .filter(|tx| {
            let day = crate::standard::local_date(tx.created_at, tz);
            day >= from && day <= to
        })
        .collect();

    // --- by rep -------------------------------------------------------------
    let rep_names: HashMap<Uuid, String> = rp_db::list_salespeople(pool, org_id, true)
        .await?
        .into_iter()
        .map(|rep| (rep.id, rep.display_name))
        .collect();
    let mut rep_totals: BTreeMap<Option<Uuid>, (u32, Decimal)> = BTreeMap::new();
    for tx in &in_range {
        let entry = rep_totals.entry(tx.salesperson_id).or_default();
        entry.0 += 1;
        entry.1 += tx.subtotal;
    }
    let mut by_rep: Vec<SalesByRepRow> = rep_totals
        .into_iter()
        .map(|(salesperson_id, (sale_count, total))| SalesByRepRow {
            salesperson_id,
            salesperson_name: match salesperson_id {
                None => "Unassigned".to_string(),
                Some(id) => rep_names
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "Unknown rep".to_string()),
            },
            sale_count,
            total_sales: Money::new(total, currency),
        })
        .collect();
    by_rep.sort_by(|a, b| {
        b.total_sales
            .amount()
            .cmp(&a.total_sales.amount())
            .then(a.salesperson_name.cmp(&b.salesperson_name))
    });

    // --- by hour ------------------------------------------------------------
    let mut hour_totals: [(u32, Decimal); 24] = [(0, Decimal::ZERO); 24];
    for tx in &in_range {
        let bucket = &mut hour_totals[crate::standard::local_hour(tx.created_at, tz) as usize];
        bucket.0 += 1;
        bucket.1 += tx.subtotal;
    }
    let by_hour: Vec<SalesByHourRow> = hour_totals
        .iter()
        .enumerate()
        .map(|(hour, (sale_count, total))| SalesByHourRow {
            hour: hour as u32,
            sale_count: *sale_count,
            total_sales: Money::new(*total, currency),
        })
        .collect();

    // --- top customers + lapsed ---------------------------------------------
    let customers = rp_db::list_customers_for_org(pool, org_id).await?;
    let customer_by_id: HashMap<Uuid, &rp_db::models::Customer> =
        customers.iter().map(|c| (c.id, c)).collect();

    let mut customer_totals: BTreeMap<Uuid, (u32, Decimal)> = BTreeMap::new();
    for tx in &in_range {
        // Walk-ins are excluded from the ranking: no customer.
        if let Some(customer_id) = tx.customer_id {
            let entry = customer_totals.entry(customer_id).or_default();
            entry.0 += 1;
            entry.1 += tx.subtotal;
        }
    }
    let mut top_customers: Vec<TopCustomerSalesRow> = customer_totals
        .into_iter()
        .filter_map(|(customer_id, (sale_count, total))| {
            // A sale naming a customer outside the org (not
            // synced / deleted) cannot be labelled — skip it
            // rather than invent a name.
            let customer = customer_by_id.get(&customer_id)?;
            Some(TopCustomerSalesRow {
                customer_id,
                account_number: customer.account_number.clone(),
                customer_name: customer_display_name(customer),
                sale_count,
                total_sales: Money::new(total, currency),
            })
        })
        .collect();
    top_customers.sort_by(|a, b| {
        b.total_sales
            .amount()
            .cmp(&a.total_sales.amount())
            .then(a.account_number.cmp(&b.account_number))
    });
    top_customers.truncate(TOP_CUSTOMERS_LIMIT);

    // Last completed sale per customer at this store, as of `to`
    // (later purchases do not un-lapse a customer in this report).
    let mut last_purchase: HashMap<Uuid, NaiveDate> = HashMap::new();
    for tx in &completed_sales {
        let day = crate::standard::local_date(tx.created_at, tz);
        if day > to {
            continue;
        }
        if let Some(customer_id) = tx.customer_id {
            last_purchase
                .entry(customer_id)
                .and_modify(|last| {
                    if day > *last {
                        *last = day;
                    }
                })
                .or_insert(day);
        }
    }
    let cutoff = to
        .checked_sub_months(Months::new(months))
        .ok_or_else(|| ReportError::InvalidInput(format!("months {months} before {to}")))?;
    let mut lapsed_customers: Vec<LapsedCustomerRow> = customers
        .iter()
        .filter_map(|customer| {
            let last = last_purchase.get(&customer.id).copied();
            // Purchased inside the window: not lapsed. Exactly on
            // the cutoff is inside it (`months` ago today still
            // counts as a purchase within N months).
            if let Some(day) = last
                && day >= cutoff
            {
                return None;
            }
            Some(LapsedCustomerRow {
                customer_id: customer.id,
                account_number: customer.account_number.clone(),
                customer_name: customer_display_name(customer),
                email: customer.email.clone(),
                phone: customer.phone.clone(),
                last_purchase_date: last,
                never_purchased: last.is_none(),
                days_since_last_purchase: last.map(|day| (to - day).num_days()),
            })
        })
        .collect();
    lapsed_customers.sort_by(|a, b| {
        b.never_purchased
            .cmp(&a.never_purchased)
            .then(a.last_purchase_date.cmp(&b.last_purchase_date))
            .then(a.account_number.cmp(&b.account_number))
    });

    Ok(SalesReports {
        org_id,
        store_id,
        from,
        to,
        months,
        timezone,
        by_rep,
        by_hour,
        top_customers,
        lapsed_customers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::{Datelike, TimeZone, Utc};
    use rp_db::models::{Customer, Organization, Store, Transaction};
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    async fn seed_org_store(pool: &rp_db::AnyPool, org_id: Uuid, store_id: Uuid) {
        rp_db::insert_organization(
            pool,
            &Organization {
                id: org_id,
                name: "Test Paint Co".to_string(),
                default_currency: "USD".to_string(),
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
                id: store_id,
                org_id,
                code: format!("MAIN-{}", org_id.as_u128() & 0xffff),
                name: "Main Store".to_string(),
                country_code: "US".to_string(),
                region_code: "CA".to_string(),
                postal_code: "90210".to_string(),
                currency: "USD".to_string(),
                tax_zone_id: Uuid::now_v7(),
                timezone: "America/Los_Angeles".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
    }

    async fn seed_customer(pool: &rp_db::AnyPool, org_id: Uuid, id: u128, account: &str) -> Uuid {
        let customer_id = Uuid::from_u128(id);
        rp_db::insert_customer(
            pool,
            &Customer {
                id: customer_id,
                org_id,
                account_number: account.to_string(),
                customer_type: "contractor".to_string(),
                company_name: Some(format!("{account} Painting")),
                first_name: None,
                last_name: None,
                email: Some(format!("{}@example.com", account.to_lowercase())),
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
        customer_id
    }

    async fn seed_rep(pool: &rp_db::AnyPool, org_id: Uuid, id: u128, name: &str) -> Uuid {
        let rep_id = Uuid::from_u128(id);
        rp_db::insert_salesperson(
            pool,
            &rp_db::Salesperson {
                id: rep_id,
                org_id,
                display_name: name.to_string(),
                email: None,
                commission_rate_pct: Decimal::ZERO,
                active: true,
                user_id: None,
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
        rep_id
    }

    /// Insert one transaction at `hour`:00 UTC on `day`.
    #[allow(clippy::too_many_arguments)]
    async fn seed_tx(
        pool: &rp_db::AnyPool,
        org_id: Uuid,
        store_id: Uuid,
        doc: &str,
        doc_type: &str,
        day: NaiveDate,
        hour: u32,
        subtotal: &str,
        customer_id: Option<Uuid>,
        salesperson_id: Option<Uuid>,
    ) {
        let created = Utc
            .with_ymd_and_hms(day.year(), day.month(), day.day(), hour, 0, 0)
            .unwrap();
        rp_db::insert_transaction(
            pool,
            &Transaction {
                id: Uuid::now_v7(),
                org_id,
                store_id,
                till_session_id: None,
                doc_number: doc.to_string(),
                doc_type: doc_type.to_string(),
                status: "completed".to_string(),
                customer_id,
                job_id: None,
                po_number: None,
                job_name: None,
                salesperson_id,
                cashier_id: None,
                currency: "USD".to_string(),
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

    #[tokio::test]
    async fn sales_reports_aggregate_reps_hours_customers_and_lapsed() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        let store_id = Uuid::from_u128(0x1000);
        seed_org_store(&pool, org_id, store_id).await;
        let rep_a = seed_rep(&pool, org_id, 0x6000, "Rita Rep").await;
        let rep_b = seed_rep(&pool, org_id, 0x6001, "Bob Rep").await;
        let cust_1 = seed_customer(&pool, org_id, 0x4000, "CUST-1").await;
        let cust_2 = seed_customer(&pool, org_id, 0x4001, "CUST-2").await;
        let cust_3 = seed_customer(&pool, org_id, 0x4002, "CUST-3").await;
        let stale = seed_customer(&pool, org_id, 0x4003, "STALE").await;
        seed_customer(&pool, org_id, 0x4004, "NEVER").await;

        let from = date(2026, 12, 1);
        let to = date(2026, 12, 31);
        // Range sales (UTC hours; Vancouver is UTC-8 in December,
        // so local hours are 1 and 6): rep A 100+50 (cust 1),
        // rep B 200 (cust 2), unassigned 25 walk-in, rep B 10.
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-1",
            "sale",
            date(2026, 12, 2),
            9,
            "100.0000",
            Some(cust_1),
            Some(rep_a),
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-2",
            "sale",
            date(2026, 12, 3),
            14,
            "50.0000",
            Some(cust_1),
            Some(rep_a),
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-3",
            "sale",
            date(2026, 12, 3),
            9,
            "200.0000",
            Some(cust_2),
            Some(rep_b),
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-4",
            "sale",
            date(2026, 12, 4),
            14,
            "25.0000",
            None,
            None,
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-5",
            "sale",
            date(2026, 12, 4),
            14,
            "10.0000",
            Some(cust_3),
            Some(rep_b),
        )
        .await;
        // A return in range: excluded everywhere, not netted.
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-6",
            "return",
            date(2026, 12, 5),
            9,
            "-40.0000",
            Some(cust_1),
            Some(rep_a),
        )
        .await;
        // Stale customer's last purchase: 13 months before `to`.
        seed_tx(
            &pool,
            org_id,
            store_id,
            "TX-7",
            "sale",
            date(2025, 11, 15),
            10,
            "75.0000",
            Some(stale),
            Some(rep_a),
        )
        .await;

        let report = sales_reports(&pool, org_id, store_id, from, to, 12, Currency::Usd)
            .await
            .unwrap();

        // By rep, largest first: B 210, A 150, unassigned 25.
        let reps: Vec<(&str, u32, Decimal)> = report
            .by_rep
            .iter()
            .map(|r| {
                (
                    r.salesperson_name.as_str(),
                    r.sale_count,
                    r.total_sales.amount(),
                )
            })
            .collect();
        assert_eq!(
            reps,
            [
                ("Bob Rep", 2, dec("210.0000")),
                ("Rita Rep", 2, dec("150.0000")),
                ("Unassigned", 1, dec("25.0000")),
            ]
        );
        assert_eq!(report.by_rep[2].salesperson_id, None);

        // By hour (store-local): 24 buckets; 1 -> 2 sales / 300,
        // 6 -> 3 / 85.
        assert_eq!(report.timezone, "America/Los_Angeles");
        assert_eq!(report.by_hour.len(), 24);
        assert_eq!(report.by_hour[1].sale_count, 2);
        assert_eq!(report.by_hour[1].total_sales.amount(), dec("300.0000"));
        assert_eq!(report.by_hour[6].sale_count, 3);
        assert_eq!(report.by_hour[6].total_sales.amount(), dec("85.0000"));
        assert_eq!(report.by_hour[0].sale_count, 0);
        assert_eq!(report.by_hour[0].total_sales.amount(), Decimal::ZERO);

        // Top customers: walk-in excluded, return not netted.
        let top: Vec<(&str, u32, Decimal)> = report
            .top_customers
            .iter()
            .map(|r| {
                (
                    r.account_number.as_str(),
                    r.sale_count,
                    r.total_sales.amount(),
                )
            })
            .collect();
        assert_eq!(
            top,
            [
                ("CUST-2", 1, dec("200.0000")),
                ("CUST-1", 2, dec("150.0000")),
                ("CUST-3", 1, dec("10.0000")),
            ]
        );

        // Lapsed (12 months before Dec 31 2026): NEVER first
        // (flagged), then STALE with its last purchase date.
        let lapsed: Vec<&str> = report
            .lapsed_customers
            .iter()
            .map(|r| r.account_number.as_str())
            .collect();
        assert_eq!(lapsed, ["NEVER", "STALE"]);
        assert!(report.lapsed_customers[0].never_purchased);
        assert_eq!(report.lapsed_customers[0].last_purchase_date, None);
        assert_eq!(report.lapsed_customers[0].days_since_last_purchase, None);
        assert!(!report.lapsed_customers[1].never_purchased);
        assert_eq!(
            report.lapsed_customers[1].last_purchase_date,
            Some(date(2025, 11, 15))
        );
        assert_eq!(
            report.lapsed_customers[1].days_since_last_purchase,
            Some((to - date(2025, 11, 15)).num_days())
        );

        // A 24-month window un-lapses STALE; NEVER stays.
        let wider = sales_reports(&pool, org_id, store_id, from, to, 24, Currency::Usd)
            .await
            .unwrap();
        let wider_lapsed: Vec<&str> = wider
            .lapsed_customers
            .iter()
            .map(|r| r.account_number.as_str())
            .collect();
        assert_eq!(wider_lapsed, ["NEVER"]);

        let csv = render_sales_reports_csv(&report);
        assert!(csv.starts_with("section,salesperson_id,"));
        assert!(csv.contains("by_rep,"));
        assert!(csv.contains("Rita Rep"));
        assert!(csv.contains("top_customers,"));
        assert!(csv.contains("lapsed_customers,"));
        assert!(csv.contains("NEVER"));
        assert!(report.render_text().contains("Unassigned"));
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["by_hour"].as_array().unwrap().len(), 24);
        assert_eq!(json["months"], 12);
    }

    #[tokio::test]
    async fn sales_reports_empty_db_is_empty_not_null() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        let store_id = Uuid::from_u128(0x1000);
        seed_org_store(&pool, org_id, store_id).await;
        let report = sales_reports(
            &pool,
            org_id,
            store_id,
            date(2026, 12, 1),
            date(2026, 12, 31),
            12,
            Currency::Usd,
        )
        .await
        .unwrap();
        assert!(report.by_rep.is_empty());
        assert_eq!(report.by_hour.len(), 24);
        assert!(report.by_hour.iter().all(|r| r.sale_count == 0));
        assert!(report.top_customers.is_empty());
        assert!(report.lapsed_customers.is_empty());
        assert!(report.render_text().contains("(none)"));

        // Reversed range / zero months are refused.
        assert!(matches!(
            sales_reports(
                &pool,
                org_id,
                store_id,
                date(2026, 12, 31),
                date(2026, 12, 1),
                12,
                Currency::Usd
            )
            .await,
            Err(ReportError::InvalidInput(_))
        ));
        assert!(matches!(
            sales_reports(
                &pool,
                org_id,
                store_id,
                date(2026, 12, 1),
                date(2026, 12, 31),
                0,
                Currency::Usd
            )
            .await,
            Err(ReportError::InvalidInput(_))
        ));
    }
}
