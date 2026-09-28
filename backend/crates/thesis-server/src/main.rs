use std::env;

use thesis_api::websocket::{self, WebSocketHub};
use thesis_api::{router_with_sidecars, ApiDoc};
use thesis_db::Database;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use utoipa::OpenApi;

mod catalog;
mod config;
mod debug_setup;
mod health;
mod ingest;
mod monitor;
mod providers;
mod queue_digest_provider;
mod serve;
mod wiring;

use config::RuntimeConfig;
use health::ReadinessState;
use providers::ProviderClients;
use serve::{serve_until_shutdown, ServeExit};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if arguments.iter().any(|argument| argument == "--openapi") {
        println!("{}", ApiDoc::openapi().to_pretty_json()?);
        return Ok(());
    }
    if arguments
        .first()
        .is_some_and(|argument| argument == "migrate")
    {
        return run_migration().await;
    }

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();
    let config = RuntimeConfig::from_env()?;
    let clients = ProviderClients::from_env()?;
    let database = Database::connect(config.database_url.as_str()).await?;

    let readiness = ReadinessState::default();
    tokio::spawn(monitor::monitor_dependencies(
        readiness.clone(),
        database.clone(),
        clients.clone(),
        config.readiness_interval,
    ));

    let hub = WebSocketHub::new();
    let cache = wiring::build_cache(hub.clone());
    if config.ingestion_enabled {
        tokio::spawn(ingest::run_scheduler(cache.clone()));
    }
    let sidecars = wiring::build_sidecars(&database, &clients, cache);
    let app = router_with_sidecars(database, sidecars)
        .merge(health::router(readiness))
        .merge(websocket::router(hub));
    let listener = TcpListener::bind(config.bind_address).await?;
    tracing::info!(bind_address = %config.bind_address, "Rust API service listening");

    let exit = serve_until_shutdown(
        listener,
        app,
        async {
            let _ = tokio::signal::ctrl_c().await;
        },
        config.shutdown_timeout,
    )
    .await?;
    if exit == ServeExit::DrainTimedOut {
        tracing::warn!("in-flight requests did not drain before the shutdown timeout");
    }
    Ok(())
}

/// Apply the SQLx schema migrations, the only schema authority now that Alembic
/// runtime migrations are disabled. Safe to re-run: an up-to-date schema is a no-op.
async fn run_migration() -> Result<(), Box<dyn std::error::Error>> {
    let config = RuntimeConfig::from_env()?;
    let database = Database::connect(config.database_url.as_str()).await?;
    let report = database.migrate().await?;
    println!(
        "schema ready: source={:?} latest_version={} alembic_handoff_revision={}",
        report.source, report.latest_version, report.alembic_handoff_revision
    );
    Ok(())
}
