//! Semantic search over the local embedder and the in-memory index.

use std::collections::BTreeMap;

use thesis_api::search::{
    SearchFuture, SemanticArticle, SemanticSearchError, SemanticSearchHit, SemanticSearchProvider,
    SemanticSearchRequest, SemanticSearchSnapshot,
};
use thesis_db::Database;
use thesis_search::vector::{Embedder, VectorError, VectorIndex};

use crate::embedding_job::SearchIndex;

pub(crate) struct LocalSemanticSearch {
    database: Database,
    search: SearchIndex,
}

impl LocalSemanticSearch {
    pub(crate) fn new(database: Database, search: SearchIndex) -> Self {
        Self { database, search }
    }
}

fn backend(error: impl std::fmt::Display) -> SemanticSearchError {
    SemanticSearchError::Backend(error.to_string())
}

impl SemanticSearchProvider for LocalSemanticSearch {
    fn is_configured(&self) -> bool {
        self.search.embedder.unavailable_reason().is_none() && self.search.index_loaded()
    }

    fn unavailable_reason(&self) -> Option<String> {
        self.search.embedder.unavailable_reason().or_else(|| {
            (!self.search.index_loaded())
                .then(|| "native article index is still loading".to_owned())
        })
    }

    fn search(&self, request: SemanticSearchRequest) -> SearchFuture<SemanticSearchSnapshot> {
        let database = self.database.clone();
        let search = self.search.clone();
        Box::pin(async move {
            let Ok(k) = usize::try_from(request.limit) else {
                return Ok(SemanticSearchSnapshot::default());
            };
            if k == 0 || request.query.trim().is_empty() {
                return Ok(SemanticSearchSnapshot::default());
            }
            if search.embedder.unavailable_reason().is_some() || !search.index_loaded() {
                return Err(SemanticSearchError::VectorStoreUnavailable);
            }
            let mut vectors = search
                .embedder
                .embed(std::slice::from_ref(&request.query))
                .await
                .map_err(|error| match error {
                    VectorError::Unavailable(_) => SemanticSearchError::VectorStoreUnavailable,
                    other => backend(other),
                })?;
            let Some(query) = vectors.pop() else {
                return Ok(SemanticSearchSnapshot::default());
            };
            let found = search
                .index
                .nearest(&query, k, request.category.as_deref())
                .await
                .map_err(backend)?;
            let ids: Vec<i64> = found.iter().map(|hit| hit.id).collect();
            let rows = database
                .load_discovery_articles_by_ids(&ids)
                .await
                .map_err(backend)?;
            let articles: BTreeMap<i64, SemanticArticle> = rows
                .into_iter()
                .filter_map(|row| {
                    Some((
                        row.id,
                        SemanticArticle {
                            id: row.id,
                            title: row.title,
                            source: row.source,
                            summary: row.summary,
                            image: row.image_url,
                            published: row.published_at.map(|time| time.to_rfc3339()),
                            category: row.category,
                            url: row.url?,
                        },
                    ))
                })
                .collect();
            let hits = found
                .into_iter()
                .map(|hit| SemanticSearchHit {
                    article_id: Some(hit.id),
                    distance: f64::from(1.0 - hit.score),
                    similarity_score: f64::from(hit.score),
                })
                .collect();
            Ok(SemanticSearchSnapshot { hits, articles })
        })
    }
}
