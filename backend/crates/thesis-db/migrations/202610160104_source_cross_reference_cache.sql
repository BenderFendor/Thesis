-- Cross-reference retrieval has no claim-truth verdict or confidence score.
-- Keep the legacy table intact while the Python runtime remains a cutover fallback.
CREATE TABLE source_cross_reference_cache (
    claim_hash TEXT PRIMARY KEY,
    claim_text TEXT NOT NULL,
    sources_json JSONB,
    verified_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX ix_source_cross_reference_cache_expiry ON source_cross_reference_cache (expires_at);
