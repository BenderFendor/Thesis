-- Support bounded lexical refreshes when an existing article's text changes.
CREATE INDEX ix_articles_lexical_revision ON articles
    ((COALESCE(updated_at, created_at, published_at, TIMESTAMP '1970-01-01')), id)
    WHERE NULLIF(BTRIM(title), '') IS NOT NULL AND NULLIF(BTRIM(url), '') IS NOT NULL;
