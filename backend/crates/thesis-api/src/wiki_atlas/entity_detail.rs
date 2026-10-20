//! `GET /api/wiki/atlas/entities/{entity_id}`: the full Atlas inspector record.
//!
//! Mirrors `get_atlas_entity` in `backend/app/services/atlas_entity.py`.

use std::collections::HashSet;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{NaiveDateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use super::dossier::{build_dossier_sections, DossierSection};
use super::entity_details::entity_details;
use super::graph::connections::{
    collect_connections_unsorted, connection_filters, entity_not_found, normalize_entity_id_alias,
    sort_connections,
};
use super::graph::projection::legacy::catalog_name_for_outlet_id;
use super::graph::{build_response, project};
use super::ownership_context::ownership_context;
use super::{
    AtlasConfidenceTier, AtlasConnectionResponse, AtlasEntityType, AtlasEvidenceRefResponse,
    AtlasGraphFiltersInput, AtlasGraphResponse,
};
use crate::AppState;

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = AtlasEntityRecord)]
pub(crate) struct AtlasEntityRecordResponse {
    id: String,
    entity_type: AtlasEntityType,
    label: String,
    #[schema(required = false)]
    subtitle: Option<String>,
    #[schema(required = false)]
    country_code: Option<String>,
    #[schema(required = false)]
    status: Option<String>,
    #[schema(required = false)]
    confidence_tier: Option<AtlasConfidenceTier>,
    #[schema(required = false)]
    last_verified_at: Option<NaiveDateTime>,
    #[schema(required = false)]
    profile_path: Option<String>,
    #[schema(required = false)]
    #[schema(schema_with = super::free_form_object_schema)]
    details: Value,
    #[schema(required = false)]
    entity_kind: Option<String>,
    #[schema(required = false)]
    dossier_sections: Vec<DossierSection>,
    #[schema(required = false)]
    evidence: Vec<AtlasEvidenceRefResponse>,
    #[schema(required = false)]
    connections: Vec<AtlasConnectionResponse>,
}

/// The wide outlet/organization/person projection used for chains and control walks.
fn ownership_filters() -> AtlasGraphFiltersInput {
    AtlasGraphFiltersInput {
        entity_types: vec![
            AtlasEntityType::Outlet,
            AtlasEntityType::Organization,
            AtlasEntityType::Person,
        ],
        limit_nodes: Some(600),
        limit_edges: 2500,
        include_evidence_preview: false,
        ..AtlasGraphFiltersInput::default()
    }
}

/// Preview evidence of every connection in encounter order, deduplicated by id.
fn deduplicated_evidence(connections: &[AtlasConnectionResponse]) -> Vec<AtlasEvidenceRefResponse> {
    let mut seen = HashSet::new();
    connections
        .iter()
        .flat_map(|item| item.edge.evidence_preview.iter())
        .filter(|evidence| seen.insert(evidence.id.as_str()))
        .cloned()
        .collect()
}

fn internal_error() -> Response {
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

#[utoipa::path(
    get,
    path = "/api/wiki/atlas/entities/{entity_id}",
    operation_id = "get_atlas_entity_record_api_wiki_atlas_entities__entity_id__get",
    params(("entity_id" = String, Path, description = "Atlas entity ID")),
    responses(
        (status = 200, description = "Successful Response", body = AtlasEntityRecordResponse), (status = 422, description = "Validation Error", body = crate::models::HttpValidationError)),
    tag = "wiki-atlas",
    summary = "Get Atlas Entity Record",
    description = "Return the full inspector record for one Atlas entity."
)]
pub(crate) async fn get_entity_record(
    State(state): State<AppState>,
    Path(raw_entity_id): Path<String>,
) -> Response {
    let entity_id = normalize_entity_id_alias(raw_entity_id);
    let generated_at = Utc::now();
    let as_of = generated_at.naive_utc();
    let filters = connection_filters(&entity_id);
    let reporter_limit = filters.limit_nodes.map(|limit| limit.clamp(50, 600));
    let Ok(projection) = state
        .database
        .load_atlas_projection_data(as_of, as_of, reporter_limit)
        .await
    else {
        return internal_error();
    };
    let graph = build_response(
        project(&projection, &filters, as_of, as_of),
        filters,
        generated_at,
    );
    let Some(node) = graph
        .nodes
        .iter()
        .find(|node| node.id == entity_id)
        .cloned()
    else {
        return entity_not_found();
    };
    let neighborhood_nodes = graph.nodes.clone();

    let mut connections = collect_connections_unsorted(graph, &entity_id);
    let evidence = deduplicated_evidence(&connections);
    sort_connections(&mut connections);

    let catalog_name = catalog_name_for_outlet_id(&entity_id);
    let Ok(data) = state
        .database
        .load_atlas_entity_detail_data(&entity_id, catalog_name.as_deref())
        .await
    else {
        return internal_error();
    };
    let Ok(classes) = state.database.entity_class_map().await else {
        return internal_error();
    };
    let ownership = ownership_graph_context(
        &entity_id,
        &projection,
        generated_at,
        &neighborhood_nodes,
        &classes,
    );
    let Some(built) = entity_details(&entity_id, data.as_ref(), &connections, ownership) else {
        return entity_not_found();
    };
    let sections = build_dossier_sections(&entity_id, &built.details, &connections);
    Json(AtlasEntityRecordResponse {
        id: node.id,
        entity_type: node.entity_type,
        label: node.label,
        subtitle: node.subtitle,
        country_code: node.country_code,
        status: node.status,
        confidence_tier: node.confidence_tier,
        last_verified_at: built.last_verified_at.or(node.updated_at),
        profile_path: node.profile_path,
        details: Value::Object(built.details),
        entity_kind: built.entity_kind,
        dossier_sections: sections,
        evidence,
        connections,
    })
    .into_response()
}

fn ownership_graph_context(
    entity_id: &str,
    projection: &thesis_db::AtlasProjectionData,
    generated_at: chrono::DateTime<Utc>,
    neighborhood_nodes: &[super::AtlasNodeResponse],
    classes: &super::ownership_context::EntityClasses,
) -> serde_json::Map<String, Value> {
    if entity_id.starts_with("reporter:") {
        return serde_json::Map::new();
    }
    let as_of = generated_at.naive_utc();
    let filters = ownership_filters();
    let AtlasGraphResponse { nodes, edges, .. } = build_response(
        project(projection, &filters, as_of, as_of),
        filters,
        generated_at,
    );
    ownership_context(entity_id, &nodes, &edges, neighborhood_nodes, classes)
}
