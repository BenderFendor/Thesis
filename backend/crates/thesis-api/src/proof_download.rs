//! `GET /api/wiki/evidence/relationships/{relationship_id}/proof`: the zipped proof bundle.
//!
//! Mirrors `download_relationship_proof` in `backend/app/api/routes/wiki_evidence.py`.

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use thesis_db::RelationshipProofLoadError;
use utoipa::IntoParams;

use crate::claims::authorize_materialization;
use crate::models::{HttpValidationError, ValidationError, ValidationLocation};
use crate::proof_bundle::{build_proof_bundle, ProofOptions};
use crate::relationships::{effective_timestamp, max_length_error, parse_optional_datetime};
use crate::AppState;

const DEFAULT_DATASET_SNAPSHOT: &str = "working-tree";
const MAX_DATASET_SNAPSHOT: usize = 128;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct ProofQueryParameters {
    #[param(required = false, value_type = NaiveDateTime, nullable = true)]
    as_of: Option<String>,
    #[param(required = false, value_type = NaiveDateTime, nullable = true)]
    known_at: Option<String>,
    #[param(required = false, max_length = 128, default = "working-tree")]
    dataset_snapshot: Option<String>,
}

fn detail(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"detail": message}))).into_response()
}

fn query_error(uri: &Uri) -> HttpValidationError {
    HttpValidationError {
        detail: vec![ValidationError {
            loc: vec![ValidationLocation::Text("query".to_owned())],
            msg: "Invalid query string".to_owned(),
            error_type: "query_parsing".to_owned(),
            input: Value::String(uri.query().unwrap_or_default().to_owned()),
            ctx: None,
        }],
    }
}

fn parse_query(uri: &Uri) -> Result<ProofQuery, HttpValidationError> {
    let Query(values) =
        Query::<ProofQueryParameters>::try_from_uri(uri).map_err(|_| query_error(uri))?;
    let as_of = parse_optional_datetime(values.as_of.as_deref(), "as_of")?;
    let known_at = parse_optional_datetime(values.known_at.as_deref(), "known_at")?;
    let dataset_snapshot = values
        .dataset_snapshot
        .unwrap_or_else(|| DEFAULT_DATASET_SNAPSHOT.to_owned());
    if dataset_snapshot.chars().count() > MAX_DATASET_SNAPSHOT {
        return Err(max_length_error(
            "dataset_snapshot",
            &dataset_snapshot,
            MAX_DATASET_SNAPSHOT,
        ));
    }
    Ok(ProofQuery {
        as_of,
        known_at,
        dataset_snapshot,
    })
}

struct ProofQuery {
    as_of: Option<NaiveDateTime>,
    known_at: Option<NaiveDateTime>,
    dataset_snapshot: String,
}

#[utoipa::path(
    get,
    path = "/api/wiki/evidence/relationships/{relationship_id}/proof",
    operation_id = "download_relationship_proof_api_wiki_evidence_relationships__relationship_id__proof_get",
    tag = "wiki-evidence",
    summary = "Download Relationship Proof",
    description = "Download the zipped proof bundle for an accepted relationship.\n\nProofs for relationships involving a non-public (privacy-scoped) entity\nrequire the same operator token as materialization — public-outlet\nownership proofs stay freely downloadable, but proofs touching restricted\nentities must not be exposed to anonymous callers.",
    params(
        ("relationship_id" = String, Path, description = "Accepted relationship ID"),
        ProofQueryParameters,
        ("X-Scoop-Materialize-Token" = Option<String>, Header, description = "Operator secret")
    ),
    responses(
        (status = 200, description = "Successful Response", content_type = "application/json", body = Value),
        (status = 422, description = "Validation Error", body = HttpValidationError)
    )
)]
pub(crate) async fn download_relationship_proof(
    State(state): State<AppState>,
    Path(relationship_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let query = match parse_query(&uri) {
        Ok(query) => query,
        Err(error) => return error.into_response(),
    };

    let data = match state
        .database
        .load_relationship_proof_data(&relationship_id)
        .await
    {
        Ok(Some(data)) => data,
        Ok(None) | Err(RelationshipProofLoadError::NotFound) => {
            return detail(StatusCode::NOT_FOUND, "relationship not found");
        }
        Err(RelationshipProofLoadError::EndpointsNotFound) => {
            return detail(
                StatusCode::NOT_FOUND,
                "relationship endpoints do not resolve",
            );
        }
        Err(RelationshipProofLoadError::Database(error)) => {
            tracing::error!(%error, "proof bundle load failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let restricted = [&data.subject, &data.object_entity]
        .iter()
        .any(|entity| entity.privacy_scope != "public");
    if restricted {
        let configured = std::env::var("SCOOP_MATERIALIZE_TOKEN").ok();
        let supplied = headers
            .get("X-Scoop-Materialize-Token")
            .and_then(|value| value.to_str().ok());
        if let Err(error) = authorize_materialization(configured.as_deref(), supplied) {
            return error.into_response();
        }
    }
    let options = ProofOptions {
        as_of: effective_timestamp(query.as_of),
        known_at: effective_timestamp(query.known_at),
        generated_at: Utc::now(),
        commit_sha: std::env::var("SCOOP_COMMIT_SHA").unwrap_or_else(|_| "unknown".to_owned()),
        dataset_snapshot: query.dataset_snapshot,
    };
    match build_proof_bundle(&data, options) {
        Ok(content) => {
            let disposition = format!("attachment; filename=\"scoop-proof-{relationship_id}.zip\"");
            let mut response = (StatusCode::OK, content).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/zip"),
            );
            if let Ok(value) = HeaderValue::from_str(&disposition) {
                response
                    .headers_mut()
                    .insert(header::CONTENT_DISPOSITION, value);
            }
            response
        }
        Err(error) => detail(StatusCode::NOT_FOUND, &error.0),
    }
}
