-- Outcome of resolving an alias against Wikidata (plan 06 section 5.5). A match also links the
-- alias to a `reporters` row; the other outcomes are recorded so they are not retried every run.
CREATE TABLE alias_resolutions (
    alias_id BIGINT PRIMARY KEY REFERENCES author_aliases (id) ON DELETE CASCADE,
    state TEXT NOT NULL,
    qid TEXT,
    score DOUBLE PRECISION,
    explanation TEXT,
    candidates JSONB NOT NULL DEFAULT '[]'::jsonb,
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_alias_resolutions_state CHECK (state IN ('matched', 'ambiguous', 'no_journalist', 'failed'))
);
CREATE INDEX ix_alias_resolutions_checked ON alias_resolutions (checked_at);
