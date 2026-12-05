-- One ledger of per-source lookups already made (GLEIF, EDGAR, and later adapters), replacing the
-- GLEIF-only table so each adapter shares the same freshness query.
CREATE TABLE source_checks (
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    outcome TEXT NOT NULL,
    detail TEXT,
    PRIMARY KEY (source, key)
);
INSERT INTO source_checks (source, key, checked_at, outcome, detail)
    SELECT 'gleif', lei, checked_at, outcome, detail FROM gleif_checks;
DROP TABLE gleif_checks;
