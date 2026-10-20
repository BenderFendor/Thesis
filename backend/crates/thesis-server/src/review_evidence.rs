//! DNS-pinned, bounded retrieval for operator-attached evidence documents.

use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use thesis_api::{FetchedReviewEvidence, ReviewEvidenceFetchFuture, ReviewEvidenceFetcher};

use crate::providers::SafeHttpFetcher;

pub(crate) struct HttpReviewEvidenceFetcher {
    pub(crate) fetcher: SafeHttpFetcher,
}

const ALLOWED_TYPES: &[&str] = &[
    "text/html",
    "text/plain",
    "application/json",
    "application/pdf",
    "application/xml",
    "text/xml",
];

impl ReviewEvidenceFetcher for HttpReviewEvidenceFetcher {
    fn fetch(&self, url: String) -> ReviewEvidenceFetchFuture {
        let fetcher = self.fetcher;
        Box::pin(async move {
            let response = fetcher
                .fetch(
                    &url,
                    Duration::from_secs(15),
                    3,
                    2 * 1024 * 1024,
                    Some(ALLOWED_TYPES),
                )
                .await
                .map_err(|error| error.to_string())?;
            if !response.status.is_success() {
                return Err(format!(
                    "evidence source returned HTTP {}",
                    response.status.as_u16()
                ));
            }
            let content_type = response
                .headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| "evidence source has no valid content type".to_owned())?
                .to_owned();
            Ok(FetchedReviewEvidence {
                final_url: response.final_url,
                content_type,
                body: response.body,
            })
        })
    }
}
