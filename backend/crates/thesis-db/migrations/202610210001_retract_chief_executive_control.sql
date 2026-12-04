-- The Wikidata ownership walk recorded chief executive (P169) statements as `controls`. Ownership
-- chains and media measurement read `controls` as control of the outlet, so chief executives were
-- shown as controlling owners. Those claims are retracted, not deleted, along with any accepted
-- relationship that no other source supports. The walk no longer reads P169.
UPDATE accepted_relationships AS r
SET retracted_at = (now() AT TIME ZONE 'utc')
WHERE r.predicate = 'controls'
  AND r.retracted_at IS NULL
  AND EXISTS (SELECT 1 FROM relationship_claim_links AS l WHERE l.relationship_id = r.id)
  AND NOT EXISTS (
      SELECT 1 FROM relationship_claim_links AS l
      JOIN evidence_claims AS c ON c.id = l.claim_id
      WHERE l.relationship_id = r.id
        AND NOT (c.predicate = 'controls' AND c.asserted_by = 'evidence_ingest:wikidata')
  );

UPDATE evidence_claims
SET retracted_at = (now() AT TIME ZONE 'utc')
WHERE predicate = 'controls'
  AND asserted_by = 'evidence_ingest:wikidata'
  AND retracted_at IS NULL;
