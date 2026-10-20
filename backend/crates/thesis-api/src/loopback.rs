//! Restricts routes to the operator's own machine, judged by the connection's peer address.
//! Forwarded headers are never consulted. A request without peer information is refused.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Request};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

pub(crate) async fn loopback_only(request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
    if peer.is_some_and(|ConnectInfo(address)| address.ip().is_loopback()) {
        next.run(request).await
    } else {
        ApiError::forbidden("this route is only available from the local machine").into_response()
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Request, StatusCode};
    use axum::middleware::from_fn;
    use axum::routing::get;
    use axum::Router;
    use tower::ServiceExt;

    use super::loopback_only;

    async fn status_from(peer: Option<&str>) -> StatusCode {
        let app = Router::new()
            .route("/x", get(|| async { "ok" }))
            .layer(from_fn(loopback_only));
        let mut request = Request::builder()
            .uri("/x")
            .body(Body::empty())
            .expect("request");
        if let Some(address) = peer {
            let address: SocketAddr = address.parse().expect("socket address");
            request.extensions_mut().insert(ConnectInfo(address));
        }
        app.oneshot(request).await.expect("response").status()
    }

    #[tokio::test]
    async fn only_loopback_peers_pass() {
        assert_eq!(status_from(Some("127.0.0.1:5000")).await, StatusCode::OK);
        assert_eq!(status_from(Some("[::1]:5000")).await, StatusCode::OK);
        assert_eq!(
            status_from(Some("192.168.1.20:5000")).await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(status_from(None).await, StatusCode::FORBIDDEN);
    }
}
