-- Reject stale embeddings when an article changes during model computation.
ALTER TABLE articles ADD COLUMN embedding_text_revision BIGINT NOT NULL DEFAULT 0;
ALTER TABLE article_embeddings ADD COLUMN text_revision BIGINT NOT NULL DEFAULT -1;

CREATE FUNCTION advance_embedding_text_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.title IS DISTINCT FROM OLD.title OR NEW.summary IS DISTINCT FROM OLD.summary THEN
        NEW.embedding_text_revision := OLD.embedding_text_revision + 1;
        NEW.embedding_generated := FALSE;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER articles_embedding_text_revision
BEFORE UPDATE OF title, summary ON articles
FOR EACH ROW EXECUTE FUNCTION advance_embedding_text_revision();
