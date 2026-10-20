//! Keeps the readiness endpoint honest by probing dependencies on an interval.
//!
//! Ready means the database answers and its schema is current (plan 01 section 4.4). Optional
//! capabilities, such as the embedding model, do not block readiness: their absence shows up as an
//! explicit "unavailable" on the routes that need them.

use std::time::Duration;

use thesis_db::{Database, SchemaReadinessError};
use tokio::time::{interval, MissedTickBehavior};

use crate::health::ReadinessState;

const DATABASE: &str = "database";
const SCHEMA: &str = "schema";

/// Probe the database every `period`, blocking readiness while it is down or its schema is behind.
pub(crate) async fn monitor_dependencies(
    readiness: ReadinessState,
    database: Database,
    period: Duration,
) {
    let mut ticks = interval(period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let ping = database.ping().await.is_ok();
        let schema = if ping {
            database.check_schema_readiness().await.err()
        } else {
            None
        };
        apply(&readiness, ping, schema.as_ref()).await;
    }
}

/// Block or clear each dependency from one round of probe results. A failed ping says nothing
/// about the schema, so that blocker is cleared until the database answers again.
async fn apply(readiness: &ReadinessState, ping: bool, schema: Option<&SchemaReadinessError>) {
    if ping {
        readiness.clear(DATABASE).await;
    } else {
        readiness.block(DATABASE, "database ping failed").await;
    }
    match schema {
        Some(error) => readiness.block(SCHEMA, error.to_string()).await,
        None => readiness.clear(SCHEMA).await,
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use thesis_db::SchemaReadinessError;
    use tower::ServiceExt;

    use super::apply;
    use crate::health::{router, ReadinessState};

    async fn ready_status(state: &ReadinessState) -> StatusCode {
        router(state.clone())
            .oneshot(
                Request::get("/health/ready")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response")
            .status()
    }

    #[tokio::test]
    async fn only_the_database_and_its_schema_decide_readiness() {
        let state = ReadinessState::default();
        apply(&state, true, None).await;
        assert_eq!(ready_status(&state).await, StatusCode::OK);

        apply(&state, true, Some(&SchemaReadinessError::MigrationsPending)).await;
        assert_eq!(ready_status(&state).await, StatusCode::SERVICE_UNAVAILABLE);

        apply(&state, false, None).await;
        assert_eq!(ready_status(&state).await, StatusCode::SERVICE_UNAVAILABLE);

        apply(&state, true, None).await;
        assert_eq!(
            ready_status(&state).await,
            StatusCode::OK,
            "recovers without a restart"
        );
    }
}
