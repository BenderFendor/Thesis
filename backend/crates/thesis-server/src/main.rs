use std::env;

use thesis_api::cache_stream::CacheStreamState;
use thesis_api::websocket::{self, WebSocketHub};
use thesis_api::{router_with_sidecars, ApiDoc};
use thesis_db::Database;
use tokio::net::TcpListener;
use utoipa::OpenApi;

mod alias_job;
mod byline_job;
mod catalog;
mod cluster_job;
mod config;
mod debug_parsing;
mod debug_setup;
mod edgar_job;
mod embedder;
mod embedding_job;
mod funding_job;
mod gleif_job;
mod head_job;
mod health;
mod ingest;
mod jobs;
mod littlesis_job;
mod logging;
mod monitor;
mod nonprofit_job;
mod ownership_job;
mod persist;
mod profile_job;
mod providers;
mod publication_job;
mod qid_job;
mod queue_digest_provider;
mod ratings_job;
mod request_trace;
mod review_evidence;
mod runtime_debug;
mod semantic_search;
mod semaxis_scorer;
mod serve;
mod wiki_index_job;
mod wikidata_api;
mod wikidata_job;
mod wiring;

use config::RuntimeConfig;
use health::ReadinessState;
use jobs::Supervisor;
use providers::ProviderClients;
use serve::{serve_until_shutdown, ServeExit};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if arguments.iter().any(|argument| argument == "--openapi") {
        println!("{}", ApiDoc::openapi().to_pretty_json()?);
        return Ok(());
    }
    // A `.env` file supplies defaults; variables already in the environment win.
    let _ = dotenvy::dotenv();
    if arguments
        .first()
        .is_some_and(|argument| argument == "migrate")
    {
        return run_migration().await;
    }

    let log_level = logging::init();
    let config = RuntimeConfig::from_env()?;
    let clients = ProviderClients::from_env()?;
    let database = Database::connect(config.database_url.as_str()).await?;
    let schema = database.migrate().await?;
    tracing::info!(
        latest_version = schema.latest_version,
        "database schema is current"
    );

    let readiness = ReadinessState::default();
    let dependency_monitor = tokio::spawn(monitor::monitor_dependencies(
        readiness.clone(),
        database.clone(),
        config.readiness_interval,
    ));

    let hub = WebSocketHub::new();
    let cache = wiring::build_cache(hub.clone());
    let loaded = persist::load_cache(&cache, &database).await?;
    tracing::info!(loaded, "article cache loaded from the database");
    let closed = database.close_abandoned_job_runs().await?;
    if closed > 0 {
        tracing::warn!(closed, "closed job runs left running by a previous process");
    }
    let mut supervisor = Supervisor::new(database.clone());
    let metrics = supervisor.metrics();
    let streams = cache.sse_registry();
    let search = embedding_job::SearchIndex::new(embedder::LocalEmbedder::start(
        embedder::data_dir().join("models"),
    ));
    if config.ingestion_enabled {
        spawn_outbound_jobs(&mut supervisor, &cache, &database, &clients, &search)?;
    } else {
        tracing::info!(
            "ingestion is off: RSS refresh and jobs that fetch outside data are not started"
        );
    }
    let download = config.ingestion_enabled.then(|| clients.http.clone());
    spawn_local_jobs(&mut supervisor, &database, &search, download);
    let request_events = request_trace::RequestEvents::with_metrics(metrics.clone());
    let runtime = runtime_debug::ServerRuntime {
        events: request_events.clone(),
        hub: hub.clone(),
        streams: streams.clone(),
        metrics: metrics.clone(),
        database: database.clone(),
        session_id: clients.llm_logs.session_id(),
        search: search.clone(),
    };
    let sidecars = wiring::build_sidecars(
        &database,
        &clients,
        cache,
        runtime,
        search.clone(),
        log_level,
    );
    let app = runtime_debug::with_stream_tracking(
        request_trace::with_request_trace(
            router_with_sidecars(database, sidecars)
                .merge(health::router(readiness))
                .merge(websocket::router(hub.clone()))
                .merge(runtime_debug::metrics_router(metrics)),
            request_events,
        ),
        streams,
    );
    let listener = TcpListener::bind(config.bind_address).await?;
    tracing::info!(bind_address = %config.bind_address, "Rust API service listening");

    let exit = serve_until_shutdown(
        listener,
        app,
        async move {
            shutdown_signal().await;
            hub.shutdown();
        },
        config.shutdown_timeout,
    )
    .await?;
    if exit == ServeExit::DrainTimedOut {
        tracing::warn!("in-flight requests did not drain before the shutdown timeout");
    }
    supervisor.shutdown(config.shutdown_timeout).await;
    dependency_monitor.abort();
    let _ = dependency_monitor.await;
    Ok(())
}

/// RSS refresh and every job that fetches data from outside services. `THESIS_RUST_INGESTION=0`
/// leaves them all unstarted, so the server makes no outbound requests of its own.
fn spawn_outbound_jobs(
    supervisor: &mut Supervisor<Database>,
    cache: &CacheStreamState,
    database: &Database,
    clients: &ProviderClients,
    search: &embedding_job::SearchIndex,
) -> Result<(), reqwest::Error> {
    {
        let state = cache.clone();
        let store = database.clone();
        supervisor.spawn(ingest::RSS_REFRESH_JOB, move |_| {
            ingest::rss_refresh_run(state.clone(), store.clone())
        });
    }
    {
        let store = database.clone();
        let fetcher = clients.safe_http;
        supervisor.spawn(head_job::HEAD_METADATA_JOB, move |_| {
            head_job::head_metadata_run(store.clone(), fetcher)
        });
    }
    {
        let store = database.clone();
        let http = clients.http.clone();
        supervisor.spawn(wikidata_job::WIKIDATA_RESOLVE_JOB, move |_| {
            wikidata_job::wikidata_resolve_run(store.clone(), http.clone())
        });
    }
    {
        let store = database.clone();
        let http = clients.http.clone();
        supervisor.spawn(qid_job::QID_DISCOVERY_JOB, move |_| {
            qid_job::qid_discovery_run(store.clone(), http.clone())
        });
    }
    {
        let store = database.clone();
        let http = clients.http.clone();
        supervisor.spawn(ownership_job::OWNERSHIP_WALK_JOB, move |_| {
            ownership_job::ownership_walk_run(store.clone(), http.clone())
        });
    }
    {
        let store = database.clone();
        let http = clients.http.clone();
        supervisor.spawn(profile_job::PROFILE_JOB, move |_| {
            profile_job::profile_run(store.clone(), http.clone())
        });
    }
    {
        let store = database.clone();
        let http = clients.http.clone();
        supervisor.spawn(gleif_job::GLEIF_JOB, move |_| {
            gleif_job::gleif_run(store.clone(), http.clone())
        });
    }
    {
        let store = database.clone();
        let http = clients.http.clone();
        let contact = std::env::var("SCOOP_SEC_CONTACT")
            .ok()
            .filter(|value| !value.trim().is_empty());
        supervisor.spawn(edgar_job::EDGAR_JOB, move |_| {
            edgar_job::edgar_run(store.clone(), http.clone(), contact.clone())
        });
    }
    {
        let store = database.clone();
        let http = clients.http.clone();
        supervisor.spawn(nonprofit_job::NONPROFIT_JOB, move |_| {
            nonprofit_job::nonprofit_run(store.clone(), http.clone())
        });
    }
    {
        let store = database.clone();
        let http = funding_job::funding_http_client()?;
        supervisor.spawn(funding_job::FUNDING_JOB, move |_| {
            funding_job::funding_run(store.clone(), http.clone())
        });
    }
    {
        let store = database.clone();
        let indexer = wiring::build_wiki_indexer(database, clients, search.clone());
        let runtime_metrics = supervisor.metrics();
        supervisor.spawn(wiki_index_job::WIKI_INDEX_JOB, move |_| {
            wiki_index_job::wiki_index_run(store.clone(), indexer.clone(), runtime_metrics.clone())
        });
    }
    Ok(())
}

/// Jobs that only read and write the database or run the local embedding model. The LittleSis
/// import reads bundled files and downloads them through `download` only when ingestion is on.
fn spawn_local_jobs(
    supervisor: &mut Supervisor<Database>,
    database: &Database,
    search: &embedding_job::SearchIndex,
    download: Option<reqwest::Client>,
) {
    {
        let store = database.clone();
        supervisor.spawn(littlesis_job::LITTLESIS_JOB, move |_| {
            littlesis_job::littlesis_run(store.clone(), download.clone())
        });
    }
    {
        let store = database.clone();
        supervisor.spawn(alias_job::ALIAS_LINKING_JOB, move |_| {
            alias_job::alias_linking_run(store.clone())
        });
    }
    {
        let store = database.clone();
        supervisor.spawn(byline_job::BYLINE_BACKFILL_JOB, move |_| {
            byline_job::byline_backfill_run(store.clone())
        });
    }
    {
        let worker = providers::discovery::build_cluster_worker(database.clone(), search.clone());
        supervisor.spawn(cluster_job::CLUSTER_SNAPSHOT_JOB, move |_| {
            cluster_job::cluster_snapshot_run(worker.clone())
        });
    }
    {
        let store = database.clone();
        supervisor.spawn(ratings_job::SOURCE_RATINGS_JOB, move |_| {
            ratings_job::source_ratings_run(store.clone())
        });
    }
    {
        let store = database.clone();
        let shared = search.clone();
        supervisor.spawn(embedding_job::EMBEDDING_JOB, move |_| {
            embedding_job::embedding_run(store.clone(), shared.clone())
        });
    }
    {
        let store = database.clone();
        supervisor.spawn(publication_job::PUBLICATION_ENTITIES_JOB, move |_| {
            publication_job::publication_entities_run(store.clone())
        });
    }
}

/// Resolves on Ctrl-C or, on Unix, SIGTERM, which is what `runlocal.sh` and service managers send.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            },
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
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
