//! The Thesis server: HTTP API, background jobs and the SQLite database in one process.
//!
//! The `thesis-server` binary and the desktop and Android apps (`app/`) all start it through
//! [`run`]. Settings come from [`RuntimeConfig`]; [`Profile`] sets how much work runs at once.

use std::future::Future;

use thesis_api::cache_stream::CacheStreamState;
use thesis_api::websocket::{self, WebSocketHub};
use thesis_api::{router_with_sidecars, ApiDoc};
use thesis_db::{Database, MigrationReport};
use tokio::net::TcpListener;
use utoipa::OpenApi;

mod alias_job;
mod background;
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
mod profile;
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
pub mod snapshot;
mod wiki_index_job;
mod wikidata_api;
mod wikidata_job;
mod wiring;

pub use background::{refresh_news, JobControl};
pub use config::{ApiToken, DatabaseUrl, RuntimeConfig, RuntimeConfigError};
pub use embedder::data_dir;
pub use logging::LogLevelController;
pub use profile::{Profile, ProfileName};

use health::ReadinessState;
use jobs::Supervisor;
use providers::ProviderClients;
use serve::{serve_until_shutdown, ServeExit};

/// Any error that stops the server from starting or serving.
pub type ServerError = Box<dyn std::error::Error + Send + Sync>;

/// Install the process-wide log subscriber (`RUST_LOG` filter). Call once, before [`run`]; the
/// returned controller lets the loopback debug routes change the level.
pub fn init_logging() -> LogLevelController {
    logging::init()
}

/// The OpenAPI contract of every route, as pretty-printed JSON.
pub fn openapi_json() -> Result<String, serde_json::Error> {
    ApiDoc::openapi().to_pretty_json()
}

/// Apply the SQLx schema migrations, the only schema authority. Safe to re-run: an up-to-date
/// schema is a no-op.
pub async fn migrate(config: &RuntimeConfig) -> Result<MigrationReport, ServerError> {
    let database = Database::connect(config.database_url.as_str()).await?;
    Ok(database.migrate().await?)
}

/// Open and migrate the database, start the background jobs and serve HTTP on
/// `config.bind_address` until `shutdown` resolves, then drain requests and stop the jobs.
pub async fn run(
    config: RuntimeConfig,
    log_level: LogLevelController,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServerError> {
    let profile = config.profile;
    tracing::info!(?profile, "performance profile");
    if let Some(threads) = profile.parser_threads {
        if let Err(error) = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global()
        {
            tracing::warn!(%error, "parser thread count not applied: the thread pool already exists");
        }
    }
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
    let overflow = ingest::Overflow::default();
    let cache = wiring::build_cache(
        hub.clone(),
        ingest::RefreshLimits {
            feed_fetches: profile.feed_fetches,
            cache_articles: profile.cache_articles,
        },
        overflow.clone(),
    );
    let loaded = persist::load_cache(&cache, &database, profile.cache_articles).await?;
    tracing::info!(loaded, "article cache loaded from the database");
    let closed = database.close_abandoned_job_runs().await?;
    if closed > 0 {
        tracing::warn!(closed, "closed job runs left running by a previous process");
    }
    let mut supervisor = Supervisor::new(database.clone())
        .limit_runs(profile.job_slots)
        .gated_by(config.job_control.opened());
    let metrics = supervisor.metrics();
    let streams = cache.sse_registry();
    let search = embedding_job::SearchIndex::new(embedder::LocalEmbedder::start(
        embedder::data_dir().join("models"),
        profile.model_idle_release,
    ));
    let _refresh_served = config.ingestion_enabled.then(|| {
        background::serve_refresh(&config.job_control, &cache, &database, &overflow, &metrics)
    });
    if config.ingestion_enabled {
        spawn_outbound_jobs(
            &mut supervisor,
            &cache,
            &database,
            &clients,
            &search,
            profile,
            overflow,
        )?;
    } else {
        tracing::info!(
            "ingestion is off: RSS refresh and jobs that fetch outside data are not started"
        );
    }
    if profile.research_jobs {
        let download = config.ingestion_enabled.then(|| clients.http.clone());
        let store = database.clone();
        supervisor.spawn(littlesis_job::LITTLESIS_JOB, move |_| {
            littlesis_job::littlesis_run(store.clone(), download.clone())
        });
    }
    spawn_local_jobs(&mut supervisor, &database, &search);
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
    let app = serve::behind_token(app, config.api_token.as_ref());
    let listener = TcpListener::bind(config.bind_address).await?;
    tracing::info!(bind_address = %config.bind_address, "Rust API service listening");

    let exit = serve_until_shutdown(
        listener,
        app,
        async move {
            shutdown.await;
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
    profile: Profile,
    overflow: ingest::Overflow,
) -> Result<(), reqwest::Error> {
    {
        let state = cache.clone();
        let store = database.clone();
        supervisor.spawn(ingest::RSS_REFRESH_JOB, move |_| {
            ingest::rss_refresh_run(state.clone(), store.clone(), overflow.clone())
        });
    }
    {
        let store = database.clone();
        let fetcher = clients.safe_http;
        supervisor.spawn(head_job::HEAD_METADATA_JOB, move |_| {
            head_job::head_metadata_run(store.clone(), fetcher, profile.head_fetches)
        });
    }
    if profile.research_jobs {
        spawn_research_jobs(supervisor, database, clients)?;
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

/// Ownership, funding and entity research from Wikidata, GLEIF, EDGAR, nonprofit filings and
/// funding records. The phone profile leaves these to the desktop and takes the results from
/// its snapshot.
fn spawn_research_jobs(
    supervisor: &mut Supervisor<Database>,
    database: &Database,
    clients: &ProviderClients,
) -> Result<(), reqwest::Error> {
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
    Ok(())
}

/// Jobs that only read and write the database or run the local embedding model.
fn spawn_local_jobs(
    supervisor: &mut Supervisor<Database>,
    database: &Database,
    search: &embedding_job::SearchIndex,
) {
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
