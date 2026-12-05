//! The evidence behind one accepted relationship: its endpoints, claims, observations,
//! snapshots, documents and calculation traces, read in one transaction.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDateTime;
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{FromRow, SqlitePool};

use super::{
    fetch_claim_evidence_links, fetch_documents, fetch_observations, fetch_snapshots,
    AtlasAcceptedRelationshipRecord, AtlasDocumentRecord, AtlasEvidenceClaimRecord,
    AtlasObservationRecord, AtlasRelationshipClaimLinkRecord, AtlasSnapshotRecord,
    CalculationTraceRecord,
};
use crate::Database;

#[derive(Clone, Debug, FromRow)]
pub struct RelationshipProofEndpoint {
    pub id: String,
    pub record_kind: String,
    pub canonical_name: String,
    pub privacy_scope: String,
}

#[derive(Clone, Debug)]
pub struct RelationshipProofClaim {
    pub id: String,
    pub subject_entity_id: String,
    pub predicate: String,
    pub object_entity_id: Option<String>,
    pub object_value: Option<Json<Value>>,
    pub qualifiers: Json<Value>,
    pub valid_from: Option<NaiveDateTime>,
    pub valid_to: Option<NaiveDateTime>,
    pub recorded_at: NaiveDateTime,
    pub retracted_at: Option<NaiveDateTime>,
    pub asserted_by: String,
    pub evidence_class: String,
    pub status: String,
    pub method_version: String,
    pub observation_ids: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct RelationshipProofData {
    pub relationship: AtlasAcceptedRelationshipRecord,
    pub subject: RelationshipProofEndpoint,
    pub object_entity: RelationshipProofEndpoint,
    pub claims: Vec<RelationshipProofClaim>,
    pub observations: Vec<AtlasObservationRecord>,
    pub snapshots: Vec<AtlasSnapshotRecord>,
    pub documents: Vec<AtlasDocumentRecord>,
    pub calculation_traces: Vec<CalculationTraceRecord>,
}

#[derive(Debug)]
pub enum RelationshipProofLoadError {
    NotFound,
    EndpointsNotFound,
    Database(sqlx::Error),
}

impl std::fmt::Display for RelationshipProofLoadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => formatter.write_str("relationship not found"),
            Self::EndpointsNotFound => formatter.write_str("relationship endpoints do not resolve"),
            Self::Database(error) => {
                write!(formatter, "failed to load relationship proof: {error}")
            }
        }
    }
}

impl std::error::Error for RelationshipProofLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::NotFound | Self::EndpointsNotFound => None,
        }
    }
}

impl From<sqlx::Error> for RelationshipProofLoadError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

async fn load_relationship_proof_data(
    pool: &SqlitePool,
    relationship_id: &str,
) -> Result<Option<RelationshipProofData>, RelationshipProofLoadError> {
    let mut transaction = pool.begin().await?;
    let Some(relationship) = sqlx::query_as::<_, AtlasAcceptedRelationshipRecord>(
        "SELECT id, subject_entity_id, predicate, object_entity_id, qualifiers, valid_from, valid_to, \
                recorded_at, retracted_at, acceptance_policy_version, status, lifecycle_state, materialized_at \
         FROM accepted_relationships WHERE id = $1",
    )
    .bind(relationship_id)
    .fetch_optional(&mut *transaction)
    .await?
    else {
        transaction.rollback().await?;
        return Ok(None);
    };
    let endpoint_ids = [
        relationship.subject_entity_id.clone(),
        relationship.object_entity_id.clone(),
    ];
    let endpoints = sqlx::query_as::<_, RelationshipProofEndpoint>(
        "SELECT id, record_kind, canonical_name, privacy_scope FROM evidence_entities \
         WHERE id IN (SELECT value FROM json_each($1)) ORDER BY id",
    )
    .bind(sqlx::types::Json(endpoint_ids.as_slice()))
    .fetch_all(&mut *transaction)
    .await?;
    let by_id = endpoints
        .into_iter()
        .map(|row| (row.id.clone(), row))
        .collect::<HashMap<_, _>>();
    let Some(subject) = by_id.get(&relationship.subject_entity_id).cloned() else {
        return Err(RelationshipProofLoadError::EndpointsNotFound);
    };
    let Some(object_entity) = by_id.get(&relationship.object_entity_id).cloned() else {
        return Err(RelationshipProofLoadError::EndpointsNotFound);
    };
    let link_rows = sqlx::query_as::<_, AtlasRelationshipClaimLinkRecord>(
        "SELECT relationship_id, claim_id FROM relationship_claim_links \
         WHERE relationship_id = $1 ORDER BY claim_id",
    )
    .bind(relationship_id)
    .fetch_all(&mut *transaction)
    .await?;
    let claim_ids = link_rows
        .iter()
        .map(|row| row.claim_id.clone())
        .collect::<Vec<_>>();
    let claim_rows = if claim_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as::<_, AtlasEvidenceClaimRecord>(
            "SELECT id, subject_entity_id, predicate, object_entity_id, object_value, qualifiers, \
                    valid_from, valid_to, recorded_at, retracted_at, asserted_by, evidence_class, status, method_version \
             FROM evidence_claims WHERE id IN (SELECT value FROM json_each($1)) ORDER BY id",
        )
        .bind(sqlx::types::Json(&claim_ids))
        .fetch_all(&mut *transaction)
        .await?
    };
    let claim_evidence_links = fetch_claim_evidence_links(&mut transaction, &claim_ids).await?;
    let mut observation_ids_by_claim = BTreeMap::<String, Vec<String>>::new();
    for link in &claim_evidence_links {
        observation_ids_by_claim
            .entry(link.claim_id.clone())
            .or_default()
            .push(link.observation_id.clone());
    }
    let claims = claim_rows
        .into_iter()
        .map(|claim| RelationshipProofClaim {
            observation_ids: observation_ids_by_claim
                .remove(&claim.id)
                .unwrap_or_default(),
            id: claim.id,
            subject_entity_id: claim.subject_entity_id,
            predicate: claim.predicate,
            object_entity_id: claim.object_entity_id,
            object_value: claim.object_value,
            qualifiers: claim.qualifiers,
            valid_from: claim.valid_from,
            valid_to: claim.valid_to,
            recorded_at: claim.recorded_at,
            retracted_at: claim.retracted_at,
            asserted_by: claim.asserted_by,
            evidence_class: claim.evidence_class,
            status: claim.status,
            method_version: claim.method_version,
        })
        .collect::<Vec<_>>();
    let observation_ids = claim_evidence_links
        .iter()
        .map(|row| row.observation_id.clone())
        .collect::<Vec<_>>();
    let observations = fetch_observations(&mut transaction, &observation_ids).await?;
    let snapshot_ids = observations
        .iter()
        .map(|row| row.snapshot_id.clone())
        .collect::<Vec<_>>();
    let snapshots = fetch_snapshots(&mut transaction, &snapshot_ids).await?;
    let document_ids = snapshots
        .iter()
        .map(|row| row.document_id.clone())
        .collect::<Vec<_>>();
    let documents = fetch_documents(&mut transaction, &document_ids).await?;
    let calculation_traces = sqlx::query_as::<_, CalculationTraceRecord>(
        "SELECT id, relationship_id, measurement_name, input_claim_ids, subgraph, algorithm_version, result, created_at \
         FROM calculation_traces WHERE relationship_id = $1 ORDER BY id",
    )
    .bind(relationship_id)
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(Some(RelationshipProofData {
        relationship,
        subject,
        object_entity,
        claims,
        observations,
        snapshots,
        documents,
        calculation_traces,
    }))
}

impl Database {
    pub async fn load_relationship_proof_data(
        &self,
        relationship_id: &str,
    ) -> Result<Option<RelationshipProofData>, RelationshipProofLoadError> {
        load_relationship_proof_data(&self.pool, relationship_id).await
    }
}
