//! Keeps the readiness endpoint honest by probing dependencies on an interval.

use std::time::Duration;

use thesis_db::Database;
use tokio::time::{interval, MissedTickBehavior};

use crate::health::ReadinessState;
use crate::providers::ProviderClients;

const DATABASE: &str = "database";
const CHROMA: &str = "chroma";
const EMBEDDING: &str = "embedding_service";

/// Probe the database and vector services every `period`, blocking readiness while any is down.
///
/// The LLM and queue-digest providers are configuration-only (no health endpoint), so they
/// never block readiness; their absence surfaces as explicit 503s on the routes that need them.
pub(crate) async fn monitor_dependencies(
    readiness: ReadinessState,
    database: Database,
    clients: ProviderClients,
    period: Duration,
) {
    let mut ticks = interval(period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let database_ok = database.ping().await.is_ok();
        let providers = clients.probe_dependencies().await;
        update(&readiness, DATABASE, database_ok, "database ping failed").await;
        update(
            &readiness,
            CHROMA,
            providers.chroma,
            "Chroma heartbeat failed",
        )
        .await;
        update(
            &readiness,
            EMBEDDING,
            providers.embedding,
            "embedding service is not loaded",
        )
        .await;
    }
}

async fn update(readiness: &ReadinessState, dependency: &str, healthy: bool, reason: &str) {
    if healthy {
        readiness.clear(dependency).await;
    } else {
        readiness.block(dependency, reason).await;
    }
}
