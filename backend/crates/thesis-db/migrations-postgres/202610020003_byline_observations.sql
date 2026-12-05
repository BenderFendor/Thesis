-- Plan 06: byline observations and outlet-scoped author aliases.
-- An alias is "this name at this outlet". It links to a `reporters` row only when the resolver has
-- identity evidence beyond the byline; until then it is an honest unresolved byline.
CREATE TABLE author_aliases (
    id BIGSERIAL PRIMARY KEY,
    outlet_scope TEXT NOT NULL,
    normalized_name TEXT NOT NULL,
    display_name TEXT NOT NULL,
    is_collective BOOLEAN NOT NULL DEFAULT FALSE,
    reporter_id INTEGER REFERENCES reporters (id) ON DELETE SET NULL,
    first_seen TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uq_author_aliases_scope_name UNIQUE (outlet_scope, normalized_name)
);
CREATE INDEX ix_author_aliases_reporter ON author_aliases (reporter_id);

-- One row per article and parsed author. `raw_text` is the untouched source string.
CREATE TABLE byline_observations (
    id BIGSERIAL PRIMARY KEY,
    article_id INTEGER NOT NULL REFERENCES articles (id) ON DELETE CASCADE,
    source TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    raw_text TEXT NOT NULL,
    name TEXT NOT NULL,
    normalized_name TEXT NOT NULL,
    agency_context TEXT,
    is_collective BOOLEAN NOT NULL DEFAULT FALSE,
    author_url TEXT,
    same_as JSONB NOT NULL DEFAULT '[]'::jsonb,
    alias_id BIGINT NOT NULL REFERENCES author_aliases (id),
    observed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_byline_observations_source CHECK (source IN ('structured', 'rss_byline')),
    CONSTRAINT uq_byline_observations_article_source_ordinal UNIQUE (article_id, source, ordinal)
);
CREATE INDEX ix_byline_observations_alias ON byline_observations (alias_id);
