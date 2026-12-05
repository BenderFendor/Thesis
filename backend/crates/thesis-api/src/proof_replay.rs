//! Exercise persisted proof-corpus measurements and the public Atlas dossier projection.

use std::collections::{BTreeMap, BTreeSet};

use axum::body::{to_bytes, Body};
use axum::http::Request;
use axum::Router;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use thesis_db::Database;
use tower::ServiceExt;

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MEASUREMENTS: [&str; 6] = [
    "publication_cadence",
    "corrections_retractions",
    "byline_coauthor_network",
    "original_vs_syndicated",
    "reporter_movement",
    "ownership_concentration",
];

/// Seed the same configured outlet identities used by the native publication worker.
/// No claims are accepted and no network calls are made.
pub async fn seed_catalog_publications(database: &Database) -> Result<(), sqlx::Error> {
    let mut rows = BTreeMap::new();
    for source in crate::source_catalog::configured_catalog() {
        let base = source
            .name
            .split(" - ")
            .next()
            .unwrap_or(&source.name)
            .trim();
        rows.entry(base)
            .or_insert_with(|| thesis_db::PublicationWrite {
                source_name: base.to_owned(),
                catalog_key: thesis_search::entity_id::stable_source_id(base),
                domain: reqwest::Url::parse(&source.site_url).ok().and_then(|url| {
                    url.host_str()
                        .map(thesis_ingest::source_url_guard::normalize_host)
                }),
                qid: None,
            });
    }
    database
        .sync_catalog_publications(&rows.into_values().collect::<Vec<_>>())
        .await?;
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectionError {
    #[error("proof projection request could not be constructed: {0}")]
    Request(#[from] axum::http::Error),
    #[error("proof projection response could not be read: {0}")]
    Body(#[from] axum::Error),
    #[error("proof projection response did not match its contract: {0}")]
    Contract(#[from] serde_json::Error),
    #[error("{path} returned HTTP {status}")]
    Http { path: String, status: u16 },
    #[error("{0}")]
    Assertion(&'static str),
}

#[derive(Debug, Serialize)]
pub struct ProjectionReport {
    pub measurements: Vec<String>,
    pub dossier_api_exercised: bool,
    pub dossier_entity_id: String,
}

#[derive(Deserialize)]
struct MeasurementsResponse {
    measurements: Vec<Measurement>,
}

#[derive(Deserialize)]
struct Measurement {
    measurement_name: String,
    algorithm_version: String,
}

#[derive(Deserialize)]
struct GraphResponse {
    nodes: Vec<GraphNode>,
}

#[derive(Deserialize)]
struct GraphNode {
    id: String,
    label: String,
    entity_type: String,
}

#[derive(Deserialize)]
struct DossierResponse {
    dossier_sections: Vec<DossierSection>,
}

#[derive(Deserialize)]
struct DossierSection {
    key: String,
    statements: Vec<DossierStatement>,
}

#[derive(Deserialize)]
struct DossierStatement {
    answer: String,
    state: String,
    lifecycle_state: Option<String>,
}

async fn get_json<T: DeserializeOwned>(app: &Router, path: &str) -> Result<T, ProjectionError> {
    let response = app
        .clone()
        .oneshot(Request::builder().uri(path).body(Body::empty())?)
        .await
        .unwrap_or_else(|never| match never {});
    if !response.status().is_success() {
        return Err(ProjectionError::Http {
            path: path.to_owned(),
            status: response.status().as_u16(),
        });
    }
    let bytes = to_bytes(response.into_body(), MAX_RESPONSE_BYTES).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn section<'a>(
    dossier: &'a DossierResponse,
    key: &str,
) -> Result<&'a DossierSection, ProjectionError> {
    dossier
        .dossier_sections
        .iter()
        .find(|section| section.key == key)
        .ok_or(ProjectionError::Assertion(
            "required dossier section is absent",
        ))
}

fn assert_dossier(dossier: &DossierResponse) -> Result<(), ProjectionError> {
    let summary = section(dossier, "summary")?;
    let owner = summary
        .statements
        .first()
        .ok_or(ProjectionError::Assertion(
            "CNN dossier has no current owner statement",
        ))?;
    if owner.answer != "Warner Bros. Discovery" || owner.state != "known" {
        return Err(ProjectionError::Assertion(
            "CNN dossier did not retain the evidenced current Warner Bros. Discovery owner",
        ));
    }
    let ownership = section(dossier, "ownership_control")?;
    if !ownership.statements.iter().any(|statement| {
        statement.answer == "Paramount Skydance"
            && statement.lifecycle_state.as_deref() == Some("proposed")
    }) {
        return Err(ProjectionError::Assertion(
            "CNN dossier did not separate the proposed Paramount Skydance transaction",
        ));
    }
    if summary
        .statements
        .iter()
        .any(|statement| statement.answer == "Ellison-controlled entities")
    {
        return Err(ProjectionError::Assertion(
            "CNN dossier promoted the unsupported Ellison ownership shortcut",
        ));
    }
    Ok(())
}

/// Use the same registered handlers as API consumers, without opening a network listener.
/// The supplied database must already contain the successfully replayed frozen corpus.
pub async fn verify_projections(database: Database) -> Result<ProjectionReport, ProjectionError> {
    let app = crate::router(database);
    let response: MeasurementsResponse =
        get_json(&app, "/api/wiki/atlas/analysis/media-measurements").await?;
    let names: BTreeSet<&str> = response
        .measurements
        .iter()
        .map(|measurement| measurement.measurement_name.as_str())
        .collect();
    if names != BTreeSet::from(MEASUREMENTS)
        || response.measurements.len() != MEASUREMENTS.len()
        || response
            .measurements
            .iter()
            .any(|measurement| measurement.algorithm_version.is_empty())
    {
        return Err(ProjectionError::Assertion(
            "replay did not produce the six distinct versioned media measurements",
        ));
    }
    let graph: GraphResponse = get_json(
        &app,
        "/api/wiki/atlas/graph?entity_types=outlet,organization,person&limit_nodes=600&limit_edges=2500",
    )
    .await?;
    let cnn = graph
        .nodes
        .into_iter()
        .find(|node| node.label == "CNN" && node.entity_type == "outlet")
        .ok_or(ProjectionError::Assertion(
            "CNN publication is absent from the Atlas graph",
        ))?;
    let dossier: DossierResponse =
        get_json(&app, &format!("/api/wiki/atlas/entities/{}", cnn.id)).await?;
    assert_dossier(&dossier)?;
    Ok(ProjectionReport {
        measurements: response
            .measurements
            .into_iter()
            .map(|measurement| measurement.measurement_name)
            .collect(),
        dossier_api_exercised: true,
        dossier_entity_id: cnn.id,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use sqlx::SqlitePool;
    use thesis_db::proof_corpus_replay::{replay_corpus_on_pool, ReplayMode};

    use super::{seed_catalog_publications, verify_projections};

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn frozen_replay_preserves_current_owner_proposal_and_six_measurements(pool: SqlitePool) {
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/evidence_corpus");
        seed_catalog_publications(&thesis_db::Database::from_pool(pool.clone()))
            .await
            .expect("native catalog publication identities");
        let replay = replay_corpus_on_pool(&pool, &corpus, ReplayMode::Development)
            .await
            .expect("offline development replay");
        assert!(
            !replay.release_eligible,
            "development replay is never release approval"
        );
        let report = verify_projections(thesis_db::Database::from_pool(pool.clone()))
            .await
            .expect("persisted measurements and CNN dossier invariants");
        assert!(report.dossier_api_exercised);
        let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calculation_traces")
            .fetch_one(&pool)
            .await
            .expect("persisted traces");
        assert_eq!(stored, 6);
    }
}
