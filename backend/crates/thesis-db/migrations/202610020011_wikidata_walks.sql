-- Wikidata items whose ownership statements have been read, so a run walks only what is new or
-- stale (plan 05 section 4.2).
CREATE TABLE wikidata_walks (
    qid TEXT PRIMARY KEY,
    walked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    statements INTEGER NOT NULL DEFAULT 0,
    accepted INTEGER NOT NULL DEFAULT 0
);
