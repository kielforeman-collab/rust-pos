-- Durable job-run history — SQLite edge schema.
--
-- The job runner (rp-jobs) previously kept run history only in
-- process memory: a restart lost it, and the due check (daily /
-- monthly schedules) forgot the last run, so a restarted process
-- could re-fire a job that already ran that day/month. One row
-- per execution now records job name, instant, outcome, summary,
-- error, and the job's JSON output.
--
-- Retention is enforced on write by rp-db (job_runs module):
-- rows older than 90 days relative to the newest write are
-- pruned, and each org keeps at most its newest 500 runs.
--
-- No FOREIGN KEYs, matching the email-log rule (migration
-- `0039`): org/store are recorded as plain TEXT ids so history
-- survives org/store row changes. Ids, timestamps and JSON stay
-- TEXT in both dialects; `success` is INTEGER 0/1.
--
-- Same shape as migrations/postgres/0042_job_runs.sql.

CREATE TABLE job_runs (
    id TEXT PRIMARY KEY,
    org_id TEXT NOT NULL,
    store_id TEXT,
    job_name TEXT NOT NULL,
    ran_at TEXT NOT NULL,
    success INTEGER NOT NULL CHECK (success IN (0, 1)),
    summary TEXT NOT NULL,
    error TEXT,
    output_json TEXT
);

CREATE INDEX idx_job_runs_org_ran_at
    ON job_runs (org_id, ran_at);

CREATE INDEX idx_job_runs_org_job_ran_at
    ON job_runs (org_id, job_name, ran_at);
