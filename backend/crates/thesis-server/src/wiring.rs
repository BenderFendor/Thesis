//! Builds every runtime sidecar the Rust API serves, from one shared set of provider clients.

use std::sync::Arc;

use thesis_api::article_analysis::ArticleAnalysisState;
use thesis_api::blindspots::BlindspotAnalysisState;
use thesis_api::cache_stream::CacheStreamState;
use thesis_api::gdelt::GdeltSyncState;
use thesis_api::queue_digest::QueueDigestState;
use thesis_api::source_catalog::SourceCatalogState;
use thesis_api::wiki::WikiState;
use thesis_api::RouterSidecars;
use thesis_db::Database;

use thesis_api::websocket::WebSocketHub;

use crate::embedding_job::SearchIndex;
use crate::ingest::{Overflow, RefreshLimits, RssRefreshProvider};
use crate::providers::article_analysis::build_article_analysis_sidecars;
use crate::providers::discovery::build_discovery_state;
use crate::providers::entity_research::{entity_research_provider, entity_research_state};
use crate::providers::gdelt::GdeltHttpSyncProvider;
use crate::providers::news_research::build_news_research_state;
use crate::providers::source_catalog::{
    DatabaseSourceCatalogStore, DatabaseSourceCredibilityProvider, SafeRssFeedProvider,
};
use crate::providers::verification::build_verification_state;
use crate::providers::wiki::{
    ConfiguredWikiSourceScorer, ReporterWikiEnrichmentProvider, WikiIndexerProvider,
};
use crate::providers::ProviderClients;
use crate::review_evidence::HttpReviewEvidenceFetcher;
use crate::runtime_debug::ServerRuntime;
use crate::semantic_search::LocalSemanticSearch;
use crate::semaxis_scorer::StoredEmbeddingScorer;
use thesis_api::search::SemanticSearchState;

/// Attach the available runtime integrations to the shared database, cache and native index.
pub(crate) fn build_sidecars(
    database: &Database,
    clients: &ProviderClients,
    cache: CacheStreamState,
    runtime: ServerRuntime,
    search: SearchIndex,
    log_level: crate::logging::LogLevelController,
) -> RouterSidecars {
    let operator = std::env::var("SCOOP_OPERATOR")
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let parser = Arc::new(crate::debug_parsing::DebugParser {
        fetcher: clients.safe_http,
        cache: cache.clone(),
    });
    let mut sidecars = RouterSidecars::default()
        .with_review_operator(operator)
        .with_review_evidence_fetcher(Arc::new(HttpReviewEvidenceFetcher {
            fetcher: clients.safe_http,
        }))
        .with_semaxis(Arc::new(StoredEmbeddingScorer::new(
            database.clone(),
            search.embedder.clone(),
        )))
        .with_semantic_search(SemanticSearchState::with_provider(
            LocalSemanticSearch::new(database.clone(), search.clone()),
        ))
        .with_cache_stream(cache)
        .with_blindspots(BlindspotAnalysisState::with_live_integrations(
            database.clone(),
        ))
        .with_discovery(build_discovery_state(database.clone(), search.clone()))
        .with_article_analysis(article_analysis(clients))
        .with_news_research(build_news_research_state(
            database.clone(),
            clients,
            search.clone(),
        ))
        .with_verification(build_verification_state(database.clone(), search.clone()))
        .with_gdelt_sync(gdelt_sync(database, clients, search.clone()))
        .with_source_catalog(source_catalog(database, clients))
        .with_entity_research(entity_research_state(
            database.clone(),
            clients.clone(),
            search.clone(),
        ))
        .with_wiki(wiki(database, clients));
    let (debug_config, mut debug_providers) = crate::debug_setup::debug_sidecar(clients);
    debug_providers.runtime = Some(Arc::new(runtime));
    debug_providers.log_level = Some(Arc::new(log_level));
    debug_providers.parsing = Some(parser.clone());
    debug_providers.image_backfill = Some(parser);
    sidecars = sidecars.with_debug(debug_config, debug_providers);
    if let Some(provider) = clients.queue_digest.clone() {
        sidecars = sidecars.with_queue_digest(QueueDigestState::with_provider(provider));
    }
    sidecars
}

fn article_analysis(clients: &ProviderClients) -> ArticleAnalysisState {
    let (extraction, analysis) =
        build_article_analysis_sidecars(clients.safe_http, clients.chat.clone());
    ArticleAnalysisState::new(extraction, analysis)
}

fn gdelt_sync(
    database: &Database,
    clients: &ProviderClients,
    search: SearchIndex,
) -> GdeltSyncState {
    GdeltSyncState::with_provider(GdeltHttpSyncProvider::new(
        database.clone(),
        clients.http.clone(),
        search,
    ))
}

fn source_catalog(database: &Database, clients: &ProviderClients) -> SourceCatalogState {
    SourceCatalogState::new(
        Some(Arc::new(SafeRssFeedProvider::new(clients.safe_http))),
        Some(Arc::new(DatabaseSourceCatalogStore::new(database.clone()))),
        Some(Arc::new(DatabaseSourceCredibilityProvider::new(
            database.clone(),
        ))),
    )
}

pub(crate) fn build_wiki_indexer(
    database: &Database,
    clients: &ProviderClients,
    search: SearchIndex,
) -> WikiIndexerProvider {
    WikiIndexerProvider::new(
        database.clone(),
        clients.http.clone(),
        entity_research_provider(database.clone(), clients.clone(), search),
        Arc::new(ConfiguredWikiSourceScorer::new(clients.chat.clone())),
    )
}

fn wiki(database: &Database, clients: &ProviderClients) -> WikiState {
    WikiState::new(Some(Arc::new(
        crate::wiki_index_job::QueuedWikiIndexer::new(database.clone()),
    )))
    .with_enrichment(Arc::new(ReporterWikiEnrichmentProvider::new(
        database.clone(),
        clients.safe_http,
    )))
}

/// Cache stream state whose refresh worker runs the Rust RSS pipeline and whose updates
/// reach `/ws` clients.
pub(crate) fn build_cache(
    hub: WebSocketHub,
    limits: RefreshLimits,
    overflow: Overflow,
) -> CacheStreamState {
    let state = CacheStreamState::new().with_update_publisher(Arc::new(hub));
    let provider = RssRefreshProvider::new(
        state.clone(),
        crate::debug_setup::country_aliases(),
        limits,
        overflow,
    );
    state.with_refresh_provider(Arc::new(provider))
}
