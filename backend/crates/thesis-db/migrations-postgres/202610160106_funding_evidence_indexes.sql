-- Keep funder disclosure lookups bounded to the subjects requested by the API.
CREATE INDEX IF NOT EXISTS ix_evidence_claims_funded_by_current
    ON evidence_claims (subject_entity_id, object_entity_id)
    WHERE predicate = 'funded_by' AND retracted_at IS NULL
      AND status IN ('candidate', 'accepted');
