-- Reader-facing context for entities that carry a Wikidata item: the item's description, a
-- Commons image with its credit line, a few key facts, and the English Wikipedia intro. These are
-- descriptive context shown on profile pages, not evidence claims; ownership and funding stay in
-- the evidence spine. Images are hotlinked from Wikimedia Commons, never stored here.
CREATE TABLE entity_profiles (
    entity_id varchar(64) PRIMARY KEY REFERENCES evidence_entities (id) ON DELETE CASCADE,
    qid text NOT NULL,
    description text,
    image_file text,
    image_thumb_url text,
    image_page_url text,
    image_artist text,
    image_license text,
    facts jsonb NOT NULL DEFAULT '[]'::jsonb,
    official_website text,
    wikipedia_title text,
    wikipedia_extract text,
    fetched_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX entity_profiles_fetched_at ON entity_profiles (fetched_at);
