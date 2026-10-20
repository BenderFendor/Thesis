//! Non-HTTP protocol metadata consumed by the generated Scoop CLI contract.

use serde_json::json;
use utoipa::Modify;

pub(crate) struct ProtocolMetadata;

impl Modify for ProtocolMetadata {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi.extensions.get_or_insert_with(Default::default).insert(
            "x-scoop-websockets".to_owned(),
            json!([{
                "operationId": "websocket_endpoint_ws_ws",
                "path": "/ws",
                "summary": "Accept WebSocket connections for real-time news push to the frontend."
            }]),
        );
    }
}
