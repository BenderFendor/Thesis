//! Temporary migration verification harness. Removed after the socket smoke run.
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use thesis_api::websocket::{self, WebSocketHub};

async fn publish(State(hub): State<WebSocketHub>, Json(event): Json<Value>) -> Json<Value> {
    let queued = hub.broadcast_json(&event).await.expect("serializable JSON");
    let (clients, written) = hub.stats();
    Json(json!({"queued":queued,"clients":clients,"written":written}))
}
async fn stats(State(hub): State<WebSocketHub>) -> Json<Value> {
    let (clients, written) = hub.stats();
    Json(json!({"clients":clients,"written":written}))
}
async fn shutdown(State(hub): State<WebSocketHub>) -> Json<Value> {
    hub.shutdown();
    Json(json!({"shutdown":true}))
}
#[tokio::main]
async fn main() {
    let hub = WebSocketHub::new();
    let app = Router::new()
        .route("/publish", post(publish))
        .route("/stats", get(stats))
        .route("/shutdown", post(shutdown))
        .with_state(hub.clone())
        .merge(websocket::router(hub));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:58465")
        .await
        .expect("smoke listener");
    println!("websocket smoke ready on 58465");
    axum::serve(listener, app).await.expect("smoke server");
}
