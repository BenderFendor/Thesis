//! Nonprofit outlet revenue from IRS Form 990 data (plan 05 section 4.4), read through ProPublica's
//! Nonprofit Explorer. For each entity with an EIN, the latest filing's revenue lines become
//! `revenue_share` claims: the amount of each line and the filing's total revenue, so a share is
//! exact against a known denominator. The streams are the ones Form 990 reports; they are not
//! split further than the form allows (contributions mix individual, foundation and government
//! gifts, and the form does not separate them). IRS data is a government record.

use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, SpineDocument, SpineStatement, StatementObject};

use crate::jobs::{JobError, JobReport, JobSpec};

pub(crate) const NONPROFIT_JOB: JobSpec = JobSpec {
    name: "nonprofit_revenue",
    start_delay: Duration::from_secs(420),
    every: Duration::from_secs(1_800),
    timeout: Duration::from_secs(600),
    backoff_initial: Duration::from_secs(600),
    backoff_max: Duration::from_secs(7_200),
};

const SOURCE: &str = "propublica";
const API: &str = "https://projects.propublica.org/nonprofits/api/v2/organizations";
const PAGE: &str = "https://projects.propublica.org/nonprofits/organizations";
const METHOD_VERSION: &str = "irs990_propublica/1.0";
const EXTRACTOR: &str = "evidence_ingest.irs990";
const ASSERTED_BY: &str = "evidence_ingest:irs990";
const USER_AGENT: &str = "ScoopResearch/0.1 (local news research workstation)";
const REQUEST_DELAY: Duration = Duration::from_millis(1_000);
const ORGANIZATIONS_PER_RUN: i64 = 10;
const FRESH_DAYS: i32 = 30;

/// One revenue line of a filing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    stream: &'static str,
    field: &'static str,
    amount: i64,
}

/// The latest filing with revenue data.
#[derive(Clone, Debug, PartialEq)]
struct Filing {
    ein: String,
    organization: String,
    fiscal_year: i64,
    total_revenue: i64,
    lines: Vec<Line>,
    raw: Value,
}

fn amount(filing: &Value, field: &str) -> Option<i64> {
    filing[field].as_i64().filter(|value| *value >= 0)
}

/// The latest filing's revenue lines. `investment_and_other` is the remainder of total revenue
/// after the two reported lines, so the lines always add to the total. A filing whose lines exceed
/// its total is unusable and gives nothing.
fn parse_filing(body: &Value) -> Option<Filing> {
    let filing = body["filings_with_data"]
        .as_array()?
        .iter()
        .filter(|filing| amount(filing, "totrevenue").is_some_and(|total| total > 0))
        .max_by_key(|filing| filing["tax_prd_yr"].as_i64().unwrap_or(0))?;
    let total = amount(filing, "totrevenue")?;
    let contributions = amount(filing, "totcntrbgfts").unwrap_or(0);
    let program = amount(filing, "totprgmrevnue").unwrap_or(0);
    let other = total.checked_sub(contributions)?.checked_sub(program)?;
    if other < 0 {
        return None;
    }
    let lines = [
        ("contributions_and_grants", "totcntrbgfts", contributions),
        ("program_service_revenue", "totprgmrevnue", program),
        ("investment_and_other", "totrevenue", other),
    ]
    .into_iter()
    .filter(|(_, _, amount)| *amount > 0)
    .map(|(stream, field, amount)| Line {
        stream,
        field,
        amount,
    })
    .collect();
    Some(Filing {
        ein: body["organization"]["ein"]
            .as_i64()
            .map(|ein| format!("{ein:09}"))?,
        organization: body["organization"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        fiscal_year: filing["tax_prd_yr"].as_i64()?,
        total_revenue: total,
        lines,
        raw: filing.clone(),
    })
}

fn spine_statement(entity_id: &str, filing: &Filing, line: &Line) -> SpineStatement {
    let period = format!("FY{}", filing.fiscal_year);
    SpineStatement {
        document: SpineDocument {
            id: format!("doc_irs990_{}_{}", filing.ein, filing.fiscal_year),
            source_url: format!("{PAGE}/{}", filing.ein),
            document_type: "irs_form_990".to_owned(),
            source_class: "government_record".to_owned(),
            title: Some(format!(
                "IRS Form 990, {} ({}), {period}",
                filing.organization, filing.ein
            )),
        },
        raw_snapshot: filing.raw.to_string().into_bytes(),
        retriever: EXTRACTOR.to_owned(),
        retriever_version: METHOD_VERSION.to_owned(),
        content_type: Some("application/json".to_owned()),
        locator: json!({ "field": line.field, "tax_year": filing.fiscal_year }),
        structured_value: json!({
            "stream": line.stream,
            "amount": line.amount,
            "total_revenue": filing.total_revenue,
        }),
        extractor: EXTRACTOR.to_owned(),
        extractor_version: METHOD_VERSION.to_owned(),
        reviewed_by: Some(ASSERTED_BY.to_owned()),
        subject_entity_id: entity_id.to_owned(),
        predicate: "revenue_share".to_owned(),
        object: StatementObject::Value(json!({
            "stream": line.stream,
            "amount": line.amount,
            "total_revenue": filing.total_revenue,
        })),
        qualifiers: json!({ "period": period, "currency": "USD" }),
        asserted_by: ASSERTED_BY.to_owned(),
        evidence_class: "government_record".to_owned(),
        method_version: METHOD_VERSION.to_owned(),
    }
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

async fn fetch(http: &Client, ein: &str) -> Result<Option<Value>, JobError> {
    tokio::time::sleep(REQUEST_DELAY).await;
    let response = http
        .get(format!("{API}/{ein}.json"))
        .header("User-Agent", USER_AGENT)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|error| JobError {
            message: format!("ProPublica request failed: {error}"),
            retryable: true,
        })?;
    match response.status().as_u16() {
        404 => Ok(None),
        200 => response.json().await.map(Some).map_err(|error| JobError {
            message: format!("ProPublica sent unreadable JSON: {error}"),
            retryable: true,
        }),
        status => Err(JobError {
            message: format!("ProPublica answered HTTP {status}"),
            retryable: status == 429 || status >= 500,
        }),
    }
}

/// Record a filing's lines and accept them under the policy; returns how many were accepted.
async fn record_filing(
    database: &Database,
    entity_id: &str,
    filing: &Filing,
) -> Result<i64, JobError> {
    let mut accepted = 0;
    for line in &filing.lines {
        let recorded = database
            .record_statement(&spine_statement(entity_id, filing, line))
            .await
            .map_err(retryable)?;
        match database
            .accept_attribute_claim(&recorded.claim_id, ASSERTED_BY)
            .await
        {
            Ok(()) => accepted += 1,
            Err(thesis_db::MaterializeClaimError::EvidenceSpine(_)) => {}
            Err(thesis_db::MaterializeClaimError::Database(error)) => return Err(retryable(error)),
        }
    }
    Ok(accepted)
}

pub(crate) async fn nonprofit_run(database: Database, http: Client) -> Result<JobReport, JobError> {
    let pending = database
        .identifiers_to_check(SOURCE, "ein", FRESH_DAYS, ORGANIZATIONS_PER_RUN)
        .await
        .map_err(retryable)?;
    if pending.is_empty() {
        return Ok(JobReport::skipped("every known EIN was checked recently"));
    }
    let (mut organizations, mut claims) = (0_u64, 0_i64);
    for (entity_id, ein) in pending {
        let (outcome, accepted) = match fetch(&http, &ein).await? {
            None => ("not_found", 0),
            Some(body) => match parse_filing(&body) {
                None => ("no_usable_filing", 0),
                Some(filing) => (
                    "revenue",
                    record_filing(&database, &entity_id, &filing).await?,
                ),
            },
        };
        database
            .mark_checked(SOURCE, &ein, outcome, Some(&accepted.to_string()))
            .await
            .map_err(retryable)?;
        organizations += 1;
        claims += accepted;
    }
    Ok(JobReport::success(
        json!({ "organizations": organizations, "accepted_revenue_claims": claims }),
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{parse_filing, spine_statement};

    fn body() -> serde_json::Value {
        json!({ "organization": { "ein": 520907625_i64, "name": "National Public Radio Inc" },
            "filings_with_data": [
                { "tax_prd_yr": 2022, "totrevenue": 305_638_035_i64, "totcntrbgfts": 94_580_605_i64, "totprgmrevnue": 206_492_301_i64 },
                { "tax_prd_yr": 2023, "totrevenue": 302_474_004_i64, "totcntrbgfts": 98_568_123_i64, "totprgmrevnue": 197_005_395_i64 },
                { "tax_prd_yr": 2024, "totrevenue": 0 } ] })
    }

    #[test]
    fn the_latest_filing_with_revenue_gives_lines_that_add_to_the_total() {
        let filing = parse_filing(&body()).expect("filing");
        assert_eq!(
            (filing.fiscal_year, filing.ein.as_str()),
            (2023, "520907625")
        );
        let streams: Vec<_> = filing
            .lines
            .iter()
            .map(|line| (line.stream, line.amount))
            .collect();
        assert_eq!(
            streams,
            [
                ("contributions_and_grants", 98_568_123),
                ("program_service_revenue", 197_005_395),
                ("investment_and_other", 6_900_486),
            ]
        );
        assert_eq!(
            filing.lines.iter().map(|line| line.amount).sum::<i64>(),
            filing.total_revenue
        );
    }

    #[test]
    fn a_filing_whose_lines_exceed_its_total_or_that_has_no_revenue_gives_nothing() {
        let over = json!({ "organization": { "ein": 1 }, "filings_with_data": [
            { "tax_prd_yr": 2023, "totrevenue": 100, "totcntrbgfts": 80, "totprgmrevnue": 80 } ] });
        assert_eq!(parse_filing(&over), None);
        assert_eq!(parse_filing(&json!({ "filings_with_data": [] })), None);
        assert_eq!(parse_filing(&json!({})), None);
    }

    #[test]
    fn a_line_becomes_a_government_record_value_claim_with_its_period() {
        let filing = parse_filing(&body()).expect("filing");
        let statement = spine_statement("ent_npr", &filing, &filing.lines[0]);
        assert_eq!(statement.predicate, "revenue_share");
        assert_eq!(statement.evidence_class, "government_record");
        assert_eq!(
            statement.qualifiers,
            json!({ "period": "FY2023", "currency": "USD" })
        );
        assert_eq!(statement.document.id, "doc_irs990_520907625_2023");
        assert!(
            matches!(&statement.object, thesis_db::StatementObject::Value(value) if value["amount"] == 98_568_123)
        );
    }
}
