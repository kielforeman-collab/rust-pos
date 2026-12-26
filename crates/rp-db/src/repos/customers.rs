use sqlx::AnyPool;
use sqlx::any::AnyRow;
use uuid::Uuid;

use super::{
    dec_col, dec_str, not_found, opt_date_col, opt_date_str, opt_dec_col, opt_dec_str, opt_dt_col,
    opt_dt_str, opt_i32_col, opt_text_col, opt_uuid_col, opt_uuid_str, text_col, uuid_col,
    uuid_str,
};
use crate::codec::bool_col;
use crate::error::DbError;
use crate::models::Customer;

pub(crate) fn customer_from_row(row: &AnyRow) -> Result<Customer, DbError> {
    Ok(Customer {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        account_number: text_col(row, "account_number")?,
        customer_type: text_col(row, "customer_type")?,
        company_name: opt_text_col(row, "company_name")?,
        first_name: opt_text_col(row, "first_name")?,
        last_name: opt_text_col(row, "last_name")?,
        email: opt_text_col(row, "email")?,
        phone: opt_text_col(row, "phone")?,
        price_level_id: opt_uuid_col(row, "price_level_id")?,
        salesperson_id: opt_uuid_col(row, "salesperson_id")?,
        tax_exempt_cert: opt_text_col(row, "tax_exempt_cert")?,
        tax_exempt_expires: opt_date_col(row, "tax_exempt_expires")?,
        charge_enabled: bool_col(row, "charge_enabled")?,
        credit_limit: dec_col(row, "credit_limit")?,
        payment_terms: text_col(row, "payment_terms")?,
        terms_days: opt_i32_col(row, "terms_days")?,
        finance_rate_pct_monthly: opt_dec_col(row, "finance_rate_pct_monthly")?,
        credit_hold: bool_col(row, "credit_hold")?,
        require_po_number: bool_col(row, "require_po_number")?,
        require_job_name: bool_col(row, "require_job_name")?,
        portal_enabled: bool_col(row, "portal_enabled")?,
        address_line1: opt_text_col(row, "address_line1")?,
        address_line2: opt_text_col(row, "address_line2")?,
        city: opt_text_col(row, "city")?,
        province: opt_text_col(row, "province")?,
        postal_code: opt_text_col(row, "postal_code")?,
        notes: opt_text_col(row, "notes")?,
        ship_to_name: opt_text_col(row, "ship_to_name")?,
        ship_to_address_line1: opt_text_col(row, "ship_to_address_line1")?,
        ship_to_address_line2: opt_text_col(row, "ship_to_address_line2")?,
        ship_to_city: opt_text_col(row, "ship_to_city")?,
        ship_to_province: opt_text_col(row, "ship_to_province")?,
        ship_to_postal_code: opt_text_col(row, "ship_to_postal_code")?,
        ship_to_phone: opt_text_col(row, "ship_to_phone")?,
        ship_to_instructions: opt_text_col(row, "ship_to_instructions")?,
        tax_exempt_group_id: opt_uuid_col(row, "tax_exempt_group_id")?,
        merged_into: opt_uuid_col(row, "merged_into")?,
        merged_at: opt_dt_col(row, "merged_at")?,
    })
}

// --- customers --------------------------------------------------------------

pub async fn insert_customer(pool: &AnyPool, customer: &Customer) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO customers (id, org_id, account_number, customer_type, company_name, first_name, last_name, email, phone, price_level_id, salesperson_id, tax_exempt_cert, tax_exempt_expires, charge_enabled, credit_limit, payment_terms, terms_days, finance_rate_pct_monthly, credit_hold, require_po_number, require_job_name, portal_enabled, address_line1, address_line2, city, province, postal_code, notes, ship_to_name, ship_to_address_line1, ship_to_address_line2, ship_to_city, ship_to_province, ship_to_postal_code, ship_to_phone, ship_to_instructions, tax_exempt_group_id, merged_into, merged_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30, $31, $32, $33, $34, $35, $36, $37, $38, $39)",
    )
    .bind(uuid_str(customer.id))
    .bind(uuid_str(customer.org_id))
    .bind(&customer.account_number)
    .bind(&customer.customer_type)
    .bind(&customer.company_name)
    .bind(&customer.first_name)
    .bind(&customer.last_name)
    .bind(&customer.email)
    .bind(&customer.phone)
    .bind(opt_uuid_str(customer.price_level_id))
    .bind(opt_uuid_str(customer.salesperson_id))
    .bind(&customer.tax_exempt_cert)
    .bind(opt_date_str(customer.tax_exempt_expires))
    .bind(customer.charge_enabled)
    .bind(dec_str(customer.credit_limit))
    .bind(&customer.payment_terms)
    .bind(customer.terms_days)
    .bind(opt_dec_str(customer.finance_rate_pct_monthly))
    .bind(customer.credit_hold)
    .bind(customer.require_po_number)
    .bind(customer.require_job_name)
    .bind(customer.portal_enabled)
    .bind(&customer.address_line1)
    .bind(&customer.address_line2)
    .bind(&customer.city)
    .bind(&customer.province)
    .bind(&customer.postal_code)
    .bind(&customer.notes)
    .bind(&customer.ship_to_name)
    .bind(&customer.ship_to_address_line1)
    .bind(&customer.ship_to_address_line2)
    .bind(&customer.ship_to_city)
    .bind(&customer.ship_to_province)
    .bind(&customer.ship_to_postal_code)
    .bind(&customer.ship_to_phone)
    .bind(&customer.ship_to_instructions)
    .bind(opt_uuid_str(customer.tax_exempt_group_id))
    .bind(opt_uuid_str(customer.merged_into))
    .bind(opt_dt_str(customer.merged_at))
    .execute(pool)
    .await?;
    Ok(())
}

/// Replace every editable field of a customer (the counter's
/// "Edit customer" form, `POST /pos/customers/{id}`). `id` and
/// `org_id` are the key and never change. Deliberately does NOT
/// touch `ship_to_*`, `tax_exempt_group_id` or
/// `merged_into`/`merged_at`: ship-to and group membership have
/// their own setters (absent-in-request must not clear them),
/// and an edit must never un-merge a merged-away customer.
/// Returns [`DbError::NotFound`] when no row matched.
pub async fn update_customer(pool: &AnyPool, customer: &Customer) -> Result<(), DbError> {
    let result = sqlx::query(
        "UPDATE customers SET account_number = $1, customer_type = $2, company_name = $3, first_name = $4, last_name = $5, email = $6, phone = $7, price_level_id = $8, salesperson_id = $9, tax_exempt_cert = $10, tax_exempt_expires = $11, charge_enabled = $12, credit_limit = $13, payment_terms = $14, terms_days = $15, finance_rate_pct_monthly = $16, credit_hold = $17, require_po_number = $18, require_job_name = $19, portal_enabled = $20, address_line1 = $21, address_line2 = $22, city = $23, province = $24, postal_code = $25, notes = $26 WHERE id = $27 AND org_id = $28",
    )
    .bind(&customer.account_number)
    .bind(&customer.customer_type)
    .bind(&customer.company_name)
    .bind(&customer.first_name)
    .bind(&customer.last_name)
    .bind(&customer.email)
    .bind(&customer.phone)
    .bind(opt_uuid_str(customer.price_level_id))
    .bind(opt_uuid_str(customer.salesperson_id))
    .bind(&customer.tax_exempt_cert)
    .bind(opt_date_str(customer.tax_exempt_expires))
    .bind(customer.charge_enabled)
    .bind(dec_str(customer.credit_limit))
    .bind(&customer.payment_terms)
    .bind(customer.terms_days)
    .bind(opt_dec_str(customer.finance_rate_pct_monthly))
    .bind(customer.credit_hold)
    .bind(customer.require_po_number)
    .bind(customer.require_job_name)
    .bind(customer.portal_enabled)
    .bind(&customer.address_line1)
    .bind(&customer.address_line2)
    .bind(&customer.city)
    .bind(&customer.province)
    .bind(&customer.postal_code)
    .bind(&customer.notes)
    .bind(uuid_str(customer.id))
    .bind(uuid_str(customer.org_id))
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(DbError::NotFound(format!("customer {}", customer.id)));
    }
    Ok(())
}

pub async fn get_customer_by_account(
    pool: &AnyPool,
    org_id: Uuid,
    account_number: &str,
) -> Result<Customer, DbError> {
    let row = sqlx::query("SELECT * FROM customers WHERE org_id = $1 AND account_number = $2")
        .bind(uuid_str(org_id))
        .bind(account_number)
        .fetch_one(pool)
        .await
        .map_err(not_found(&format!("customer {account_number}")))?;
    customer_from_row(&row)
}

pub async fn list_customers_for_org(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<Vec<Customer>, DbError> {
    let rows = sqlx::query("SELECT * FROM customers WHERE org_id = $1 ORDER BY account_number ASC")
        .bind(uuid_str(org_id))
        .fetch_all(pool)
        .await?;
    rows.iter().map(customer_from_row).collect()
}

/// Replace a customer's price level (the counter's price-level
/// picker, `POST /pos/customers/{id}/price-level`). `None` clears
/// it back to list pricing.
pub async fn update_customer_price_level(
    pool: &AnyPool,
    id: Uuid,
    price_level_id: Option<Uuid>,
) -> Result<(), DbError> {
    sqlx::query("UPDATE customers SET price_level_id = $1 WHERE id = $2")
        .bind(opt_uuid_str(price_level_id))
        .bind(uuid_str(id))
        .execute(pool)
        .await?;
    Ok(())
}
