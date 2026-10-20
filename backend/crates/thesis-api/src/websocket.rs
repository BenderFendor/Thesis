//! Process-local `/ws` broadcast transport compatible with FastAPI's news push.
//!
//! Each client owns a bounded outbound queue. Publishing never awaits socket I/O:
//! the hub enqueues independently and disconnects a client whose queue is full.
//! The hub has no replay and does not share events across processes. Client text
//! is ignored; binary input disconnects. Ping/Pong control frames stay below the
//! ASGI message layer. The 16 MiB message limit and 20-second ping/timeout values
//! mirror this repository's Uvicorn defaults.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use axum::extract::{
    ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    State,
};
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use futures_util::{stream::SplitSink, SinkExt, StreamExt};
use serde::Serialize;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

const MAX_MESSAGE_SIZE: usize = 16 * 1024 * 1024;
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(20);
const KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(20);
const CLOSE_WRITE_TIMEOUT: Duration = Duration::from_secs(1);
const CLIENT_QUEUE_CAPACITY: usize = 64;
const TUNGSTENITE_MESSAGE_TOO_LONG_PREFIX: &str = "Space limit exceeded: Message too long:";

type SocketSink = SplitSink<WebSocket, Message>;

#[derive(Clone, Copy)]
enum DisconnectAction {
    Pending,
    Stop,
    FlushPeerClose,
    Close { code: u16, reason: &'static str },
}

#[derive(Clone)]
struct Connection {
    id: u64,
    sender: mpsc::Sender<Message>,
    cancel: watch::Sender<DisconnectAction>,
}

struct HubState {
    connections: StdMutex<Vec<Connection>>,
    next_connection_id: AtomicU64,
    events_sent: AtomicU64,
    shutting_down: AtomicBool,
}

/// Cloneable process-local news event fanout for `/ws` connections.
#[derive(Clone)]
pub struct WebSocketHub {
    state: Arc<HubState>,
}

impl WebSocketHub {
    /// Create a hub with no replay and bounded per-client outbound queues.
    pub fn new() -> Self {
        Self {
            state: Arc::new(HubState {
                connections: StdMutex::new(Vec::new()),
                next_connection_id: AtomicU64::new(0),
                events_sent: AtomicU64::new(0),
                shutting_down: AtomicBool::new(false),
            }),
        }
    }

    /// Serialize once and enqueue a text frame for each current connection.
    ///
    /// A full queue removes only that client and delivery continues to the
    /// remaining clients. The return value counts queues that accepted the
    /// event; `stats` counts text frames successfully written to sockets.
    /// Concurrent calls have no global order, while each individual client's
    /// queue preserves the order in which its sends are accepted.
    pub async fn broadcast_json<T>(&self, event: &T) -> Result<usize, serde_json::Error>
    where
        T: Serialize + Sync + ?Sized,
    {
        let frame = Message::Text(serde_json::to_string(event)?.into());
        let mut queued = 0;
        let mut connections = self
            .state
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        connections.retain(|connection| {
            if connection.sender.try_send(frame.clone()).is_ok() {
                queued += 1;
                true
            } else {
                let _ = connection.cancel.send(DisconnectAction::Close {
                    code: 1013,
                    reason: "outbound queue is full",
                });
                false
            }
        });
        Ok(queued)
    }

    /// Current connection count and the number of successfully written text frames.
    pub fn stats(&self) -> (u64, u64) {
        let connections = self
            .state
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        (
            connections as u64,
            self.state.events_sent.load(Ordering::Relaxed),
        )
    }

    /// Stop admitting clients and ask all connected clients to reconnect later.
    pub fn shutdown(&self) {
        self.state.shutting_down.store(true, Ordering::Release);
        let connections = {
            let mut connections = self
                .state
                .connections
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *connections)
        };
        for connection in connections {
            let _ = connection.cancel.send(DisconnectAction::Close {
                code: 1001,
                reason: "server shutting down",
            });
        }
    }

    fn register(
        &self,
    ) -> Option<(
        ConnectionGuard,
        mpsc::Receiver<Message>,
        watch::Receiver<DisconnectAction>,
    )> {
        let mut connections = self
            .state
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.state.shutting_down.load(Ordering::Acquire) {
            return None;
        }
        let id = self
            .state
            .next_connection_id
            .fetch_add(1, Ordering::Relaxed);
        let (sender, outgoing) = mpsc::channel(CLIENT_QUEUE_CAPACITY);
        let (cancel, cancellation) = watch::channel(DisconnectAction::Pending);
        connections.push(Connection {
            id,
            sender: sender.clone(),
            cancel,
        });
        Some((
            ConnectionGuard {
                hub: self.clone(),
                id,
                sender,
            },
            outgoing,
            cancellation,
        ))
    }

    fn disconnect(&self, id: u64, action: DisconnectAction) {
        let connection = {
            let mut connections = self
                .state
                .connections
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            connections
                .iter()
                .position(|connection| connection.id == id)
                .map(|index| connections.remove(index))
        };
        if let Some(connection) = connection {
            let _ = connection.cancel.send(action);
        }
    }
}

impl Default for WebSocketHub {
    fn default() -> Self {
        Self::new()
    }
}

struct ConnectionGuard {
    hub: WebSocketHub,
    id: u64,
    sender: mpsc::Sender<Message>,
}

impl ConnectionGuard {
    fn try_send(&self, message: Message) -> bool {
        if self.sender.try_send(message).is_ok() {
            true
        } else {
            self.hub.disconnect(
                self.id,
                DisconnectAction::Close {
                    code: 1013,
                    reason: "outbound queue is full",
                },
            );
            false
        }
    }

    fn close(&self, code: u16, reason: &'static str) {
        self.hub
            .disconnect(self.id, DisconnectAction::Close { code, reason });
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.hub.disconnect(self.id, DisconnectAction::Stop);
    }
}

enum ConnectionActivity<Incoming> {
    Incoming(Incoming),
    KeepalivePing,
    PongTimeout,
    Cancelled,
    WriterFinished,
}

async fn write_connection(
    mut sink: SocketSink,
    mut outgoing: mpsc::Receiver<Message>,
    mut cancellation: watch::Receiver<DisconnectAction>,
    state: Arc<HubState>,
) {
    loop {
        let message = tokio::select! {
            biased;
            changed = cancellation.changed() => {
                if changed.is_ok() {
                    let action = *cancellation.borrow_and_update();
                    close_sink(&mut sink, action).await;
                }
                break;
            }
            message = outgoing.recv() => match message {
                Some(message) => message,
                None => {
                    break;
                }
            }
        };
        let is_text = matches!(&message, Message::Text(_));

        let result = tokio::select! {
            result = sink.send(message) => result,
            changed = cancellation.changed() => {
                if changed.is_ok() {
                    let action = *cancellation.borrow_and_update();
                    close_sink(&mut sink, action).await;
                }
                break;
            }
        };
        if result.is_err() {
            break;
        }
        if is_text {
            state.events_sent.fetch_add(1, Ordering::Relaxed);
        }
    }
}

async fn close_sink(sink: &mut SocketSink, action: DisconnectAction) {
    match action {
        DisconnectAction::Close { code, reason } => {
            let close = Message::Close(Some(CloseFrame {
                code,
                reason: reason.into(),
            }));
            let _ = tokio::time::timeout(CLOSE_WRITE_TIMEOUT, sink.send(close)).await;
        }
        DisconnectAction::FlushPeerClose => {
            // Reading a peer Close queues its protocol response in Tungstenite.
            // Flush it before either half of the split socket is dropped.
            let _ = tokio::time::timeout(CLOSE_WRITE_TIMEOUT, sink.flush()).await;
        }
        DisconnectAction::Pending | DisconnectAction::Stop => {}
    }
}

impl crate::cache_stream::CacheUpdatePublisher for WebSocketHub {
    fn publish_cache_updated(&self, event: &serde_json::Value) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let hub = self.clone();
        let event = event.clone();
        runtime.spawn(async move {
            let _ = hub.broadcast_json(&event).await;
        });
    }
}

/// Router for the FastAPI-compatible `/ws` endpoint.
pub fn router(hub: WebSocketHub) -> Router {
    Router::new()
        .route("/ws", get(upgrade_websocket))
        .with_state(hub)
}

async fn upgrade_websocket(upgrade: WebSocketUpgrade, State(hub): State<WebSocketHub>) -> Response {
    upgrade
        .max_message_size(MAX_MESSAGE_SIZE)
        .on_upgrade(move |socket| handle_connection(socket, hub))
}

async fn handle_connection(socket: WebSocket, hub: WebSocketHub) {
    let (sink, mut incoming) = socket.split();
    let Some((connection, outgoing, mut cancellation)) = hub.register() else {
        return;
    };
    let mut writer = tokio::spawn(write_connection(
        sink,
        outgoing,
        cancellation.clone(),
        Arc::clone(&hub.state),
    ));
    let ping_interval = tokio::time::sleep(KEEPALIVE_INTERVAL);
    tokio::pin!(ping_interval);
    let pong_timeout = tokio::time::sleep(KEEPALIVE_TIMEOUT);
    tokio::pin!(pong_timeout);
    let mut ping_payload = None;
    let mut ping_sequence = 0_u64;

    loop {
        let activity = tokio::select! {
            _ = &mut writer => ConnectionActivity::WriterFinished,
            incoming = incoming.next() => ConnectionActivity::Incoming(incoming),
            _ = cancellation.changed() => ConnectionActivity::Cancelled,
            _ = &mut ping_interval, if ping_payload.is_none() => {
                ConnectionActivity::KeepalivePing
            },
            _ = &mut pong_timeout, if ping_payload.is_some() => {
                ConnectionActivity::PongTimeout
            },
        };

        match activity {
            ConnectionActivity::Incoming(incoming) => {
                if !handle_incoming(
                    incoming,
                    &connection,
                    &mut ping_payload,
                    ping_interval.as_mut(),
                ) {
                    break;
                }
            }
            ConnectionActivity::Cancelled => break,
            ConnectionActivity::WriterFinished => return,
            ConnectionActivity::KeepalivePing => {
                let payload = ping_sequence.to_be_bytes();
                ping_sequence = ping_sequence.wrapping_add(1);
                if !connection.try_send(Message::Ping(payload.to_vec().into())) {
                    break;
                }
                ping_payload = Some(payload);
                pong_timeout
                    .as_mut()
                    .reset(Instant::now() + KEEPALIVE_TIMEOUT);
            }
            ConnectionActivity::PongTimeout => {
                connection.close(1011, "keepalive ping timeout");
                break;
            }
        }
    }

    drop(connection);
    let _ = writer.await;
}

fn handle_incoming(
    incoming: Option<Result<Message, axum::Error>>,
    connection: &ConnectionGuard,
    ping_payload: &mut Option<[u8; 8]>,
    ping_interval: std::pin::Pin<&mut tokio::time::Sleep>,
) -> bool {
    match incoming {
        Some(Ok(Message::Text(_))) | Some(Ok(Message::Ping(_))) => true,
        Some(Ok(Message::Pong(payload))) => {
            if ping_payload.is_some_and(|expected| payload.as_ref() == expected.as_slice()) {
                *ping_payload = None;
                ping_interval.reset(Instant::now() + KEEPALIVE_INTERVAL);
            }
            true
        }
        Some(Ok(Message::Close(_))) => {
            connection
                .hub
                .disconnect(connection.id, DisconnectAction::FlushPeerClose);
            false
        }
        Some(Ok(Message::Binary(_))) | None => false,
        Some(Err(error)) => {
            if error
                .to_string()
                .starts_with(TUNGSTENITE_MESSAGE_TOO_LONG_PREFIX)
            {
                connection.close(1009, "");
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DisconnectAction, Message, WebSocketHub, CLIENT_QUEUE_CAPACITY};
    use serde_json::json;
    use std::time::Duration;

    fn text_payload(message: Message) -> String {
        match message {
            Message::Text(text) => text.to_string(),
            other => panic!("expected a text frame, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn full_client_queue_drops_only_the_slow_client_and_preserves_payloads() {
        let hub = WebSocketHub::new();
        let (slow, slow_outgoing, mut slow_cancellation) =
            hub.register().expect("register slow client");
        let (fast, mut fast_outgoing, _fast_cancellation) =
            hub.register().expect("register fast client");

        for sequence in 0..CLIENT_QUEUE_CAPACITY {
            let event = json!({"type": "cache_updated", "sequence": sequence});
            assert_eq!(hub.broadcast_json(&event).await.unwrap(), 2);
            assert_eq!(
                text_payload(fast_outgoing.try_recv().expect("fast queue receives event")),
                serde_json::to_string(&event).unwrap()
            );
        }

        let next = json!({"type": "cache_updated", "sequence": CLIENT_QUEUE_CAPACITY});
        assert_eq!(hub.broadcast_json(&next).await.unwrap(), 1);
        assert_eq!(
            text_payload(
                fast_outgoing
                    .try_recv()
                    .expect("fast client remains connected")
            ),
            serde_json::to_string(&next).unwrap()
        );
        assert_eq!(slow_outgoing.len(), CLIENT_QUEUE_CAPACITY);
        assert_eq!(hub.stats().0, 1);
        tokio::time::timeout(Duration::from_secs(1), slow_cancellation.changed())
            .await
            .expect("slow client is disconnected without waiting for a socket write")
            .expect("disconnect signal");
        assert!(matches!(
            *slow_cancellation.borrow_and_update(),
            DisconnectAction::Close { code: 1013, .. }
        ));

        let following = json!({"type": "status", "status": "ready"});
        assert_eq!(hub.broadcast_json(&following).await.unwrap(), 1);
        assert_eq!(
            text_payload(
                fast_outgoing
                    .try_recv()
                    .expect("fast client receives following event")
            ),
            serde_json::to_string(&following).unwrap()
        );
        drop((slow, fast));
    }

    #[tokio::test]
    async fn shutdown_closes_registered_clients_and_rejects_new_connections() {
        let hub = WebSocketHub::new();
        let (_connection, _outgoing, mut cancellation) = hub.register().expect("register client");

        hub.shutdown();

        tokio::time::timeout(Duration::from_secs(1), cancellation.changed())
            .await
            .expect("shutdown reaches client")
            .expect("shutdown signal");
        assert!(matches!(
            *cancellation.borrow_and_update(),
            DisconnectAction::Close { code: 1001, .. }
        ));
        assert_eq!(hub.stats(), (0, 0));
        assert!(hub.register().is_none());
    }

    #[tokio::test]
    async fn a_closed_client_queue_does_not_prevent_delivery_to_later_clients() {
        let hub = WebSocketHub::new();
        let (_slow, _slow_outgoing, _) = hub.register().expect("register slow client");
        let (_fast, mut fast_outgoing, _) = hub.register().expect("register fast client");
        for _ in 0..CLIENT_QUEUE_CAPACITY {
            assert_eq!(
                hub.broadcast_json(&json!({"type": "status"}))
                    .await
                    .unwrap(),
                2
            );
            fast_outgoing.try_recv().expect("drain fast client queue");
        }

        let event = json!({"type": "articles_added", "count": 3});
        assert_eq!(hub.broadcast_json(&event).await.unwrap(), 1);
        assert_eq!(
            text_payload(
                fast_outgoing
                    .try_recv()
                    .expect("later client receives event")
            ),
            serde_json::to_string(&event).unwrap()
        );
    }
}
