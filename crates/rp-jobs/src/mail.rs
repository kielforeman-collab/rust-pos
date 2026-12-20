//! The `send-queued-mail` job (post-v1.3.0 roadmap item 2;
//! Wave 8 #19 adds the in-app email sent log).
//!
//! Runs daily at 07:30 UTC, after the 07:00
//! `scheduled-report-email` job has queued the day's reports:
//! it sends every `queued` (and retries every `failed`) entry
//! in **both** queues through [`rp_mail`] when SMTP is
//! configured (`JobContext::smtp_config`, from the `RP_SMTP_*`
//! environment variables — see [`rp_mail::SmtpConfig`]):
//!
//! * the file-based email outbox (scheduled reports), and
//! * the DB email sent log (in-app email composed on the
//!   invoice / customer screens; statement rows attach the
//!   frozen statement PDF at send time).
//!
//! SMTP is opt-in: when no SMTP is configured the job still
//! **succeeds** and reports how many deliveries are left
//! queued in each queue — an unconfigured relay is the
//! default state, not a broken schedule, and both records
//! stay honest (queued sent-log rows carry the
//! not-configured note; `mailto:` still works). The job
//! fails loudly only when there is nothing it could send
//! (no outbox directory configured and no deliverable
//! sent-log rows), or when any delivery failed in this run
//! (each queue records the per-entry reason, and the next
//! run retries the failed entries).

use std::sync::Arc;

use serde_json::json;

use crate::runner::{JobContext, JobDefinition, JobError, JobRunner, Schedule};

/// Job name (stable — the `rp-server jobs run` CLI takes it).
pub const SEND_QUEUED_MAIL_JOB: &str = "send-queued-mail";

/// The note queued sent-log rows carry while SMTP is
/// unconfigured (same text the edge writes at queue time).
const SMTP_NOT_CONFIGURED_NOTE: &str =
    "SMTP not configured (RP_SMTP_HOST unset) — queued, not sent";

/// Register the `send-queued-mail` job on a runner.
pub fn register_mail_jobs(runner: &JobRunner) {
    runner.register(
        JobDefinition {
            name: SEND_QUEUED_MAIL_JOB,
            description: "Send queued mail: deliver every queued (and retry every failed) entry in the file-based email outbox and the in-app email sent log over SMTP when RP_SMTP_* is configured; succeeds with counts left queued when it is not",
            schedule: Schedule::Daily { hour: 7, minute: 30 },
        },
        Arc::new(|ctx: &JobContext| {
            Box::pin(async move {
                let deliverable_log =
                    rp_db::list_deliverable_email_log(&ctx.pool, ctx.org_id, Some(ctx.store_id)).await?;
                let outbox_dir = match &ctx.email_outbox_dir {
                    Some(dir) => Some(dir.clone()),
                    None if deliverable_log.is_empty() => {
                        return Err(JobError::Failed(
                            "send-queued-mail: no email outbox configured                              (set JobContext::email_outbox_dir / rp-server jobs run --email-outbox)                              and no queued in-app email in the sent log"
                                .to_string(),
                        ));
                    }
                    // No outbox directory, but in-app email is
                    // waiting: send that queue; the scheduled
                    // reports simply have nowhere to queue.
                    None => None,
                };
                let Some(config) = ctx.smtp_config.clone() else {
                    let outbox_queued = match &outbox_dir {
                        Some(dir) => rp_reports::read_outbox_manifest(dir)
                            .map_err(JobError::Report)?
                            .iter()
                            .filter(|d| d.status == "queued" || d.status == "failed")
                            .count(),
                        None => 0,
                    };
                    for entry in deliverable_log.iter().filter(|e| e.status == "queued") {
                        rp_db::note_email_log_queued(
                            &ctx.pool,
                            entry.id,
                            SMTP_NOT_CONFIGURED_NOTE,
                        )
                        .await?;
                    }
                    return Ok((
                        format!(
                            "send-queued-mail: SMTP not configured (RP_SMTP_HOST unset); {outbox_queued} outbox deliverable(s) and {} sent-log deliverable(s) left queued",
                            deliverable_log.len()
                        ),
                        json!({
                            "smtp_configured": false,
                            "queued": outbox_queued,
                            "email_log_queued": deliverable_log.len(),
                        }),
                    ));
                };
                let transport = rp_mail::LettreTransport::new(&config)
                    .map_err(|err| JobError::Failed(err.to_string()))?;

                let outbox_summary = match &outbox_dir {
                    Some(dir) => Some(
                        rp_mail::send_queued_mail(dir, &transport)
                            .await
                            .map_err(|err| JobError::Failed(err.to_string()))?,
                    ),
                    None => None,
                };

                let pool = ctx.pool.clone();
                let org_id = ctx.org_id;
                let store_id = ctx.store_id;
                let currency = ctx.currency;
                let store_name = rp_db::get_store(&ctx.pool, ctx.store_id)
                    .await
                    .map(|store| store.name)
                    .unwrap_or_else(|_| "Rust POS".to_string());
                let log_summary = rp_mail::send_queued_email_log(
                    &ctx.pool,
                    ctx.org_id,
                    Some(ctx.store_id),
                    &transport,
                    |entry| {
                        let pool = pool.clone();
                        let store_name = store_name.clone();
                        let entry = entry.clone();
                        async move {
                            rp_mail::resolve_email_log_attachment(
                                &pool, org_id, store_id, currency, &store_name, &entry,
                            )
                            .await
                        }
                    },
                )
                .await
                .map_err(|err| JobError::Failed(err.to_string()))?;

                let output = json!({
                    "smtp_configured": true,
                    "outbox": outbox_summary
                        .as_ref()
                        .map(|s| serde_json::to_value(s).expect("send summary serialises")),
                    "email_log": serde_json::to_value(&log_summary)
                        .expect("send summary serialises"),
                });
                let outbox_sent = outbox_summary.as_ref().map_or(0, |s| s.sent);
                let outbox_failed: Vec<String> = outbox_summary
                    .as_ref()
                    .map(|s| {
                        s.failed
                            .iter()
                            .map(|f| format!("{} ({})", f.file_name, f.reason))
                            .collect()
                    })
                    .unwrap_or_default();
                let log_failed: Vec<String> = log_summary
                    .failed
                    .iter()
                    .map(|f| format!("{} ({})", f.recipient, f.reason))
                    .collect();
                if outbox_failed.is_empty() && log_failed.is_empty() {
                    Ok((
                        format!(
                            "send-queued-mail: sent {outbox_sent} outbox deliverable(s) and {} sent-log deliverable(s)",
                            log_summary.sent
                        ),
                        output,
                    ))
                } else {
                    let mut failures = outbox_failed;
                    failures.extend(log_failed);
                    Err(JobError::Failed(format!(
                        "send-queued-mail: {} deliverable(s) failed: {}",
                        failures.len(),
                        failures.join("; ")
                    )))
                }
            })
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use rp_db::models::{Organization, Store};

    async fn test_pool() -> rp_db::AnyPool {
        let pool = rp_db::connect("sqlite::memory:").await.unwrap();
        rp_db::migrate(&pool, rp_db::Dialect::Sqlite).await.unwrap();
        pool
    }

    async fn test_ctx(pool: rp_db::AnyPool, outbox_dir: Option<std::path::PathBuf>) -> JobContext {
        let org_id = uuid::Uuid::from_u128(0x2000);
        let store_id = uuid::Uuid::from_u128(0x1000);
        rp_db::insert_organization(
            &pool,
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
            &pool,
            &Store {
                id: store_id,
                org_id,
                code: "MAIN".to_string(),
                name: "Main Store".to_string(),
                country_code: "US".to_string(),
                region_code: "CA".to_string(),
                postal_code: "90210".to_string(),
                currency: "USD".to_string(),
                tax_zone_id: uuid::Uuid::now_v7(),
                timezone: "America/Los_Angeles".to_string(),
                is_warehouse: false,
            },
        )
        .await
        .unwrap();
        let mut ctx = JobContext::new(pool, org_id, store_id, rp_domain::Currency::Usd);
        ctx.email_outbox_dir = outbox_dir;
        ctx
    }

    #[tokio::test]
    async fn send_queued_mail_job_succeeds_unconfigured_and_leaves_queue() {
        let pool = test_pool().await;
        let dir = std::env::temp_dir().join(format!("rp-mail-job-{}", uuid::Uuid::now_v7()));
        rp_reports::deliver_to_outbox(
            &dir,
            "kpi-dashboard",
            "manager@example.com",
            "KPI dashboard",
            Utc::now(),
            "kpi.pdf",
            b"%PDF-1.4",
        )
        .unwrap();
        let ctx = test_ctx(pool, Some(dir.clone())).await;
        // No SMTP config: the job succeeds, nothing is sent.
        let runner = JobRunner::new();
        register_mail_jobs(&runner);
        let run = runner.run_now(&ctx, SEND_QUEUED_MAIL_JOB).await.unwrap();
        assert!(run.success, "{run:?}");
        assert!(run.summary.contains("SMTP not configured"));
        assert!(
            run.summary
                .contains("1 outbox deliverable(s) and 0 sent-log deliverable(s) left queued"),
            "{}",
            run.summary
        );
        assert_eq!(run.output.unwrap()["queued"], 1);
        assert_eq!(
            rp_reports::read_outbox_manifest(&dir).unwrap()[0].status,
            "queued"
        );
        // And with no outbox at all the job fails loudly.
        let ctx = test_ctx(test_pool().await, None).await;
        let run = runner.run_now(&ctx, SEND_QUEUED_MAIL_JOB).await.unwrap();
        assert!(!run.success);
        assert!(run.error.as_deref().unwrap().contains("no email outbox"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn send_queued_mail_job_fails_when_the_server_is_unreachable() {
        let pool = test_pool().await;
        let dir = std::env::temp_dir().join(format!("rp-mail-job-{}", uuid::Uuid::now_v7()));
        rp_reports::deliver_to_outbox(
            &dir,
            "kpi-dashboard",
            "manager@example.com",
            "KPI dashboard",
            Utc::now(),
            "kpi.pdf",
            b"%PDF-1.4",
        )
        .unwrap();
        let mut ctx = test_ctx(pool, Some(dir.clone())).await;
        // SMTP configured, but port 1 on loopback refuses: the
        // real lettre transport fails, the manifest records it,
        // and the job fails so the run history shows it.
        ctx.smtp_config = Some(rp_mail::SmtpConfig {
            host: "127.0.0.1".to_string(),
            port: 1,
            username: None,
            password: None,
            tls: rp_mail::SmtpTls::Off,
            from: "pos@example.com".to_string(),
        });
        let runner = JobRunner::new();
        register_mail_jobs(&runner);
        let run = runner.run_now(&ctx, SEND_QUEUED_MAIL_JOB).await.unwrap();
        assert!(!run.success, "{run:?}");
        assert!(
            run.error
                .as_deref()
                .unwrap()
                .contains("1 deliverable(s) failed")
        );
        let manifest = rp_reports::read_outbox_manifest(&dir).unwrap();
        assert_eq!(manifest[0].status, "failed");
        assert!(
            manifest[0]
                .error
                .as_deref()
                .unwrap()
                .contains("SMTP send failed")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn log_entry(org_id: uuid::Uuid, recipient: &str) -> rp_db::EmailLogEntry {
        rp_db::EmailLogEntry {
            id: uuid::Uuid::now_v7(),
            org_id,
            store_id: None,
            customer_id: None,
            transaction_id: None,
            recipient: recipient.to_string(),
            subject: "Invoice INV-1".to_string(),
            body: "Total due: $10.00".to_string(),
            attachment_type: "invoice".to_string(),
            attachment_ref: Some("INV-1".to_string()),
            attachment_file_name: None,
            status: "queued".to_string(),
            error: None,
            attempts: 0,
            queued_by: None,
            created_at: Utc::now(),
            last_attempt_at: None,
            sent_at: None,
        }
    }

    #[tokio::test]
    async fn send_queued_mail_job_drains_the_sent_log_without_an_outbox() {
        // No outbox directory, but in-app email is queued:
        // the job still runs over the sent log.
        let pool = test_pool().await;
        let ctx = test_ctx(pool.clone(), None).await;
        // Composed at this store (the compose path stamps
        // store_id; only the composing store sends its rows).
        let mut row = log_entry(ctx.org_id, "customer@example.com");
        row.store_id = Some(ctx.store_id);
        rp_db::insert_email_log(&pool, &row).await.unwrap();
        let runner = JobRunner::new();
        register_mail_jobs(&runner);

        // Unconfigured: succeeds, row stays queued with the
        // not-configured note — never a fake sent.
        let run = runner.run_now(&ctx, SEND_QUEUED_MAIL_JOB).await.unwrap();
        assert!(run.success, "{run:?}");
        assert!(
            run.summary
                .contains("1 sent-log deliverable(s) left queued"),
            "{}",
            run.summary
        );
        let logged = rp_db::get_email_log(&pool, row.id).await.unwrap();
        assert_eq!(logged.status, "queued");
        assert_eq!(logged.attempts, 0);
        assert!(logged.error.as_deref().unwrap().contains("not sent"));

        // Configured but unreachable: the row is marked
        // failed with the real reason and the job fails.
        let mut ctx = ctx;
        ctx.smtp_config = Some(rp_mail::SmtpConfig {
            host: "127.0.0.1".to_string(),
            port: 1,
            username: None,
            password: None,
            tls: rp_mail::SmtpTls::Off,
            from: "pos@example.com".to_string(),
        });
        let run = runner.run_now(&ctx, SEND_QUEUED_MAIL_JOB).await.unwrap();
        assert!(!run.success, "{run:?}");
        let logged = rp_db::get_email_log(&pool, row.id).await.unwrap();
        assert_eq!(logged.status, "failed");
        assert_eq!(logged.attempts, 1);
        assert!(
            logged
                .error
                .as_deref()
                .unwrap()
                .contains("SMTP send failed")
        );
        assert_eq!(logged.sent_at, None);
    }
}
