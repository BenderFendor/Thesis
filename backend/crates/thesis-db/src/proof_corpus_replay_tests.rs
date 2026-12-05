use super::{replay_corpus_on_pool, ReplayMode};
use crate::sqlx::SqlitePool;
use std::path::Path;

#[sqlx::test(migrations = "./migrations")]
async fn frozen_corpus_uses_production_adapters_review_and_materialization(pool: SqlitePool) {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/evidence_corpus");
    let report = replay_corpus_on_pool(&pool, &corpus, ReplayMode::Development)
        .await
        .expect("all frozen cases replay through production adapters");
    assert_eq!(report.status, "database_replay_passed");
    assert_eq!(report.case_count, 20);
    assert_eq!(report.capture_count, 22);
    assert!(!report.release_eligible);
    assert!(!report.independent_reviews_validated);
    assert!(report.aggregate_assertions_passed);
    assert!(report.all_expected_claims_materialized);
    assert_eq!(report.counts.documents, 22);
    assert_eq!(report.counts.snapshots, 22);
    assert_eq!(report.counts.observations, 22);
    assert_eq!(report.counts.claims, 22);
    assert_eq!(report.counts.claim_evidence_links, 22);
    assert_eq!(report.counts.accepted_claims, 22);
    assert_eq!(report.counts.candidate_claims, 0);
    assert_eq!(report.counts.accepted_relationships, 22);
    assert!(!report.cnn_entity_id.is_empty());
    assert_eq!(report.cases.len(), 20);
    assert!(report.cases.iter().all(|case| {
        case.claim_ids.len() == case.accepted_claim_ids.len()
            && case.claim_ids.len() == case.relationship_ids.len()
            && case.rejection_reasons.is_empty()
            && !case.claim_bundle.is_empty()
    }));
}

#[sqlx::test(migrations = "./migrations")]
async fn missing_independent_review_blocks_release_before_database_mutation(pool: SqlitePool) {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/evidence_corpus");
    let error = replay_corpus_on_pool(&pool, &corpus, ReplayMode::Release)
        .await
        .expect_err("pending reviewer metadata blocks release replay");
    assert!(error
        .to_string()
        .contains("independent reviewer signoff missing"));
    let documents: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM evidence_documents")
        .fetch_one(&pool)
        .await
        .expect("evidence documents count");
    assert_eq!(documents, 0);
}
