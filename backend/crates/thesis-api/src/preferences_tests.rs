use axum::body::{to_bytes, Body};
use axum::http::{Method, Request, StatusCode};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use thesis_db::Database;
use tower::ServiceExt;

use crate::router;

async fn call(app: axum::Router, method: Method, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri("/api/preferences/favorite-sources");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .expect("request");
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
async fn favourite_sources_start_unsaved_then_round_trip_without_repeats(pool: SqlitePool) {
    let app = router(Database::from_pool(pool));
    let (status, body) = call(app.clone(), Method::GET, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "source_ids": [], "saved": false }));

    let update = json!({ "source_ids": ["al-jazeera", " propublica ", "al-jazeera"] });
    let (status, body) = call(app.clone(), Method::PUT, Some(update)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["source_ids"], json!(["al-jazeera", "propublica"]));

    let (_, body) = call(app.clone(), Method::GET, None).await;
    assert_eq!(
        body,
        json!({ "source_ids": ["al-jazeera", "propublica"], "saved": true })
    );

    let (status, body) = call(app.clone(), Method::PUT, Some(json!({ "source_ids": [] }))).await;
    assert_eq!((status, &body["saved"]), (StatusCode::OK, &json!(true)));
    let (_, body) = call(app, Method::GET, None).await;
    assert_eq!(body, json!({ "source_ids": [], "saved": true }));
}

#[sqlx::test(migrations = "../thesis-db/migrations")]
async fn a_blank_source_id_is_rejected_and_nothing_is_saved(pool: SqlitePool) {
    let app = router(Database::from_pool(pool));
    let (status, body) = call(
        app.clone(),
        Method::PUT,
        Some(json!({ "source_ids": ["bbc", "  "] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["detail"][0]["loc"], json!(["body", "source_ids"]));
    let (_, body) = call(app, Method::GET, None).await;
    assert_eq!(body["saved"], json!(false));
}
