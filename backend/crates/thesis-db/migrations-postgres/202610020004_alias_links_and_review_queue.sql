-- Links between aliases that are the same person, and the shared review queue (plan 05 4.7).
CREATE TABLE alias_links (
    low_alias_id BIGINT NOT NULL REFERENCES author_aliases (id) ON DELETE CASCADE,
    high_alias_id BIGINT NOT NULL REFERENCES author_aliases (id) ON DELETE CASCADE,
    reason TEXT NOT NULL,
    evidence TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (low_alias_id, high_alias_id),
    CONSTRAINT ck_alias_links_order CHECK (low_alias_id < high_alias_id),
    CONSTRAINT ck_alias_links_reason CHECK (reason IN ('author_url', 'same_as', 'review'))
);
CREATE INDEX ix_alias_links_high ON alias_links (high_alias_id);

-- One queue for items a person must judge. A judgement is kept on the row, so re-running the
-- producers never asks about a decided item again.
CREATE TABLE review_items (
    id BIGSERIAL PRIMARY KEY,
    kind TEXT NOT NULL,
    subject_key TEXT NOT NULL,
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    impact DOUBLE PRECISION NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'pending',
    reviewer TEXT,
    decided_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uq_review_items_kind_subject UNIQUE (kind, subject_key),
    CONSTRAINT ck_review_items_status CHECK (status IN ('pending', 'accepted', 'rejected', 'unsure'))
);
CREATE INDEX ix_review_items_pending ON review_items (kind, impact DESC) WHERE status = 'pending';
