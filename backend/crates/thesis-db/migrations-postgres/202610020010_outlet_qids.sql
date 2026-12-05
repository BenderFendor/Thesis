-- Wikidata item per catalog outlet (plan 05 section 4.2). `state` says how the item was found:
-- catalog (stated in the reviewed catalog), matched (the only item whose official website is the
-- outlet's), reviewed (a person chose among candidates), ambiguous (several items, in the review
-- queue) or none (no item has that website).
CREATE TABLE outlet_qids (
    source_name TEXT PRIMARY KEY,
    domain TEXT,
    state TEXT NOT NULL,
    qid TEXT,
    candidates JSONB NOT NULL DEFAULT '[]'::jsonb,
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_outlet_qids_state CHECK (state IN ('catalog', 'matched', 'reviewed', 'ambiguous', 'none'))
);
CREATE INDEX ix_outlet_qids_state ON outlet_qids (state);
