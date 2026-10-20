//! Validate frozen evidence-corpus inputs before any replay is attempted.
//!
//! Validation preserves the independent-review gate and verifies every captured
//! byte sequence. It does not replay database adapters or prove pipeline behavior.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

const CASE_IDS: &[&str] = &[
    "washington-post",
    "new-york-times",
    "wall-street-journal",
    "reuters",
    "fox-news",
    "financial-times",
    "guardian",
    "bbc",
    "associated-press",
    "npr",
    "politico",
    "economist",
    "philadelphia-inquirer",
    "tampa-bay-times",
    "usa-today-rename",
    "nbc-news",
    "msnbc-versant",
    "abc-news",
    "cnn",
    "sinclair",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorpusError(pub String);

impl std::fmt::Display for CorpusError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CorpusError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorpusValidation {
    pub version: String,
    pub case_count: usize,
    pub capture_count: usize,
    pub approved_review_count: usize,
}

fn field_text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn validate_capture(root: &Path, case_id: &str, capture: &Value) -> Result<(), CorpusError> {
    let relative = field_text(capture, "path")
        .ok_or_else(|| CorpusError(format!("{case_id}: capture path missing")))?;
    let relative_path = Path::new(relative);
    if relative_path.is_absolute()
        || relative_path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(CorpusError(format!(
            "{case_id}: unsafe capture path {relative}"
        )));
    }
    let canonical_root = root.canonicalize().map_err(|error| {
        CorpusError(format!(
            "cannot resolve corpus root {}: {error}",
            root.display()
        ))
    })?;
    let path = root
        .join(relative_path)
        .canonicalize()
        .map_err(|error| CorpusError(format!("{case_id}: missing capture {relative}: {error}")))?;
    if !path.starts_with(&canonical_root) || !path.is_file() {
        return Err(CorpusError(format!(
            "{case_id}: capture escapes corpus: {relative}"
        )));
    }
    let expected_hash = field_text(capture, "sha256")
        .ok_or_else(|| CorpusError(format!("{case_id}: capture hash missing for {relative}")))?;
    let actual_hash = format!(
        "{:x}",
        Sha256::digest(fs::read(&path).map_err(|error| {
            CorpusError(format!(
                "{case_id}: cannot read capture {relative}: {error}"
            ))
        })?)
    );
    if !expected_hash.eq_ignore_ascii_case(&actual_hash) {
        return Err(CorpusError(format!("{case_id}: hash mismatch {relative}")));
    }
    if field_text(capture, "source_url").is_none() || field_text(capture, "retrieved_at").is_none()
    {
        return Err(CorpusError(format!(
            "{case_id}: capture request metadata incomplete"
        )));
    }
    if capture.get("http_status").and_then(Value::as_i64) != Some(200) {
        return Err(CorpusError(format!(
            "{case_id}: capture HTTP status was not 200"
        )));
    }
    Ok(())
}

fn validate_review(case_id: &str, case: &Value, required: bool) -> Result<bool, CorpusError> {
    let review = case.get("review").and_then(Value::as_object);
    let approved = review
        .and_then(|value| value.get("status"))
        .and_then(Value::as_str)
        == Some("approved")
        && review
            .and_then(|value| value.get("reviewer"))
            .and_then(Value::as_str)
            .is_some_and(|name| !name.trim().is_empty());
    if required && !approved {
        return Err(CorpusError(format!(
            "{case_id}: independent reviewer signoff missing"
        )));
    }
    Ok(approved)
}

fn replay_records<'a>(case_id: &str, case: &'a Value) -> Result<&'a [Value], CorpusError> {
    case.get("records")
        .and_then(Value::as_array)
        .filter(|_| field_text(case, "adapter").is_some())
        .map(Vec::as_slice)
        .ok_or_else(|| CorpusError(format!("{case_id}: replay adapter or records missing")))
}

fn has_expectations(case: &Value) -> bool {
    case.get("expectations")
        .and_then(Value::as_array)
        .is_some_and(|items| !items.is_empty())
}

fn capture_index(case_id: &str, record: &Value) -> Result<usize, CorpusError> {
    let Some(value) = record.get("capture_index") else {
        return Ok(0);
    };
    let index = value.as_u64().ok_or_else(|| {
        CorpusError(format!(
            "{case_id}: record capture_index must be a non-negative integer"
        ))
    })?;
    usize::try_from(index)
        .map_err(|_| CorpusError(format!("{case_id}: record capture_index is too large")))
}

fn validate_case(
    root: &Path,
    case: &Value,
    require_approval: bool,
) -> Result<(usize, bool), CorpusError> {
    let case_id = field_text(case, "case_id").unwrap_or("unknown");
    let captures = case
        .get("captures")
        .and_then(Value::as_array)
        .ok_or_else(|| CorpusError(format!("{case_id}: captures must be a list")))?;
    if captures.is_empty() {
        return Err(CorpusError(format!("{case_id}: no immutable captures")));
    }
    for capture in captures {
        validate_capture(root, case_id, capture)?;
    }
    let approved = validate_review(case_id, case, require_approval)?;
    if !has_expectations(case) {
        return Err(CorpusError(format!(
            "{case_id}: reviewed expectations missing"
        )));
    }
    let records = replay_records(case_id, case)?;
    for record in records {
        let index = capture_index(case_id, record)?;
        if index >= captures.len() {
            return Err(CorpusError(format!(
                "{case_id}: record references missing capture {index}"
            )));
        }
    }
    Ok((captures.len(), approved))
}

fn read_manifest(root: &Path) -> Result<Value, CorpusError> {
    let manifest_path = root.join("manifest.json");
    let bytes = fs::read(&manifest_path).map_err(|error| {
        CorpusError(format!(
            "missing corpus manifest {}: {error}",
            manifest_path.display()
        ))
    })?;
    serde_json::from_slice(&bytes)
        .map_err(|error| CorpusError(format!("invalid corpus manifest JSON: {error}")))
}

fn validate_corpus_with_mode(
    root: &Path,
    manifest: &Value,
    require_approval: bool,
) -> Result<CorpusValidation, CorpusError> {
    if manifest.get("network_access").and_then(Value::as_bool) != Some(false) {
        return Err(CorpusError(
            "manifest must explicitly disable network access".to_owned(),
        ));
    }
    let version = field_text(manifest, "version")
        .ok_or_else(|| CorpusError("manifest version missing".to_owned()))?
        .to_owned();
    let cases = manifest
        .get("cases")
        .and_then(Value::as_array)
        .ok_or_else(|| CorpusError("manifest cases must be a list".to_owned()))?;
    let mut ids = Vec::with_capacity(cases.len());
    let mut capture_count = 0;
    let mut approved_review_count = 0;
    let mut failures = Vec::new();
    for case in cases {
        let case_id =
            field_text(case, "case_id").ok_or_else(|| CorpusError("case_id missing".to_owned()))?;
        ids.push(case_id);
        match validate_case(root, case, require_approval) {
            Ok((count, approved)) => {
                capture_count += count;
                approved_review_count += usize::from(approved);
            }
            Err(error) => failures.push(error.0),
        }
    }
    ids.sort_unstable();
    let mut expected = CASE_IDS.to_vec();
    expected.sort_unstable();
    if ids != expected {
        let missing = expected
            .iter()
            .filter(|id| !ids.contains(id))
            .copied()
            .collect::<Vec<_>>();
        let extra = ids
            .iter()
            .filter(|id| !expected.contains(id))
            .copied()
            .collect::<Vec<_>>();
        return Err(CorpusError(format!(
            "corpus case mismatch: missing={missing:?} extra={extra:?}"
        )));
    }
    if !failures.is_empty() {
        return Err(CorpusError(format!(
            "corpus release gates failed:\n- {}",
            failures.join("\n- ")
        )));
    }
    Ok(CorpusValidation {
        version,
        case_count: cases.len(),
        capture_count,
        approved_review_count,
    })
}

/// Validate a manifest value against immutable captures and independent reviewer signoff.
pub fn validate_corpus_manifest(
    root: &Path,
    manifest: &Value,
) -> Result<CorpusValidation, CorpusError> {
    validate_corpus_with_mode(root, manifest, true)
}

/// Validate replay inputs without treating review metadata as approved.
pub fn validate_corpus_manifest_for_development(
    root: &Path,
    manifest: &Value,
) -> Result<CorpusValidation, CorpusError> {
    validate_corpus_with_mode(root, manifest, false)
}

fn validate_corpus_from_path(
    root: &Path,
    require_approval: bool,
) -> Result<CorpusValidation, CorpusError> {
    let manifest = read_manifest(root)?;
    validate_corpus_with_mode(root, &manifest, require_approval)
}

/// Validate immutable captures, expectations, and independent reviewer signoff.
pub fn validate_corpus(root: &Path) -> Result<CorpusValidation, CorpusError> {
    validate_corpus_from_path(root, true)
}

/// Validate replay inputs for development without treating review metadata as approved.
///
/// This permits the replay harness to exercise adapters and policy/materialization against
/// unapproved captures. It does not change the manifest or grant release eligibility.
pub fn validate_corpus_for_development(root: &Path) -> Result<CorpusValidation, CorpusError> {
    validate_corpus_from_path(root, false)
}

pub fn default_corpus_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/evidence_corpus")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_frozen_manifest_and_reports_independent_review_gate() {
        let root = default_corpus_path();
        let error = validate_corpus(&root).expect_err("unapproved captures must fail closed");
        let message = error.to_string();
        for case_id in CASE_IDS {
            assert!(
                message.contains(&format!("{case_id}: independent reviewer signoff missing")),
                "missing review blocker for {case_id}: {message}"
            );
        }
        assert_eq!(
            message
                .matches("independent reviewer signoff missing")
                .count(),
            CASE_IDS.len()
        );
    }

    #[test]
    fn development_validation_keeps_unapproved_corpus_ineligible_for_release() {
        let validation =
            validate_corpus_for_development(&default_corpus_path()).expect("capture inputs");
        assert_eq!(validation.case_count, CASE_IDS.len());
        assert_eq!(validation.capture_count, 22);
        assert_eq!(validation.approved_review_count, 0);
    }

    #[test]
    fn rejects_negative_and_non_integer_capture_indices() {
        for record in [json!({"capture_index": -1}), json!({"capture_index": "1"})] {
            assert!(capture_index("fixture", &record).is_err());
        }
        assert_eq!(capture_index("fixture", &json!({})).unwrap(), 0);
    }

    #[test]
    fn refuses_parent_traversal_capture_paths() {
        let temp = std::env::temp_dir().join(format!("corpus-path-{}", std::process::id()));
        fs::create_dir_all(&temp).unwrap();
        let error = validate_capture(
            &temp,
            "fixture",
            &json!({"path":"../outside", "sha256":"00"}),
        )
        .expect_err("parent traversal must be rejected before reading");
        assert!(error.to_string().contains("unsafe capture path"));
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn verifies_capture_hash_and_http_metadata() {
        let root = std::env::temp_dir().join(format!("corpus-hash-{}", std::process::id()));
        let capture_path = root.join("raw/capture.bin");
        fs::create_dir_all(capture_path.parent().unwrap()).unwrap();
        fs::write(&capture_path, b"frozen response").unwrap();
        let hash = format!("{:x}", Sha256::digest(b"frozen response"));
        let capture = json!({
            "path": "raw/capture.bin",
            "sha256": hash,
            "source_url": "https://example.test/source",
            "retrieved_at": "2026-01-01T00:00:00",
            "http_status": 200
        });
        validate_capture(&root, "fixture", &capture).unwrap();
        let mut tampered = capture;
        tampered["sha256"] = Value::String("00".repeat(32));
        let error = validate_capture(&root, "fixture", &tampered).unwrap_err();
        assert!(error.to_string().contains("hash mismatch"));
        fs::remove_dir_all(root).unwrap();
    }
}
