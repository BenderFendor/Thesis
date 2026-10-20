//! Loopback-only operator review queue and evidence attachment routes (plan 05 section 4.7).

use std::borrow::Cow;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thesis_db::{
    sha256_hex, ClaimReviewOutcome, Database, DecisionOutcome, EntityMergeReviewOutcome,
    SpineDocument, SpineStatement, StatementObject, ALIAS_LINK_REVIEW, CLAIM_REVIEW,
};
use thesis_ingest::html_extract::extract_article_from_html;
use utoipa::{IntoParams, ToSchema};

use crate::error::ApiError;
use crate::loopback::loopback_only;

pub type ReviewEvidenceFetchFuture =
    Pin<Box<dyn Future<Output = Result<FetchedReviewEvidence, String>> + Send>>;

/// The server's bounded, SSRF-safe URL retrieval capability for operator evidence attachments.
pub trait ReviewEvidenceFetcher: Send + Sync {
    fn fetch(&self, url: String) -> ReviewEvidenceFetchFuture;
}

#[derive(Clone, Debug)]
pub struct FetchedReviewEvidence {
    pub final_url: String,
    pub content_type: String,
    pub body: Vec<u8>,
}

#[derive(Clone)]
pub(crate) struct ReviewState {
    database: Database,
    operator: Option<String>,
    evidence_fetcher: Option<Arc<dyn ReviewEvidenceFetcher>>,
}

/// Routes under `/api/review`, answering loopback clients only.
pub(crate) fn router(
    database: Database,
    operator: Option<String>,
    evidence_fetcher: Option<Arc<dyn ReviewEvidenceFetcher>>,
) -> Router {
    Router::new()
        .route("/api/review/summary", get(get_review_summary))
        .route("/api/review/items", get(get_review_items))
        .route(
            "/api/review/items/{id}/decision",
            axum::routing::post(decide_review_item),
        )
        .route(
            "/api/review/items/{id}/evidence",
            axum::routing::post(attach_review_evidence),
        )
        .route(
            "/api/review/snapshots/{snapshot_id}",
            get(get_review_snapshot),
        )
        .route_layer(axum::middleware::from_fn(loopback_only))
        .with_state(ReviewState {
            database,
            operator,
            evidence_fetcher,
        })
}

pub(crate) enum ReviewRouteError {
    Api(ApiError),
    Conflict(String),
}

impl From<ApiError> for ReviewRouteError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl IntoResponse for ReviewRouteError {
    fn into_response(self) -> Response {
        match self {
            Self::Api(error) => error.into_response(),
            Self::Conflict(detail) => {
                (StatusCode::CONFLICT, Json(json!({ "detail": detail }))).into_response()
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct ReviewItemsQuery {
    kind: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct ReviewCount {
    kind: String,
    status: String,
    count: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct ReviewSummaryResponse {
    operator_configured: bool,
    counts: Vec<ReviewCount>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct ReviewItemResponse {
    id: i64,
    kind: String,
    subject_key: String,
    impact: f64,
    payload: Value,
    #[schema(required = false)]
    policy_failure: Option<String>,
    failed_gates: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct ReviewItemsResponse {
    kind: String,
    items: Vec<ReviewItemResponse>,
    has_more: bool,
    #[schema(required = false)]
    next_offset: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/api/review/summary",
    operation_id = "get_review_summary",
    responses((status = 200, description = "Review queue counts", body = ReviewSummaryResponse))
)]
pub(crate) async fn get_review_summary(
    State(state): State<ReviewState>,
) -> Result<Json<ReviewSummaryResponse>, ApiError> {
    let rows = state
        .database
        .review_summary()
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(ReviewSummaryResponse {
        operator_configured: state.operator.is_some(),
        counts: rows
            .into_iter()
            .map(|(kind, status, count)| ReviewCount {
                kind,
                status,
                count,
            })
            .collect(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/review/items",
    operation_id = "get_review_items",
    params(ReviewItemsQuery),
    responses(
        (status = 200, description = "Pending review items", body = ReviewItemsResponse),
        (status = 400, description = "Invalid limit")
    )
)]
pub(crate) async fn get_review_items(
    State(state): State<ReviewState>,
    Query(query): Query<ReviewItemsQuery>,
) -> Result<Json<ReviewItemsResponse>, ApiError> {
    let limit = query.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(ApiError::invalid_input("limit must be between 1 and 200"));
    }
    let offset = query.offset.unwrap_or(0);
    if !(0..=1_000_000).contains(&offset) {
        return Err(ApiError::invalid_input(
            "offset must be between 0 and 1000000",
        ));
    }
    let kind = query.kind.as_deref().unwrap_or(ALIAS_LINK_REVIEW);
    if kind == CLAIM_REVIEW {
        if let Err(error) = state.database.refresh_claim_review_items().await {
            tracing::error!(%error, "claim review refresh failed");
            return Err(ApiError::internal(error));
        }
    } else if kind == "entity_merge" {
        if let Err(error) = state.database.refresh_entity_merge_review_items().await {
            tracing::error!(%error, "entity merge review refresh failed");
            return Err(ApiError::internal(error));
        }
    }
    let mut items = match state
        .database
        .pending_review_items_page(kind, limit + 1, offset)
        .await
    {
        Ok(items) => items,
        Err(error) => {
            tracing::error!(%error, kind, "review item page query failed");
            return Err(ApiError::internal(error));
        }
    };
    let has_more = items.len() > limit as usize;
    if has_more {
        items.pop();
    }
    let next_offset = has_more.then_some(offset + items.len() as i64);
    Ok(Json(ReviewItemsResponse {
        kind: kind.to_owned(),
        items: items
            .into_iter()
            .map(|item| {
                let policy_failure = item
                    .payload
                    .0
                    .get("policy_failure")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let failed_gates = item
                    .payload
                    .0
                    .get("failed_gates")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                ReviewItemResponse {
                    id: item.id,
                    kind: item.kind,
                    subject_key: item.subject_key,
                    impact: item.impact,
                    payload: item.payload.0,
                    policy_failure,
                    failed_gates,
                }
            })
            .collect(),
        has_more,
        next_offset,
    }))
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Judgement {
    Accepted,
    Rejected,
    Unsure,
}

impl Judgement {
    fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Unsure => "unsure",
        }
    }
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub(crate) struct ReviewDecisionRequest {
    status: Judgement,
    /// For a QID match, the selected QID must be one of the returned candidates.
    choice: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct ReviewDecisionResponse {
    id: i64,
    status: String,
    reviewer: String,
    #[schema(required = false)]
    claim_id: Option<String>,
    #[schema(required = false)]
    materialized: Option<bool>,
    #[schema(required = false)]
    relationship_id: Option<String>,
    #[schema(required = false)]
    policy_failure: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/review/items/{id}/decision",
    operation_id = "decide_review_item",
    params(("id" = i64, Path, description = "Review item id")),
    request_body = ReviewDecisionRequest,
    responses(
        (status = 200, description = "Decision recorded", body = ReviewDecisionResponse),
        (status = 400, description = "Invalid QID choice"),
        (status = 404, description = "Review item not found"),
        (status = 409, description = "Review item is stale or already decided"),
        (status = 503, description = "Operator is not configured")
    )
)]
pub(crate) async fn decide_review_item(
    State(state): State<ReviewState>,
    Path(id): Path<i64>,
    Json(decision): Json<ReviewDecisionRequest>,
) -> Result<Json<ReviewDecisionResponse>, ReviewRouteError> {
    let Some(operator) = state.operator.as_deref() else {
        return Err(ReviewRouteError::Api(ApiError::unavailable(
            "set SCOOP_OPERATOR to name the person who reviews",
        )));
    };
    let item = state
        .database
        .review_item_by_id(id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found(format!("review item {id} not found")))?;
    if item.kind == CLAIM_REVIEW {
        return match state
            .database
            .decide_claim_review_item(id, decision.status.as_str(), operator)
            .await
            .map_err(ApiError::internal)?
        {
            ClaimReviewOutcome::Recorded(result) => Ok(Json(ReviewDecisionResponse {
                id,
                status: decision.status.as_str().to_owned(),
                reviewer: operator.to_owned(),
                claim_id: Some(result.claim_id),
                materialized: Some(result.materialized),
                relationship_id: result.relationship_id,
                policy_failure: result.policy_failure,
            })),
            ClaimReviewOutcome::NotFound => Err(ReviewRouteError::Api(ApiError::not_found(
                format!("review item {id} not found"),
            ))),
            ClaimReviewOutcome::WrongKind => Err(ReviewRouteError::Api(ApiError::invalid_input(
                "review item is not a claim",
            ))),
            ClaimReviewOutcome::Stale => Err(ReviewRouteError::Conflict(
                "claim evidence changed; review the latest generation".to_owned(),
            )),
            ClaimReviewOutcome::AlreadyDecided => Err(ReviewRouteError::Conflict(
                "review item is already decided".to_owned(),
            )),
        };
    }
    if item.kind == "entity_merge" {
        return match state
            .database
            .decide_entity_merge_review_item(id, decision.status.as_str(), operator)
            .await
            .map_err(ApiError::internal)?
        {
            EntityMergeReviewOutcome::Recorded => Ok(Json(ReviewDecisionResponse {
                id,
                status: decision.status.as_str().to_owned(),
                reviewer: operator.to_owned(),
                claim_id: None,
                materialized: None,
                relationship_id: None,
                policy_failure: None,
            })),
            EntityMergeReviewOutcome::NotFound => Err(ReviewRouteError::Api(ApiError::not_found(
                format!("review item {id} not found"),
            ))),
            EntityMergeReviewOutcome::WrongKind => Err(ReviewRouteError::Api(
                ApiError::invalid_input("review item is not an entity merge proposal"),
            )),
            EntityMergeReviewOutcome::Stale => Err(ReviewRouteError::Conflict(
                "entity merge proposal is stale; review the latest item".to_owned(),
            )),
            EntityMergeReviewOutcome::AlreadyDecided => Err(ReviewRouteError::Conflict(
                "review item is already decided".to_owned(),
            )),
        };
    }
    let outcome = state
        .database
        .decide_review_item(
            id,
            decision.status.as_str(),
            operator,
            decision.choice.as_deref(),
        )
        .await
        .map_err(ApiError::internal)?;
    match outcome {
        DecisionOutcome::Recorded => Ok(Json(ReviewDecisionResponse {
            id,
            status: decision.status.as_str().to_owned(),
            reviewer: operator.to_owned(),
            claim_id: None,
            materialized: None,
            relationship_id: None,
            policy_failure: None,
        })),
        DecisionOutcome::NotFound => Err(ReviewRouteError::Api(ApiError::not_found(format!(
            "review item {id} not found",
        )))),
        DecisionOutcome::InvalidChoice => Err(ReviewRouteError::Api(ApiError::invalid_input(
            "accepting this item needs `choice`, one of the proposed candidates",
        ))),
    }
}

#[derive(Clone, Copy, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReviewSourceClass {
    GovernmentRecord,
    RegistryFiling,
    CourtRecord,
    AuditedStatement,
    OwnSite,
    ArticleStructuredData,
    ThirdPartyAssessment,
}

impl ReviewSourceClass {
    fn as_str(self) -> &'static str {
        match self {
            Self::GovernmentRecord => "government_record",
            Self::RegistryFiling => "registry_filing",
            Self::CourtRecord => "court_record",
            Self::AuditedStatement => "audited_statement",
            Self::OwnSite => "own_site",
            Self::ArticleStructuredData => "article_structured_data",
            Self::ThirdPartyAssessment => "third_party_assessment",
        }
    }
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub(crate) struct ReviewEvidenceRequest {
    url: String,
    source_class: ReviewSourceClass,
    excerpt: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct ReviewEvidenceResponse {
    id: i64,
    status: String,
    source_url: String,
    final_url: String,
    source_class: String,
    snapshot_id: String,
    sha256: String,
    observation_id: String,
    claim_id: String,
    materialized: bool,
    #[schema(required = false)]
    policy_failure: Option<String>,
}

fn validate_attachment_url(url: &str) -> Result<(), ApiError> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| ApiError::invalid_input("url must be a valid HTTP(S) URL"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || url.len() > 2_048
    {
        return Err(ApiError::invalid_input(
            "url must be a credential-free HTTP(S) URL no longer than 2048 bytes",
        ));
    }
    Ok(())
}

async fn source_class_for_host(
    database: &Database,
    subject_entity_id: &str,
    requested: ReviewSourceClass,
    url: &str,
) -> Result<String, ApiError> {
    let host = reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_ascii_lowercase));
    let Some(host) = host else {
        return Ok("third_party_assessment".to_owned());
    };
    if matches!(requested, ReviewSourceClass::OwnSite) {
        return database
            .review_entity_domain_matches(subject_entity_id, &host)
            .await
            .map(|matches| {
                if matches {
                    "own_site".to_owned()
                } else {
                    "third_party_assessment".to_owned()
                }
            })
            .map_err(ApiError::internal);
    }
    let official_government_host = host.ends_with(".gov") || host.ends_with(".gov.uk");
    if !official_government_host {
        return Ok("third_party_assessment".to_owned());
    }
    let registry_host = host == "sec.gov"
        || host.ends_with(".sec.gov")
        || host == "find-and-update.company-information.service.gov.uk"
        || host.ends_with(".company-information.service.gov.uk");
    let court_host = host == "uscourts.gov" || host.ends_with(".uscourts.gov");
    let class = match requested {
        ReviewSourceClass::ThirdPartyAssessment => "third_party_assessment",
        ReviewSourceClass::RegistryFiling if registry_host => "registry_filing",
        ReviewSourceClass::CourtRecord if court_host => "court_record",
        _ => "government_record",
    };
    Ok(class.to_owned())
}

fn fetched_text(fetched: &FetchedReviewEvidence) -> Result<Cow<'_, str>, ApiError> {
    let content_type = fetched.content_type.to_ascii_lowercase();
    if content_type.contains("pdf") {
        return Err(ApiError::invalid_input(
            "PDF text extraction is not configured; provide text or HTML evidence",
        ));
    }
    if content_type.contains("html") {
        let html = std::str::from_utf8(&fetched.body)
            .map_err(|_| ApiError::invalid_input("fetched HTML is not valid UTF-8"))?;
        return Ok(Cow::Owned(extract_article_from_html(html).text));
    }
    std::str::from_utf8(&fetched.body)
        .map(Cow::Borrowed)
        .map_err(|_| ApiError::invalid_input("fetched evidence is not extractable UTF-8 text"))
}

#[utoipa::path(
    post,
    path = "/api/review/items/{id}/evidence",
    operation_id = "attach_review_evidence",
    params(("id" = i64, Path, description = "Claim review item id")),
    request_body = ReviewEvidenceRequest,
    responses(
        (status = 200, description = "Evidence was snapshotted and linked", body = ReviewEvidenceResponse),
        (status = 400, description = "Invalid URL or excerpt"),
        (status = 404, description = "Review item or claim not found"),
        (status = 409, description = "Item is stale or is not a pending claim"),
        (status = 502, description = "Evidence fetch failed"),
        (status = 503, description = "Evidence fetcher or operator is unavailable")
    )
)]
pub(crate) async fn attach_review_evidence(
    State(state): State<ReviewState>,
    Path(id): Path<i64>,
    Json(request): Json<ReviewEvidenceRequest>,
) -> Result<Json<ReviewEvidenceResponse>, ReviewRouteError> {
    let operator = state.operator.as_deref().ok_or_else(|| {
        ApiError::unavailable("set SCOOP_OPERATOR to name the person who reviews")
    })?;
    let fetcher = state
        .evidence_fetcher
        .as_ref()
        .ok_or_else(|| ApiError::unavailable("safe evidence URL retrieval is not configured"))?;
    validate_attachment_url(&request.url)?;
    if request.excerpt.trim().is_empty() || request.excerpt.chars().count() > 4_000 {
        return Err(ReviewRouteError::Api(ApiError::invalid_input(
            "excerpt must contain 1 to 4000 characters",
        )));
    }
    let item = state
        .database
        .review_item_by_id(id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found(format!("review item {id} not found")))?;
    if item.kind != CLAIM_REVIEW || item.status != "pending" {
        return Err(ReviewRouteError::Conflict(
            "evidence can only be attached to a pending claim review item".to_owned(),
        ));
    }
    let claim_id = item.payload.0["claim_id"]
        .as_str()
        .filter(|claim_id| !claim_id.is_empty())
        .ok_or_else(|| ReviewRouteError::Conflict("claim review item has no claim id".to_owned()))?
        .to_owned();
    let claim = state
        .database
        .load_claim_record(&claim_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found(format!("claim {claim_id} not found")))?;
    let fetched = fetcher
        .fetch(request.url.clone())
        .await
        .map_err(|error| ApiError::upstream("evidence source", error))?;
    validate_attachment_url(&fetched.final_url)?;
    let raw_excerpt_start = fetched
        .body
        .windows(request.excerpt.len())
        .position(|window| window == request.excerpt.as_bytes())
        .ok_or_else(|| {
            ReviewRouteError::Api(ApiError::invalid_input(
                "excerpt must occur literally in the fetched response bytes",
            ))
        })?;
    let text = fetched_text(&fetched)?;
    let excerpt_start = text
        .find(&request.excerpt)
        .ok_or_else(|| ApiError::invalid_input("excerpt must exactly match fetched evidence"))?;
    let source_class = source_class_for_host(
        &state.database,
        &claim.subject_entity_id,
        request.source_class,
        &fetched.final_url,
    )
    .await?;
    let document_hash = sha256_hex(format!("{}|{source_class}", fetched.final_url).as_bytes());
    let raw_hash = sha256_hex(&fetched.body);
    let object = if let Some(object_id) = claim.object_entity_id.clone() {
        StatementObject::Entity(object_id)
    } else if let Some(object_value) = claim.object_value.clone() {
        StatementObject::Value(object_value)
    } else {
        return Err(ReviewRouteError::Conflict(
            "claim has no materializable object".to_owned(),
        ));
    };
    let outcome = state
        .database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: format!("review_doc_{}", &document_hash[..32]),
                source_url: fetched.final_url.clone(),
                document_type: "operator_submitted_evidence".to_owned(),
                source_class: source_class.clone(),
                title: None,
            },
            raw_snapshot: fetched.body,
            retriever: "safe_http".to_owned(),
            retriever_version: "1".to_owned(),
            content_type: Some(fetched.content_type),
            locator: json!({
                "excerpt": request.excerpt.clone(),
                "excerpt_start": excerpt_start,
                "excerpt_end": excerpt_start + request.excerpt.len(),
                "raw_excerpt_start": raw_excerpt_start,
                "raw_excerpt_end": raw_excerpt_start + request.excerpt.len(),
                "requested_url": request.url.clone(),
                "final_url": fetched.final_url.clone(),
                "operator": operator,
            }),
            structured_value: json!({
                "claim_id": claim_id,
                "requested_source_class": request.source_class.as_str(),
                "content_sha256": raw_hash,
            }),
            extractor: "operator_review_excerpt".to_owned(),
            extractor_version: "1".to_owned(),
            reviewed_by: None,
            subject_entity_id: claim.subject_entity_id,
            predicate: claim.predicate,
            object,
            qualifiers: claim.qualifiers,
            asserted_by: claim.asserted_by,
            evidence_class: source_class.clone(),
            method_version: claim.method_version,
        })
        .await
        .map_err(ApiError::internal)?;
    if outcome.claim_id != claim_id {
        return Err(ReviewRouteError::Conflict(
            "attached evidence did not match the reviewed claim".to_owned(),
        ));
    }
    state
        .database
        .refresh_claim_review_items()
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(ReviewEvidenceResponse {
        id,
        status: "captured".to_owned(),
        source_url: request.url,
        final_url: fetched.final_url,
        source_class,
        snapshot_id: format!("snap_{}", &raw_hash[..32]),
        sha256: raw_hash,
        observation_id: outcome.observation_id,
        claim_id,
        materialized: false,
        policy_failure: None,
    }))
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct ReviewSnapshotResponse {
    snapshot_id: String,
    sha256: String,
    content_type: Option<String>,
    content_base64: String,
}

#[utoipa::path(
    get,
    path = "/api/review/snapshots/{snapshot_id}",
    operation_id = "get_review_snapshot",
    params(("snapshot_id" = String, Path, description = "Content-addressed snapshot id")),
    responses(
        (status = 200, description = "Stored snapshot bytes", body = ReviewSnapshotResponse),
        (status = 404, description = "Snapshot not found"),
        (status = 503, description = "Snapshot bytes are unavailable")
    )
)]
pub(crate) async fn get_review_snapshot(
    State(state): State<ReviewState>,
    Path(snapshot_id): Path<String>,
) -> Result<Json<ReviewSnapshotResponse>, ApiError> {
    let snapshot = state
        .database
        .review_snapshot(&snapshot_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found("evidence snapshot not found"))?;
    let content = snapshot
        .content_bytes
        .ok_or_else(|| ApiError::unavailable("snapshot bytes are not stored"))?;
    Ok(Json(ReviewSnapshotResponse {
        snapshot_id: snapshot.id,
        sha256: snapshot.sha256_raw,
        content_type: snapshot.content_type,
        content_base64: base64::engine::general_purpose::STANDARD.encode(content),
    }))
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use std::net::SocketAddr;
    use std::sync::Arc;

    use axum::body::{to_bytes, Body};
    use axum::extract::ConnectInfo;
    use axum::http::{Method, Request, StatusCode};
    use serde_json::{json, Value};
    use sqlx::PgPool;
    use thesis_db::{
        Database, ReviewItemWrite, SpineDocument, SpineStatement, StatementObject,
        ALIAS_LINK_REVIEW,
    };
    use tower::ServiceExt;

    use super::{router, FetchedReviewEvidence, ReviewEvidenceFetchFuture, ReviewEvidenceFetcher};

    struct FixtureEvidenceFetcher {
        final_url: String,
        body: Vec<u8>,
    }

    impl ReviewEvidenceFetcher for FixtureEvidenceFetcher {
        fn fetch(&self, _url: String) -> ReviewEvidenceFetchFuture {
            let final_url = self.final_url.clone();
            let body = self.body.clone();
            Box::pin(async move {
                Ok(FetchedReviewEvidence {
                    final_url,
                    content_type: "text/plain; charset=utf-8".to_owned(),
                    body,
                })
            })
        }
    }

    async fn call(
        app: axum::Router,
        method: Method,
        uri: &str,
        peer: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let mut request = request
            .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
            .expect("request");
        let peer: SocketAddr = peer.parse().expect("peer");
        request.extensions_mut().insert(ConnectInfo(peer));
        let response = app.oneshot(request).await.expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn operator_on_loopback_lists_and_judges_items(pool: PgPool) {
        let database = Database::from_pool(pool);
        database
            .queue_review_items(
                ALIAS_LINK_REVIEW,
                &[ReviewItemWrite {
                    subject_key: "1:2".to_owned(),
                    payload: json!({ "low": 1, "high": 2, "score": 0.6 }),
                    impact: 0.6,
                }],
            )
            .await
            .expect("queue");
        let app = router(database, Some("operator".to_owned()), None);
        let local = "127.0.0.1:4000";

        let (status, body) = call(app.clone(), Method::GET, "/api/review/items", local, None).await;
        assert_eq!(status, StatusCode::OK);
        let id = body["items"][0]["id"].as_i64().expect("id");
        assert_eq!(body["items"][0]["payload"]["score"], 0.6);

        let (status, _) = call(
            app.clone(),
            Method::GET,
            "/api/review/items",
            "10.0.0.5:4000",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(
            app.clone(),
            Method::GET,
            "/api/review/items?limit=0",
            local,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let uri = format!("/api/review/items/{id}/decision");
        let (status, body) = call(
            app.clone(),
            Method::POST,
            &uri,
            local,
            Some(json!({ "status": "rejected" })),
        )
        .await;
        assert_eq!(
            (status, body["reviewer"].as_str()),
            (StatusCode::OK, Some("operator"))
        );
        let (status, _) = call(
            app.clone(),
            Method::POST,
            "/api/review/items/999/decision",
            local,
            Some(json!({ "status": "unsure" })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, body) = call(app, Method::GET, "/api/review/summary", local, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["counts"][0]["status"], "rejected");
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn the_loopback_gate_does_not_turn_unknown_paths_into_403(pool: PgPool) {
        let app = router(Database::from_pool(pool), None, None);
        let (status, _) = call(app, Method::GET, "/api/not-a-route", "10.0.0.5:4000", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn without_an_operator_the_queue_is_readable_but_not_judgeable(pool: PgPool) {
        let app = router(Database::from_pool(pool), None, None);
        let local = "[::1]:4000";
        let (status, body) =
            call(app.clone(), Method::GET, "/api/review/summary", local, None).await;
        assert_eq!(
            (status, &body["operator_configured"]),
            (StatusCode::OK, &json!(false))
        );
        let (status, _) = call(
            app,
            Method::POST,
            "/api/review/items/1/decision",
            local,
            Some(json!({ "status": "accepted" })),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn evidence_attachment_uses_final_url_for_source_class_and_keeps_policy(pool: PgPool) {
        let database = Database::from_pool(pool);
        let publisher = database
            .resolve_external_entity("domain", "publisher.example", "publication", "Publisher")
            .await
            .expect("publisher");
        let parent = database
            .resolve_external_entity("fixture", "parent", "legal_entity", "Parent")
            .await
            .expect("parent");
        let original = SpineStatement {
            document: SpineDocument {
                id: "origin_review_doc".to_owned(),
                source_url: "https://source.example/original".to_owned(),
                document_type: "article".to_owned(),
                source_class: "third_party_assessment".to_owned(),
                title: Some("Original source".to_owned()),
            },
            raw_snapshot: b"Publisher is controlled by Parent.".to_vec(),
            retriever: "fixture".to_owned(),
            retriever_version: "test/1".to_owned(),
            content_type: Some("text/plain".to_owned()),
            locator: json!({"excerpt": "Publisher is controlled by Parent."}),
            structured_value: json!({"claim": "fixture"}),
            extractor: "fixture".to_owned(),
            extractor_version: "1".to_owned(),
            reviewed_by: None,
            subject_entity_id: publisher,
            predicate: "directly_owns".to_owned(),
            object: StatementObject::Entity(parent),
            qualifiers: json!({}),
            asserted_by: "fixture".to_owned(),
            evidence_class: "third_party_assessment".to_owned(),
            method_version: "review_attachment_test/1".to_owned(),
        };
        database.record_statement(&original).await.expect("claim");
        let app = router(
            database,
            Some("operator".to_owned()),
            Some(Arc::new(FixtureEvidenceFetcher {
                final_url: "https://untrusted.example/final".to_owned(),
                body: b"Updated filing: Publisher is controlled by Parent.".to_vec(),
            })),
        );
        let local = "127.0.0.1:4000";
        let (status, queue) = call(
            app.clone(),
            Method::GET,
            "/api/review/items?kind=claim",
            local,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "claim review queue response: {queue}"
        );
        let original_id = queue["items"][0]["id"]
            .as_i64()
            .unwrap_or_else(|| panic!("claim review queue omitted the expected item: {queue}"));
        let attach_uri = format!("/api/review/items/{original_id}/evidence");
        let (status, attached) = call(
            app.clone(),
            Method::POST,
            &attach_uri,
            local,
            Some(json!({
                "url": "https://www.publisher.example/original",
                "source_class": "own_site",
                "excerpt": "Publisher is controlled by Parent."
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "evidence attachment response: {attached}"
        );
        assert_eq!(attached["source_class"], "third_party_assessment");
        assert_eq!(attached["final_url"], "https://untrusted.example/final");
        assert_eq!(attached["status"], "captured");
        let snapshot_uri = format!(
            "/api/review/snapshots/{}",
            attached["snapshot_id"].as_str().unwrap()
        );
        let (status, snapshot) = call(app.clone(), Method::GET, &snapshot_uri, local, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            snapshot["content_base64"],
            base64::engine::general_purpose::STANDARD
                .encode(b"Updated filing: Publisher is controlled by Parent.")
        );

        let (status, queue) = call(
            app.clone(),
            Method::GET,
            "/api/review/items?kind=claim",
            local,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let current_id = queue["items"][0]["id"].as_i64().expect("new claim item");
        assert_ne!(
            current_id, original_id,
            "new evidence opens a new generation"
        );
        let (status, decision) = call(
            app,
            Method::POST,
            &format!("/api/review/items/{current_id}/decision"),
            local,
            Some(json!({"status": "accepted"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(decision["materialized"], false);
        assert_eq!(decision["claim_id"], attached["claim_id"]);
        assert!(
            decision["policy_failure"]
                .as_str()
                .is_some_and(|reason| !reason.is_empty()),
            "review cannot bypass evidence-class policy"
        );
    }
}
