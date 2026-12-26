//! Same-store sales + new accounts (Wave 8 #29; legacy
//! `FrmReportingSameStoreSales`,
//! `FrmReportingNewAccountsOpened`,
//! `FrmReportingNewAccountsPrior12Months`).
//!
//! **Same-store sales** — for `[from, to]` (UTC calendar
//! days, inclusive) each store's net sales against the same
//! period twelve months earlier (`[from - 12mo, to - 12mo]`).
//! Basis, stated plainly: completed `sale` + `return`
//! documents, subtotal (merchandise before tax/fees),
//! returns netted at their stored negative subtotal — the
//! KPI report's net-sales basis. A store is *comparable*
//! only when it had at least one completed sale/return in
//! the prior period (the schema has no store-opened date,
//! so prior activity is the honest proxy, labelled as
//! such). A store with no prior-period activity reports
//! `prior_net_sales: None` — rendered `N/A`, never an
//! invented zero baseline — and no change or percent. A
//! prior period that nets to exactly zero keeps its real
//! zero and a change amount, but the percent is `None`
//! (never divide-by-zero). The same-store totals sum the
//! comparable stores only; `current_total_all_stores`
//! covers every store in scope so the two are never
//! confused.
//!
//! **New accounts** — `customers` carries no `created_at`
//! and a customer's UUIDv7 mint time is not an opened date
//! (the legacy migrator mints fresh ids at import), so the
//! opened date is the earliest `customer_create` audit row
//! (`rp_db::customer_opened_dates`). Accounts with no such
//! row (imported / synced / pre-audit) are counted in
//! `unknown_opened_count` and listed nowhere — never
//! assigned an invented date. Sections: opened in
//! `[from, to]`, opened in the trailing twelve months
//! ending at `to` (`(to - 12mo, to]`), and that trailing
//! year by calendar month (all twelve buckets, zeros
//! included).
//!
//! All money is [`rp_domain::Money`] and the change percent
//! is an exact [`Decimal`] — never floats.

use chrono::{Datelike, Months, NaiveDate};
use rp_domain::{Currency, Money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ReportError;
use crate::standard::csv_field;

/// One store's current vs prior-year net sales.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SameStoreRow {
    pub store_id: Uuid,
    pub store_code: String,
    pub store_name: String,
    /// Had completed sale/return activity in the prior
    /// period — the same-store comparison applies.
    pub comparable: bool,
    pub current_net_sales: Money,
    pub current_sale_count: u32,
    pub current_return_count: u32,
    /// `None` = no prior-period activity (`N/A`); a real
    /// zero-net prior period is `Some(0)`.
    pub prior_net_sales: Option<Money>,
    pub prior_sale_count: u32,
    pub prior_return_count: u32,
    /// Current − prior; `None` when prior is `N/A`.
    pub change: Option<Money>,
    /// Change as a percent of prior, exact decimal;
    /// `None` when prior is `N/A` or zero.
    pub change_pct: Option<Decimal>,
}

/// One newly opened account (opened date from the
/// `customer_create` audit row).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewAccountRow {
    pub customer_id: Uuid,
    pub account_number: String,
    /// Company name, else first + last, else account number.
    pub customer_name: String,
    pub email: Option<String>,
    pub opened_on: NaiveDate,
}

/// New accounts opened in one calendar month of the
/// trailing twelve months.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewAccountsMonthRow {
    /// `YYYY-MM`.
    pub month: String,
    pub opened_count: u32,
}

/// Same-store sales + new accounts for `[from, to]`.
/// `store_id: None` is every store in the org (the
/// new-accounts sections are always org-wide — accounts
/// belong to the org, not a store).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SameStoreReport {
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub prior_from: NaiveDate,
    pub prior_to: NaiveDate,
    pub rows: Vec<SameStoreRow>,
    pub store_count: usize,
    pub comparable_store_count: usize,
    /// Current net sales, every store in scope.
    pub current_total_all_stores: Money,
    /// Current net sales, comparable stores only.
    pub same_store_current: Money,
    /// Prior net sales, comparable stores only; `None`
    /// when no store is comparable (`N/A`).
    pub same_store_prior: Option<Money>,
    pub same_store_change: Option<Money>,
    pub same_store_change_pct: Option<Decimal>,
    /// Accounts opened in `[from, to]`, oldest first.
    pub new_accounts: Vec<NewAccountRow>,
    /// Accounts opened in `(to - 12mo, to]`, oldest first.
    pub new_accounts_prior_12_months: Vec<NewAccountRow>,
    /// The trailing twelve months by calendar month.
    pub new_accounts_by_month: Vec<NewAccountsMonthRow>,
    pub total_customers: usize,
    /// Customers with no `customer_create` audit row —
    /// opened date unknown, never invented.
    pub unknown_opened_count: usize,
}

impl SameStoreReport {
    /// Plain-text rendering (`N/A` where prior data is
    /// missing).
    pub fn render_text(&self) -> String {
        fn money(m: Option<Money>) -> String {
            match m {
                Some(m) => m.amount().to_string(),
                None => "N/A".to_string(),
            }
        }
        fn pct(p: Option<Decimal>) -> String {
            match p {
                Some(p) => format!("{p}%"),
                None => "N/A".to_string(),
            }
        }
        let mut out = format!(
            "Same-store sales — {} to {} vs {} to {}\n",
            self.from, self.to, self.prior_from, self.prior_to
        );
        for row in &self.rows {
            out.push_str(&format!(
                "  {} ({}): current {}, prior {}, change {} ({})\n",
                row.store_code,
                row.store_name,
                row.current_net_sales.amount(),
                money(row.prior_net_sales),
                money(row.change),
                pct(row.change_pct),
            ));
        }
        out.push_str(&format!(
            "  Same-store total ({} of {} store(s) comparable): current {}, prior {}, change {} ({})\n",
            self.comparable_store_count,
            self.store_count,
            self.same_store_current.amount(),
            money(self.same_store_prior),
            money(self.same_store_change),
            pct(self.same_store_change_pct),
        ));
        out.push_str(&format!(
            "New accounts: {} opened {} to {}, {} in the prior 12 months, {} of {} customer(s) with unknown opened date\n",
            self.new_accounts.len(),
            self.from,
            self.to,
            self.new_accounts_prior_12_months.len(),
            self.unknown_opened_count,
            self.total_customers,
        ));
        out
    }
}

/// The report as one CSV: a `section` column says which
/// part each row belongs to (`same_store`,
/// `same_store_total`, `new_account`,
/// `new_account_prior_12_months`, `new_accounts_by_month`,
/// `summary`). Missing prior-year figures read `N/A`,
/// never blank-or-zero, so a spreadsheet cannot mistake
/// them for real zeros.
pub fn render_same_store_csv(report: &SameStoreReport) -> String {
    fn money(m: Option<Money>) -> String {
        match m {
            Some(m) => m.amount().to_string(),
            None => "N/A".to_string(),
        }
    }
    fn pct(p: Option<Decimal>) -> String {
        match p {
            Some(p) => p.to_string(),
            None => "N/A".to_string(),
        }
    }
    let mut out = String::from(
        "section,store_code,store_name,comparable,current_net_sales,current_sale_count,current_return_count,prior_net_sales,prior_sale_count,prior_return_count,change,change_pct,customer_id,account_number,customer_name,email,opened_on,month,opened_count\n",
    );
    for row in &report.rows {
        out.push_str(&format!(
            "same_store,{},{},{},{},{},{},{},{},{},{},{},,,,,,,\n",
            csv_field(&row.store_code),
            csv_field(&row.store_name),
            row.comparable,
            row.current_net_sales.amount(),
            row.current_sale_count,
            row.current_return_count,
            money(row.prior_net_sales),
            row.prior_sale_count,
            row.prior_return_count,
            money(row.change),
            pct(row.change_pct),
        ));
    }
    out.push_str(&format!(
        "same_store_total,,,{},{},,,{},,,{},{},,,,,,,\n",
        report.comparable_store_count > 0,
        report.same_store_current.amount(),
        money(report.same_store_prior),
        money(report.same_store_change),
        pct(report.same_store_change_pct),
    ));
    for (section, accounts) in [
        ("new_account", &report.new_accounts),
        (
            "new_account_prior_12_months",
            &report.new_accounts_prior_12_months,
        ),
    ] {
        for account in accounts {
            out.push_str(&format!(
                "{section},,,,,,,,,,,,{},{},{},{},{},,\n",
                account.customer_id,
                csv_field(&account.account_number),
                csv_field(&account.customer_name),
                csv_field(account.email.as_deref().unwrap_or("")),
                account.opened_on,
            ));
        }
    }
    for month in &report.new_accounts_by_month {
        out.push_str(&format!(
            "new_accounts_by_month,,,,,,,,,,,,,,,,,{},{}\n",
            month.month, month.opened_count
        ));
    }
    out.push_str(&format!(
        "summary,,,,{},,,,,,,,,,,,,,,\n",
        report.current_total_all_stores.amount()
    ));
    out
}

fn customer_display_name(customer: &rp_db::models::Customer) -> String {
    if let Some(company) = customer
        .company_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return company.to_string();
    }
    let person = [
        customer.first_name.as_deref(),
        customer.last_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    if person.is_empty() {
        customer.account_number.clone()
    } else {
        person
    }
}

/// Change + percent against a prior figure: no prior
/// (`None`) → both `None`; prior zero → change only,
/// percent `None` (never divide-by-zero).
fn change_against(
    current: Decimal,
    prior: Option<Decimal>,
    currency: Currency,
) -> (Option<Money>, Option<Decimal>) {
    let Some(prior) = prior else {
        return (None, None);
    };
    let change = current - prior;
    let pct = if prior.is_zero() {
        None
    } else {
        Some(
            (change / prior * Decimal::from(100))
                .round_dp(4)
                .normalize(),
        )
    };
    (Some(Money::new(change, currency)), pct)
}

/// Compute the same-store + new-accounts report. A reversed
/// range, or a `store_id` outside the org, is refused —
/// never reported as invented zeros.
pub async fn same_store_report(
    pool: &rp_db::AnyPool,
    org_id: Uuid,
    store_id: Option<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
    currency: Currency,
) -> Result<SameStoreReport, ReportError> {
    if from > to {
        return Err(ReportError::InvalidInput(format!(
            "from {from} is after to {to}"
        )));
    }
    let prior_from = from
        .checked_sub_months(Months::new(12))
        .ok_or_else(|| ReportError::InvalidInput(format!("12 months before {from}")))?;
    let prior_to = to
        .checked_sub_months(Months::new(12))
        .ok_or_else(|| ReportError::InvalidInput(format!("12 months before {to}")))?;

    let mut stores = rp_db::list_stores_for_org(pool, org_id).await?;
    if let Some(wanted) = store_id {
        stores.retain(|s| s.id == wanted);
        if stores.is_empty() {
            return Err(ReportError::InvalidInput(format!(
                "store {wanted} is not in this organization"
            )));
        }
    }

    let mut rows = Vec::with_capacity(stores.len());
    let mut current_total = Decimal::ZERO;
    let mut same_current = Decimal::ZERO;
    let mut same_prior = Decimal::ZERO;
    let mut comparable_store_count = 0usize;
    for store in &stores {
        let (window_from, window_to) =
            crate::standard::utc_date_range(prior_from.min(from), prior_to.max(to));
        let transactions =
            rp_db::list_transactions_for_store_range(pool, store.id, window_from, window_to)
                .await?;
        // (net, sales, returns) per period; prior activity
        // is any completed sale/return in the prior window.
        let mut current = (Decimal::ZERO, 0u32, 0u32);
        let mut prior = (Decimal::ZERO, 0u32, 0u32);
        for tx in transactions.iter().filter(|tx| {
            tx.status == "completed" && (tx.doc_type == "sale" || tx.doc_type == "return")
        }) {
            let day = tx.created_at.date_naive();
            let bucket = if day >= from && day <= to {
                &mut current
            } else if day >= prior_from && day <= prior_to {
                &mut prior
            } else {
                continue;
            };
            bucket.0 += tx.subtotal;
            if tx.doc_type == "sale" {
                bucket.1 += 1;
            } else {
                bucket.2 += 1;
            }
        }
        let comparable = prior.1 + prior.2 > 0;
        let prior_net = comparable.then_some(prior.0);
        let (change, change_pct) = change_against(current.0, prior_net, currency);
        current_total += current.0;
        if comparable {
            comparable_store_count += 1;
            same_current += current.0;
            same_prior += prior.0;
        }
        rows.push(SameStoreRow {
            store_id: store.id,
            store_code: store.code.clone(),
            store_name: store.name.clone(),
            comparable,
            current_net_sales: Money::new(current.0, currency),
            current_sale_count: current.1,
            current_return_count: current.2,
            prior_net_sales: prior_net.map(|net| Money::new(net, currency)),
            prior_sale_count: prior.1,
            prior_return_count: prior.2,
            change,
            change_pct,
        });
    }
    let same_prior_opt = (comparable_store_count > 0).then_some(same_prior);
    let (same_change, same_change_pct) = change_against(same_current, same_prior_opt, currency);

    // --- new accounts ---------------------------------------------------
    let customers = rp_db::list_customers_for_org(pool, org_id).await?;
    let opened_dates = rp_db::customer_opened_dates(pool, org_id).await?;
    let mut dated: Vec<NewAccountRow> = Vec::new();
    let mut unknown_opened_count = 0usize;
    for customer in &customers {
        match opened_dates.get(&customer.id) {
            Some(opened_at) => dated.push(NewAccountRow {
                customer_id: customer.id,
                account_number: customer.account_number.clone(),
                customer_name: customer_display_name(customer),
                email: customer.email.clone(),
                opened_on: opened_at.date_naive(),
            }),
            None => unknown_opened_count += 1,
        }
    }
    dated.sort_by(|a, b| {
        a.opened_on
            .cmp(&b.opened_on)
            .then(a.account_number.cmp(&b.account_number))
    });
    let new_accounts: Vec<NewAccountRow> = dated
        .iter()
        .filter(|a| a.opened_on >= from && a.opened_on <= to)
        .cloned()
        .collect();
    // Trailing twelve months ending at `to`: (to - 12mo, to].
    let new_accounts_prior_12_months: Vec<NewAccountRow> = dated
        .iter()
        .filter(|a| a.opened_on > prior_to && a.opened_on <= to)
        .cloned()
        .collect();
    // Twelve calendar-month buckets ending with `to`'s month.
    let mut new_accounts_by_month = Vec::with_capacity(12);
    for back in (0..12u32).rev() {
        let month_start = NaiveDate::from_ymd_opt(to.year(), to.month(), 1)
            .and_then(|first| first.checked_sub_months(Months::new(back)))
            .ok_or_else(|| ReportError::InvalidInput(format!("month before {to}")))?;
        let opened_count = new_accounts_prior_12_months
            .iter()
            .filter(|a| {
                a.opened_on.year() == month_start.year()
                    && a.opened_on.month() == month_start.month()
            })
            .count() as u32;
        new_accounts_by_month.push(NewAccountsMonthRow {
            month: format!("{:04}-{:02}", month_start.year(), month_start.month()),
            opened_count,
        });
    }

    Ok(SameStoreReport {
        org_id,
        store_id,
        from,
        to,
        prior_from,
        prior_to,
        store_count: rows.len(),
        rows,
        comparable_store_count,
        current_total_all_stores: Money::new(current_total, currency),
        same_store_current: Money::new(same_current, currency),
        same_store_prior: same_prior_opt.map(|net| Money::new(net, currency)),
        same_store_change: same_change,
        same_store_change_pct: same_change_pct,
        new_accounts,
        new_accounts_prior_12_months,
        new_accounts_by_month,
        total_customers: customers.len(),
        unknown_opened_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_pool;
    use chrono::{TimeZone, Utc};
    use rp_db::models::{Customer, Organization, Store, Transaction};
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    async fn seed_org(pool: &rp_db::AnyPool, org_id: Uuid) {
        rp_db::insert_organization(
            pool,
            &Organization {
                id: org_id,
                name: "Test Paint Co".to_string(),
                default_currency: "CAD".to_string(),
                enabled_modules: serde_json::json!({}),
                settings_json: serde_json::json!({}),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
    }

    async fn seed_store(pool: &rp_db::AnyPool, org_id: Uuid, id: u128, code: &str) -> Uuid {
        let store_id = Uuid::from_u128(id);
        rp_db::insert_store(
            pool,
            &Store {
                id: store_id,
                org_id,
                code: code.to_string(),
                name: format!("Store {code}"),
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
        store_id
    }

    #[allow(clippy::too_many_arguments)]
    async fn seed_tx(
        pool: &rp_db::AnyPool,
        org_id: Uuid,
        store_id: Uuid,
        doc: &str,
        doc_type: &str,
        status: &str,
        day: NaiveDate,
        subtotal: &str,
    ) {
        let created = Utc
            .with_ymd_and_hms(day.year(), day.month(), day.day(), 10, 0, 0)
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
                status: status.to_string(),
                customer_id: None,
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

    async fn seed_customer(
        pool: &rp_db::AnyPool,
        org_id: Uuid,
        id: u128,
        account: &str,
        opened: Option<NaiveDate>,
    ) -> Uuid {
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
        if let Some(day) = opened {
            // The audit writer stamps `created_at = now`, so
            // seed the opened row directly at the wanted date.
            let created = Utc
                .with_ymd_and_hms(day.year(), day.month(), day.day(), 9, 0, 0)
                .unwrap();
            sqlx::query(
                "INSERT INTO audit_logs (id, org_id, store_id, actor_user_id, approver_user_id, action, entity_type, entity_id, reason_code, before_json, after_json, created_at) VALUES ($1, $2, NULL, $3, NULL, 'customer_create', 'customer', $4, NULL, NULL, NULL, $5)",
            )
            .bind(Uuid::now_v7().to_string())
            .bind(org_id.to_string())
            .bind(Uuid::from_u128(0x9000).to_string())
            .bind(customer_id.to_string())
            .bind(created.to_rfc3339())
            .execute(pool)
            .await
            .unwrap();
        }
        customer_id
    }

    #[tokio::test]
    async fn same_store_yoy_and_new_accounts() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        seed_org(&pool, org_id).await;
        let main = seed_store(&pool, org_id, 0x1000, "MAIN").await;
        let new_store = seed_store(&pool, org_id, 0x1001, "NEW").await;
        let zero_store = seed_store(&pool, org_id, 0x1002, "ZERO").await;

        // MAIN: prior Dec 2025 net 200 (250 sale − 50 return),
        // current Dec 2026 net 300 → +100, +50%.
        seed_tx(
            &pool,
            org_id,
            main,
            "P1",
            "sale",
            "completed",
            date(2025, 12, 5),
            "250.0000",
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            main,
            "P2",
            "return",
            "completed",
            date(2025, 12, 6),
            "-50.0000",
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            main,
            "C1",
            "sale",
            "completed",
            date(2026, 12, 5),
            "300.0000",
        )
        .await;
        // Voided / quote docs never count.
        seed_tx(
            &pool,
            org_id,
            main,
            "C2",
            "sale",
            "voided",
            date(2026, 12, 6),
            "999.0000",
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            main,
            "C3",
            "quote",
            "completed",
            date(2026, 12, 6),
            "999.0000",
        )
        .await;
        // NEW: current only — prior is N/A, not zero.
        seed_tx(
            &pool,
            org_id,
            new_store,
            "N1",
            "sale",
            "completed",
            date(2026, 12, 5),
            "80.0000",
        )
        .await;
        // ZERO: prior activity netting to exactly zero —
        // real zero prior, change shown, percent N/A.
        seed_tx(
            &pool,
            org_id,
            zero_store,
            "Z1",
            "sale",
            "completed",
            date(2025, 12, 5),
            "40.0000",
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            zero_store,
            "Z2",
            "return",
            "completed",
            date(2025, 12, 6),
            "-40.0000",
        )
        .await;
        seed_tx(
            &pool,
            org_id,
            zero_store,
            "Z3",
            "sale",
            "completed",
            date(2026, 12, 5),
            "10.0000",
        )
        .await;

        // Accounts: one opened in period, one in the trailing
        // 12 months (Mar 2026), one older, one unknown.
        seed_customer(&pool, org_id, 0x4000, "CUST-1", Some(date(2026, 12, 2))).await;
        seed_customer(&pool, org_id, 0x4001, "CUST-2", Some(date(2026, 3, 15))).await;
        seed_customer(&pool, org_id, 0x4002, "CUST-3", Some(date(2024, 6, 1))).await;
        seed_customer(&pool, org_id, 0x4003, "LEGACY", None).await;

        let report = same_store_report(
            &pool,
            org_id,
            None,
            date(2026, 12, 1),
            date(2026, 12, 31),
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(report.prior_from, date(2025, 12, 1));
        assert_eq!(report.prior_to, date(2025, 12, 31));
        assert_eq!(report.store_count, 3);
        assert_eq!(report.comparable_store_count, 2);
        let row = |code: &str| report.rows.iter().find(|r| r.store_code == code).unwrap();
        let main_row = row("MAIN");
        assert!(main_row.comparable);
        assert_eq!(main_row.current_net_sales.amount(), dec("300.0000"));
        assert_eq!(main_row.prior_net_sales.unwrap().amount(), dec("200.0000"));
        assert_eq!(main_row.change.unwrap().amount(), dec("100.0000"));
        assert_eq!(main_row.change_pct, Some(dec("50")));
        assert_eq!(main_row.prior_return_count, 1);
        let new_row = row("NEW");
        assert!(!new_row.comparable);
        assert_eq!(new_row.prior_net_sales, None);
        assert_eq!(new_row.change, None);
        assert_eq!(new_row.change_pct, None);
        let zero_row = row("ZERO");
        assert!(zero_row.comparable);
        assert_eq!(zero_row.prior_net_sales.unwrap().amount(), Decimal::ZERO);
        assert_eq!(zero_row.change.unwrap().amount(), dec("10.0000"));
        assert_eq!(zero_row.change_pct, None);
        // Totals: all stores current 390; same-store 310 vs 200.
        assert_eq!(report.current_total_all_stores.amount(), dec("390.0000"));
        assert_eq!(report.same_store_current.amount(), dec("310.0000"));
        assert_eq!(report.same_store_prior.unwrap().amount(), dec("200.0000"));
        assert_eq!(report.same_store_change_pct, Some(dec("55")));

        // New accounts.
        let opened: Vec<&str> = report
            .new_accounts
            .iter()
            .map(|a| a.account_number.as_str())
            .collect();
        assert_eq!(opened, ["CUST-1"]);
        let trailing: Vec<&str> = report
            .new_accounts_prior_12_months
            .iter()
            .map(|a| a.account_number.as_str())
            .collect();
        assert_eq!(trailing, ["CUST-2", "CUST-1"]);
        assert_eq!(report.new_accounts_by_month.len(), 12);
        assert_eq!(report.new_accounts_by_month[0].month, "2026-01");
        assert_eq!(report.new_accounts_by_month[11].month, "2026-12");
        assert_eq!(report.new_accounts_by_month[2].opened_count, 1);
        assert_eq!(report.new_accounts_by_month[11].opened_count, 1);
        assert_eq!(report.total_customers, 4);
        assert_eq!(report.unknown_opened_count, 1);

        // CSV: N/A for the missing prior year, sections present.
        let csv = render_same_store_csv(&report);
        assert!(
            csv.contains("same_store,NEW,Store NEW,false,80.0000,1,0,N/A,0,0,N/A,N/A"),
            "{csv}"
        );
        assert!(csv.contains("same_store_total"));
        assert!(csv.contains("new_account_prior_12_months"));
        assert!(report.render_text().contains("N/A"));
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["rows"][1]["prior_net_sales"], serde_json::Value::Null);

        // Single-store scope + refusals.
        let scoped = same_store_report(
            &pool,
            org_id,
            Some(main),
            date(2026, 12, 1),
            date(2026, 12, 31),
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(scoped.rows.len(), 1);
        assert!(matches!(
            same_store_report(
                &pool,
                org_id,
                Some(Uuid::now_v7()),
                date(2026, 12, 1),
                date(2026, 12, 31),
                Currency::Cad
            )
            .await,
            Err(ReportError::InvalidInput(_))
        ));
        assert!(matches!(
            same_store_report(
                &pool,
                org_id,
                None,
                date(2026, 12, 31),
                date(2026, 12, 1),
                Currency::Cad
            )
            .await,
            Err(ReportError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn same_store_without_prior_year_is_na_not_zero() {
        let pool = test_pool().await;
        let org_id = Uuid::from_u128(0x2000);
        seed_org(&pool, org_id).await;
        let main = seed_store(&pool, org_id, 0x1000, "MAIN").await;
        seed_tx(
            &pool,
            org_id,
            main,
            "C1",
            "sale",
            "completed",
            date(2026, 12, 5),
            "100.0000",
        )
        .await;
        let report = same_store_report(
            &pool,
            org_id,
            None,
            date(2026, 12, 1),
            date(2026, 12, 31),
            Currency::Cad,
        )
        .await
        .unwrap();
        assert_eq!(report.comparable_store_count, 0);
        assert_eq!(report.same_store_prior, None);
        assert_eq!(report.same_store_change, None);
        assert_eq!(report.same_store_change_pct, None);
        assert_eq!(report.current_total_all_stores.amount(), dec("100.0000"));
        assert!(report.new_accounts.is_empty());
        assert_eq!(report.new_accounts_by_month.len(), 12);
        assert!(
            report
                .new_accounts_by_month
                .iter()
                .all(|m| m.opened_count == 0)
        );
    }
}
