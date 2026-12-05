//! Database-backed offline replay for every frozen proof-corpus adapter.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{FromRow, SqlitePool};
use thesis_evidence::corpus::{self, CorpusError, CorpusValidation};

use crate::{sha256_hex, CapturedEvidence, ClaimReviewOutcome, Database, StatementOutcome};

const DEVELOPMENT_REVIEWER: &str = "development replay only; not independent review";
const EXPECTED_COUNT_KEYS: [&str; 3] = ["documents", "observations", "claims"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayMode {
    /// Require the independent reviewer gate before any database work.
    Release,
    /// Exercise adapters and policy in a disposable database without release eligibility.
    Development,
}

impl ReplayMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Development => "development",
        }
    }

    fn release_eligible(self, validation: &CorpusValidation) -> bool {
        self == Self::Release && validation.approved_review_count == validation.case_count
    }
}

#[derive(Debug)]
pub enum ReplayError {
    Corpus(CorpusError),
    Database(sqlx::Error),
    Schema(String),
    InvalidInput(String),
    Assertion(String),
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corpus(error) => write!(formatter, "{error}"),
            Self::Database(error) => write!(formatter, "database replay failed: {error}"),
            Self::Schema(error) => write!(formatter, "database schema is not ready: {error}"),
            Self::InvalidInput(error) => write!(formatter, "invalid replay input: {error}"),
            Self::Assertion(error) => write!(formatter, "replay assertion failed: {error}"),
        }
    }
}

impl std::error::Error for ReplayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Corpus(error) => Some(error),
            Self::Database(error) => Some(error),
            Self::Schema(_) | Self::InvalidInput(_) | Self::Assertion(_) => None,
        }
    }
}

impl From<CorpusError> for ReplayError {
    fn from(error: CorpusError) -> Self {
        Self::Corpus(error)
    }
}

impl From<sqlx::Error> for ReplayError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ReplayCounts {
    pub documents: i64,
    pub snapshots: i64,
    pub observations: i64,
    pub claims: i64,
    pub claim_evidence_links: i64,
    pub accepted_claims: i64,
    pub candidate_claims: i64,
    pub accepted_relationships: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReplayClaimBundle {
    pub claim_id: String,
    pub subject_entity_id: String,
    pub predicate: String,
    pub object_entity_id: Option<String>,
    pub object_value: Option<Value>,
    pub qualifiers: Value,
    pub evidence_class: String,
    pub status: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReplayCaseResult {
    pub case_id: String,
    pub adapter: String,
    pub claims_created: usize,
    pub candidates: usize,
    pub accepted_after_policy: usize,
    pub rejection_reasons: Vec<String>,
    pub claim_ids: Vec<String>,
    pub accepted_claim_ids: Vec<String>,
    pub relationship_ids: Vec<String>,
    pub claim_bundle: Vec<ReplayClaimBundle>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReplayReport {
    /// This status covers the database stage. The API wrapper adds measurements and dossier checks.
    pub status: &'static str,
    pub replay_mode: &'static str,
    pub corpus_version: String,
    pub case_count: usize,
    pub capture_count: usize,
    pub network_access: bool,
    pub schema_ready: bool,
    pub independent_reviews_validated: bool,
    pub approved_review_count: usize,
    pub release_eligible: bool,
    pub aggregate_assertions_passed: bool,
    pub all_expected_claims_materialized: bool,
    pub expected_counts: BTreeMap<String, i64>,
    pub counts: ReplayCounts,
    /// The persisted evidence entity id for CNN, for the API layer to resolve into an Atlas outlet id.
    pub cnn_entity_id: String,
    pub cases: Vec<ReplayCaseResult>,
}

#[derive(Deserialize)]
struct CorpusManifest {
    network_access: bool,
    #[serde(default)]
    expected_counts: BTreeMap<String, i64>,
    cases: Vec<CorpusCase>,
}

#[derive(Deserialize)]
struct CorpusCase {
    case_id: String,
    adapter: String,
    records: Vec<Value>,
    captures: Vec<CorpusCapture>,
    expectations: Vec<Value>,
    review: Option<CorpusReview>,
}

#[derive(Deserialize)]
struct CorpusCapture {
    path: String,
    sha256: String,
    source_url: String,
    retrieved_at: String,
    http_status: i32,
    content_type: Option<String>,
}

#[derive(Deserialize)]
struct CorpusReview {
    status: String,
    reviewer: Option<String>,
}

struct PreparedCorpus {
    validation: CorpusValidation,
    expected_counts: BTreeMap<String, i64>,
    cases: Vec<PreparedCase>,
}

struct PreparedCase {
    case_id: String,
    adapter: String,
    records: Vec<Value>,
    expectations: Vec<Value>,
    reviewer: String,
    captures: Vec<PreparedCapture>,
}

struct PreparedCapture {
    source_url: String,
    raw: Vec<u8>,
    retrieved_at: NaiveDateTime,
    http_status: i32,
    content_type: Option<String>,
}

#[derive(FromRow)]
struct ReplayClaimRow {
    claim_id: String,
    subject_entity_id: String,
    subject_name: String,
    predicate: String,
    object_entity_id: Option<String>,
    object_name: Option<String>,
    object_value: Option<Json<Value>>,
    qualifiers: Json<Value>,
    evidence_class: String,
    status: String,
}

/// Validate all frozen inputs before reading or changing the target database, then run the
/// production adapters, review queue, acceptance policy, and materialization path.
///
/// The caller must supply a migrated, disposable PostgreSQL database. Existing evidence data is
/// rejected so this function cannot replay into an application database by accident.
pub async fn replay_corpus_on_pool(
    pool: &SqlitePool,
    corpus_root: &Path,
    mode: ReplayMode,
) -> Result<ReplayReport, ReplayError> {
    let prepared = prepare_corpus(corpus_root, mode)?;
    let database = Database::from_pool(pool.clone());
    database
        .check_schema_readiness()
        .await
        .map_err(|error| ReplayError::Schema(error.to_string()))?;
    ensure_empty_evidence_spine(pool).await?;

    let release_eligible = mode.release_eligible(&prepared.validation);
    let mut cases = Vec::with_capacity(prepared.cases.len());
    let mut replayed_claim_ids = Vec::new();
    for case in &prepared.cases {
        let case_result = replay_case(pool, &database, case).await?;
        replayed_claim_ids.extend(case_result.claim_ids.iter().cloned());
        cases.push(case_result);
    }

    let counts = load_counts(pool).await?;
    assert_aggregate_counts(&counts, &prepared.expected_counts)?;
    let all_expected_claims_materialized = cases.iter().all(|case| {
        !case.claim_ids.is_empty()
            && case.claim_ids.len() == case.accepted_claim_ids.len()
            && case.claim_ids.len() == case.relationship_ids.len()
            && case.rejection_reasons.is_empty()
    });
    if !all_expected_claims_materialized {
        return Err(ReplayError::Assertion(
            "one or more expected claims were not accepted and materialized".to_owned(),
        ));
    }
    let cnn_entity_id = sqlx::query_scalar::<_, String>(
        "SELECT id FROM evidence_entities WHERE canonical_name = 'CNN' AND status <> 'merged' \
         ORDER BY created_at, id LIMIT 1",
    )
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| ReplayError::Assertion("CNN evidence entity was not persisted".to_owned()))?;
    if replayed_claim_ids.len() != counts.claims as usize {
        return Err(ReplayError::Assertion(format!(
            "case claims totaled {}, but database contains {} claims",
            replayed_claim_ids.len(),
            counts.claims
        )));
    }

    Ok(ReplayReport {
        status: "database_replay_passed",
        replay_mode: mode.as_str(),
        corpus_version: prepared.validation.version,
        case_count: prepared.validation.case_count,
        capture_count: prepared.validation.capture_count,
        network_access: false,
        schema_ready: true,
        independent_reviews_validated: release_eligible,
        approved_review_count: prepared.validation.approved_review_count,
        release_eligible,
        aggregate_assertions_passed: true,
        all_expected_claims_materialized,
        expected_counts: prepared.expected_counts,
        counts,
        cnn_entity_id,
        cases,
    })
}

fn prepare_corpus(root: &Path, mode: ReplayMode) -> Result<PreparedCorpus, ReplayError> {
    let manifest_path = root.join("manifest.json");
    let bytes = fs::read(&manifest_path).map_err(|error| {
        ReplayError::InvalidInput(format!(
            "cannot read corpus manifest {}: {error}",
            manifest_path.display()
        ))
    })?;
    let manifest_value: Value = serde_json::from_slice(&bytes).map_err(|error| {
        ReplayError::InvalidInput(format!("cannot parse corpus manifest: {error}"))
    })?;
    let validation = match mode {
        ReplayMode::Release => corpus::validate_corpus_manifest(root, &manifest_value)?,
        ReplayMode::Development => {
            corpus::validate_corpus_manifest_for_development(root, &manifest_value)?
        }
    };
    let manifest: CorpusManifest = serde_json::from_value(manifest_value).map_err(|error| {
        ReplayError::InvalidInput(format!("cannot parse corpus manifest: {error}"))
    })?;
    if manifest.network_access {
        return Err(ReplayError::InvalidInput(
            "manifest must explicitly disable network access".to_owned(),
        ));
    }
    validate_expected_count_keys(&manifest.expected_counts)?;
    let canonical_root = root.canonicalize().map_err(|error| {
        ReplayError::InvalidInput(format!(
            "cannot resolve corpus root {}: {error}",
            root.display()
        ))
    })?;
    let cases = manifest
        .cases
        .into_iter()
        .map(|case| prepare_case(&canonical_root, case, mode))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PreparedCorpus {
        validation,
        expected_counts: manifest.expected_counts,
        cases,
    })
}

fn prepare_case(
    canonical_root: &Path,
    case: CorpusCase,
    mode: ReplayMode,
) -> Result<PreparedCase, ReplayError> {
    if !supported_adapter(&case.adapter) {
        return Err(ReplayError::InvalidInput(format!(
            "{}: unsupported adapter {}",
            case.case_id, case.adapter
        )));
    }
    if case.records.is_empty() {
        return Err(ReplayError::InvalidInput(format!(
            "{}: no replay records",
            case.case_id
        )));
    }
    if case.captures.is_empty() {
        return Err(ReplayError::InvalidInput(format!(
            "{}: no immutable captures",
            case.case_id
        )));
    }
    if case.expectations.is_empty() {
        return Err(ReplayError::InvalidInput(format!(
            "{}: reviewed expectations missing",
            case.case_id
        )));
    }
    let reviewer = reviewer_for_case(&case, mode)?;
    validate_expectations(&case.case_id, &case.expectations)?;
    for record in &case.records {
        if !record.is_object() {
            return Err(ReplayError::InvalidInput(format!(
                "{}: replay record must be a JSON object",
                case.case_id
            )));
        }
        let index = capture_index(&case.case_id, record)?;
        if index >= case.captures.len() {
            return Err(ReplayError::InvalidInput(format!(
                "{}: record references missing capture {index}",
                case.case_id
            )));
        }
    }
    let captures = case
        .captures
        .into_iter()
        .map(|capture| prepare_capture(canonical_root, &case.case_id, capture))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PreparedCase {
        case_id: case.case_id,
        adapter: case.adapter,
        records: case.records,
        expectations: case.expectations,
        reviewer,
        captures,
    })
}

fn reviewer_for_case(case: &CorpusCase, mode: ReplayMode) -> Result<String, ReplayError> {
    if mode == ReplayMode::Development {
        return Ok(DEVELOPMENT_REVIEWER.to_owned());
    }
    let reviewer = case
        .review
        .as_ref()
        .filter(|review| review.status == "approved")
        .and_then(|review| review.reviewer.as_deref())
        .map(str::trim)
        .filter(|reviewer| !reviewer.is_empty())
        .ok_or_else(|| {
            ReplayError::InvalidInput(format!(
                "{}: independent reviewer signoff missing",
                case.case_id
            ))
        })?;
    Ok(reviewer.to_owned())
}

fn prepare_capture(
    canonical_root: &Path,
    case_id: &str,
    capture: CorpusCapture,
) -> Result<PreparedCapture, ReplayError> {
    if capture.http_status != 200 {
        return Err(ReplayError::InvalidInput(format!(
            "{case_id}: capture HTTP status was not 200"
        )));
    }
    let relative = Path::new(&capture.path);
    if relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(ReplayError::InvalidInput(format!(
            "{case_id}: unsafe capture path {}",
            capture.path
        )));
    }
    let path = canonical_root
        .join(relative)
        .canonicalize()
        .map_err(|error| {
            ReplayError::InvalidInput(format!(
                "{case_id}: cannot resolve capture {}: {error}",
                capture.path
            ))
        })?;
    if !path.starts_with(canonical_root) || !path.is_file() {
        return Err(ReplayError::InvalidInput(format!(
            "{case_id}: capture escapes corpus: {}",
            capture.path
        )));
    }
    let raw = fs::read(&path).map_err(|error| {
        ReplayError::InvalidInput(format!(
            "{case_id}: cannot read capture {}: {error}",
            capture.path
        ))
    })?;
    if !sha256_hex(&raw).eq_ignore_ascii_case(&capture.sha256) {
        return Err(ReplayError::InvalidInput(format!(
            "{case_id}: hash mismatch {}",
            capture.path
        )));
    }
    let retrieved_at = chrono::DateTime::parse_from_rfc3339(&capture.retrieved_at)
        .map_err(|error| {
            ReplayError::InvalidInput(format!(
                "{case_id}: invalid capture timestamp {}: {error}",
                capture.retrieved_at
            ))
        })?
        .naive_utc();
    if capture.source_url.trim().is_empty() {
        return Err(ReplayError::InvalidInput(format!(
            "{case_id}: capture source URL is missing"
        )));
    }
    Ok(PreparedCapture {
        source_url: capture.source_url,
        raw,
        retrieved_at,
        http_status: capture.http_status,
        content_type: capture.content_type,
    })
}

fn validate_expectations(case_id: &str, expectations: &[Value]) -> Result<(), ReplayError> {
    const STRING_FIELDS: [&str; 8] = [
        "predicate",
        "subject",
        "object",
        "lifecycle_state",
        "acceptance_status",
        "forbidden_predicate",
        "forbidden_subject",
        "forbidden_object",
    ];
    for expectation in expectations {
        let Some(fields) = expectation.as_object() else {
            return Err(ReplayError::InvalidInput(format!(
                "{case_id}: expectation must be a JSON object"
            )));
        };
        for field in STRING_FIELDS {
            if fields
                .get(field)
                .is_some_and(|value| !value.is_null() && !value.is_string())
            {
                return Err(ReplayError::InvalidInput(format!(
                    "{case_id}: expectation field {field} must be a string"
                )));
            }
        }
        if ![
            "predicate",
            "forbidden_predicate",
            "forbidden_subject",
            "forbidden_object",
        ]
        .iter()
        .any(|field| fields.get(*field).and_then(Value::as_str).is_some())
        {
            return Err(ReplayError::InvalidInput(format!(
                "{case_id}: expectation has no assertion"
            )));
        }
    }
    Ok(())
}

fn validate_expected_count_keys(expected: &BTreeMap<String, i64>) -> Result<(), ReplayError> {
    if expected
        .keys()
        .any(|key| !EXPECTED_COUNT_KEYS.contains(&key.as_str()))
    {
        return Err(ReplayError::InvalidInput(
            "expected_counts contains an unsupported aggregate".to_owned(),
        ));
    }
    for key in EXPECTED_COUNT_KEYS {
        match expected.get(key) {
            Some(count) if *count >= 0 => {}
            Some(_) => {
                return Err(ReplayError::InvalidInput(format!(
                    "expected count {key} must not be negative"
                )));
            }
            None => {
                return Err(ReplayError::InvalidInput(format!(
                    "expected count {key} is missing"
                )));
            }
        }
    }
    Ok(())
}

fn supported_adapter(adapter: &str) -> bool {
    matches!(
        adapter,
        "corporate_records" | "article_records" | "fcc" | "sponsorship"
    )
}

fn capture_index(case_id: &str, record: &Value) -> Result<usize, ReplayError> {
    let Some(value) = record.get("capture_index") else {
        return Ok(0);
    };
    let index = value.as_u64().ok_or_else(|| {
        ReplayError::InvalidInput(format!(
            "{case_id}: record capture_index must be a non-negative integer"
        ))
    })?;
    usize::try_from(index).map_err(|_| {
        ReplayError::InvalidInput(format!("{case_id}: record capture_index is too large"))
    })
}

async fn ensure_empty_evidence_spine(pool: &SqlitePool) -> Result<(), ReplayError> {
    let has_data = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM evidence_documents) \
         OR EXISTS (SELECT 1 FROM document_snapshots) \
         OR EXISTS (SELECT 1 FROM evidence_observations) \
         OR EXISTS (SELECT 1 FROM evidence_claims) \
         OR EXISTS (SELECT 1 FROM claim_evidence_links) \
         OR EXISTS (SELECT 1 FROM accepted_relationships)",
    )
    .fetch_one(pool)
    .await?;
    if has_data {
        return Err(ReplayError::InvalidInput(
            "proof-corpus replay requires an empty evidence spine in a disposable database"
                .to_owned(),
        ));
    }
    Ok(())
}

async fn replay_case(
    pool: &SqlitePool,
    database: &Database,
    case: &PreparedCase,
) -> Result<ReplayCaseResult, ReplayError> {
    let mut claim_ids = Vec::with_capacity(case.records.len());
    let mut claims_created = 0;
    for (record_index, record) in case.records.iter().enumerate() {
        let capture_index = capture_index(&case.case_id, record)?;
        let capture = case.captures.get(capture_index).ok_or_else(|| {
            ReplayError::InvalidInput(format!(
                "{}: record references missing capture {capture_index}",
                case.case_id
            ))
        })?;
        let metadata = CapturedEvidence {
            source_url: &capture.source_url,
            raw_snapshot: &capture.raw,
            retrieved_at: capture.retrieved_at,
            http_status: Some(capture.http_status),
            content_type: capture.content_type.as_deref(),
        };
        let outcome = dispatch_adapter(database, &case.adapter, record, metadata, record_index)
            .await?
            .ok_or_else(|| {
                ReplayError::InvalidInput(format!(
                    "{} record {record_index} was rejected by {}",
                    case.case_id, case.adapter
                ))
            })?;
        claims_created += usize::from(outcome.claim_created);
        claim_ids.push(outcome.claim_id);
    }
    let candidates = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM evidence_claims WHERE id IN (SELECT value FROM json_each($1)) AND status = 'candidate'",
    )
    .bind(sqlx::types::Json(&claim_ids))
    .fetch_one(pool)
    .await? as usize;

    database.refresh_claim_review_items().await?;
    let mut accepted_claim_ids = Vec::new();
    let mut relationship_ids = Vec::new();
    let mut rejection_reasons = Vec::new();
    for claim_id in &claim_ids {
        let review_ids = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM review_items WHERE kind = 'claim' AND status = 'pending' \
             AND payload ->> 'claim_id' = $1 ORDER BY id",
        )
        .bind(claim_id)
        .fetch_all(pool)
        .await?;
        let [review_id] = review_ids.as_slice() else {
            return Err(ReplayError::Assertion(format!(
                "{}: expected one pending claim review item for {claim_id}, got {}",
                case.case_id,
                review_ids.len()
            )));
        };
        let outcome = database
            .decide_claim_review_item(*review_id, "accepted", &case.reviewer)
            .await?;
        let ClaimReviewOutcome::Recorded(result) = outcome else {
            return Err(ReplayError::Assertion(format!(
                "{}: claim review did not record acceptance for {claim_id}: {outcome:?}",
                case.case_id
            )));
        };
        if let Some(reason) = result.policy_failure {
            rejection_reasons.push(format!("{claim_id}: {reason}"));
        }
        if result.materialized {
            accepted_claim_ids.push(result.claim_id);
            if let Some(relationship_id) = result.relationship_id {
                relationship_ids.push(relationship_id);
            }
        }
    }
    let claim_rows = load_claim_rows(pool, &claim_ids).await?;
    assert_case_expectations(case, &claim_rows)?;
    let claim_bundle = claim_rows
        .into_iter()
        .map(|claim| ReplayClaimBundle {
            claim_id: claim.claim_id,
            subject_entity_id: claim.subject_entity_id,
            predicate: claim.predicate,
            object_entity_id: claim.object_entity_id,
            object_value: claim.object_value.map(|value| value.0),
            qualifiers: claim.qualifiers.0,
            evidence_class: claim.evidence_class,
            status: claim.status,
        })
        .collect();
    Ok(ReplayCaseResult {
        case_id: case.case_id.clone(),
        adapter: case.adapter.clone(),
        claims_created,
        candidates,
        accepted_after_policy: accepted_claim_ids.len(),
        rejection_reasons,
        claim_ids,
        accepted_claim_ids,
        relationship_ids,
        claim_bundle,
    })
}

async fn dispatch_adapter(
    database: &Database,
    adapter: &str,
    record: &Value,
    capture: CapturedEvidence<'_>,
    record_index: usize,
) -> Result<Option<StatementOutcome>, ReplayError> {
    let outcome = match adapter {
        "corporate_records" => {
            database
                .record_corporate_evidence(record, capture, record_index)
                .await?
        }
        "article_records" => {
            database
                .record_article_evidence(record, capture, record_index)
                .await?
        }
        "fcc" => {
            database
                .record_fcc_evidence(record, capture, record_index)
                .await?
        }
        "sponsorship" => {
            database
                .record_sponsorship_evidence(record, capture, record_index)
                .await?
        }
        unsupported => {
            return Err(ReplayError::InvalidInput(format!(
                "unsupported frozen adapter {unsupported}"
            )));
        }
    };
    Ok(outcome)
}

async fn load_claim_rows(
    pool: &SqlitePool,
    claim_ids: &[String],
) -> Result<Vec<ReplayClaimRow>, ReplayError> {
    Ok(sqlx::query_as::<_, ReplayClaimRow>(
        "SELECT claim.id AS claim_id, claim.subject_entity_id, subject.canonical_name AS subject_name, \
                claim.predicate, claim.object_entity_id, object.canonical_name AS object_name, \
                claim.object_value, claim.qualifiers, claim.evidence_class, claim.status \
         FROM evidence_claims AS claim \
         LEFT JOIN evidence_entities AS subject ON subject.id = claim.subject_entity_id \
         LEFT JOIN evidence_entities AS object ON object.id = claim.object_entity_id \
         WHERE claim.id IN (SELECT value FROM json_each($1))",
    )
    .bind(sqlx::types::Json(claim_ids))
    .fetch_all(pool)
    .await?)
}

fn assert_case_expectations(
    case: &PreparedCase,
    claims: &[ReplayClaimRow],
) -> Result<(), ReplayError> {
    let expected_predicates: BTreeSet<&str> = case
        .expectations
        .iter()
        .filter_map(|expectation| expectation["predicate"].as_str())
        .collect();
    let actual_predicates: BTreeSet<&str> = claims
        .iter()
        .map(|claim| claim.predicate.as_str())
        .collect();
    if actual_predicates != expected_predicates {
        return Err(ReplayError::Assertion(format!(
            "{} predicate mismatch: expected={expected_predicates:?}, actual={actual_predicates:?}",
            case.case_id
        )));
    }
    for expectation in &case.expectations {
        assert_expectation(case, expectation, claims, &actual_predicates)?;
    }
    Ok(())
}

fn assert_expectation(
    case: &PreparedCase,
    expectation: &Value,
    claims: &[ReplayClaimRow],
    predicates: &BTreeSet<&str>,
) -> Result<(), ReplayError> {
    if let Some(predicate) = expectation["predicate"].as_str() {
        if !predicates.contains(predicate) {
            return Err(ReplayError::Assertion(format!(
                "{} missing expected predicate {predicate}",
                case.case_id
            )));
        }
        let expected_status = expectation["acceptance_status"]
            .as_str()
            .unwrap_or("accepted");
        let matching = claims.iter().any(|claim| {
            claim.predicate == predicate
                && claim.status == expected_status
                && optional_name_matches(Some(&claim.subject_name), expectation["subject"].as_str())
                && optional_name_matches(
                    claim.object_name.as_deref(),
                    expectation["object"].as_str(),
                )
                && expectation["lifecycle_state"].as_str().is_none_or(|state| {
                    claim.qualifiers.0["lifecycle_state"].as_str() == Some(state)
                })
        });
        if !matching {
            return Err(ReplayError::Assertion(format!(
                "{} expected accepted claim was not found: {expectation}",
                case.case_id
            )));
        }
    }
    if let Some(forbidden) = expectation["forbidden_predicate"].as_str() {
        if predicates.contains(forbidden) {
            return Err(ReplayError::Assertion(format!(
                "{} emitted forbidden predicate {forbidden}",
                case.case_id
            )));
        }
    }
    if let (Some(forbidden_subject), Some(forbidden_object)) = (
        expectation["forbidden_subject"].as_str(),
        expectation["forbidden_object"].as_str(),
    ) {
        if claims.iter().any(|claim| {
            names_match(Some(&claim.subject_name), forbidden_subject)
                && names_match(claim.object_name.as_deref(), forbidden_object)
        }) {
            return Err(ReplayError::Assertion(format!(
                "{} emitted forbidden endpoint pair: {expectation}",
                case.case_id
            )));
        }
    }
    Ok(())
}

fn optional_name_matches(actual: Option<&str>, expected: Option<&str>) -> bool {
    expected.is_none_or(|expected| names_match(actual, expected))
}

fn names_match(actual: Option<&str>, expected: &str) -> bool {
    let Some(actual) = actual else {
        return false;
    };
    let actual = normalize_name(actual);
    let expected = normalize_name(expected);
    !actual.is_empty()
        && !expected.is_empty()
        && (actual == expected || actual.contains(&expected) || expected.contains(&actual))
}

fn normalize_name(value: &str) -> String {
    let normalized = value.to_lowercase().replace('&', "and");
    let normalized = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    normalized
        .strip_prefix("the ")
        .unwrap_or(&normalized)
        .trim_end_matches(['.', ','])
        .to_owned()
}

async fn load_counts(pool: &SqlitePool) -> Result<ReplayCounts, ReplayError> {
    async fn count(pool: &SqlitePool, sql: &'static str) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar(sql).fetch_one(pool).await
    }

    Ok(ReplayCounts {
        documents: count(pool, "SELECT COUNT(*) FROM evidence_documents").await?,
        snapshots: count(pool, "SELECT COUNT(*) FROM document_snapshots").await?,
        observations: count(pool, "SELECT COUNT(*) FROM evidence_observations").await?,
        claims: count(pool, "SELECT COUNT(*) FROM evidence_claims").await?,
        claim_evidence_links: count(pool, "SELECT COUNT(*) FROM claim_evidence_links").await?,
        accepted_claims: count(
            pool,
            "SELECT COUNT(*) FROM evidence_claims WHERE status = 'accepted'",
        )
        .await?,
        candidate_claims: count(
            pool,
            "SELECT COUNT(*) FROM evidence_claims WHERE status = 'candidate'",
        )
        .await?,
        accepted_relationships: count(
            pool,
            "SELECT COUNT(*) FROM accepted_relationships WHERE status = 'accepted'",
        )
        .await?,
    })
}

fn assert_aggregate_counts(
    actual: &ReplayCounts,
    expected: &BTreeMap<String, i64>,
) -> Result<(), ReplayError> {
    for key in EXPECTED_COUNT_KEYS {
        let expected_count = expected[key];
        let actual_count = count_for_key(actual, key);
        assert_count_equal(key, actual_count, expected_count)?;
    }
    assert_count_equal(
        "documents and snapshots",
        actual.documents,
        actual.snapshots,
    )?;
    assert_count_equal(
        "documents and observations",
        actual.documents,
        actual.observations,
    )?;
    assert_count_equal(
        "observations and evidence links",
        actual.observations,
        actual.claim_evidence_links,
    )?;
    assert_materialized_counts(actual)
}

fn count_for_key(counts: &ReplayCounts, key: &str) -> i64 {
    match key {
        "documents" => counts.documents,
        "observations" => counts.observations,
        "claims" => counts.claims,
        _ => unreachable!("expected aggregate keys are fixed"),
    }
}

fn assert_count_equal(name: &str, actual: i64, expected: i64) -> Result<(), ReplayError> {
    if actual != expected {
        return Err(ReplayError::Assertion(format!(
            "corpus count mismatch for {name}: expected={expected}, actual={actual}"
        )));
    }
    Ok(())
}

fn assert_materialized_counts(actual: &ReplayCounts) -> Result<(), ReplayError> {
    if actual.accepted_claims == actual.claims
        && actual.candidate_claims == 0
        && actual.accepted_relationships == actual.claims
    {
        return Ok(());
    }
    Err(ReplayError::Assertion(format!(
        "not all replayed evidence was accepted and materialized: \
         claims={}, accepted={}, candidates={}, relationships={}",
        actual.claims,
        actual.accepted_claims,
        actual.candidate_claims,
        actual.accepted_relationships
    )))
}

#[cfg(test)]
#[path = "proof_corpus_replay_tests.rs"]
mod tests;
