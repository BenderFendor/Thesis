-- One row per background job run, written by the thesis-server job supervisor.
CREATE TABLE job_runs (
    id BIGSERIAL PRIMARY KEY,
    job TEXT NOT NULL,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ,
    status TEXT NOT NULL,
    counts JSONB NOT NULL DEFAULT '{}'::jsonb,
    detail TEXT,
    retryable BOOLEAN NOT NULL DEFAULT FALSE,
    CONSTRAINT ck_job_runs_status CHECK (status IN ('running','success','partial','failed','skipped','blocked'))
);
CREATE INDEX ix_job_runs_job_started ON job_runs (job, started_at DESC);
