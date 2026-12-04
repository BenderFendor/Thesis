//! Evidence-spine ingestion for funders and revenue-source statements (plan 05 sections 4.4–4.5).
//! Missing optional feeds are reported as blocked; names alone never join a funder to an outlet.

use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, JobRunStatus, MaterializeClaimError};
use thesis_ingest::corporate::normalize_decimal_string;

use crate::jobs::{JobError, JobReport, JobSpec};

mod fara;
mod http_cache;
mod irs;
mod usaspending;
mod wikidata;

use fara::run_fara;
pub(crate) use http_cache::funding_http_client;
use irs::run_irs_990pf;
use usaspending::run_usaspending;
use wikidata::run_wikidata;

/// Each run reads a capped batch of identifiers not checked in the last week, like the other
/// evidence jobs, so the whole catalog is covered within hours rather than one batch a day.
pub(crate) const FUNDING_JOB: JobSpec = JobSpec {
    name: "funding_evidence",
    start_delay: Duration::from_secs(480),
    every: Duration::from_secs(1_800),
    timeout: Duration::from_secs(2_700),
    backoff_initial: Duration::from_secs(600),
    backoff_max: Duration::from_secs(14_400),
};

const METHOD_VERSION: &str = "funding_ingest/1.0";
const EXTRACTOR: &str = "funding_ingest";
const ASSERTED_BY: &str = "funding_ingest";
const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

#[derive(Default)]
struct Tally {
    items_read: u64,
    statements: u64,
    accepted: u64,
    candidates: u64,
    unresolved: u64,
    stale_cache: u64,
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

fn adapter_error(message: impl Into<String>, retryable: bool) -> JobError {
    JobError {
        message: message.into(),
        retryable,
    }
}

async fn materialize(database: &Database, claim_id: &str) -> Result<bool, JobError> {
    match database
        .materialize_claim(claim_id, ASSERTED_BY, false)
        .await
    {
        Ok(_) => Ok(true),
        Err(MaterializeClaimError::EvidenceSpine(_)) => Ok(false),
        Err(MaterializeClaimError::Database(error)) => Err(retryable(error)),
    }
}

fn string_field(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        let field = &value[*key];
        field.as_str().map(str::to_owned).or_else(|| {
            field
                .as_i64()
                .map(|number| number.to_string())
                .or_else(|| field.as_u64().map(|number| number.to_string()))
        })
    })
}

fn parse_positive_amount(raw: &str) -> Option<String> {
    let normalized = normalize_decimal_string(&raw.trim().replace(',', ""))?;
    let numeric = normalized.parse::<f64>().ok()?;
    (numeric.is_finite() && numeric > 0.0).then_some(normalized)
}

fn parse_amount(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => parse_positive_amount(&number.to_string()),
        Value::String(raw) => parse_positive_amount(raw),
        _ => None,
    }
}

fn normalize_ein(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let bytes = raw.as_bytes();
    if bytes.len() == 9 && bytes.iter().all(u8::is_ascii_digit) {
        return Some(raw.to_owned());
    }
    if bytes.len() == 10
        && bytes[2] == b'-'
        && bytes[..2].iter().all(u8::is_ascii_digit)
        && bytes[3..].iter().all(u8::is_ascii_digit)
    {
        return Some(format!("{}{}", &raw[..2], &raw[3..]));
    }
    None
}

fn allowed_https_url(raw: &str, allowed_hosts: &[&str]) -> Result<reqwest::Url, JobError> {
    let url = reqwest::Url::parse(raw)
        .map_err(|error| adapter_error(format!("invalid configured source URL: {error}"), false))?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !allowed_hosts
            .iter()
            .any(|host| url.host_str() == Some(host))
    {
        return Err(adapter_error(
            "configured source URL is outside the permitted HTTPS hosts",
            false,
        ));
    }
    Ok(url)
}

/// A run with unconfigured optional feeds is `Partial` when the always-on adapters still read
/// something, and `Blocked` only when nothing was read at all.
fn blocked_run_status(tally: &Tally) -> JobRunStatus {
    if tally.items_read > 0 || tally.statements > 0 {
        JobRunStatus::Partial
    } else {
        JobRunStatus::Blocked
    }
}

pub(crate) async fn funding_run(database: Database, http: Client) -> Result<JobReport, JobError> {
    let mut tally = Tally::default();
    run_wikidata(&database, &http, &mut tally).await?;
    run_usaspending(&database, &http, &mut tally).await?;
    let mut blocked = Vec::new();
    if let Some(reason) = run_irs_990pf(&database, &http, &mut tally).await? {
        blocked.push(reason);
    }
    if let Some(reason) = run_fara(&database, &http, &mut tally).await? {
        blocked.push(reason);
    }
    let mut report = JobReport::success(json!({
        "wikidata_items": tally.items_read,
        "statements": tally.statements,
        "accepted": tally.accepted,
        "candidates": tally.candidates,
        "unresolved_exact_identifiers": tally.unresolved,
        "stale_cache_responses": tally.stale_cache,
        "blocked_sources": blocked,
    }));
    if !blocked.is_empty() {
        report.status = blocked_run_status(&tally);
        report.detail = Some(blocked.join("; "));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use thesis_db::JobRunStatus;

    use super::{blocked_run_status, normalize_ein, Tally};

    #[test]
    fn unconfigured_optional_feeds_block_only_a_run_that_read_nothing() {
        assert_eq!(blocked_run_status(&Tally::default()), JobRunStatus::Blocked);
        let read = Tally {
            items_read: 24,
            ..Tally::default()
        };
        assert_eq!(blocked_run_status(&read), JobRunStatus::Partial);
    }

    #[test]
    fn ein_accepts_only_nine_digits_with_an_optional_irs_dash() {
        assert_eq!(normalize_ein("12-3456789").as_deref(), Some("123456789"));
        assert_eq!(normalize_ein("123456789").as_deref(), Some("123456789"));
        assert!(normalize_ein("issuer 12-3456789").is_none());
    }
}
