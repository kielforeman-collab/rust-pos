//! Durable job-run history (migration `0042_job_runs`).
//!
//! One row per scheduled-job execution, written by the runner
//! (`rp-jobs`) after the job finishes — success or failure. This
//! is what lets run history and the daily/monthly due check
//! survive a process restart instead of living only in the
//! runner's memory.
//!
//! Retention is enforced here, on write, per org: rows older
//! than [`JOB_RUN_RETENTION_DAYS`] relative to the run being
//! written are pruned, and each org keeps at most its newest
//! [`JOB_RUN_RETENTION_MAX_PER_ORG`] runs. Anchoring the age
//! prune to the written run's `ran_at` (not the wall clock)
//! keeps simulated/backdated runs deterministic in tests.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::AnyPool;
use uuid::Uuid;

use crate::codec::*;
use crate::error::DbError;

/// Newest runs kept per org.
pub const JOB_RUN_RETENTION_MAX_PER_ORG: i64 = 500;
/// Runs older than this (relative to the newest write) prune.
pub const JOB_RUN_RETENTION_DAYS: i64 = 90;

/// One recorded job execution, as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobRunRecord {
    pub id: Uuid,
    pub org_id: Uuid,
    pub store_id: Option<Uuid>,
    pub job_name: String,
    pub ran_at: DateTime<Utc>,
    pub success: bool,
    pub summary: String,
    pub error: Option<String>,
    /// The job's JSON output, when it succeeded.
    pub output: Option<serde_json::Value>,
}

fn record_from_row(row: &sqlx::any::AnyRow) -> Result<JobRunRecord, DbError> {
    let output_json = opt_text_col(row, "output_json")?;
    let output = match output_json {
        Some(text) => Some(
            serde_json::from_str(&text)
                .map_err(|e| DbError::InvalidData(format!("job_runs.output_json: {e}")))?,
        ),
        None => None,
    };
    Ok(JobRunRecord {
        id: uuid_col(row, "id")?,
        org_id: uuid_col(row, "org_id")?,
        store_id: opt_uuid_col(row, "store_id")?,
        job_name: text_col(row, "job_name")?,
        ran_at: dt_col(row, "ran_at")?,
        success: i64_col(row, "success")? != 0,
        summary: text_col(row, "summary")?,
        error: opt_text_col(row, "error")?,
        output,
    })
}

/// Insert one run, then enforce retention for its org (age
/// prune + newest-N cap). All three statements run in one
/// transaction so a crash cannot leave the table unpruned
/// half-way.
pub async fn insert_job_run(pool: &AnyPool, record: &JobRunRecord) -> Result<(), DbError> {
    let output_json = match &record.output {
        Some(value) => Some(
            serde_json::to_string(value)
                .map_err(|e| DbError::InvalidData(format!("job_runs.output_json: {e}")))?,
        ),
        None => None,
    };
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO job_runs (id, org_id, store_id, job_name, ran_at, success, summary, error, output_json) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(uuid_str(record.id))
    .bind(uuid_str(record.org_id))
    .bind(opt_uuid_str(record.store_id))
    .bind(&record.job_name)
    .bind(dt_str(record.ran_at))
    .bind(if record.success { 1i64 } else { 0i64 })
    .bind(&record.summary)
    .bind(&record.error)
    .bind(output_json)
    .execute(&mut *tx)
    .await?;

    // Age prune, anchored to this run's instant.
    let cutoff = record.ran_at - Duration::days(JOB_RUN_RETENTION_DAYS);
    sqlx::query("DELETE FROM job_runs WHERE org_id = $1 AND ran_at < $2")
        .bind(uuid_str(record.org_id))
        .bind(dt_str(cutoff))
        .execute(&mut *tx)
        .await?;

    // Newest-N cap per org. The NOT IN subquery shape works on
    // both SQLite and Postgres.
    sqlx::query(
        "DELETE FROM job_runs WHERE org_id = $1 AND id NOT IN \
         (SELECT id FROM job_runs WHERE org_id = $1 \
          ORDER BY ran_at DESC, id DESC LIMIT $2)",
    )
    .bind(uuid_str(record.org_id))
    .bind(JOB_RUN_RETENTION_MAX_PER_ORG)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

/// Run history for one org, oldest first (the order the
/// runner's in-memory history uses). Returns the newest
/// `limit` runs (clamped to 1..=500), still oldest-first
/// within that window.
pub async fn list_job_runs(
    pool: &AnyPool,
    org_id: Uuid,
    limit: i64,
) -> Result<Vec<JobRunRecord>, DbError> {
    let limit = limit.clamp(1, JOB_RUN_RETENTION_MAX_PER_ORG);
    let rows = sqlx::query(
        "SELECT * FROM job_runs WHERE org_id = $1 \
         ORDER BY ran_at DESC, id DESC LIMIT $2",
    )
    .bind(uuid_str(org_id))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut records = rows
        .iter()
        .map(record_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    records.reverse();
    Ok(records)
}

/// The most recent run of one job for an org, if any. This is
/// the restart-proof input to the runner's due check.
pub async fn last_job_run(
    pool: &AnyPool,
    org_id: Uuid,
    job_name: &str,
) -> Result<Option<JobRunRecord>, DbError> {
    let row = sqlx::query(
        "SELECT * FROM job_runs WHERE org_id = $1 AND job_name = $2 \
         ORDER BY ran_at DESC, id DESC LIMIT 1",
    )
    .bind(uuid_str(org_id))
    .bind(job_name)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(record_from_row).transpose()
}

/// The latest `ran_at` per job name for an org — one query to
/// seed the runner's due-check map after a restart.
pub async fn last_job_run_times(
    pool: &AnyPool,
    org_id: Uuid,
) -> Result<Vec<(String, DateTime<Utc>)>, DbError> {
    let rows = sqlx::query(
        "SELECT job_name, MAX(ran_at) AS last_ran_at FROM job_runs \
         WHERE org_id = $1 GROUP BY job_name",
    )
    .bind(uuid_str(org_id))
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| Ok((text_col(row, "job_name")?, dt_col(row, "last_ran_at")?)))
        .collect()
}
