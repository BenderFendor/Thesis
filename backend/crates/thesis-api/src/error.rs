//! The one error type handlers return when they do not build a bespoke response.
//!
//! The body is `{ "detail": <string> }`, the only part the frontend reads. Causes of
//! `Upstream` and `Internal` are logged here once and never sent to the client.

use std::error::Error as StdError;

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

type Cause = Box<dyn StdError + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(String),
    /// An optional integration or dependency is not available. Never fabricate data.
    #[error("{reason}")]
    Unavailable { reason: String },
    #[error("rate limit reached")]
    RateLimited { retry_after_seconds: Option<u64> },
    #[error("{service} request failed")]
    Upstream {
        service: &'static str,
        #[source]
        source: Cause,
    },
    #[error("internal error")]
    Internal(#[source] Cause),
}

impl ApiError {
    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::NotFound(detail.into())
    }

    pub fn invalid_input(detail: impl Into<String>) -> Self {
        Self::InvalidInput(detail.into())
    }

    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self::Forbidden(detail.into())
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
        }
    }

    pub fn upstream(service: &'static str, source: impl Into<Cause>) -> Self {
        Self::Upstream {
            service,
            source: source.into(),
        }
    }

    pub fn internal(source: impl Into<Cause>) -> Self {
        Self::Internal(source.into())
    }

    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::InvalidInput(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::Unavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
            Self::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Upstream { .. } => StatusCode::BAD_GATEWAY,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match &self {
            Self::Upstream { service, source } => {
                tracing::error!(service, error = %source, "upstream request failed");
            }
            Self::Internal(source) => tracing::error!(error = %source, "internal error"),
            _ => {}
        }
        let mut response =
            (self.status(), Json(json!({ "detail": self.to_string() }))).into_response();
        if let Self::RateLimited {
            retry_after_seconds: Some(seconds),
        } = self
        {
            if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::header::RETRY_AFTER;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use serde_json::{json, Value};

    use super::ApiError;

    async fn render(error: ApiError) -> (StatusCode, Option<String>, Value) {
        let response = error.into_response();
        let status = response.status();
        let retry = response
            .headers()
            .get(RETRY_AFTER)
            .map(|value| value.to_str().expect("ascii").to_owned());
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        (status, retry, serde_json::from_slice(&body).expect("json"))
    }

    #[tokio::test]
    async fn client_errors_carry_their_detail() {
        let (status, _, body) = render(ApiError::not_found("claim 7 not found")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, json!({ "detail": "claim 7 not found" }));
        let (status, _, _) = render(ApiError::invalid_input("limit must be positive")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _, body) = render(ApiError::unavailable("no OpenRouter key")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["detail"], "no OpenRouter key");
    }

    #[tokio::test]
    async fn internal_and_upstream_causes_stay_out_of_the_body() {
        let (status, _, body) = render(ApiError::internal("password=hunter2 in dsn")).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, json!({ "detail": "internal error" }));
        let (status, _, body) = render(ApiError::upstream("gdelt", "connection reset")).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body, json!({ "detail": "gdelt request failed" }));
    }

    #[tokio::test]
    async fn rate_limit_sets_retry_after() {
        let (status, retry, _) = render(ApiError::RateLimited {
            retry_after_seconds: Some(30),
        })
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(retry.as_deref(), Some("30"));
    }
}
