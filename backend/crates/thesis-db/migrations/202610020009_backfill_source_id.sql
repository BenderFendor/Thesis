-- `articles.source_id` was never written by the Rust pipeline, so source filters and the per-source
-- coverage views had nothing to match. It is the source name as a slug: trimmed, whitespace runs
-- turned into hyphens, lowercase (the same rule the catalog and the blindspot viewer use).
UPDATE articles
SET source_id = lower(regexp_replace(btrim(source), '\s+', '-', 'g'))
WHERE source_id IS NULL;
