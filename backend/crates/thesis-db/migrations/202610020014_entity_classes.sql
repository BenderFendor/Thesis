-- What a source says an entity is (Wikidata "instance of" items), so the ownership category can be
-- derived from the ultimate owner's class (plan 05 section 4.8).
CREATE TABLE entity_classes (
    entity_id VARCHAR(64) NOT NULL REFERENCES evidence_entities (id) ON DELETE CASCADE,
    class_qid TEXT NOT NULL,
    PRIMARY KEY (entity_id, class_qid)
);
