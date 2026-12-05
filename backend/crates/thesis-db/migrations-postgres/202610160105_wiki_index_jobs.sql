-- Persist operator-triggered wiki work before acknowledging admission.
ALTER TABLE job_runs DROP CONSTRAINT ck_job_runs_status;
ALTER TABLE job_runs ADD CONSTRAINT ck_job_runs_status
    CHECK (status IN ('queued','running','success','partial','failed','skipped','blocked'));
CREATE TABLE wiki_index_jobs (
    job_id BIGINT PRIMARY KEY REFERENCES job_runs(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('source','reporters')),
    request_json JSONB NOT NULL
);
