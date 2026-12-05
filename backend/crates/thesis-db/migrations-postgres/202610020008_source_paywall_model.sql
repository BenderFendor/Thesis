-- Reviewed paywall model of a source (plan 02 section 6): hard, metered, freemium or free. It is the
-- fallback below the paywall status observed on an article's own page.
ALTER TABLE source_metadata ADD COLUMN paywall_model TEXT;
