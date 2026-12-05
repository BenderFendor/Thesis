-- GLEIF parent lookups already made, with what GLEIF answered (plan 05 section 4.2).
CREATE TABLE gleif_checks (
    lei TEXT PRIMARY KEY,
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    outcome TEXT NOT NULL,
    detail TEXT
);
