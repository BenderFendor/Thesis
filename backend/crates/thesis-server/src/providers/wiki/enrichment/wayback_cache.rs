use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::{StatusCode, Url};
use serde_json::{json, Value};
use thesis_db::{sha256_hex, Database, FundingSourceCacheRecord, FundingSourceCacheWrite};

use crate::providers::SafeHttpFetcher;

const SOURCE: &str = "reporter_wayback";
const MAX_BYTES: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

pub(super) async fn fetch_json(
    database: &Database,
    fetcher: SafeHttpFetcher,
    url: &Url,
) -> Option<Value> {
    if let Some(payload) = load_cached(database, url).await {
        return Some(payload);
    }
    let response = match fetcher
        .fetch(
            url.as_str(),
            TIMEOUT,
            5,
            MAX_BYTES,
            Some(&["application/json"]),
        )
        .await
    {
        Ok(response) => response,
        Err(error) => {
            tracing::debug!(%error, %url, "Wayback snapshot lookup unavailable");
            return None;
        }
    };
    if response.status != StatusCode::OK || !is_cdx_endpoint(&response.final_url) {
        tracing::debug!(status = %response.status, final_url = %response.final_url, %url, "Wayback CDX endpoint unavailable");
        return None;
    }
    let payload = match parse_json_response(response.status, &response.body) {
        Some(payload) => payload,
        None => {
            tracing::debug!(%url, "Wayback CDX response is not bounded JSON");
            return None;
        }
    };

    let final_url = response.final_url;
    let provenance = json!({
        "retrieved_by": "thesis-server/reporter_wayback",
        "final_url": final_url,
    });
    let hash = sha256_hex(&response.body);
    let header = |key| {
        response
            .headers
            .get(key)
            .and_then(|value| value.to_str().ok())
    };
    if let Err(error) = database
        .store_funding_source_cache(&FundingSourceCacheWrite {
            source: SOURCE,
            cache_key: url.as_str(),
            request_url: url.as_str(),
            response_status: 200,
            content_type: header(reqwest::header::CONTENT_TYPE),
            etag: header(reqwest::header::ETAG),
            last_modified: header(reqwest::header::LAST_MODIFIED),
            sha256_raw: &hash,
            body: &response.body,
            provenance: &provenance,
        })
        .await
    {
        tracing::warn!(%error, %url, "Wayback CDX cache write failed");
    }
    Some(payload)
}

async fn load_cached(database: &Database, url: &Url) -> Option<Value> {
    match database.funding_source_cache(SOURCE, url.as_str()).await {
        Ok(Some(record)) => {
            let payload = cached_payload(&record, Utc::now());
            if payload.is_none() {
                tracing::debug!(%url, "Wayback CDX cache entry is expired or invalid");
            }
            payload
        }
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(%error, %url, "Wayback CDX cache read failed");
            None
        }
    }
}

fn cached_payload(record: &FundingSourceCacheRecord, now: DateTime<Utc>) -> Option<Value> {
    if record.response_status != 200
        || record.body.len() > MAX_BYTES
        || now >= record.retrieved_at + chrono::Duration::days(7)
    {
        return None;
    }
    let payload = parse_json_response(StatusCode::OK, &record.body)?;
    let final_url = record.provenance.0.get("final_url")?.as_str()?;
    is_cdx_endpoint(final_url).then_some(payload)
}

fn parse_json_response(status: StatusCode, body: &[u8]) -> Option<Value> {
    if status != StatusCode::OK || body.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(body).ok()
}

fn is_cdx_endpoint(value: &str) -> bool {
    let Some(authority) = value
        .split_once("://")
        .and_then(|(_, remainder)| remainder.split(['/', '?', '#']).next())
    else {
        return false;
    };
    if authority.contains('@') {
        return false;
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| host.eq_ignore_ascii_case("web.archive.org"))
        && url.path() == "/cdx/search/cdx"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use thesis_db::sqlx::types::Json;

    #[test]
    fn bounded_json_response_requires_success_and_valid_json() {
        assert_eq!(
            parse_json_response(StatusCode::OK, br#"[["timestamp"]]"#),
            Some(json!([["timestamp"]]))
        );
        assert!(parse_json_response(StatusCode::SERVICE_UNAVAILABLE, b"[]").is_none());
        assert!(parse_json_response(StatusCode::OK, b"not JSON").is_none());
        assert!(parse_json_response(StatusCode::OK, &vec![b' '; MAX_BYTES + 1]).is_none());
    }

    #[test]
    fn cached_empty_payloads_are_valid_but_stale_failed_or_wrong_origin_records_are_not() {
        assert!(!is_cdx_endpoint(
            "https://web.archive.org:8443/cdx/search/cdx"
        ));
        assert!(!is_cdx_endpoint("http://web.archive.org/cdx/search/cdx"));
        assert!(!is_cdx_endpoint("https://@web.archive.org/cdx/search/cdx"));
        let now = Utc::now();
        let mut record = FundingSourceCacheRecord {
            source: SOURCE.to_owned(),
            cache_key: "query".to_owned(),
            request_url:
                "https://web.archive.org/cdx/search/cdx?url=https%3A%2F%2Fpublisher.test%2Fauthor"
                    .to_owned(),
            response_status: 200,
            content_type: Some("application/json".to_owned()),
            etag: None,
            last_modified: None,
            sha256_raw: sha256_hex(b"[]"),
            body: b"[]".to_vec(),
            provenance: Json(json!({"final_url":"https://web.archive.org/cdx/search/cdx"})),
            retrieved_at: now,
        };
        assert_eq!(
            cached_payload(
                &record,
                now + chrono::Duration::days(7) - chrono::Duration::seconds(1)
            ),
            Some(json!([]))
        );
        assert!(cached_payload(&record, now + chrono::Duration::days(7)).is_none());
        record.response_status = 503;
        assert!(cached_payload(&record, now).is_none());
        record.response_status = 200;
        record.provenance.0 = json!({"final_url":"https://attacker.test/cdx/search/cdx"});
        assert!(cached_payload(&record, now).is_none());
        record.provenance.0 = json!({"final_url":"https://web.archive.org/cdx/search/cdx"});
        record.body = b"not JSON".to_vec();
        assert!(cached_payload(&record, now).is_none());
        record.body = vec![b' '; MAX_BYTES + 1];
        assert!(cached_payload(&record, now).is_none());
    }
}
