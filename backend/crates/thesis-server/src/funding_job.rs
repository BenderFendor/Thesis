//! Evidence-spine ingestion for funders and revenue-source statements (plan 05 sections 4.4–4.5).
//! Missing optional feeds are reported as blocked; names alone never join a funder to an outlet.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::time::Duration;

use chrono::Utc;
use reqwest::header::{CONTENT_TYPE, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use reqwest::redirect::{
    Action as RedirectAction, Attempt as RedirectAttempt, Policy as RedirectPolicy,
};
use reqwest::{Client, RequestBuilder, Url};
use serde_json::{json, Value};
use thesis_db::{
    stable_hash, Database, FundingSourceCacheRecord, FundingSourceCacheWrite, JobRunStatus,
    MaterializeClaimError, SpineDocument, SpineStatement, StatementObject,
};
use thesis_ingest::corporate::normalize_decimal_string;

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::wikidata_api::{self, Failure};

pub(crate) const FUNDING_JOB: JobSpec = JobSpec {
    name: "funding_evidence",
    start_delay: Duration::from_secs(480),
    every: Duration::from_secs(86_400),
    timeout: Duration::from_secs(2_700),
    backoff_initial: Duration::from_secs(600),
    backoff_max: Duration::from_secs(14_400),
};

const USER_AGENT: &str = "ScoopResearch/0.1 (local news research workstation)";
const METHOD_VERSION: &str = "funding_ingest/1.0";
const EXTRACTOR: &str = "funding_ingest";
const ASSERTED_BY: &str = "funding_ingest";
const CACHE_FRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
const MAX_WIKIDATA_ITEMS: i64 = 24;
const MAX_UEIS: i64 = 12;
const MAX_FARA_RECORDS: usize = 12;
const IRS_990PF_ENV: &str = "SCOOP_FUNDING_IRS_990PF_URL";
const FARA_CURATED_ENV: &str = "SCOOP_FUNDING_FARA_CURATED_FILE";
const WIKIDATA_SOURCE: &str = "wikidata_funding";
const USA_SPENDING_SOURCE: &str = "usaspending";
const IRS_990PF_SOURCE: &str = "irs_990pf";
const FARA_SOURCE: &str = "fara_curated";
const WIKIDATA_API: &str = "https://www.wikidata.org/w/api.php";
const USA_SPENDING_API: &str = "https://api.usaspending.gov/api/v2/search/spending_by_award/";

fn redirect_stays_on_https_origin(previous: &[Url], next: &Url) -> bool {
    let Some(origin) = previous.first() else {
        return false;
    };
    origin.scheme() == "https"
        && next.scheme() == "https"
        && origin.host_str() == next.host_str()
        && origin.port_or_known_default() == next.port_or_known_default()
        && next.username().is_empty()
        && next.password().is_none()
}

fn funding_redirect_policy(attempt: RedirectAttempt) -> RedirectAction {
    if redirect_stays_on_https_origin(attempt.previous(), attempt.url()) {
        attempt.follow()
    } else {
        attempt.stop()
    }
}

pub(crate) fn funding_http_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .redirect(RedirectPolicy::custom(funding_redirect_policy))
        .build()
}

#[derive(Default)]
struct Tally {
    items_read: u64,
    statements: u64,
    accepted: u64,
    candidates: u64,
    unresolved: u64,
    stale_cache: u64,
}

struct CachedBytes {
    body: Vec<u8>,
    content_type: Option<String>,
    stale: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct WikidataFundingStatement {
    property: &'static str,
    predicate: &'static str,
    statement_id: String,
    object_qid: String,
    referenced: bool,
    raw: Value,
}

#[derive(Clone, Debug, PartialEq)]
struct Award {
    award_id: String,
    recipient_name: String,
    recipient_uei: String,
    agency_id: String,
    agency_name: String,
    amount: String,
    start_date: Option<String>,
    end_date: Option<String>,
    description: Option<String>,
}

struct AwardRecord<'a> {
    subject_id: &'a str,
    uei: &'a str,
    source_url: &'a str,
    document_id: &'a str,
    response_body: &'a [u8],
    award: &'a Award,
}

struct IrsGrantRecord<'a> {
    recipient_id: &'a str,
    funder_id: &'a str,
    funder_name: &'a str,
    document_id: &'a str,
    source_url: &'a str,
    body: &'a [u8],
    tax_year: Option<&'a str>,
    index: usize,
    grant: &'a IrsGrant,
}

#[derive(Clone, Debug, PartialEq)]
struct IrsGrant {
    recipient_ein: Option<String>,
    recipient_name: String,
    amount: String,
    purpose: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Irs990Pf {
    filer_ein: Option<String>,
    filer_name: Option<String>,
    tax_year: Option<String>,
    grants: Vec<IrsGrant>,
}

#[derive(Clone, Debug, PartialEq)]
struct FaraPayment {
    registration_number: String,
    principal_name: String,
    recipient_scheme: &'static str,
    recipient_id: String,
    recipient_name: String,
    amount: String,
    currency: String,
    period_start: String,
    period_end: String,
    purpose: String,
    source_url: String,
    source_record_id: String,
}

#[derive(Clone, Debug, PartialEq)]
struct CuratedFara {
    curated_by: String,
    license: String,
    payments: Vec<FaraPayment>,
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

fn cache_is_fresh(record: &FundingSourceCacheRecord) -> bool {
    Utc::now()
        .signed_duration_since(record.retrieved_at)
        .to_std()
        .is_ok_and(|age| age < CACHE_FRESH)
}

fn cached_bytes(record: &FundingSourceCacheRecord, stale: bool) -> CachedBytes {
    CachedBytes {
        body: record.body.clone(),
        content_type: record.content_type.clone(),
        stale,
    }
}

#[derive(Clone, Copy)]
struct FundingCacheRequest<'a> {
    source: &'a str,
    cache_key: &'a str,
    request_url: &'a str,
    license: &'a str,
    max_bytes: usize,
}

async fn request_cached(
    database: &Database,
    request: RequestBuilder,
    context: FundingCacheRequest<'_>,
) -> Result<CachedBytes, JobError> {
    let cached = load_funding_cache(database, context).await?;
    if let Some(record) = cached.as_ref().filter(|record| cache_is_fresh(record)) {
        return Ok(cached_bytes(record, false));
    }
    let requested_url = parse_funding_url(context)?;
    let mut request = request
        .header("User-Agent", USER_AGENT)
        .timeout(Duration::from_secs(30));
    if let Some(record) = &cached {
        request = add_cache_validators(request, record);
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => return stale_or_request_error(context, cached.as_ref(), error),
    };
    complete_funding_response(database, response, cached.as_ref(), context, &requested_url).await
}

async fn load_funding_cache(
    database: &Database,
    context: FundingCacheRequest<'_>,
) -> Result<Option<FundingSourceCacheRecord>, JobError> {
    let cached = database
        .funding_source_cache(context.source, context.cache_key)
        .await
        .map_err(retryable)?;
    if cached
        .as_ref()
        .is_some_and(|record| record.body.len() > context.max_bytes)
    {
        return Err(adapter_error(
            format!(
                "{} cached response exceeded {} bytes",
                context.source, context.max_bytes
            ),
            false,
        ));
    }
    Ok(cached)
}

fn parse_funding_url(context: FundingCacheRequest<'_>) -> Result<reqwest::Url, JobError> {
    let url = reqwest::Url::parse(context.request_url).map_err(|error| {
        adapter_error(
            format!("invalid {} request URL: {error}", context.source),
            false,
        )
    })?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(adapter_error(
            format!(
                "{} request URL must be credential-free HTTPS",
                context.source
            ),
            false,
        ));
    }
    Ok(url)
}

fn add_cache_validators(
    mut request: RequestBuilder,
    cached: &FundingSourceCacheRecord,
) -> RequestBuilder {
    if let Some(etag) = cached.etag.as_deref() {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = cached.last_modified.as_deref() {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }
    request
}

fn stale_or_request_error(
    context: FundingCacheRequest<'_>,
    cached: Option<&FundingSourceCacheRecord>,
    error: reqwest::Error,
) -> Result<CachedBytes, JobError> {
    if let Some(record) = cached {
        tracing::warn!(
            source = context.source,
            cache_key = context.cache_key,
            %error,
            "funding adapter using stale cached response"
        );
        return Ok(cached_bytes(record, true));
    }
    Err(adapter_error(
        format!("{} request failed: {error}", context.source),
        true,
    ))
}

async fn complete_funding_response(
    database: &Database,
    response: reqwest::Response,
    cached: Option<&FundingSourceCacheRecord>,
    context: FundingCacheRequest<'_>,
    requested_url: &reqwest::Url,
) -> Result<CachedBytes, JobError> {
    validate_funding_response_origin(context, response.url(), requested_url)?;
    match response.status().as_u16() {
        304 => refresh_cached_response(database, cached, context).await,
        200 => read_and_store_funding_response(database, response, context).await,
        status => handle_funding_http_error(context, cached, status),
    }
}

fn validate_funding_response_origin(
    context: FundingCacheRequest<'_>,
    final_url: &reqwest::Url,
    requested_url: &reqwest::Url,
) -> Result<(), JobError> {
    if final_url.scheme() == "https"
        && final_url.host_str() == requested_url.host_str()
        && final_url.port_or_known_default() == requested_url.port_or_known_default()
        && final_url.username().is_empty()
        && final_url.password().is_none()
    {
        return Ok(());
    }
    Err(adapter_error(
        format!(
            "{} redirected outside its permitted HTTPS origin",
            context.source
        ),
        false,
    ))
}

async fn refresh_cached_response(
    database: &Database,
    cached: Option<&FundingSourceCacheRecord>,
    context: FundingCacheRequest<'_>,
) -> Result<CachedBytes, JobError> {
    let Some(record) = cached else {
        return Err(adapter_error(
            format!("{} returned 304 without a cached response", context.source),
            true,
        ));
    };
    database
        .store_funding_source_cache(&FundingSourceCacheWrite {
            source: context.source,
            cache_key: context.cache_key,
            request_url: context.request_url,
            response_status: record.response_status,
            content_type: record.content_type.as_deref(),
            etag: record.etag.as_deref(),
            last_modified: record.last_modified.as_deref(),
            sha256_raw: &record.sha256_raw,
            body: &record.body,
            provenance: &record.provenance.0,
        })
        .await
        .map_err(retryable)?;
    Ok(cached_bytes(record, false))
}

fn handle_funding_http_error(
    context: FundingCacheRequest<'_>,
    cached: Option<&FundingSourceCacheRecord>,
    status: u16,
) -> Result<CachedBytes, JobError> {
    if let Some(record) = cached {
        tracing::warn!(
            source = context.source,
            cache_key = context.cache_key,
            status,
            "funding adapter using stale cache after HTTP error"
        );
        return Ok(cached_bytes(record, true));
    }
    Err(adapter_error(
        format!("{} answered HTTP {status}", context.source),
        status == 429 || status >= 500,
    ))
}

async fn read_and_store_funding_response(
    database: &Database,
    mut response: reqwest::Response,
    context: FundingCacheRequest<'_>,
) -> Result<CachedBytes, JobError> {
    if response
        .content_length()
        .is_some_and(|length| length > context.max_bytes as u64)
    {
        return Err(adapter_error(
            format!(
                "{} response exceeded {} bytes",
                context.source, context.max_bytes
            ),
            false,
        ));
    }
    let content_type = response_header(&response, CONTENT_TYPE);
    let etag = response_header(&response, ETAG);
    let last_modified = response_header(&response, LAST_MODIFIED);
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        adapter_error(
            format!("{} response read failed: {error}", context.source),
            true,
        )
    })? {
        if body.len().saturating_add(chunk.len()) > context.max_bytes {
            return Err(adapter_error(
                format!(
                    "{} response exceeded {} bytes",
                    context.source, context.max_bytes
                ),
                false,
            ));
        }
        body.extend_from_slice(&chunk);
    }
    store_funding_response_cache(database, context, body, content_type, etag, last_modified).await
}

fn response_header(
    response: &reqwest::Response,
    header: reqwest::header::HeaderName,
) -> Option<String> {
    response
        .headers()
        .get(header)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

async fn store_funding_response_cache(
    database: &Database,
    context: FundingCacheRequest<'_>,
    body: Vec<u8>,
    content_type: Option<String>,
    etag: Option<String>,
    last_modified: Option<String>,
) -> Result<CachedBytes, JobError> {
    let sha = thesis_db::sha256_hex(&body);
    let provenance =
        json!({"license": context.license, "retrieved_by": "thesis-server/funding_job"});
    database
        .store_funding_source_cache(&FundingSourceCacheWrite {
            source: context.source,
            cache_key: context.cache_key,
            request_url: context.request_url,
            response_status: 200,
            content_type: content_type.as_deref(),
            etag: etag.as_deref(),
            last_modified: last_modified.as_deref(),
            sha256_raw: &sha,
            body: &body,
            provenance: &provenance,
        })
        .await
        .map_err(retryable)?;
    Ok(CachedBytes {
        body,
        content_type,
        stale: false,
    })
}

async fn cache_json_value(
    database: &Database,
    source: &str,
    key: &str,
    request_url: &str,
    value: &Value,
    license: &str,
) -> Result<(), JobError> {
    let body = serde_json::to_vec(value).map_err(|error| {
        adapter_error(format!("could not serialize {source} JSON: {error}"), false)
    })?;
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(adapter_error(
            format!("{source} response exceeded {MAX_RESPONSE_BYTES} bytes"),
            false,
        ));
    }
    let sha = thesis_db::sha256_hex(&body);
    let provenance = json!({"license": license, "retrieved_by": "thesis-server/funding_job"});
    database
        .store_funding_source_cache(&FundingSourceCacheWrite {
            source,
            cache_key: key,
            request_url,
            response_status: 200,
            content_type: Some("application/json"),
            etag: None,
            last_modified: None,
            sha256_raw: &sha,
            body: &body,
            provenance: &provenance,
        })
        .await
        .map_err(retryable)
}

async fn cached_wikidata_value(
    database: &Database,
    http: &Client,
    source: &str,
    key: &str,
    request_url: &str,
    params: &[(&str, &str)],
) -> Result<(Value, bool), JobError> {
    let cached = database
        .funding_source_cache(source, key)
        .await
        .map_err(retryable)?;
    if cached
        .as_ref()
        .is_some_and(|record| record.body.len() > MAX_RESPONSE_BYTES)
    {
        return Err(adapter_error(
            format!("cached Wikidata response exceeded {MAX_RESPONSE_BYTES} bytes"),
            false,
        ));
    }
    if let Some(record) = cached.as_ref().filter(|record| cache_is_fresh(record)) {
        let value = serde_json::from_slice(&record.body).map_err(|error| {
            adapter_error(format!("cached Wikidata JSON is invalid: {error}"), false)
        })?;
        return Ok((value, false));
    }
    let fetched = match wikidata_api::get(http, params).await {
        Ok(value) => value,
        Err(Failure::RateLimited(wait)) => {
            if let Some(record) = cached.as_ref() {
                return serde_json::from_slice(&record.body)
                    .map(|value| (value, true))
                    .map_err(|error| {
                        adapter_error(format!("cached Wikidata JSON is invalid: {error}"), false)
                    });
            }
            return Err(adapter_error(
                format!(
                    "Wikidata rate limited funding ingestion for {} seconds",
                    wait.as_secs()
                ),
                true,
            ));
        }
        Err(Failure::Other(message)) => {
            if let Some(record) = cached.as_ref() {
                return serde_json::from_slice(&record.body)
                    .map(|value| (value, true))
                    .map_err(|error| {
                        adapter_error(format!("cached Wikidata JSON is invalid: {error}"), false)
                    });
            }
            return Err(adapter_error(message, true));
        }
    };
    cache_json_value(database, source, key, request_url, &fetched, "CC0-1.0").await?;
    Ok((fetched, false))
}

fn valid_qid(qid: &str) -> bool {
    qid.strip_prefix('Q').is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn parse_wikidata_funding(claims: &Value) -> Vec<WikidataFundingStatement> {
    [("P8324", "funded_by"), ("P2770", "source_of_income")]
        .into_iter()
        .flat_map(|(property, predicate)| {
            claims[property]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |statement| {
                    let object_qid = statement["mainsnak"]["datavalue"]["value"]["id"].as_str()?;
                    if !valid_qid(object_qid) {
                        return None;
                    }
                    let statement_id = statement["id"].as_str().map_or_else(
                        || stable_hash(&[json!(property), statement.clone()])[..24].to_owned(),
                        str::to_owned,
                    );
                    Some(WikidataFundingStatement {
                        property,
                        predicate,
                        statement_id,
                        object_qid: object_qid.to_owned(),
                        referenced: statement["references"]
                            .as_array()
                            .is_some_and(|references| !references.is_empty()),
                        raw: statement.clone(),
                    })
                })
        })
        .collect()
}

fn response_url_for_qid(qid: &str) -> String {
    format!("{WIKIDATA_API}?action=wbgetentities&ids={qid}&props=claims&format=json")
}

async fn wikidata_labels(
    database: &Database,
    http: &Client,
    qids: &[String],
    tally: &mut Tally,
) -> Result<BTreeMap<String, String>, JobError> {
    if qids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids = qids.join("|");
    let key = stable_hash(&[json!(ids)])[..32].to_owned();
    let url = format!(
        "{WIKIDATA_API}?action=wbgetentities&ids={ids}&props=labels&languages=en&format=json"
    );
    let (value, stale) = cached_wikidata_value(
        database,
        http,
        "wikidata_funding_labels",
        &key,
        &url,
        &[
            ("action", "wbgetentities"),
            ("ids", &ids),
            ("props", "labels"),
            ("languages", "en"),
        ],
    )
    .await?;
    tally.stale_cache += u64::from(stale);
    let mut labels = BTreeMap::new();
    for qid in qids {
        let label = value["entities"][qid]["labels"]["en"]["value"]
            .as_str()
            .unwrap_or(qid)
            .to_owned();
        labels.insert(qid.clone(), label);
    }
    Ok(labels)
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

async fn record_wikidata_statement(
    database: &Database,
    subject_id: &str,
    subject_qid: &str,
    statement: &WikidataFundingStatement,
    label: &str,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let object_id = database
        .resolve_external_entity("wikidata_qid", &statement.object_qid, "legal_entity", label)
        .await
        .map_err(retryable)?;
    let evidence_class = if statement.referenced {
        "wikidata_referenced_statement"
    } else {
        "third_party_assessment"
    };
    let raw_snapshot = json!({
        "retrieved_from": response_url_for_qid(subject_qid),
        "subject_qid": subject_qid,
        "property": statement.property,
        "statement": statement.raw,
    })
    .to_string()
    .into_bytes();
    let statement_key = stable_hash(&[
        json!(subject_qid),
        json!(statement.property),
        json!(statement.statement_id),
    ]);
    let source_url = format!(
        "https://www.wikidata.org/wiki/{subject_qid}#{}",
        statement.statement_id
    );
    let written = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: format!("doc_wikidata_funding_{}", &statement_key[..32]),
                source_url,
                document_type: "wikidata_funding_statement".to_owned(),
                source_class: evidence_class.to_owned(),
                title: Some(format!("Wikidata {subject_qid} {} statement", statement.property)),
            },
            raw_snapshot,
            retriever: EXTRACTOR.to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/json".to_owned()),
            locator: json!({"property": statement.property, "statement_id": statement.statement_id}),
            structured_value: json!({
                "property": statement.property,
                "subject_qid": subject_qid,
                "funder_qid": statement.object_qid,
                "funder_name": label,
                "referenced": statement.referenced,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: statement.referenced.then(|| ASSERTED_BY.to_owned()),
            subject_entity_id: subject_id.to_owned(),
            predicate: statement.predicate.to_owned(),
            object: StatementObject::Entity(object_id),
            qualifiers: json!({"wikidata_property": statement.property, "wikidata_statement_id": statement.statement_id}),
            asserted_by: ASSERTED_BY.to_owned(),
            evidence_class: evidence_class.to_owned(),
            method_version: METHOD_VERSION.to_owned(),
        })
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    if statement.referenced {
        if materialize(database, &written.claim_id).await? {
            tally.accepted += 1;
        } else {
            tally.candidates += 1;
        }
    } else {
        tally.candidates += 1;
    }
    Ok(())
}

async fn run_wikidata(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let pending = database
        .identifiers_to_check(WIKIDATA_SOURCE, "wikidata_qid", 7, MAX_WIKIDATA_ITEMS)
        .await
        .map_err(retryable)?;
    for (subject_id, qid) in pending {
        if !valid_qid(&qid) {
            database
                .mark_checked(WIKIDATA_SOURCE, &qid, "invalid_identifier", None)
                .await
                .map_err(retryable)?;
            continue;
        }
        let (item, stale) = cached_wikidata_value(
            database,
            http,
            WIKIDATA_SOURCE,
            &qid,
            &response_url_for_qid(&qid),
            &[
                ("action", "wbgetentities"),
                ("ids", &qid),
                ("props", "claims"),
            ],
        )
        .await?;
        tally.stale_cache += u64::from(stale);
        let claims = &item["entities"][&qid]["claims"];
        if claims.is_null() {
            database
                .mark_checked(WIKIDATA_SOURCE, &qid, "item_unavailable", None)
                .await
                .map_err(retryable)?;
            tally.items_read += 1;
            continue;
        }
        let statements = parse_wikidata_funding(claims);
        let object_qids = statements
            .iter()
            .map(|statement| statement.object_qid.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let labels = wikidata_labels(database, http, &object_qids, tally).await?;
        for statement in &statements {
            let label = labels
                .get(&statement.object_qid)
                .map(String::as_str)
                .unwrap_or(&statement.object_qid);
            record_wikidata_statement(database, &subject_id, &qid, statement, label, tally).await?;
        }
        database
            .mark_checked(
                WIKIDATA_SOURCE,
                &qid,
                if statements.is_empty() {
                    "no_funding_statements"
                } else {
                    "funding_statements"
                },
                Some(&statements.len().to_string()),
            )
            .await
            .map_err(retryable)?;
        tally.items_read += 1;
    }
    Ok(())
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

fn normalize_uei(raw: &str) -> Option<String> {
    let uei = raw.trim().to_ascii_uppercase();
    (uei.len() == 12 && uei.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(uei)
}

fn parse_usa_awards(payload: &Value, expected_uei: &str) -> Vec<Award> {
    let Some(expected_uei) = normalize_uei(expected_uei) else {
        return Vec::new();
    };
    let Some(rows) = payload["results"].as_array() else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let recipient_uei = normalize_uei(&string_field(row, &["Recipient UEI"])?)?;
            if recipient_uei != expected_uei {
                return None;
            }
            let agency = &row["Awarding Agency"];
            let agency_id = string_field(agency, &["id"])
                .or_else(|| string_field(row, &["Awarding Agency Code"]))?;
            let agency_name = string_field(agency, &["name"])
                .or_else(|| string_field(row, &["Awarding Agency Name"]))?;
            Some(Award {
                award_id: string_field(row, &["Award ID"])?,
                recipient_name: string_field(row, &["Recipient Name"]).unwrap_or_default(),
                recipient_uei,
                agency_id,
                agency_name,
                amount: parse_amount(&row["Award Amount"])?,
                start_date: string_field(row, &["Start Date", "Period of Performance Start Date"]),
                end_date: string_field(
                    row,
                    &["End Date", "Period of Performance Current End Date"],
                ),
                description: string_field(row, &["Description"]),
            })
        })
        .collect()
}

fn usa_spending_query(uei: &str) -> Value {
    json!({
        "filters": {
            "recipient_search_text": [uei],
            "time_period": [{"start_date": "2007-10-01", "end_date": Utc::now().format("%Y-%m-%d").to_string()}],
            "award_type_codes": ["A", "B", "C", "D"]
        },
        "fields": ["Award ID", "Recipient Name", "Recipient UEI", "Award Amount", "Start Date", "End Date", "Awarding Agency", "Description"],
        "page": 1,
        "limit": 100,
        "sort": "Award Amount",
        "order": "desc",
        "subawards": false
    })
}

fn usaspending_document_id(response_body: &[u8]) -> String {
    format!(
        "doc_usaspending_{}",
        &thesis_db::sha256_hex(response_body)[..32]
    )
}

async fn record_award(
    database: &Database,
    record: AwardRecord<'_>,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let AwardRecord {
        subject_id,
        uei,
        source_url,
        document_id,
        response_body,
        award,
    } = record;
    let funder_id = database
        .resolve_external_entity(
            "usaspending_agency_id",
            &award.agency_id,
            "organization",
            &award.agency_name,
        )
        .await
        .map_err(retryable)?;
    let qualifiers = json!({
        "amount": award.amount,
        "currency": "USD",
        "period_start": award.start_date,
        "period_end": award.end_date,
        "purpose": award.description,
        "award_id": award.award_id,
        "recipient_uei": uei,
    });
    let recorded = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: document_id.to_owned(),
                source_url: source_url.to_owned(),
                document_type: "usaspending_award_response".to_owned(),
                source_class: "government_record".to_owned(),
                title: Some(format!(
                    "USAspending award response for recipient UEI {uei}"
                )),
            },
            raw_snapshot: response_body.to_vec(),
            retriever: "funding_ingest.usaspending".to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/json".to_owned()),
            locator: json!({"award_id": award.award_id, "recipient_uei": uei}),
            structured_value: json!({
                "award_id": award.award_id,
                "recipient_name": award.recipient_name,
                "recipient_uei": award.recipient_uei,
                "agency_id": award.agency_id,
                "agency_name": award.agency_name,
                "amount": award.amount,
                "currency": "USD",
                "start_date": award.start_date,
                "end_date": award.end_date,
                "description": award.description,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: Some(ASSERTED_BY.to_owned()),
            subject_entity_id: subject_id.to_owned(),
            predicate: "funded_by".to_owned(),
            object: StatementObject::Entity(funder_id),
            qualifiers,
            asserted_by: ASSERTED_BY.to_owned(),
            evidence_class: "government_record".to_owned(),
            method_version: METHOD_VERSION.to_owned(),
        })
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    if materialize(database, &recorded.claim_id).await? {
        tally.accepted += 1;
    } else {
        tally.candidates += 1;
    }
    Ok(())
}

async fn run_usaspending(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let targets = database
        .identifiers_to_check(USA_SPENDING_SOURCE, "uei", 30, MAX_UEIS)
        .await
        .map_err(retryable)?;
    for (subject_id, uei) in targets {
        let Some(uei) = normalize_uei(&uei) else {
            database
                .mark_checked(USA_SPENDING_SOURCE, &uei, "invalid_identifier", None)
                .await
                .map_err(retryable)?;
            continue;
        };
        let query = usa_spending_query(&uei);
        let request_url = USA_SPENDING_API.to_owned();
        let key = uei.clone();
        let response = request_cached(
            database,
            http.post(USA_SPENDING_API).json(&query),
            FundingCacheRequest {
                source: USA_SPENDING_SOURCE,
                cache_key: &key,
                request_url: &request_url,
                license: "us_government_public_data",
                max_bytes: MAX_RESPONSE_BYTES,
            },
        )
        .await?;
        tally.stale_cache += u64::from(response.stale);
        let payload: Value = serde_json::from_slice(&response.body).map_err(|error| {
            adapter_error(format!("USAspending returned invalid JSON: {error}"), true)
        })?;
        let document_id = usaspending_document_id(&response.body);
        let awards = parse_usa_awards(&payload, &uei);
        for award in &awards {
            record_award(
                database,
                AwardRecord {
                    subject_id: &subject_id,
                    uei: &uei,
                    source_url: USA_SPENDING_API,
                    document_id: &document_id,
                    response_body: &response.body,
                    award,
                },
                tally,
            )
            .await?;
        }
        database
            .mark_checked(
                USA_SPENDING_SOURCE,
                &uei,
                if awards.is_empty() {
                    "no_exact_uei_awards"
                } else {
                    "awards"
                },
                Some(&awards.len().to_string()),
            )
            .await
            .map_err(retryable)?;
    }
    Ok(())
}

fn xml_local_name(raw: &str) -> &str {
    raw.rsplit(':').next().unwrap_or(raw)
}

fn xml_character(value: u32) -> Option<char> {
    if !matches!(value, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF) {
        return None;
    }
    char::from_u32(value)
}

fn xml_tag_end(xml: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (offset, character) in xml[start..].char_indices() {
        match quote {
            Some(expected) if character == expected => quote = None,
            Some(_) => continue,
            None => match character {
                '"' | '\'' => quote = Some(character),
                '>' => return Some(start + offset),
                _ => {}
            },
        }
    }
    None
}

fn xml_decode(raw: &str) -> Result<String, String> {
    let mut decoded = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(index) = rest.find('&') {
        decoded.push_str(&rest[..index]);
        let entity_end = rest[index..]
            .find(';')
            .map(|offset| index + offset)
            .ok_or_else(|| "unterminated XML entity".to_owned())?;
        let entity = &rest[index + 1..entity_end];
        match entity {
            "amp" => decoded.push('&'),
            "lt" => decoded.push('<'),
            "gt" => decoded.push('>'),
            "quot" => decoded.push('"'),
            "apos" => decoded.push('\''),
            numeric if numeric.starts_with("#x") || numeric.starts_with("#X") => {
                let value = u32::from_str_radix(&numeric[2..], 16)
                    .map_err(|_| "invalid XML character reference".to_owned())?;
                decoded.push(
                    xml_character(value)
                        .ok_or_else(|| "invalid XML character reference".to_owned())?,
                );
            }
            numeric if numeric.starts_with('#') => {
                let value = numeric[1..]
                    .parse::<u32>()
                    .map_err(|_| "invalid XML character reference".to_owned())?;
                decoded.push(
                    xml_character(value)
                        .ok_or_else(|| "invalid XML character reference".to_owned())?,
                );
            }
            _ => return Err("unknown XML entity".to_owned()),
        }
        rest = &rest[entity_end + 1..];
    }
    decoded.push_str(rest);
    Ok(decoded)
}

#[derive(Default)]
struct IrsXmlState {
    stack: Vec<String>,
    groups: Vec<BTreeMap<String, String>>,
    current_group: Option<BTreeMap<String, String>>,
    group_depth: usize,
    filer_ein: Option<String>,
    filer_name: Option<String>,
    tax_year: Option<String>,
    root_seen: bool,
    root_closed: bool,
}

fn parse_irs_xml(body: &[u8]) -> Result<Irs990Pf, String> {
    let xml = std::str::from_utf8(body).map_err(|_| "IRS response is not UTF-8 XML".to_owned())?;
    if xml.contains("<!DOCTYPE") || xml.contains("<!ENTITY") {
        return Err("IRS XML DTD/entity declarations are not accepted".to_owned());
    }
    let mut state = IrsXmlState::default();
    let mut cursor = 0;
    while let Some(open_relative) = xml[cursor..].find('<') {
        let open = cursor + open_relative;
        append_irs_xml_text(xml, cursor, open, &mut state)?;
        cursor = consume_irs_xml_markup(xml, open, &mut state)?;
    }
    finish_irs_xml(xml, cursor, &state)?;
    Ok(Irs990Pf {
        filer_ein: state.filer_ein.and_then(|raw| normalize_ein(&raw)),
        filer_name: state.filer_name,
        tax_year: state.tax_year,
        grants: state
            .groups
            .into_iter()
            .filter_map(parse_irs_grant)
            .collect(),
    })
}

fn append_irs_xml_text(
    xml: &str,
    start: usize,
    end: usize,
    state: &mut IrsXmlState,
) -> Result<(), String> {
    let value = xml_decode(xml[start..end].trim())?;
    if value.is_empty() {
        return Ok(());
    }
    let Some(tag) = state.stack.last().cloned() else {
        return Err("text outside IRS XML root".to_owned());
    };
    if matches!(tag.as_str(), "TaxYr" | "TaxYear") && state.tax_year.is_none() {
        state.tax_year = Some(value.clone());
    }
    if let Some(group) = state.current_group.as_mut() {
        append_irs_grant_field(group, &tag, value);
    } else {
        capture_irs_filer_field(state, &tag, value);
    }
    Ok(())
}

fn append_irs_grant_field(group: &mut BTreeMap<String, String>, tag: &str, value: String) {
    if !matches!(
        tag,
        "RecipientEIN"
            | "RecipientBusinessName"
            | "BusinessNameLine1Txt"
            | "BusinessNameLine2Txt"
            | "Amt"
            | "GrantOrContributionAmt"
            | "GrantOrContributionPurposeTxt"
            | "PurposeTxt"
    ) {
        return;
    }
    group
        .entry(tag.to_owned())
        .and_modify(|existing| {
            if !existing.is_empty() {
                existing.push(' ');
            }
            existing.push_str(&value);
        })
        .or_insert(value);
}

fn capture_irs_filer_field(state: &mut IrsXmlState, tag: &str, value: String) {
    if state.stack.iter().any(|part| part == "Filer") {
        if tag == "EIN" && state.filer_ein.is_none() {
            state.filer_ein = Some(value.clone());
        }
        if tag == "BusinessNameLine1Txt" && state.filer_name.is_none() {
            state.filer_name = Some(value.clone());
        }
    }
    if matches!(tag, "TaxYr" | "TaxYear") && state.tax_year.is_none() {
        state.tax_year = Some(value);
    }
}

fn consume_irs_xml_markup(
    xml: &str,
    open: usize,
    state: &mut IrsXmlState,
) -> Result<usize, String> {
    if xml[open..].starts_with("<!--") {
        return skip_irs_xml_comment(xml, open);
    }
    let close = xml_tag_end(xml, open).ok_or_else(|| "unterminated IRS XML tag".to_owned())?;
    let raw_tag = xml[open + 1..close].trim();
    if raw_tag.starts_with("![CDATA[") {
        return append_irs_cdata(xml, close, state);
    }
    if raw_tag.starts_with('?') {
        return Ok(close + 1);
    }
    if raw_tag.starts_with('!') {
        return Err("unsupported IRS XML declaration".to_owned());
    }
    if let Some(closing) = raw_tag.strip_prefix('/') {
        close_irs_xml_element(closing.trim(), state)?;
    } else {
        open_irs_xml_element(raw_tag, state)?;
    }
    Ok(close + 1)
}

fn skip_irs_xml_comment(xml: &str, open: usize) -> Result<usize, String> {
    xml[open + 4..]
        .find("-->")
        .map(|offset| open + 4 + offset + 3)
        .ok_or_else(|| "unterminated IRS XML comment".to_owned())
}

fn append_irs_cdata(xml: &str, tag_end: usize, state: &mut IrsXmlState) -> Result<usize, String> {
    let cdata_end = xml[tag_end + 1..]
        .find("]]>")
        .map(|offset| tag_end + 1 + offset)
        .ok_or_else(|| "unterminated IRS XML CDATA".to_owned())?;
    if state.stack.is_empty() {
        return Err("IRS XML CDATA appears outside the root element".to_owned());
    }
    if let (Some(group), Some(tag)) = (state.current_group.as_mut(), state.stack.last()) {
        group
            .entry(tag.clone())
            .or_default()
            .push_str(&xml[tag_end + 1..cdata_end]);
    }
    Ok(cdata_end + 3)
}

fn close_irs_xml_element(closing: &str, state: &mut IrsXmlState) -> Result<(), String> {
    let closing = xml_local_name(closing);
    let Some(opening) = state.stack.pop() else {
        return Err("unexpected IRS XML closing tag".to_owned());
    };
    if opening != closing {
        return Err("mismatched IRS XML tags".to_owned());
    }
    if state.stack.is_empty() {
        state.root_closed = true;
    }
    if state.current_group.is_some() && state.stack.len() + 1 == state.group_depth {
        state
            .groups
            .push(state.current_group.take().unwrap_or_default());
        state.group_depth = 0;
    }
    Ok(())
}

fn open_irs_xml_element(raw_tag: &str, state: &mut IrsXmlState) -> Result<(), String> {
    let self_closing = raw_tag.ends_with('/');
    let name = raw_tag
        .trim_end_matches('/')
        .split_ascii_whitespace()
        .next()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "empty IRS XML tag".to_owned())?;
    let name = xml_local_name(name).to_owned();
    if state.stack.is_empty() {
        if state.root_seen {
            return Err("multiple IRS XML root elements".to_owned());
        }
        state.root_seen = true;
    }
    if matches!(
        name.as_str(),
        "GrantOrContributionPdDurYrGrp" | "PFGrntOrCntrbtnPdDrYr"
    ) {
        if state.current_group.is_some() {
            return Err("nested IRS grant groups are unsupported".to_owned());
        }
        state.current_group = Some(BTreeMap::new());
        state.group_depth = state.stack.len() + 1;
    }
    if !self_closing {
        state.stack.push(name);
    } else if state.stack.is_empty() {
        state.root_closed = true;
    }
    Ok(())
}

fn finish_irs_xml(xml: &str, cursor: usize, state: &IrsXmlState) -> Result<(), String> {
    if state.stack.is_empty() && !xml[cursor..].trim().is_empty() {
        return Err("text outside IRS XML root".to_owned());
    }
    if !state.root_seen
        || !state.root_closed
        || state.current_group.is_some()
        || !state.stack.is_empty()
    {
        return Err("incomplete IRS XML document".to_owned());
    }
    Ok(())
}

fn parse_irs_grant(group: BTreeMap<String, String>) -> Option<IrsGrant> {
    let recipient_ein = group.get("RecipientEIN").and_then(|raw| normalize_ein(raw));
    let recipient_name = group
        .get("BusinessNameLine1Txt")
        .or_else(|| group.get("RecipientBusinessName"))
        .map(|name| {
            group
                .get("BusinessNameLine2Txt")
                .filter(|line| !line.trim().is_empty())
                .map_or_else(
                    || name.trim().to_owned(),
                    |line| format!("{} {}", name.trim(), line.trim()),
                )
        })
        .unwrap_or_default();
    let amount = ["Amt", "GrantOrContributionAmt"]
        .iter()
        .find_map(|field| group.get(*field))
        .and_then(|raw| parse_positive_amount(raw))?;
    let purpose = group
        .get("GrantOrContributionPurposeTxt")
        .or_else(|| group.get("PurposeTxt"))
        .map(|purpose| purpose.trim().to_owned())
        .filter(|purpose| !purpose.is_empty());
    Some(IrsGrant {
        recipient_ein,
        recipient_name,
        amount,
        purpose,
    })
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

async fn record_irs_grant(
    database: &Database,
    record: IrsGrantRecord<'_>,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let IrsGrantRecord {
        recipient_id,
        funder_id,
        funder_name,
        document_id,
        source_url,
        body,
        tax_year,
        index,
        grant,
    } = record;
    let qualifiers = json!({
        "amount": grant.amount,
        "currency": "USD",
        "period": tax_year.map(|year| format!("FY{year}")),
        "purpose": grant.purpose,
    });
    let recorded = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: document_id.to_owned(),
                source_url: source_url.to_owned(),
                document_type: "irs_990pf_grants".to_owned(),
                source_class: "government_record".to_owned(),
                title: Some(format!("IRS Form 990-PF grant filing for {funder_name}")),
            },
            raw_snapshot: body.to_vec(),
            retriever: "funding_ingest.irs_990pf".to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/xml".to_owned()),
            locator: json!({"grant_group_index": index, "recipient_ein": grant.recipient_ein}),
            structured_value: json!({
                "recipient_name": grant.recipient_name,
                "recipient_ein": grant.recipient_ein,
                "amount": grant.amount,
                "currency": "USD",
                "tax_year": tax_year,
                "purpose": grant.purpose,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: Some(ASSERTED_BY.to_owned()),
            subject_entity_id: recipient_id.to_owned(),
            predicate: "funded_by".to_owned(),
            object: StatementObject::Entity(funder_id.to_owned()),
            qualifiers,
            asserted_by: ASSERTED_BY.to_owned(),
            evidence_class: "government_record".to_owned(),
            method_version: METHOD_VERSION.to_owned(),
        })
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    if materialize(database, &recorded.claim_id).await? {
        tally.accepted += 1;
    } else {
        tally.candidates += 1;
    }
    Ok(())
}

async fn run_irs_990pf(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<Option<String>, JobError> {
    let Some(configured_url) = std::env::var(IRS_990PF_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        return Ok(Some(format!(
            "{IRS_990PF_ENV} is not configured; IRS 990-PF ingestion is blocked"
        )));
    };
    let url = match allowed_https_url(&configured_url, &["www.irs.gov", "apps.irs.gov"]) {
        Ok(url) => url,
        Err(error) => {
            return Ok(Some(format!(
                "IRS 990-PF configured source is blocked: {}",
                error.message
            )));
        }
    };
    let cache_key = stable_hash(&[json!(url.as_str())])[..32].to_owned();
    let fetched = match request_cached(
        database,
        http.get(url.clone()),
        FundingCacheRequest {
            source: IRS_990PF_SOURCE,
            cache_key: &cache_key,
            request_url: url.as_str(),
            license: "public_domain",
            max_bytes: MAX_RESPONSE_BYTES,
        },
    )
    .await
    {
        Ok(fetched) => fetched,
        Err(error) if !error.retryable => {
            return Ok(Some(format!(
                "IRS 990-PF source is blocked: {}",
                error.message
            )));
        }
        Err(error) => return Err(error),
    };
    tally.stale_cache += u64::from(fetched.stale);
    if fetched
        .content_type
        .as_deref()
        .is_some_and(|content_type| content_type.to_ascii_lowercase().contains("zip"))
        || url.path().to_ascii_lowercase().ends_with(".zip")
    {
        return Ok(Some("IRS 990-PF bulk ZIP is configured, but this adapter accepts direct XML filings only; configure an XML URL".to_owned()));
    }
    let filing = match parse_irs_xml(&fetched.body) {
        Ok(filing) => filing,
        Err(error) => return Ok(Some(format!("IRS 990-PF XML is unavailable: {error}"))),
    };
    let Some(filer_ein) = filing.filer_ein.as_deref() else {
        return Ok(Some(
            "IRS 990-PF filing has no exact filer EIN; no funder claim was created".to_owned(),
        ));
    };
    if filing.grants.is_empty() {
        return Ok(None);
    }
    let funder_name = filing
        .filer_name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(filer_ein);
    let funder_id = database
        .resolve_external_entity("ein", filer_ein, "organization", funder_name)
        .await
        .map_err(retryable)?;
    let recipient_eins = filing
        .grants
        .iter()
        .filter_map(|grant| grant.recipient_ein.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let recipients = database
        .funding_entities_by_external_ids("ein", &recipient_eins)
        .await
        .map_err(retryable)?;
    let document_id = format!("doc_irs_990pf_{}", &cache_key[..32]);
    for (index, grant) in filing.grants.iter().enumerate() {
        let Some(ein) = grant.recipient_ein.as_ref() else {
            tally.unresolved += 1;
            continue;
        };
        let Some(recipient_id) = recipients.get(ein) else {
            tally.unresolved += 1;
            continue;
        };
        record_irs_grant(
            database,
            IrsGrantRecord {
                recipient_id,
                funder_id: &funder_id,
                funder_name,
                document_id: &document_id,
                source_url: url.as_str(),
                body: &fetched.body,
                tax_year: filing.tax_year.as_deref(),
                index,
                grant,
            },
            tally,
        )
        .await?;
    }
    Ok(None)
}

fn parse_curated_fara(value: &Value) -> Result<CuratedFara, String> {
    let curated_by = value["curated_by"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "curated FARA data must name a human curator".to_owned())?
        .to_owned();
    let license = value["license"]
        .as_str()
        .ok_or_else(|| "curated FARA data must declare its source licence".to_owned())?
        .to_owned();
    if !matches!(
        license.as_str(),
        "public_domain" | "government_public_record"
    ) {
        return Err(
            "curated FARA source licence is not an approved public-record licence".to_owned(),
        );
    }
    let rows = value["payments"]
        .as_array()
        .ok_or_else(|| "curated FARA data needs a payments array".to_owned())?;
    if rows.len() > MAX_FARA_RECORDS {
        return Err(format!(
            "curated FARA payments exceed the per-run limit of {MAX_FARA_RECORDS}"
        ));
    }
    let mut payments = Vec::new();
    for row in rows {
        let registration_number = string_field(row, &["registration_number"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks a registration number".to_owned())?;
        let principal_name = string_field(row, &["principal_name"])
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "FARA payment lacks a principal name".to_owned())?;
        let recipient_ein =
            string_field(row, &["recipient_ein"]).and_then(|value| normalize_ein(&value));
        let recipient_uei =
            string_field(row, &["recipient_uei"]).and_then(|value| normalize_uei(&value));
        let (recipient_scheme, recipient_id) = match (recipient_ein, recipient_uei) {
            (Some(ein), _) => ("ein", ein),
            (None, Some(uei)) => ("uei", uei),
            (None, None) => {
                return Err("FARA payment needs an exact recipient EIN or UEI".to_owned())
            }
        };
        let source_url = string_field(row, &["source_url"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks its official source PDF URL".to_owned())?;
        let source_url_parsed =
            allowed_https_url(&source_url, &["efile.fara.gov"]).map_err(|error| error.message)?;
        if !source_url_parsed
            .path()
            .to_ascii_lowercase()
            .ends_with(".pdf")
        {
            return Err(
                "curated FARA evidence URL must be an official efile.fara.gov PDF".to_owned(),
            );
        }
        let currency = string_field(row, &["currency"])
            .filter(|value| {
                value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_alphabetic())
            })
            .ok_or_else(|| "FARA payment currency must be a three-letter code".to_owned())?
            .to_ascii_uppercase();
        let amount = parse_amount(&row["amount"])
            .ok_or_else(|| "FARA payment amount must be positive".to_owned())?;
        let period_start = string_field(row, &["period_start"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks a period start".to_owned())?;
        let period_end = string_field(row, &["period_end"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks a period end".to_owned())?;
        let purpose = string_field(row, &["purpose"])
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "FARA payment lacks a purpose".to_owned())?;
        let source_record_id = string_field(row, &["source_record_id"])
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "FARA payment lacks a source record locator".to_owned())?;
        payments.push(FaraPayment {
            registration_number,
            principal_name,
            recipient_scheme,
            recipient_id,
            recipient_name: string_field(row, &["recipient_name"]).unwrap_or_default(),
            amount,
            currency,
            period_start,
            period_end,
            purpose,
            source_url,
            source_record_id,
        });
    }
    Ok(CuratedFara {
        curated_by,
        license,
        payments,
    })
}

fn read_bounded_file(path: &str, max_bytes: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut bounded = std::fs::File::open(path)?.take((max_bytes as u64).saturating_add(1));
    let mut bytes = Vec::new();
    bounded.read_to_end(&mut bytes)?;
    Ok((bytes.len() <= max_bytes).then_some(bytes))
}

async fn read_fara_curated(
    database: &Database,
    tally: &mut Tally,
) -> Result<Result<(Vec<u8>, CuratedFara), String>, JobError> {
    let Some(path) = std::env::var(FARA_CURATED_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        return Ok(Err(format!(
            "{FARA_CURATED_ENV} is not configured; curated FARA ingestion is blocked"
        )));
    };
    let cache_key = stable_hash(&[json!(path)])[..32].to_owned();
    let source_url = format!("file://{}", path);
    let bytes = match read_bounded_file(&path, MAX_RESPONSE_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => {
            return Ok(Err(format!(
                "curated FARA file exceeds {MAX_RESPONSE_BYTES} bytes"
            )))
        }
        Err(error) => {
            if let Some(cached) = database
                .funding_source_cache(FARA_SOURCE, &cache_key)
                .await
                .map_err(retryable)?
            {
                tally.stale_cache += 1;
                cached.body
            } else {
                return Ok(Err(format!("curated FARA file is unavailable: {error}")));
            }
        }
    };
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Ok(Err(format!(
            "cached curated FARA file exceeds {MAX_RESPONSE_BYTES} bytes"
        )));
    }
    let value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(error) => return Ok(Err(format!("curated FARA file is invalid JSON: {error}"))),
    };
    let curated = match parse_curated_fara(&value) {
        Ok(curated) => curated,
        Err(error) => return Ok(Err(error)),
    };
    let sha = thesis_db::sha256_hex(&bytes);
    let provenance = json!({"license": curated.license, "curated_by": curated.curated_by});
    database
        .store_funding_source_cache(&FundingSourceCacheWrite {
            source: FARA_SOURCE,
            cache_key: &cache_key,
            request_url: &source_url,
            response_status: 200,
            content_type: Some("application/json"),
            etag: None,
            last_modified: None,
            sha256_raw: &sha,
            body: &bytes,
            provenance: &provenance,
        })
        .await
        .map_err(retryable)?;
    Ok(Ok((bytes, curated)))
}

async fn record_fara_payment(
    database: &Database,
    http: &Client,
    manifest_bytes: &[u8],
    curator: &str,
    license: &str,
    payment: &FaraPayment,
    tally: &mut Tally,
) -> Result<Option<String>, JobError> {
    let target = database
        .funding_entities_by_external_ids(
            payment.recipient_scheme,
            std::slice::from_ref(&payment.recipient_id),
        )
        .await
        .map_err(retryable)?;
    let Some(recipient_id) = target.get(&payment.recipient_id) else {
        tally.unresolved += 1;
        return Ok(None);
    };
    let pdf_url = match allowed_https_url(&payment.source_url, &["efile.fara.gov"]) {
        Ok(url) => url,
        Err(error) => {
            return Ok(Some(format!(
                "FARA source record {} is blocked: {}",
                payment.source_record_id, error.message
            )));
        }
    };
    let cache_key = format!("pdf:{}", &stable_hash(&[json!(pdf_url.as_str())])[..28]);
    let cached = match request_cached(
        database,
        http.get(pdf_url.clone()),
        FundingCacheRequest {
            source: FARA_SOURCE,
            cache_key: &cache_key,
            request_url: pdf_url.as_str(),
            license,
            max_bytes: MAX_RESPONSE_BYTES,
        },
    )
    .await
    {
        Ok(cached) => cached,
        Err(error) if !error.retryable => {
            return Ok(Some(format!(
                "FARA source record {} is blocked: {}",
                payment.source_record_id, error.message
            )));
        }
        Err(error) => return Err(error),
    };
    tally.stale_cache += u64::from(cached.stale);
    let is_pdf_content_type = cached.content_type.as_deref().is_some_and(|content_type| {
        content_type
            .split(';')
            .next()
            .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("application/pdf"))
    });
    if !is_pdf_content_type || !cached.body.starts_with(b"%PDF-") {
        return Ok(Some(format!(
            "FARA source record {} is blocked because its official URL did not return a PDF",
            payment.source_record_id
        )));
    }
    let funder_id = database
        .resolve_external_entity(
            "fara_registration",
            &payment.registration_number,
            "organization",
            &payment.principal_name,
        )
        .await
        .map_err(retryable)?;
    let qualifiers = json!({
        "amount": payment.amount,
        "currency": payment.currency,
        "period_start": payment.period_start,
        "period_end": payment.period_end,
        "purpose": payment.purpose,
        "fara_registration": payment.registration_number,
    });
    let doc_key = stable_hash(&[json!(payment.source_url)])[..32].to_owned();
    let recorded = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: format!("doc_fara_payment_{doc_key}"),
                source_url: payment.source_url.clone(),
                document_type: "fara_supplemental_payment".to_owned(),
                source_class: "government_record".to_owned(),
                title: Some(format!(
                    "FARA supplemental statement, registration {}",
                    payment.registration_number
                )),
            },
            raw_snapshot: cached.body,
            retriever: "funding_ingest.fara_curated".to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/pdf".to_owned()),
            locator: json!({
                "registration_number": payment.registration_number,
                "source_record_id": payment.source_record_id,
                "curator": curator,
                "curated_manifest_sha256": thesis_db::sha256_hex(manifest_bytes),
            }),
            structured_value: json!({
                "principal_name": payment.principal_name,
                "recipient_name": payment.recipient_name,
                "recipient_id_scheme": payment.recipient_scheme,
                "recipient_id": payment.recipient_id,
                "amount": payment.amount,
                "currency": payment.currency,
                "period_start": payment.period_start,
                "period_end": payment.period_end,
                "purpose": payment.purpose,
                "source_record_id": payment.source_record_id,
                "curator": curator,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: Some(curator.to_owned()),
            subject_entity_id: recipient_id.to_owned(),
            predicate: "funded_by".to_owned(),
            object: StatementObject::Entity(funder_id),
            qualifiers,
            asserted_by: ASSERTED_BY.to_owned(),
            evidence_class: "government_record".to_owned(),
            method_version: METHOD_VERSION.to_owned(),
        })
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    if materialize(database, &recorded.claim_id).await? {
        tally.accepted += 1;
    } else {
        tally.candidates += 1;
    }
    Ok(None)
}

async fn run_fara(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<Option<String>, JobError> {
    let (manifest_bytes, curated) = match read_fara_curated(database, tally).await? {
        Ok(value) => value,
        Err(reason) => return Ok(Some(reason)),
    };
    let mut blocked = None;
    for payment in &curated.payments {
        if let Some(reason) = record_fara_payment(
            database,
            http,
            &manifest_bytes,
            &curated.curated_by,
            &curated.license,
            payment,
            tally,
        )
        .await?
        {
            blocked.get_or_insert(reason);
        }
    }
    Ok(blocked)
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
        report.status = if tally.statements == 0 {
            JobRunStatus::Blocked
        } else {
            JobRunStatus::Partial
        };
        report.detail = Some(blocked.join("; "));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        normalize_ein, normalize_uei, parse_curated_fara, parse_irs_xml, parse_usa_awards,
        parse_wikidata_funding, usaspending_document_id,
    };

    #[test]
    fn wikidata_funder_and_income_statements_are_separate_and_reference_sensitive() {
        let claims = json!({
            "P8324": [
                {"id":"Q1$fund","mainsnak":{"datavalue":{"value":{"id":"Q20"}}},"references":[{"snaks":{}}]},
                {"id":"Q1$uncited","mainsnak":{"datavalue":{"value":{"id":"Q21"}}}}
            ],
            "P2770": [{"id":"Q1$income","mainsnak":{"datavalue":{"value":{"id":"Q22"}}},"references":[{"snaks":{}}]}]
        });
        let parsed = parse_wikidata_funding(&claims);
        assert_eq!(parsed.len(), 3);
        assert_eq!(
            (parsed[0].predicate, parsed[0].referenced),
            ("funded_by", true)
        );
        assert_eq!(
            (parsed[1].predicate, parsed[1].referenced),
            ("funded_by", false)
        );
        assert_eq!(
            (parsed[2].predicate, parsed[2].referenced),
            ("source_of_income", true)
        );
    }

    #[test]
    fn usaspending_accepts_only_exact_recipient_uei_and_requires_stable_agency_id() {
        let payload = json!({"results":[
            {"Award ID":"A-1","Recipient Name":"Example News","Recipient UEI":"abc123def456","Award Amount":125.5,"Awarding Agency":{"id":"7500","name":"Department of Example"},"Description":"Printing services"},
            {"Award ID":"A-2","Recipient Name":"Name collision","Recipient UEI":"000000000000","Award Amount":500,"Awarding Agency":{"id":"7500","name":"Department of Example"}},
            {"Award ID":"A-3","Recipient Name":"Missing identifier","Recipient UEI":"ABC123DEF456","Award Amount":500},
            {"Award ID":"A-4","Recipient Name":"Exact UEI with formatted numeric amount","Recipient UEI":"ABC123DEF456","Award Amount":"12,500.50","Awarding Agency":{"id":"7500","name":"Department of Example"}},
            {"Award ID":"A-5","Recipient Name":"Negative award amount","Recipient UEI":"ABC123DEF456","Award Amount":-20,"Awarding Agency":{"id":"7500","name":"Department of Example"}}
        ]});
        let awards = parse_usa_awards(&payload, "abc123def456");
        assert_eq!(awards.len(), 2);
        assert_eq!(awards[0].award_id, "A-1");
        assert_eq!(awards[0].agency_id, "7500");
        assert_eq!(awards[0].amount, "125.5");
        assert_eq!(awards[1].award_id, "A-4");
        assert_eq!(awards[1].amount, "12500.5");
        assert_eq!(
            normalize_uei("ABC123DEF456").as_deref(),
            Some("ABC123DEF456")
        );
        assert!(normalize_uei("prefix ABC123DEF456").is_none());
        assert!(normalize_uei("name match only").is_none());
    }

    #[test]
    fn usaspending_preserves_decimal_tokens_beyond_binary_float_precision() {
        let payload: serde_json::Value = serde_json::from_slice(
            br#"{"results":[{"Award ID":"A-precision","Recipient Name":"Example News","Recipient UEI":"ABC123DEF456","Award Amount":9007199254740993.01,"Awarding Agency":{"id":"7500","name":"Department of Example"}}]}"#,
        )
        .expect("USAspending JSON");
        let awards = parse_usa_awards(&payload, "ABC123DEF456");
        assert_eq!(awards.len(), 1);
        assert_eq!(awards[0].amount, "9007199254740993.01");
    }

    #[test]
    fn usaspending_document_identity_tracks_the_cached_response_snapshot() {
        let response = br#"{"results":[{"Award ID":"A-1"}]}"#;
        let changed_response = br#"{"results":[{"Award ID":"A-2"}]}"#;
        assert_eq!(
            usaspending_document_id(response),
            usaspending_document_id(response)
        );
        assert_ne!(
            usaspending_document_id(response),
            usaspending_document_id(changed_response)
        );
    }

    #[test]
    fn irs_xml_fixture_joins_only_explicit_recipient_ein_and_preserves_grant_fields() {
        let xml = br#"<?xml version="1.0"?><Return><ReturnHeader><TaxYr>2024</TaxYr></ReturnHeader><ReturnData><IRS990PF><Filer><EIN>12-3456789</EIN><BusinessName><BusinessNameLine1Txt>Example Foundation</BusinessNameLine1Txt></BusinessName></Filer><SupplementaryInformationGrp><GrantOrContributionPdDurYrGrp><RecipientEIN>98-7654321</RecipientEIN><RecipientBusinessName><BusinessNameLine1Txt>News Outlet</BusinessNameLine1Txt><BusinessNameLine2Txt>Inc.</BusinessNameLine2Txt></RecipientBusinessName><Amt>25000.01</Amt><GrantOrContributionPurposeTxt>Local reporting</GrantOrContributionPurposeTxt></GrantOrContributionPdDurYrGrp><GrantOrContributionPdDurYrGrp><RecipientBusinessName><BusinessNameLine1Txt>Unknown Recipient</BusinessNameLine1Txt></RecipientBusinessName><Amt>1000</Amt></GrantOrContributionPdDurYrGrp></SupplementaryInformationGrp></IRS990PF></ReturnData></Return>"#;
        let parsed = parse_irs_xml(xml).expect("fixture parses");
        assert_eq!(parsed.filer_ein.as_deref(), Some("123456789"));
        assert_eq!(parsed.filer_name.as_deref(), Some("Example Foundation"));
        assert_eq!(parsed.tax_year.as_deref(), Some("2024"));
        assert_eq!(parsed.grants.len(), 2);
        assert_eq!(parsed.grants[0].recipient_ein.as_deref(), Some("987654321"));
        assert_eq!(parsed.grants[0].recipient_name, "News Outlet Inc.");
        assert_eq!(parsed.grants[0].amount, "25000.01");
        assert_eq!(parsed.grants[0].purpose.as_deref(), Some("Local reporting"));
        assert_eq!(
            parsed.grants[1].recipient_ein, None,
            "no name-only recipient join"
        );
    }

    #[test]
    fn irs_parser_rejects_entity_expansion_malformed_entities_and_tags() {
        assert!(parse_irs_xml(b"<!DOCTYPE x [<!ENTITY y 'z'>]><Return/>").is_err());
        assert!(parse_irs_xml(b"<Return><Filer></Return>").is_err());
        assert!(parse_irs_xml(b"<Return>&unlisted;</Return>").is_err());
        assert!(parse_irs_xml(b"<Return>&#0;</Return>").is_err());
        assert!(parse_irs_xml(b"<Return/><SecondRoot/>").is_err());
        assert!(parse_irs_xml(b"<Return>trailing").is_err());
        assert!(parse_irs_xml(br#"<Return attr="><Filer></Filer></Return>"#).is_err());
        assert!(parse_irs_xml(b"<Return>&unterminated</Return>").is_err());
        assert!(parse_irs_xml(b"<!-- filing comment --><Return/>").is_ok());
    }

    #[test]
    fn irs_parser_supports_documented_grant_field_aliases_and_drops_negative_amounts() {
        let xml = br#"<Return><PFGrntOrCntrbtnPdDrYr><RecipientEIN>98-7654321</RecipientEIN><GrantOrContributionAmt>125.5</GrantOrContributionAmt><PurposeTxt>Community journalism</PurposeTxt></PFGrntOrCntrbtnPdDrYr><GrantOrContributionPdDurYrGrp><RecipientEIN>12-3456789</RecipientEIN><Amt>-25</Amt></GrantOrContributionPdDurYrGrp></Return>"#;
        let parsed = parse_irs_xml(xml).expect("documented field aliases parse");
        assert_eq!(parsed.grants.len(), 1);
        assert_eq!(parsed.grants[0].recipient_ein.as_deref(), Some("987654321"));
        assert_eq!(parsed.grants[0].amount, "125.5");
        assert_eq!(
            parsed.grants[0].purpose.as_deref(),
            Some("Community journalism")
        );
        assert_eq!(normalize_ein("12-3456789").as_deref(), Some("123456789"));
        assert_eq!(normalize_ein("123456789").as_deref(), Some("123456789"));
        assert!(normalize_ein("issuer 12-3456789").is_none());
    }

    #[test]
    fn curated_fara_requires_human_provenance_approved_license_and_official_pdf() {
        let manifest = json!({
            "curated_by":"reviewer@example.test",
            "license":"public_domain",
            "payments":[{
                "registration_number":"3457","principal_name":"Example Foreign Principal",
                "recipient_ein":"12-3456789","recipient_name":"News Outlet",
                "amount":"15000.25","currency":"USD","period_start":"2025-01-01","period_end":"2025-06-30",
                "purpose":"advertising","source_url":"https://efile.fara.gov/docs/3457/payment.pdf",
                "source_record_id":"supplemental-statement-2025-1"
            }]
        });
        let parsed = parse_curated_fara(&manifest).expect("valid curated fixture");
        assert_eq!(parsed.payments.len(), 1);
        assert_eq!(parsed.payments[0].recipient_scheme, "ein");
        assert_eq!(parsed.payments[0].registration_number, "3457");
        assert_eq!(parsed.payments[0].amount, "15000.25");
        let mut prohibited = manifest.clone();
        prohibited["license"] = json!("unlicensed");
        assert!(parse_curated_fara(&prohibited).is_err());
        let mut non_official = manifest.clone();
        non_official["payments"][0]["source_url"] = json!("https://example.org/payment.pdf");
        assert!(parse_curated_fara(&non_official).is_err());
        let mut credentialed = manifest;
        credentialed["payments"][0]["source_url"] =
            json!("https://user:pass@efile.fara.gov/docs/3457/payment.pdf");
        assert!(parse_curated_fara(&credentialed).is_err());
    }
    #[test]
    fn funding_redirect_policy_allows_only_same_https_origin() {
        let origin = reqwest::Url::parse("https://records.example/filing").expect("origin");
        assert!(super::redirect_stays_on_https_origin(
            std::slice::from_ref(&origin),
            &reqwest::Url::parse("https://records.example/redirected").expect("same-origin URL"),
        ));
        assert!(!super::redirect_stays_on_https_origin(
            std::slice::from_ref(&origin),
            &reqwest::Url::parse("https://other.example/redirected").expect("cross-origin URL"),
        ));
        assert!(!super::redirect_stays_on_https_origin(
            std::slice::from_ref(&origin),
            &reqwest::Url::parse("http://records.example/redirected").expect("insecure URL"),
        ));
        assert!(!super::redirect_stays_on_https_origin(
            std::slice::from_ref(&origin),
            &reqwest::Url::parse("https://records.example:444/redirected")
                .expect("different port URL"),
        ));
        assert!(!super::redirect_stays_on_https_origin(
            std::slice::from_ref(&origin),
            &reqwest::Url::parse("https://user:pass@records.example/redirected")
                .expect("credential URL"),
        ));
        assert!(!super::redirect_stays_on_https_origin(
            &[],
            &reqwest::Url::parse("https://records.example/redirected").expect("missing origin URL"),
        ));
    }
}
