-- Claim-level human judgments are tied to the exact evidence set. A new observation
-- creates a new generation, so a rejection is suppressed until evidence changes.
ALTER TABLE document_snapshots
    ADD COLUMN content_bytes BYTEA;

ALTER TABLE review_items
    DROP CONSTRAINT ck_review_items_status,
    ADD CONSTRAINT ck_review_items_status
        CHECK (status IN ('pending', 'accepted', 'rejected', 'unsure', 'superseded'));

CREATE TABLE claim_review_decisions (
    claim_id VARCHAR(64) NOT NULL REFERENCES evidence_claims (id) ON DELETE CASCADE,
    evidence_fingerprint VARCHAR(64) NOT NULL,
    judgement VARCHAR(16) NOT NULL,
    reviewer VARCHAR(255) NOT NULL,
    decided_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_claim_review_decisions PRIMARY KEY (claim_id, evidence_fingerprint),
    CONSTRAINT ck_claim_review_decisions_judgement
        CHECK (judgement IN ('accepted', 'rejected', 'unsure'))
);

CREATE INDEX ix_claim_review_decisions_claim
    ON claim_review_decisions (claim_id, decided_at DESC);
