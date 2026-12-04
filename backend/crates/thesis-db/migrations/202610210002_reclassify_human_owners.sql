-- The Wikidata ownership walk typed every owner (P127, P749) as a legal entity, so individual owners
-- such as Rupert Murdoch appeared as companies. An entity that Wikidata classes as human (P31 = Q5)
-- is a person. Only entities still carrying the walk's default kind are changed.
UPDATE evidence_entities AS e
SET record_kind = 'person',
    entity_kind = 'person',
    updated_at = (now() AT TIME ZONE 'utc')
WHERE e.record_kind = 'legal_entity'
  AND e.entity_kind = 'legal_entity'
  AND EXISTS (
      SELECT 1 FROM entity_classes AS c
      WHERE c.entity_id = e.id AND c.class_qid = 'Q5'
  );
