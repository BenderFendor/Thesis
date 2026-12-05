-- Revalidated source payloads make public funding ingestion auditable and repeatable offline.
CREATE TABLE funding_source_cache (
    source TEXT NOT NULL,
    cache_key TEXT NOT NULL,
    request_url TEXT NOT NULL,
    response_status INTEGER NOT NULL,
    content_type TEXT,
    etag TEXT,
    last_modified TEXT,
    sha256_raw VARCHAR(64) NOT NULL,
    body BYTEA NOT NULL,
    provenance JSONB NOT NULL DEFAULT '{}'::jsonb,
    retrieved_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_funding_source_cache PRIMARY KEY (source, cache_key),
    CONSTRAINT ck_funding_source_cache_status CHECK (response_status BETWEEN 200 AND 299)
);

CREATE INDEX ix_funding_source_cache_retrieved_at
    ON funding_source_cache (retrieved_at DESC);
