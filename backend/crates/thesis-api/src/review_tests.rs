use base64::Engine as _;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use thesis_db::{
    Database, ReviewItemWrite, SpineDocument, SpineStatement, StatementObject, ALIAS_LINK_REVIEW,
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
async fn operator_on_loopback_lists_and_judges_items(pool: SqlitePool) {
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
async fn the_loopback_gate_does_not_turn_unknown_paths_into_403(pool: SqlitePool) {
    let app = router(Database::from_pool(pool), None, None);
    let (status, _) = call(app, Method::GET, "/api/not-a-route", "10.0.0.5:4000", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../thesis-db/migrations")]
async fn without_an_operator_the_queue_is_readable_but_not_judgeable(pool: SqlitePool) {
    let app = router(Database::from_pool(pool), None, None);
    let local = "[::1]:4000";
    let (status, body) = call(app.clone(), Method::GET, "/api/review/summary", local, None).await;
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
async fn evidence_attachment_uses_final_url_for_source_class_and_keeps_policy(pool: SqlitePool) {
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
