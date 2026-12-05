use std::future::{Future, IntoFuture};
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time;

use crate::config::ApiToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServeExit {
    Graceful,
    DrainTimedOut,
}

/// With a token, serve every route only under `/<token>`: other processes on the device can
/// reach the loopback port, but not guess the prefix, so they get 404 for every path.
pub(crate) fn behind_token(app: Router, token: Option<&ApiToken>) -> Router {
    match token {
        Some(token) => Router::new().nest(&format!("/{}", token.as_str()), app),
        None => app,
    }
}

/// Serve until the supplied signal resolves, then bound the in-flight drain.
pub(crate) async fn serve_until_shutdown(
    listener: TcpListener,
    app: Router,
    shutdown_signal: impl Future<Output = ()> + Send + 'static,
    drain_timeout: Duration,
) -> io::Result<ServeExit> {
    let (shutdown, shutdown_rx) = oneshot::channel();
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = shutdown_rx.await;
    })
    .into_future();
    tokio::pin!(server);

    tokio::select! {
        result = &mut server => {
            result?;
            Ok(ServeExit::Graceful)
        }
        _ = shutdown_signal => {
            let _ = shutdown.send(());
            match time::timeout(drain_timeout, &mut server).await {
                Ok(result) => {
                    result?;
                    Ok(ServeExit::Graceful)
                }
                Err(_) => Ok(ServeExit::DrainTimedOut),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::http::StatusCode;
    use axum::routing::get;
    use axum::Router;
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::{behind_token, serve_until_shutdown, ServeExit};
    use crate::config::ApiToken;

    #[tokio::test]
    async fn serves_real_http_request_then_drains_on_signal() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral listener");
        let address = listener.local_addr().expect("listener address");
        let app = Router::new().route("/live", get(|| async { StatusCode::OK }));
        let (shutdown, shutdown_rx) = oneshot::channel();
        let server = tokio::spawn(serve_until_shutdown(
            listener,
            app,
            async move {
                let _ = shutdown_rx.await;
            },
            Duration::from_secs(1),
        ));

        let response = reqwest::Client::new()
            .get(format!("http://{address}/live"))
            .send()
            .await
            .expect("live HTTP response");
        assert_eq!(response.status(), StatusCode::OK);
        drop(response);
        shutdown.send(()).expect("send shutdown signal");
        assert_eq!(
            server.await.expect("server task").expect("server result"),
            ServeExit::Graceful
        );
    }

    #[tokio::test]
    async fn with_a_token_only_requests_under_it_reach_the_routes() {
        let token = ApiToken::parse("0123456789abcdef0123456789abcdef").expect("token");
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral listener");
        let address = listener.local_addr().expect("listener address");
        let peer = |axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<
            std::net::SocketAddr,
        >| async move { peer.ip().to_string() };
        let app = Router::new().route("/peer", get(peer));
        let (shutdown, shutdown_rx) = oneshot::channel();
        let server = tokio::spawn(serve_until_shutdown(
            listener,
            behind_token(app, Some(&token)),
            async move {
                let _ = shutdown_rx.await;
            },
            Duration::from_secs(1),
        ));

        let client = reqwest::Client::new();
        let status = |path: String| {
            let client = client.clone();
            async move {
                client
                    .get(format!("http://{address}{path}"))
                    .send()
                    .await
                    .expect("HTTP response")
            }
        };
        assert_eq!(
            status("/peer".to_owned()).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            status("/ffffffffffffffffffffffffffffffff/peer".to_owned())
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        let allowed = status(format!("/{}/peer", token.as_str())).await;
        assert_eq!(allowed.status(), StatusCode::OK);
        assert_eq!(
            allowed.text().await.expect("body"),
            "127.0.0.1",
            "client address still reaches handlers"
        );
        shutdown.send(()).expect("send shutdown signal");
        server.await.expect("server task").expect("server result");
    }
}
