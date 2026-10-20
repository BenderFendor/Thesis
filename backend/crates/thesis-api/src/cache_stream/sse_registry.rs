use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use futures_util::Stream;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SseStreamCounts {
    pub active: u64,
    pub created: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SseStreamSnapshot {
    pub active_streams: u64,
    pub total_streams_created: u64,
    pub streams: BTreeMap<String, SseStreamCounts>,
}

#[derive(Clone, Default)]
pub struct SseStreamRegistry {
    inner: Arc<Mutex<RegistryState>>,
}

#[derive(Default)]
struct RegistryState {
    active_streams: u64,
    total_streams_created: u64,
    streams: BTreeMap<&'static str, SseStreamCounts>,
}

impl SseStreamRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Track one named SSE response until its body reaches EOF or is dropped.
    /// Stream names are static route labels, so diagnostic cardinality is bounded.
    pub fn track_stream<S>(&self, name: &'static str, stream: S) -> TrackedSseStream<S>
    where
        S: Stream + Send + 'static,
    {
        TrackedSseStream {
            stream: Box::pin(stream),
            guard: Some(self.register(name)),
        }
    }

    /// Register an active stream when a caller cannot wrap its stream directly.
    pub fn register(&self, name: &'static str) -> SseStreamGuard {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.active_streams = state.active_streams.saturating_add(1);
        state.total_streams_created = state.total_streams_created.saturating_add(1);
        let counts = state.streams.entry(name).or_default();
        counts.active = counts.active.saturating_add(1);
        counts.created = counts.created.saturating_add(1);
        SseStreamGuard {
            registry: self.clone(),
            name,
        }
    }

    pub fn snapshot(&self) -> SseStreamSnapshot {
        let state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        SseStreamSnapshot {
            active_streams: state.active_streams,
            total_streams_created: state.total_streams_created,
            streams: state
                .streams
                .iter()
                .map(|(name, counts)| ((*name).to_owned(), counts.clone()))
                .collect(),
        }
    }

    fn finish(&self, name: &'static str) {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.active_streams = state.active_streams.saturating_sub(1);
        if let Some(counts) = state.streams.get_mut(name) {
            counts.active = counts.active.saturating_sub(1);
        }
    }
}

pub struct SseStreamGuard {
    registry: SseStreamRegistry,
    name: &'static str,
}

impl Drop for SseStreamGuard {
    fn drop(&mut self) {
        self.registry.finish(self.name);
    }
}

pub struct TrackedSseStream<S> {
    stream: Pin<Box<S>>,
    guard: Option<SseStreamGuard>,
}

impl<S> Stream for TrackedSseStream<S>
where
    S: Stream,
{
    type Item = S::Item;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        let result = this.stream.as_mut().poll_next(context);
        if matches!(result, Poll::Ready(None)) {
            this.guard.take();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use futures_util::{stream, StreamExt};

    use super::SseStreamRegistry;

    #[tokio::test]
    async fn completion_and_drop_release_only_their_own_active_streams() {
        let registry = SseStreamRegistry::new();
        let mut completed = registry.track_stream("news", stream::iter([1, 2]));
        let pending = registry.track_stream("news", stream::pending::<u8>());

        assert_eq!(registry.snapshot().active_streams, 2);
        assert_eq!(registry.snapshot().total_streams_created, 2);
        assert_eq!(completed.next().await, Some(1));
        assert_eq!(completed.next().await, Some(2));
        assert_eq!(completed.next().await, None);
        assert_eq!(registry.snapshot().active_streams, 1);
        drop(pending);

        let snapshot = registry.snapshot();
        assert_eq!(snapshot.active_streams, 0);
        assert_eq!(snapshot.total_streams_created, 2);
        assert_eq!(snapshot.streams["news"].active, 0);
        assert_eq!(snapshot.streams["news"].created, 2);
    }
}
