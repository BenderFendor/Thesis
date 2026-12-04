//! Conditional, size-bounded HTTP fetches cached in `funding_source_cache`.

use std::time::Duration;

use chrono::Utc;
use reqwest::header::{CONTENT_TYPE, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use reqwest::redirect::{
    Action as RedirectAction, Attempt as RedirectAttempt, Policy as RedirectPolicy,
};
use reqwest::{Client, RequestBuilder, Url};
use serde_json::{json, Value};
use thesis_db::{Database, FundingSourceCacheRecord, FundingSourceCacheWrite};

use crate::jobs::JobError;

use super::{adapter_error, retryable, MAX_RESPONSE_BYTES};

const USER_AGENT: &str = "ScoopResearch/0.1 (local news research workstation)";
const CACHE_FRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);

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

pub(super) struct CachedBytes {
    pub(super) body: Vec<u8>,
    pub(super) content_type: Option<String>,
    pub(super) stale: bool,
}

pub(super) fn cache_is_fresh(record: &FundingSourceCacheRecord) -> bool {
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
pub(super) struct FundingCacheRequest<'a> {
    pub(super) source: &'a str,
    pub(super) cache_key: &'a str,
    pub(super) request_url: &'a str,
    pub(super) license: &'a str,
    pub(super) max_bytes: usize,
}

pub(super) async fn request_cached(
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

pub(super) async fn cache_json_value(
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

#[cfg(test)]
mod tests {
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
