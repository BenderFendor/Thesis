-- One embedding per article for the model that made it (32-bit little-endian floats). Postgres is
-- the source of truth; the in-memory search index is rebuilt from this table at start.
CREATE TABLE article_embeddings (
    article_id INTEGER PRIMARY KEY REFERENCES articles (id) ON DELETE CASCADE,
    model TEXT NOT NULL,
    dimension INTEGER NOT NULL,
    vector BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_article_embeddings_size CHECK (octet_length(vector) = dimension * 4)
);
CREATE INDEX ix_article_embeddings_model ON article_embeddings (model);
