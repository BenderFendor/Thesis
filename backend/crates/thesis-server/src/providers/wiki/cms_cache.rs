use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::Url;
use serde_json::{json, Value};
use thesis_db::{sha256_hex, Database, FundingSourceCacheRecord, FundingSourceCacheWrite};

use crate::providers::SafeHttpFetcher;

const SOURCE: &str = "reporter_cms";
const MAX_BYTES: usize = 1024 * 1024;

pub(super) async fn fetch_json(
    database: &Database,
    fetcher: SafeHttpFetcher,
    url: &Url,
) -> Option<(Value, String)> {
    if let Some(payload) = load_cached(database, url).await {
        return Some(payload);
    }
    let response = match fetcher
        .fetch(
            url.as_str(),
            Duration::from_secs(10),
            5,
            MAX_BYTES,
            Some(&["application/json", "application/vnd.api+json"]),
        )
        .await
    {
        Ok(response) => response,
        Err(error) => {
            tracing::debug!(%error, %url, "publisher CMS discovery unavailable");
            return None;
        }
    };
    if response.status != reqwest::StatusCode::OK {
        tracing::debug!(status = %response.status, %url, "publisher CMS endpoint unavailable");
        return None;
    }
    let payload = match serde_json::from_slice(&response.body) {
        Ok(payload) => payload,
        Err(error) => {
            tracing::debug!(%error, %url, "publisher CMS response is not JSON");
            return None;
        }
    };
    let provenance =
        json!({"retrieved_by":"thesis-server/reporter_cms", "final_url":response.final_url});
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
        tracing::warn!(%error, %url, "publisher CMS cache write failed");
    }
    Some((payload, response.final_url))
}

async fn load_cached(database: &Database, url: &Url) -> Option<(Value, String)> {
    match database.funding_source_cache(SOURCE, url.as_str()).await {
        Ok(Some(record)) => cached_payload(&record, Utc::now()),
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(%error, %url, "publisher CMS cache read failed");
            None
        }
    }
}

fn cached_payload(
    record: &FundingSourceCacheRecord,
    now: DateTime<Utc>,
) -> Option<(Value, String)> {
    if record.response_status != 200
        || record.body.len() > MAX_BYTES
        || now >= record.retrieved_at + chrono::Duration::days(7)
    {
        return None;
    }
    let payload = serde_json::from_slice(&record.body).ok()?;
    let final_url = record.provenance.0.get("final_url")?.as_str()?.to_owned();
    Some((payload, final_url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_empty_results_are_valid_but_stale_failed_and_corrupt_captures_are_not() {
        let now = Utc::now();
        let mut record = FundingSourceCacheRecord {
            source: SOURCE.into(),
            cache_key: "query".into(),
            request_url: "https://publisher.test/query".into(),
            response_status: 200,
            content_type: Some("application/json".into()),
            etag: None,
            last_modified: None,
            sha256_raw: sha256_hex(b"[]"),
            body: b"[]".to_vec(),
            provenance: thesis_db::sqlx::types::Json(
                json!({"final_url":"https://publisher.test/final"}),
            ),
            retrieved_at: now,
        };
        assert_eq!(
            cached_payload(
                &record,
                now + chrono::Duration::days(7) - chrono::Duration::seconds(1)
            ),
            Some((json!([]), "https://publisher.test/final".into()))
        );
        assert!(cached_payload(&record, now + chrono::Duration::days(7)).is_none());
        record.response_status = 503;
        assert!(cached_payload(&record, now).is_none());
        record.response_status = 200;
        record.body = b"not JSON".to_vec();
        assert!(cached_payload(&record, now).is_none());
        record.body = b"[]".to_vec();
        record.provenance.0 = json!({});
        assert!(cached_payload(&record, now).is_none());
    }
}
