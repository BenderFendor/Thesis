//! SEC EDGAR Exhibit 21 subsidiary lists (plan 05 section 4.2). For each public company whose
//! Wikidata item carries a Central Index Key, read the latest 10-K's Exhibit 21 and record each
//! listed subsidiary as consolidated by the filer. These are the company's own regulatory filings,
//! so the statements are `registry_filing` evidence.
//!
//! SEC rejects requests without a contact in the User-Agent, so the job runs only when
//! `SCOOP_SEC_CONTACT` is set and reports itself blocked otherwise.

use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, SpineDocument, SpineStatement, StatementObject};

use crate::jobs::{JobError, JobReport, JobSpec};

pub(crate) const EDGAR_JOB: JobSpec = JobSpec {
    name: "edgar_subsidiaries",
    start_delay: Duration::from_secs(360),
    every: Duration::from_secs(1_800),
    timeout: Duration::from_secs(1_200),
    backoff_initial: Duration::from_secs(600),
    backoff_max: Duration::from_secs(7_200),
};

const SOURCE: &str = "edgar";
const METHOD_VERSION: &str = "edgar_exhibit_21/1.0";
const EXTRACTOR: &str = "evidence_ingest.edgar";
const ASSERTED_BY: &str = "evidence_ingest:edgar";
/// SEC allows 10 requests a second; stay well under it.
const REQUEST_DELAY: Duration = Duration::from_millis(300);
const COMPANIES_PER_RUN: i64 = 8;
const FRESH_DAYS: i32 = 30;
/// Rows kept from one exhibit, so a malformed table cannot flood the spine.
const MAX_SUBSIDIARIES: usize = 2_000;

/// The latest 10-K in a company's submissions.
#[derive(Clone, Debug, PartialEq)]
struct Filing {
    accession: String,
    filing_date: String,
}

impl Filing {
    fn accession_nodash(&self) -> String {
        self.accession.replace('-', "")
    }
}

fn latest_10k(submissions: &Value) -> Option<Filing> {
    let recent = &submissions["filings"]["recent"];
    let index = recent["form"]
        .as_array()?
        .iter()
        .position(|form| form == "10-K")?;
    Some(Filing {
        accession: recent["accessionNumber"][index].as_str()?.to_owned(),
        filing_date: recent["filingDate"][index]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    })
}

/// The Exhibit 21 link in a filing's directory listing, as an absolute URL.
fn exhibit_21_url(index_html: &str, base: &str) -> Option<String> {
    let lower = index_html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("href=\"") {
        let start = from + found + 6;
        let end = start + lower[start..].find('"')?;
        let href = &index_html[start..end];
        let name = href.to_ascii_lowercase();
        if (name.contains("ex21") || name.contains("ex-21") || name.contains("exhibit21"))
            && (name.ends_with(".htm") || name.ends_with(".html"))
        {
            return Some(if href.starts_with("http") {
                href.to_owned()
            } else if href.starts_with('/') {
                format!("https://www.sec.gov{href}")
            } else {
                format!("{base}{href}")
            });
        }
        from = end;
    }
    None
}

/// Visible text tokens of an HTML document: tags become separators, common entities are decoded.
fn tokens(html: &str) -> Vec<String> {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' => {
                in_tag = true;
                text.push('|');
            }
            '>' => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    decode_entities(&text)
        .split('|')
        .map(|token| token.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|token| !token.is_empty())
        .collect()
}

fn decode_entities(text: &str) -> String {
    let mut decoded = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"");
    while let Some(start) = decoded.find("&#") {
        let Some(length) = decoded[start..].find(';') else {
            break;
        };
        let code = &decoded[start + 2..start + length];
        let character = code
            .strip_prefix(['x', 'X'])
            .map_or_else(
                || code.parse::<u32>().ok(),
                |hex| u32::from_str_radix(hex, 16).ok(),
            )
            .and_then(char::from_u32)
            .unwrap_or(' ');
        decoded.replace_range(start..=start + length, &character.to_string());
    }
    decoded
}

fn is_header(name: &str, jurisdiction: &str) -> bool {
    let (name, jurisdiction) = (name.to_lowercase(), jurisdiction.to_lowercase());
    (name.starts_with("entity name")
        || name.starts_with("name of subsidiary")
        || name.starts_with("subsidiary"))
        && ["country", "state", "jurisdiction"]
            .iter()
            .any(|word| jurisdiction.contains(word))
}

/// `(subsidiary name, jurisdiction)` pairs from an Exhibit 21 table. Filers share no schema beyond
/// a two-column "name / jurisdiction" table, so rows are read after that header as alternating
/// tokens and reading stops at the first row that cannot be a name and jurisdiction.
fn parse_exhibit_21(html: &str) -> Vec<(String, String)> {
    let tokens = tokens(html);
    let Some(header) = tokens
        .windows(2)
        .position(|pair| is_header(&pair[0], &pair[1]))
    else {
        return Vec::new();
    };
    tokens[header + 2..]
        .chunks_exact(2)
        .take_while(|pair| pair[0].len() <= 200 && pair[1].len() <= 100)
        .take(MAX_SUBSIDIARIES)
        .map(|pair| (pair[0].clone(), pair[1].clone()))
        .collect()
}

fn spine_statement(
    cik: &str,
    filing: &Filing,
    ex21_url: &str,
    ex21_bytes: &[u8],
    row: (usize, &str, &str),
    entities: (&str, &str),
) -> SpineStatement {
    let (index, name, jurisdiction) = row;
    let (subsidiary_entity, parent_entity) = entities;
    SpineStatement {
        document: SpineDocument {
            id: format!("doc_edgar_ex21_{cik}_{}", filing.accession_nodash()),
            source_url: ex21_url.to_owned(),
            document_type: "sec_exhibit_21".to_owned(),
            source_class: "registry_filing".to_owned(),
            title: Some(format!("Exhibit 21, CIK {cik}, {}", filing.accession)),
        },
        raw_snapshot: ex21_bytes.to_vec(),
        retriever: EXTRACTOR.to_owned(),
        retriever_version: METHOD_VERSION.to_owned(),
        content_type: Some("text/html".to_owned()),
        locator: json!({ "row": index, "field": "entity_name" }),
        structured_value: json!({ "name": name, "jurisdiction": jurisdiction, "filing_date": filing.filing_date }),
        extractor: EXTRACTOR.to_owned(),
        extractor_version: METHOD_VERSION.to_owned(),
        reviewed_by: Some(ASSERTED_BY.to_owned()),
        subject_entity_id: subsidiary_entity.to_owned(),
        predicate: "directly_owns".to_owned(),
        object: StatementObject::Entity(parent_entity.to_owned()),
        qualifiers: json!({
            "direct": true,
            "interest": "economic",
            "consolidation_basis": "sec_exhibit_21_consolidated_subsidiary",
        }),
        asserted_by: ASSERTED_BY.to_owned(),
        evidence_class: "registry_filing".to_owned(),
        method_version: METHOD_VERSION.to_owned(),
    }
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

struct Sec {
    http: Client,
    user_agent: String,
}

impl Sec {
    /// One paced GET; `None` on any non-200 answer.
    async fn get(&self, url: &str) -> Result<Option<(String, Vec<u8>)>, JobError> {
        tokio::time::sleep(REQUEST_DELAY).await;
        let response = self
            .http
            .get(url)
            .header("User-Agent", &self.user_agent)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|error| JobError {
                message: format!("SEC request failed: {error}"),
                retryable: true,
            })?;
        if !response.status().is_success() {
            return Ok(None);
        }
        let bytes = response.bytes().await.map_err(|error| JobError {
            message: format!("SEC body unreadable: {error}"),
            retryable: true,
        })?;
        Ok(Some((
            String::from_utf8_lossy(&bytes).into_owned(),
            bytes.to_vec(),
        )))
    }
}

/// Read one company's Exhibit 21 and record its subsidiaries. Returns the outcome and the number
/// of subsidiaries accepted.
async fn check_company(
    database: &Database,
    sec: &Sec,
    entity_id: &str,
    cik: &str,
) -> Result<(&'static str, i64), JobError> {
    let padded = format!("{cik:0>10}");
    let Some((submissions, _)) = sec
        .get(&format!(
            "https://data.sec.gov/submissions/CIK{padded}.json"
        ))
        .await?
    else {
        return Ok(("no_submissions", 0));
    };
    let Some(filing) = serde_json::from_str::<Value>(&submissions)
        .ok()
        .as_ref()
        .and_then(latest_10k)
    else {
        return Ok(("no_10k", 0));
    };
    let base = format!(
        "https://www.sec.gov/Archives/edgar/data/{cik}/{}/",
        filing.accession_nodash()
    );
    let Some((index_html, _)) = sec.get(&base).await? else {
        return Ok(("no_filing_index", 0));
    };
    let Some(ex21_url) = exhibit_21_url(&index_html, &base) else {
        return Ok(("no_exhibit_21", 0));
    };
    let Some((ex21_html, ex21_bytes)) = sec.get(&ex21_url).await? else {
        return Ok(("exhibit_unreadable", 0));
    };
    let subsidiaries = parse_exhibit_21(&ex21_html);
    if subsidiaries.is_empty() {
        return Ok(("exhibit_not_parsed", 0));
    }
    let mut accepted = 0;
    for (index, (name, jurisdiction)) in subsidiaries.iter().enumerate() {
        let subsidiary = database
            .resolve_external_entity(
                "edgar_subsidiary",
                &format!("{cik}:{}", name.to_lowercase()),
                "legal_entity",
                name,
            )
            .await
            .map_err(retryable)?;
        let statement = spine_statement(
            cik,
            &filing,
            &ex21_url,
            &ex21_bytes,
            (index, name, jurisdiction),
            (&subsidiary, entity_id),
        );
        let recorded = database
            .record_statement(&statement)
            .await
            .map_err(retryable)?;
        match database
            .materialize_claim(&recorded.claim_id, ASSERTED_BY, false)
            .await
        {
            Ok(_) => accepted += 1,
            Err(thesis_db::MaterializeClaimError::EvidenceSpine(_)) => {}
            Err(thesis_db::MaterializeClaimError::Database(error)) => return Err(retryable(error)),
        }
    }
    Ok(("subsidiaries", accepted))
}

pub(crate) async fn edgar_run(
    database: Database,
    http: Client,
    contact: Option<String>,
) -> Result<JobReport, JobError> {
    let Some(contact) = contact else {
        return Ok(JobReport::skipped(
            "blocked: set SCOOP_SEC_CONTACT; SEC rejects requests without a contact in the User-Agent",
        ));
    };
    let sec = Sec {
        http,
        user_agent: format!("ScoopResearch/0.1 ({contact})"),
    };
    let pending = database
        .identifiers_to_check(SOURCE, "cik", FRESH_DAYS, COMPANIES_PER_RUN)
        .await
        .map_err(retryable)?;
    if pending.is_empty() {
        return Ok(JobReport::skipped("every known CIK was checked recently"));
    }
    let (mut companies, mut subsidiaries) = (0_u64, 0_i64);
    for (entity_id, cik) in pending {
        let (outcome, accepted) = check_company(&database, &sec, &entity_id, &cik).await?;
        database
            .mark_checked(SOURCE, &cik, outcome, Some(&accepted.to_string()))
            .await
            .map_err(retryable)?;
        companies += 1;
        subsidiaries += accepted;
    }
    Ok(JobReport::success(
        json!({ "companies": companies, "accepted_subsidiaries": subsidiaries }),
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use thesis_db::{SpineStatement, StatementObject};

    use super::{exhibit_21_url, latest_10k, parse_exhibit_21, spine_statement};

    fn object_id(statement: &SpineStatement) -> &str {
        match &statement.object {
            StatementObject::Entity(id) => id,
            StatementObject::Value(_) => panic!("an entity object was expected"),
        }
    }

    const EXHIBIT: &str = "<html><body><p>Exhibit 21.1</p><table>\
        <tr><td><b>Entity Name</b></td><td><b>Country or State of Incorporation</b></td></tr>\
        <tr><td>Acme Media&nbsp;Holdings, Inc.</td><td>Delaware</td></tr>\
        <tr><td>Acme &amp; Sons Ltd</td><td>United&#32;Kingdom</td></tr>\
        </table></body></html>";

    #[test]
    fn the_latest_10k_is_the_first_one_listed_not_a_10q() {
        let submissions = json!({ "filings": { "recent": {
            "form": ["8-K", "10-Q", "10-K", "10-K"],
            "accessionNumber": ["a-1", "a-2", "0001437107-26-000020", "a-4"],
            "filingDate": ["2026-03-01", "2026-02-01", "2026-02-27", "2025-02-27"] } } });
        let filing = latest_10k(&submissions).expect("filing");
        assert_eq!(
            (filing.accession.as_str(), filing.filing_date.as_str()),
            ("0001437107-26-000020", "2026-02-27")
        );
        assert_eq!(filing.accession_nodash(), "000143710726000020");
        assert_eq!(
            latest_10k(&json!({ "filings": { "recent": { "form": ["8-K"] } } })),
            None
        );
    }

    #[test]
    fn the_exhibit_link_resolves_absolute_root_relative_and_relative_hrefs() {
        let base = "https://www.sec.gov/Archives/edgar/data/1/2/";
        let root = "<a href=\"/Archives/edgar/data/1/2/wbd-ex211.htm\">x</a>";
        assert_eq!(
            exhibit_21_url(root, base).as_deref(),
            Some("https://www.sec.gov/Archives/edgar/data/1/2/wbd-ex211.htm")
        );
        let relative = "<a href=\"a.htm\">a</a><a href=\"Ex-21.HTML\">x</a>";
        assert_eq!(
            exhibit_21_url(relative, base).as_deref(),
            Some("https://www.sec.gov/Archives/edgar/data/1/2/Ex-21.HTML")
        );
        assert_eq!(
            exhibit_21_url("<a href=\"https://x.test/ex21.htm\">", base).as_deref(),
            Some("https://x.test/ex21.htm")
        );
        assert_eq!(exhibit_21_url("<a href=\"report.htm\">", base), None);
    }

    #[test]
    fn subsidiary_rows_are_read_after_the_header_with_entities_decoded() {
        assert_eq!(
            parse_exhibit_21(EXHIBIT),
            [
                (
                    "Acme Media Holdings, Inc.".to_owned(),
                    "Delaware".to_owned()
                ),
                ("Acme & Sons Ltd".to_owned(), "United Kingdom".to_owned()),
            ]
        );
    }

    #[test]
    fn a_page_without_the_two_column_header_yields_nothing_rather_than_guesses() {
        assert!(parse_exhibit_21("<p>Subsidiaries of the Registrant: see 10-K</p>").is_empty());
        assert!(parse_exhibit_21("").is_empty());
    }

    #[test]
    fn a_subsidiary_statement_is_registry_evidence_naming_the_filing() {
        let filing = latest_10k(&json!({ "filings": { "recent": {
            "form": ["10-K"], "accessionNumber": ["0001-26-1"], "filingDate": ["2026-02-27"] } } }))
        .expect("filing");
        let statement = spine_statement(
            "1437107",
            &filing,
            "https://x.test/ex21.htm",
            b"raw",
            (3, "Acme", "Delaware"),
            ("ent_sub", "ent_parent"),
        );
        assert_eq!(statement.document.id, "doc_edgar_ex21_1437107_0001261");
        assert_eq!(statement.evidence_class, "registry_filing");
        assert_eq!(statement.locator["row"], 3);
        assert_eq!(
            (statement.subject_entity_id.as_str(), object_id(&statement)),
            ("ent_sub", "ent_parent")
        );
    }
}
