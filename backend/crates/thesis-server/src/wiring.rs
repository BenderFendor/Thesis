//! Builds every runtime sidecar the Rust API serves, from one shared set of provider clients.

use std::sync::Arc;

use thesis_api::article_analysis::ArticleAnalysisState;
use thesis_api::cache_stream::CacheStreamState;
use thesis_api::gdelt::GdeltSyncState;
use thesis_api::queue_digest::QueueDigestState;
use thesis_api::source_catalog::SourceCatalogState;
use thesis_api::wiki::WikiState;
use thesis_api::RouterSidecars;
use thesis_db::Database;

use thesis_api::websocket::WebSocketHub;

use crate::ingest::RssRefreshProvider;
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

/// Attach a real provider to every sidecar that has a Rust implementation.
///
/// Sidecars without one (semantic search, inline definitions, blind spots) keep
/// their explicit "unavailable" responses until their providers are ported.
pub(crate) fn build_sidecars(
    database: &Database,
    clients: &ProviderClients,
    cache: CacheStreamState,
) -> RouterSidecars {
    let mut sidecars = RouterSidecars::default()
        .with_cache_stream(cache)
        .with_discovery(build_discovery_state(database.clone(), clients.clone()))
        .with_article_analysis(article_analysis(clients))
        .with_news_research(build_news_research_state(database.clone(), clients))
        .with_verification(build_verification_state(database.clone(), clients))
        .with_gdelt_sync(gdelt_sync(database, clients))
        .with_source_catalog(source_catalog(database, clients))
        .with_entity_research(entity_research_state(database.clone(), clients.clone()))
        .with_wiki(wiki(database, clients));
    let (debug_config, debug_providers) = crate::debug_setup::debug_sidecar(clients);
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

fn gdelt_sync(database: &Database, clients: &ProviderClients) -> GdeltSyncState {
    GdeltSyncState::with_provider(GdeltHttpSyncProvider::new(
        database.clone(),
        clients.http.clone(),
        clients.chroma.clone(),
        clients.embedding.clone(),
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

fn wiki(database: &Database, clients: &ProviderClients) -> WikiState {
    let scorer = Arc::new(ConfiguredWikiSourceScorer::new(clients.chat.clone()));
    let indexer = WikiIndexerProvider::new(
        database.clone(),
        clients.http.clone(),
        entity_research_provider(database.clone(), clients.clone()),
        scorer,
    );
    WikiState::new(Some(Arc::new(indexer))).with_enrichment(Arc::new(
        ReporterWikiEnrichmentProvider::new(database.clone(), clients.safe_http),
    ))
}

/// Cache stream state whose refresh worker runs the Rust RSS pipeline and whose updates
/// reach `/ws` clients.
pub(crate) fn build_cache(hub: WebSocketHub) -> CacheStreamState {
    let state = CacheStreamState::new().with_update_publisher(Arc::new(hub));
    let provider = RssRefreshProvider::new(state.clone(), crate::debug_setup::country_aliases());
    state.with_refresh_provider(Arc::new(provider))
}
