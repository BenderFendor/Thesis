-- Research tool documents are not news articles. Unknown publication dates stay NULL;
-- retrieved_at records when the application observed them, never a guessed publication time.
CREATE TABLE research_documents (
    id BIGSERIAL PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    source TEXT,
    published_at TIMESTAMPTZ,
    retrieved_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    model TEXT NOT NULL,
    dimension INTEGER NOT NULL CHECK (dimension > 0),
    vector BYTEA NOT NULL,
    CONSTRAINT ck_research_document_vector_size CHECK (octet_length(vector) = dimension * 4)
);
CREATE INDEX ix_research_documents_model_id ON research_documents (model, id);
