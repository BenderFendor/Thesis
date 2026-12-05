-- Observed page-head facts per article (plan 02 section 6), fetched once and refreshed weekly.
CREATE TABLE article_head_metadata (
    article_id INTEGER PRIMARY KEY REFERENCES articles (id) ON DELETE CASCADE,
    fetched_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    state TEXT NOT NULL,
    error TEXT,
    og_image TEXT,
    authors JSONB NOT NULL DEFAULT '[]'::jsonb,
    accessible_for_free BOOLEAN,
    publisher JSONB,
    CONSTRAINT ck_article_head_metadata_state CHECK (state IN ('ok', 'failed'))
);
CREATE INDEX ix_article_head_metadata_fetched ON article_head_metadata (fetched_at);

-- Which rule decided articles.paywall_status: 'markup' (observed on the page), later 'catalog'.
ALTER TABLE articles ADD COLUMN paywall_source TEXT;
