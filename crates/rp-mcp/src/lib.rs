//! Read-only MCP server for Rust POS.
//!
//! Transport: stdio JSON-RPC 2.0 (newline-delimited), MCP
//! `initialize` / `tools/list` / `tools/call`. No network listener
//! exists in this crate — the host process spawns `rp-mcp` as a
//! child and talks over its stdin/stdout (design: ColorX↔POS
//! integration, Dec 24 2026; WebSocket deferred to Phase 5).
//!
//! Auth: a store service token (`rss_…`) holding the `mcp:read`
//! scope, presented via `--token` / `RP_MCP_TOKEN` at startup and
//! validated against the database before any tool runs. Every query
//! is scoped to the token's org + store. There are no write tools:
//! checkout, payment, refunds, price changes and dispense stay in
//! the GUI with a human. Money crosses the wire as decimal strings.

use std::str::FromStr;

use std::collections::HashMap;

use chrono::{NaiveDate, Utc};
use rp_db_core::AnyPool;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

/// Authenticated MCP session: the token's org/store bound every query.
#[derive(Debug, Clone)]
pub struct McpServer {
    pool: AnyPool,
    org_id: Uuid,
    store_id: Uuid,
}

impl McpServer {
    /// Validate `raw_token` against the DB and require `mcp:read`.
    pub async fn authenticate(pool: AnyPool, raw_token: &str) -> Result<Self, String> {
        let token = rp_db_core::validate_service_token(&pool, raw_token)
            .await
            .map_err(|_| "invalid service token".to_string())?;
        if !token.has_scope(rp_auth::SCOPE_MCP_READ) {
            return Err(format!(
                "service token lacks {} scope",
                rp_auth::SCOPE_MCP_READ
            ));
        }
        Ok(Self {
            pool,
            org_id: token.org_id,
            store_id: token.store_id,
        })
    }

    /// Test/embedding constructor with an already-validated identity.
    pub fn with_identity(pool: AnyPool, org_id: Uuid, store_id: Uuid) -> Self {
        Self {
            pool,
            org_id,
            store_id,
        }
    }

    /// Handle one JSON-RPC request. `None` = notification, no reply.
    pub async fn handle(&self, req: &Value) -> Option<Value> {
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "rust-pos", "version": env!("CARGO_PKG_VERSION") },
            })),
            "notifications/initialized" | "notifications/cancelled" => return None,
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tool_definitions() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.call_tool(name, &args).await {
                    Ok(value) => Ok(json!({
                        "content": [{ "type": "text", "text": value.to_string() }],
                        "structuredContent": value,
                        "isError": false,
                    })),
                    Err(err) => Ok(json!({
                        "content": [{ "type": "text", "text": err }],
                        "isError": true,
                    })),
                }
            }
            other => Err((-32601, format!("method not found: {other}"))),
        };
        let id = id?;
        Some(match result {
            Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }),
            Err((code, message)) => {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
            }
        })
    }

    pub async fn call_tool(&self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "search_products" => self.search_products(args).await,
            "get_product" => self.get_product(args).await,
            "search_customers" => self.search_customers(args).await,
            "get_customer_colour_history" => self.colour_history(args).await,
            "list_tint_formulas" => self.list_tint_formulas(args).await,
            "sales_summary" => self.sales_summary(args).await,
            "low_stock" => self.low_stock(args).await,
            "open_holds_quotes" => self.open_holds_quotes().await,
            other => Err(format!("unknown tool: {other}")),
        }
    }

    async fn search_products(&self, args: &Value) -> Result<Value, String> {
        let q = str_arg(args, "query").unwrap_or_default();
        let limit = limit_arg(args, 25);
        let pattern = format!("%{}%", q.to_lowercase());
        let rows = sqlx::query(
            "SELECT id, sku, name, list_price, base_uom, upc, category, is_active \
             FROM products WHERE org_id = $1 AND merged_into IS NULL \
             AND (LOWER(sku) LIKE $2 OR LOWER(name) LIKE $2 \
                  OR LOWER(COALESCE(upc,'')) LIKE $2) \
             ORDER BY sku ASC LIMIT $3",
        )
        .bind(self.org_id.to_string())
        .bind(pattern)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        let ids: Vec<String> = rows.iter().map(|row| text(row, "id")).collect();
        let on_hand = self.on_hand_map(&ids).await?;
        let out: Vec<Value> = rows
            .iter()
            .map(|row| {
                product_json(
                    row,
                    on_hand.get(&text(row, "id")).copied().unwrap_or_default(),
                )
            })
            .collect();
        Ok(json!({ "products": out }))
    }

    async fn get_product(&self, args: &Value) -> Result<Value, String> {
        let key = str_arg(args, "sku_or_id").ok_or("sku_or_id is required")?;
        let row = sqlx::query(
            "SELECT id, sku, name, list_price, standard_cost, base_uom, upc, \
                    category, sheen, paint_base_code, container_volume_ml, is_active \
             FROM products WHERE org_id = $1 AND (sku = $2 OR id = $2 OR upc = $2) LIMIT 1",
        )
        .bind(self.org_id.to_string())
        .bind(&key)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_err)?
        .ok_or_else(|| format!("product not found: {key}"))?;
        let on_hand = self.on_hand_map(&[text(&row, "id")]).await?;
        let mut value = product_json(
            &row,
            on_hand.get(&text(&row, "id")).copied().unwrap_or_default(),
        );
        value["standard_cost"] = json!(text(&row, "standard_cost"));
        value["sheen"] = opt_text(&row, "sheen");
        value["paint_base_code"] = opt_text(&row, "paint_base_code");
        value["container_volume_ml"] = row
            .try_get::<Option<i32>, _>("container_volume_ml")
            .ok()
            .flatten()
            .map_or(Value::Null, |v| json!(v));
        Ok(value)
    }

    async fn search_customers(&self, args: &Value) -> Result<Value, String> {
        let q = str_arg(args, "query").unwrap_or_default();
        let pattern = format!("%{}%", q.to_lowercase());
        let rows = sqlx::query(
            "SELECT id, account_number, company_name, first_name, last_name, \
                    email, phone, credit_hold, charge_enabled \
             FROM customers WHERE org_id = $1 AND merged_into IS NULL \
             AND (LOWER(account_number) LIKE $2 \
                  OR LOWER(COALESCE(company_name,'')) LIKE $2 \
                  OR LOWER(COALESCE(first_name,'')) LIKE $2 \
                  OR LOWER(COALESCE(last_name,'')) LIKE $2 \
                  OR LOWER(COALESCE(email,'')) LIKE $2) \
             ORDER BY account_number ASC LIMIT $3",
        )
        .bind(self.org_id.to_string())
        .bind(pattern)
        .bind(limit_arg(args, 25))
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        let customers: Vec<Value> = rows
            .iter()
            .map(|row| {
                json!({
                    "id": text(row, "id"),
                    "account_number": text(row, "account_number"),
                    "company_name": opt_text(row, "company_name"),
                    "first_name": opt_text(row, "first_name"),
                    "last_name": opt_text(row, "last_name"),
                    "email": opt_text(row, "email"),
                    "phone": opt_text(row, "phone"),
                    "credit_hold": int(row, "credit_hold") != 0,
                    "charge_enabled": int(row, "charge_enabled") != 0,
                })
            })
            .collect();
        Ok(json!({ "customers": customers }))
    }

    async fn colour_history(&self, args: &Value) -> Result<Value, String> {
        let customer_id = str_arg(args, "customer_id").ok_or("customer_id is required")?;
        let rows = sqlx::query(
            "SELECT * FROM tint_formulas WHERE org_id = $1 AND customer_id = $2 \
             ORDER BY dispensed_at DESC LIMIT $3",
        )
        .bind(self.org_id.to_string())
        .bind(&customer_id)
        .bind(limit_arg(args, 50))
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(json!({ "formulas": rows.iter().map(formula_json).collect::<Vec<_>>() }))
    }

    async fn list_tint_formulas(&self, args: &Value) -> Result<Value, String> {
        let colour = str_arg(args, "colour_code").unwrap_or_default();
        let pattern = format!("%{}%", colour.to_lowercase());
        let rows = sqlx::query(
            "SELECT * FROM tint_formulas WHERE org_id = $1 AND store_id = $2 \
             AND LOWER(color_code_snapshot) LIKE $3 \
             ORDER BY dispensed_at DESC LIMIT $4",
        )
        .bind(self.org_id.to_string())
        .bind(self.store_id.to_string())
        .bind(pattern)
        .bind(limit_arg(args, 50))
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(json!({ "formulas": rows.iter().map(formula_json).collect::<Vec<_>>() }))
    }

    async fn sales_summary(&self, args: &Value) -> Result<Value, String> {
        let date =
            str_arg(args, "date").unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());
        let day = NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| format!("date must be YYYY-MM-DD: {date}"))?;
        // Index-friendly [day, next day) range on the stored
        // RFC 3339 text instead of substr(...) = $3, which
        // forced a full scan (audit P4). The completed_at /
        // created_at split keeps the COALESCE semantics:
        // completed rows bucket by completion, the rest by
        // creation.
        let from = format!("{day}T00:00:00");
        let to = format!("{}T00:00:00", day.succ_opt().ok_or("date out of range")?);
        let rows = sqlx::query(
            "SELECT doc_type, grand_total, tax_total FROM transactions \
             WHERE org_id = $1 AND store_id = $2 AND status = 'completed' \
             AND ((completed_at >= $3 AND completed_at < $4) \
                  OR (completed_at IS NULL AND created_at >= $3 AND created_at < $4))",
        )
        .bind(self.org_id.to_string())
        .bind(self.store_id.to_string())
        .bind(&from)
        .bind(&to)
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        let (mut sales, mut returns, mut tax) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
        let (mut sale_count, mut return_count) = (0i64, 0i64);
        for row in &rows {
            let total = dec(&text(row, "grand_total"));
            match text(row, "doc_type").as_str() {
                "sale" => {
                    sales += total;
                    tax += dec(&text(row, "tax_total"));
                    sale_count += 1;
                }
                "return" => {
                    returns += total;
                    return_count += 1;
                }
                _ => {}
            }
        }
        Ok(json!({
            "date": date,
            "sale_count": sale_count,
            "return_count": return_count,
            "gross_sales": sales.to_string(),
            "returns_total": returns.to_string(),
            "net_sales": (sales - returns).to_string(),
            "tax_total": tax.to_string(),
        }))
    }

    async fn low_stock(&self, args: &Value) -> Result<Value, String> {
        let rows = sqlx::query(
            "SELECT r.product_id, r.min_qty, r.reorder_qty, p.sku, p.name \
             FROM reorder_points r JOIN products p ON p.id = r.product_id \
             WHERE r.store_id = $1 AND p.org_id = $2 ORDER BY p.sku ASC",
        )
        .bind(self.store_id.to_string())
        .bind(self.org_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        let ids: Vec<String> = rows.iter().map(|row| text(row, "product_id")).collect();
        let on_hand_by_product = self.on_hand_map(&ids).await?;
        let mut out = Vec::new();
        for row in &rows {
            let on_hand = on_hand_by_product
                .get(&text(row, "product_id"))
                .copied()
                .unwrap_or_default();
            let min_qty = dec(&text(row, "min_qty"));
            if on_hand <= min_qty {
                out.push(json!({
                    "product_id": text(row, "product_id"),
                    "sku": text(row, "sku"),
                    "name": text(row, "name"),
                    "on_hand": on_hand.to_string(),
                    "min_qty": min_qty.to_string(),
                    "reorder_qty": text(row, "reorder_qty"),
                }));
            }
            if out.len() >= limit_arg(args, 100) as usize {
                break;
            }
        }
        Ok(json!({ "low_stock": out }))
    }

    async fn open_holds_quotes(&self) -> Result<Value, String> {
        let holds = sqlx::query(
            "SELECT id, cashier_id, created_at FROM pos_holds \
             WHERE store_id = $1 ORDER BY created_at ASC",
        )
        .bind(self.store_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        let quotes = sqlx::query(
            "SELECT id, doc_number, customer_id, grand_total, created_at \
             FROM transactions WHERE org_id = $1 AND store_id = $2 \
             AND doc_type = 'quote' AND status = 'open' ORDER BY created_at ASC",
        )
        .bind(self.org_id.to_string())
        .bind(self.store_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(json!({
            "holds": holds.iter().map(|r| json!({
                "id": text(r, "id"),
                "cashier_id": opt_text(r, "cashier_id"),
                "created_at": text(r, "created_at"),
            })).collect::<Vec<_>>(),
            "quotes": quotes.iter().map(|r| json!({
                "id": text(r, "id"),
                "doc_number": text(r, "doc_number"),
                "customer_id": opt_text(r, "customer_id"),
                "grand_total": text(r, "grand_total"),
                "created_at": text(r, "created_at"),
            })).collect::<Vec<_>>(),
        }))
    }

    /// On-hand for a batch of products in one ledger query
    /// per 500 ids, summed exactly in Rust (decimals are
    /// TEXT) — instead of one full per-product ledger scan
    /// per product (audit P4 N+1). Products with no ledger
    /// rows are absent; callers read them as zero.
    async fn on_hand_map(
        &self,
        product_ids: &[String],
    ) -> Result<HashMap<String, Decimal>, String> {
        let mut on_hand: HashMap<String, Decimal> = HashMap::new();
        for chunk in product_ids.chunks(500) {
            if chunk.is_empty() {
                continue;
            }
            let placeholders: Vec<String> =
                (0..chunk.len()).map(|i| format!("${}", i + 2)).collect();
            let sql = format!(
                "SELECT product_id, delta_on_hand FROM inventory_ledger \
                 WHERE store_id = $1 AND product_id IN ({})",
                placeholders.join(", ")
            );
            let mut query = sqlx::query(&sql).bind(self.store_id.to_string());
            for product_id in chunk {
                query = query.bind(product_id);
            }
            for row in query.fetch_all(&self.pool).await.map_err(db_err)? {
                *on_hand.entry(text(&row, "product_id")).or_default() +=
                    dec(&text(&row, "delta_on_hand"));
            }
        }
        Ok(on_hand)
    }
}

fn tool_definitions() -> Vec<Value> {
    let tool = |name: &str, desc: &str, props: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": desc,
            "inputSchema": {
                "type": "object",
                "properties": props,
                "required": required,
            },
        })
    };
    let limit = json!({ "type": "integer", "minimum": 1, "maximum": 200 });
    vec![
        tool(
            "search_products",
            "Search products by SKU, name or UPC; includes list price and on-hand.",
            json!({ "query": { "type": "string" }, "limit": limit }),
            &[],
        ),
        tool(
            "get_product",
            "One product by SKU, id or UPC, with cost, base/sheen and on-hand.",
            json!({ "sku_or_id": { "type": "string" } }),
            &["sku_or_id"],
        ),
        tool(
            "search_customers",
            "Search customers by account, name or email.",
            json!({ "query": { "type": "string" }, "limit": limit }),
            &[],
        ),
        tool(
            "get_customer_colour_history",
            "Tint formulas recorded for a customer, newest first. Each carries tint_system + shots_per_fl_oz (Benjamin Moore Gennex 32, Sansin 48); never convert between systems.",
            json!({ "customer_id": { "type": "string" }, "limit": limit }),
            &["customer_id"],
        ),
        tool(
            "list_tint_formulas",
            "Tint formulas for this store, optionally filtered by colour code.",
            json!({ "colour_code": { "type": "string" }, "limit": limit }),
            &[],
        ),
        tool(
            "sales_summary",
            "Completed sales/returns totals for one date (YYYY-MM-DD, default today UTC).",
            json!({ "date": { "type": "string" } }),
            &[],
        ),
        tool(
            "low_stock",
            "Products at or below their reorder minimum at this store.",
            json!({ "limit": limit }),
            &[],
        ),
        tool(
            "open_holds_quotes",
            "Parked holds and open quotes at this store.",
            json!({}),
            &[],
        ),
    ]
}

fn product_json(row: &sqlx::any::AnyRow, on_hand: Decimal) -> Value {
    json!({
        "id": text(row, "id"),
        "sku": text(row, "sku"),
        "name": text(row, "name"),
        "list_price": text(row, "list_price"),
        "base_uom": text(row, "base_uom"),
        "upc": opt_text(row, "upc"),
        "category": opt_text(row, "category"),
        "is_active": int(row, "is_active") != 0,
        "on_hand": on_hand.to_string(),
    })
}

fn formula_json(row: &sqlx::any::AnyRow) -> Value {
    let colorants: Value =
        serde_json::from_str(&text(row, "colorants_json")).unwrap_or_else(|_| json!([]));
    json!({
        "id": text(row, "id"),
        "customer_id": opt_text(row, "customer_id"),
        "job_id": opt_text(row, "job_id"),
        "colour_code": text(row, "color_code_snapshot"),
        "colour_name": text(row, "color_name_snapshot"),
        "base_product_id": text(row, "base_product_id"),
        "container_volume_ml": row.try_get::<i32, _>("container_volume_ml").unwrap_or(0),
        "sheen": opt_text(row, "sheen"),
        "room_or_usage": opt_text(row, "room_or_usage"),
        "is_custom_match": int(row, "is_custom_match") != 0,
        "colorants": colorants,
        "tint_system": opt_text(row, "tint_system"),
        "shots_per_fl_oz": row.try_get::<i32, _>("shots_per_fl_oz").unwrap_or(32),
        "total_tint_cost": text(row, "total_tint_cost"),
        "tint_surcharge": text(row, "tint_surcharge"),
        "external_formula_ref": opt_text(row, "external_formula_ref"),
        "dispensed_at": text(row, "dispensed_at"),
    })
}

fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn limit_arg(args: &Value, default: i64) -> i64 {
    args.get("limit")
        .and_then(Value::as_i64)
        .unwrap_or(default)
        .clamp(1, 200)
}

fn text(row: &sqlx::any::AnyRow, col: &str) -> String {
    row.try_get::<String, _>(col).unwrap_or_default()
}

fn opt_text(row: &sqlx::any::AnyRow, col: &str) -> Value {
    match row.try_get::<Option<String>, _>(col) {
        Ok(Some(v)) => json!(v),
        _ => Value::Null,
    }
}

fn int(row: &sqlx::any::AnyRow, col: &str) -> i64 {
    row.try_get::<i64, _>(col)
        .or_else(|_| row.try_get::<i32, _>(col).map(i64::from))
        .unwrap_or(0)
}

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap_or(Decimal::ZERO)
}

fn db_err(err: sqlx::Error) -> String {
    // Never leak table/SQL detail to the MCP client.
    let _ = err;
    "database query failed".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seeded() -> (McpServer, Uuid, Uuid, String) {
        let pool = rp_db_core::connect("sqlite::memory:").await.unwrap();
        rp_db_core::migrate(&pool, rp_db_core::Dialect::Sqlite)
            .await
            .unwrap();
        let (org, store, product, customer) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let exec = |sql: &'static str, binds: Vec<String>| {
            let pool = pool.clone();
            async move {
                let mut q = sqlx::query(sql);
                for b in binds {
                    q = q.bind(b);
                }
                q.execute(&pool).await.unwrap();
            }
        };
        exec(
            "INSERT INTO products (id, org_id, sku, name, department_id, product_type, \
             base_uom, list_price, standard_cost, avg_cost, tax_class_id, upc) \
             VALUES ($1,$2,'0229S1-004','Gennex S1 Black','d','paint','gal','42.99','20.00','20.00','t','012345')",
            vec![product.to_string(), org.to_string()],
        )
        .await;
        exec(
            "INSERT INTO customers (id, org_id, account_number, customer_type, company_name) \
             VALUES ($1,$2,'C-100','contractor','Henderson Painting')",
            vec![customer.to_string(), org.to_string()],
        )
        .await;
        exec(
            "INSERT INTO tint_formulas (id, org_id, store_id, customer_id, \
             color_code_snapshot, color_name_snapshot, base_product_id, \
             container_volume_ml, colorants_json, total_tint_cost, dispensed_at) \
             VALUES ($1,$2,$3,$4,'CC-40','Cloud White',$5,3785,\
             '[{\"code\":\"S1\",\"ounces\":\"0\",\"shots\":14}]','0.18','2026-12-24T10:00:00Z')",
            vec![
                Uuid::now_v7().to_string(),
                org.to_string(),
                store.to_string(),
                customer.to_string(),
                product.to_string(),
            ],
        )
        .await;
        exec(
            "INSERT INTO tint_formulas (id, org_id, store_id, customer_id, \
             color_code_snapshot, color_name_snapshot, base_product_id, \
             container_volume_ml, colorants_json, total_tint_cost, tint_system, \
             shots_per_fl_oz, dispensed_at) \
             VALUES ($1,$2,$3,$4,'SAN-1','Sansin Cedar',$5,3785,\
             '[{\"code\":\"S1\",\"ounces\":\"0\",\"shots\":24,\"system\":\"Sansin\",\"shots_per_fl_oz\":48}]','0.24','Sansin',48,'2026-12-24T10:05:00Z')",
            vec![
                Uuid::now_v7().to_string(),
                org.to_string(),
                store.to_string(),
                customer.to_string(),
                product.to_string(),
            ],
        )
        .await;
        exec(
            "INSERT INTO inventory_ledger (id, org_id, store_id, product_id, \
             delta_on_hand, unit_cost, reason_type, reference_id, created_at) \
             VALUES ($1,$2,$3,$4,'2','20.00','receive','r1','2026-12-24T09:00:00Z')",
            vec![
                Uuid::now_v7().to_string(),
                org.to_string(),
                store.to_string(),
                product.to_string(),
            ],
        )
        .await;
        exec(
            "INSERT INTO reorder_points (id, store_id, product_id, min_qty, max_qty, reorder_qty) \
             VALUES ($1,$2,$3,'5','20','12')",
            vec![
                Uuid::now_v7().to_string(),
                store.to_string(),
                product.to_string(),
            ],
        )
        .await;
        exec(
            "INSERT INTO transactions (id, org_id, store_id, doc_number, doc_type, status, \
             subtotal, tax_total, grand_total, completed_at, created_at) VALUES \
             ($1,$2,$3,'TX-1','sale','completed','100.00','12.00','112.00',\
             '2026-12-24T11:00:00Z','2026-12-24T11:00:00Z')",
            vec![
                Uuid::now_v7().to_string(),
                org.to_string(),
                store.to_string(),
            ],
        )
        .await;
        exec(
            "INSERT INTO transactions (id, org_id, store_id, doc_number, doc_type, status, \
             customer_id, subtotal, tax_total, grand_total, created_at) VALUES \
             ($1,$2,$3,'TX-2','quote','open',$4,'50.00','6.00','56.00','2026-12-24T11:05:00Z')",
            vec![
                Uuid::now_v7().to_string(),
                org.to_string(),
                store.to_string(),
                customer.to_string(),
            ],
        )
        .await;
        exec(
            "INSERT INTO pos_holds (id, store_id, payload_json, created_at) \
             VALUES ($1,$2,'{}','2026-12-24T11:10:00Z')",
            vec![Uuid::now_v7().to_string(), store.to_string()],
        )
        .await;
        let (raw, _) = rp_db_core::create_service_token(
            &pool,
            org,
            store,
            "mcp-test",
            vec![rp_auth::SCOPE_MCP_READ.to_string()],
            None,
        )
        .await
        .unwrap();
        let server = McpServer::authenticate(pool, &raw).await.unwrap();
        (server, product, customer, raw)
    }

    #[tokio::test]
    async fn all_read_tools_return_seeded_data() {
        let (server, _product, customer, _raw) = seeded().await;

        let v = server
            .call_tool("search_products", &json!({ "query": "gennex" }))
            .await
            .unwrap();
        assert_eq!(v["products"][0]["sku"], "0229S1-004");
        assert_eq!(v["products"][0]["on_hand"], "2");

        let v = server
            .call_tool("get_product", &json!({ "sku_or_id": "0229S1-004" }))
            .await
            .unwrap();
        assert_eq!(v["list_price"], "42.99");

        let v = server
            .call_tool("search_customers", &json!({ "query": "henderson" }))
            .await
            .unwrap();
        assert_eq!(v["customers"][0]["account_number"], "C-100");

        let v = server
            .call_tool(
                "get_customer_colour_history",
                &json!({ "customer_id": customer.to_string() }),
            )
            .await
            .unwrap();
        // Newest first: Sansin formula carries 48, Gennex carries 32.
        assert_eq!(v["formulas"][0]["tint_system"], "Sansin");
        assert_eq!(v["formulas"][0]["shots_per_fl_oz"], 48);
        assert_eq!(v["formulas"][1]["colour_code"], "CC-40");
        assert_eq!(v["formulas"][1]["tint_system"], "Gennex");
        assert_eq!(v["formulas"][1]["shots_per_fl_oz"], 32);

        let v = server
            .call_tool("list_tint_formulas", &json!({ "colour_code": "cc-40" }))
            .await
            .unwrap();
        assert_eq!(v["formulas"].as_array().unwrap().len(), 1);

        let v = server
            .call_tool("sales_summary", &json!({ "date": "2026-12-24" }))
            .await
            .unwrap();
        assert_eq!(v["net_sales"], "112.00");
        assert_eq!(v["sale_count"], 1);

        let v = server.call_tool("low_stock", &json!({})).await.unwrap();
        assert_eq!(v["low_stock"][0]["sku"], "0229S1-004");

        let v = server
            .call_tool("open_holds_quotes", &json!({}))
            .await
            .unwrap();
        assert_eq!(v["holds"].as_array().unwrap().len(), 1);
        assert_eq!(v["quotes"][0]["doc_number"], "TX-2");
    }

    #[tokio::test]
    async fn json_rpc_initialize_list_call_and_unknown() {
        let (server, ..) = seeded().await;
        let v = server
            .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
            .await
            .unwrap();
        assert_eq!(v["result"]["serverInfo"]["name"], "rust-pos");

        let v = server
            .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .await
            .unwrap();
        assert_eq!(v["result"]["tools"].as_array().unwrap().len(), 8);

        let v = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": { "name": "low_stock", "arguments": {} }
            }))
            .await
            .unwrap();
        assert_eq!(v["result"]["isError"], false);

        let v = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": { "name": "checkout", "arguments": {} }
            }))
            .await
            .unwrap();
        assert_eq!(v["result"]["isError"], true);
    }

    #[tokio::test]
    async fn sales_summary_range_excludes_neighbour_days() {
        let (server, ..) = seeded().await;
        // Neighbour-day completed sales and a same-day sale
        // with no completed_at (buckets by created_at).
        for (doc, total, completed, created) in [
            (
                "TX-PREV",
                "10.00",
                Some("2026-12-23T23:59:59Z"),
                "2026-12-23T23:59:59Z",
            ),
            (
                "TX-NEXT",
                "20.00",
                Some("2026-12-25T00:00:00Z"),
                "2026-12-25T00:00:00Z",
            ),
            ("TX-NULL", "5.00", None, "2026-12-24T12:00:00Z"),
        ] {
            sqlx::query(
                "INSERT INTO transactions (id, org_id, store_id, doc_number, doc_type, status, \
                 subtotal, tax_total, grand_total, completed_at, created_at) VALUES \
                 ($1,$2,$3,$4,'sale','completed',$5,'0',$5,$6,$7)",
            )
            .bind(Uuid::now_v7().to_string())
            .bind(server.org_id.to_string())
            .bind(server.store_id.to_string())
            .bind(doc)
            .bind(total)
            .bind(completed)
            .bind(created)
            .execute(&server.pool)
            .await
            .unwrap();
        }
        let v = server
            .call_tool("sales_summary", &json!({ "date": "2026-12-24" }))
            .await
            .unwrap();
        // Seeded TX-1 (112.00) + TX-NULL (5.00); neighbours out.
        assert_eq!(v["sale_count"], 2);
        assert_eq!(v["net_sales"], "117.00");
        assert!(
            server
                .call_tool("sales_summary", &json!({ "date": "24/12/2026" }))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn token_without_mcp_scope_is_rejected() {
        let pool = rp_db_core::connect("sqlite::memory:").await.unwrap();
        rp_db_core::migrate(&pool, rp_db_core::Dialect::Sqlite)
            .await
            .unwrap();
        let (raw, _) = rp_db_core::create_service_token(
            &pool,
            Uuid::now_v7(),
            Uuid::now_v7(),
            "sync-only",
            vec![rp_auth::SCOPE_SYNC_INGEST.to_string()],
            None,
        )
        .await
        .unwrap();
        assert!(McpServer::authenticate(pool, &raw).await.is_err());
    }
}
