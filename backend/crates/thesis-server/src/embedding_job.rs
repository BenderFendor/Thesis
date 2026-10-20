//! Embedding worker (plan 03 section 3): keep an embedding for every article and the in-memory
//! search index in step with the database. Postgres is the source of truth.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{NaiveDateTime, Utc};
use serde_json::{json, Value};
use thesis_db::{
    Database, EmbeddingBacklogRow, ResearchDocumentRecord, SearchArticleRecord, SearchIndexArticle,
    SearchIndexArticleWithRevision,
};
use thesis_search::bm25::{Bm25Document, Bm25Hit, Bm25Index};
use thesis_search::hybrid::{reciprocal_rank_fusion, FusedHit};
use thesis_search::vector::{Embedder, FlatIndex, VectorError, VectorIndex, VectorItem};

use crate::embedder::{LocalEmbedder, DIMENSION, MODEL_NAME};
use crate::jobs::{JobError, JobReport, JobSpec};

pub(crate) const EMBEDDING_JOB: JobSpec = JobSpec {
    name: "embedding_worker",
    // Start at once: the first run loads stored vectors into the index, which related-article
    // lookups need.
    start_delay: Duration::from_secs(1),
    every: Duration::from_secs(20),
    timeout: Duration::from_secs(900),
    backoff_initial: Duration::from_secs(30),
    backoff_max: Duration::from_secs(600),
};

/// Articles embedded per run, and per model call within it.
const RUN_LIMIT: i64 = 1_000;
const CALL_SIZE: usize = 256;
/// Longest text sent to the model. The model reads about 256 tokens, so more is wasted.
const MAX_TEXT_CHARS: usize = 600;
const LOAD_PAGE: i64 = 5_000;
const RECONCILE_PAGE: usize = 500;
const REVISION_OVERLAP_MINUTES: i64 = 5;

/// The embedder and the indexes it feeds, shared by the worker and search routes.
#[derive(Clone)]
pub(crate) struct SearchIndex {
    pub(crate) embedder: LocalEmbedder,
    pub(crate) index: Arc<FlatIndex>,
    pub(crate) bm25: Arc<Bm25Index>,
    pub(crate) documents_index: Arc<FlatIndex>,
    documents_bm25: Arc<Bm25Index>,
    loaded: Arc<AtomicBool>,
    bm25_loaded: Arc<AtomicBool>,
    documents_loaded: Arc<AtomicBool>,
    revision_cursor: Arc<Mutex<RevisionCursor>>,
    reconcile_after_id: Arc<AtomicI64>,
    article_scan_after_id: Arc<AtomicI64>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum SearchEntity {
    Article(i64),
    ResearchDocument(i64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HybridSearchHit {
    pub(crate) entity: SearchEntity,
    pub(crate) score: f64,
    pub(crate) vector_similarity: Option<f32>,
}

#[derive(Clone, Copy)]
struct RevisionCursor {
    updated_after: NaiveDateTime,
    after_id: i64,
}

impl SearchIndex {
    pub(crate) fn new(embedder: LocalEmbedder) -> Self {
        Self {
            embedder,
            index: Arc::new(FlatIndex::new(DIMENSION)),
            bm25: Arc::new(Bm25Index::new()),
            documents_index: Arc::new(FlatIndex::new(DIMENSION)),
            documents_bm25: Arc::new(Bm25Index::new()),
            loaded: Arc::new(AtomicBool::new(false)),
            bm25_loaded: Arc::new(AtomicBool::new(false)),
            documents_loaded: Arc::new(AtomicBool::new(false)),
            revision_cursor: Arc::new(Mutex::new(RevisionCursor {
                updated_after: NaiveDateTime::MIN,
                after_id: 0,
            })),
            reconcile_after_id: Arc::new(AtomicI64::new(0)),
            article_scan_after_id: Arc::new(AtomicI64::new(0)),
        }
    }

    /// Whether the stored vectors are in the index. Lookups by stored vector (related articles)
    /// need only this; searching by text also needs the model.
    pub(crate) fn index_loaded(&self) -> bool {
        self.loaded.load(Ordering::Acquire)
    }
    /// Read-only diagnostics for the runtime status endpoint.
    pub(crate) async fn diagnostic_snapshot(&self) -> Value {
        let model_unavailable_reason = self.embedder.unavailable_reason();
        let article_loaded = self.index_loaded();
        let document_loaded = self.documents_loaded.load(Ordering::Acquire);
        let (article_vector_count, article_vector_error) = match self.index.count().await {
            Ok(count) => (Some(count), None),
            Err(error) => (None, Some(error.to_string())),
        };
        let (document_vector_count, document_vector_error) =
            match self.documents_index.count().await {
                Ok(count) => (Some(count), None),
                Err(error) => (None, Some(error.to_string())),
            };
        let indexes_loaded = article_loaded && document_loaded;
        let count_failed = article_vector_error.is_some() || document_vector_error.is_some();
        let available = model_unavailable_reason.is_none() && indexes_loaded && !count_failed;
        let healthy = if model_unavailable_reason.is_none() && indexes_loaded {
            Some(!count_failed)
        } else {
            None
        };
        let unavailable_reason = model_unavailable_reason
            .clone()
            .or_else(|| {
                (!indexes_loaded).then(|| "native vector indexes are still loading".to_owned())
            })
            .or_else(|| article_vector_error.clone())
            .or_else(|| document_vector_error.clone());
        json!({
            "available": available,
            "healthy": healthy,
            "unavailable_reason": unavailable_reason,
            "model": {
                "name": MODEL_NAME,
                "dimension": DIMENSION,
                "status": if model_unavailable_reason.is_none() {
                    "available"
                } else if model_unavailable_reason.as_deref()
                    == Some("the embedding model is still loading")
                {
                    "loading"
                } else {
                    "unavailable"
                },
                "unavailable_reason": model_unavailable_reason,
            },
            "article_vectors": {
                "loaded": article_loaded,
                "count": article_vector_count,
                "error": article_vector_error,
            },
            "research_document_vectors": {
                "loaded": document_loaded,
                "count": document_vector_count,
                "error": document_vector_error,
            },
            "article_lexical": {
                "loaded": self.bm25_loaded.load(Ordering::Acquire),
                "count": self.bm25.count(),
            },
            "research_document_lexical": {
                "loaded": document_loaded,
                "count": self.documents_bm25.count(),
            },
        })
    }

    /// Search the prebuilt article lexical corpus.
    pub(crate) fn bm25_search(
        &self,
        query: &str,
        limit: usize,
        category: Option<&str>,
    ) -> Vec<Bm25Hit> {
        if !self.bm25_loaded.load(Ordering::Acquire) {
            return Vec::new();
        }
        self.bm25.search(query, limit, category)
    }

    /// Fuse lexical and native vector rankings over articles.
    pub(crate) async fn hybrid_search(
        &self,
        query: &str,
        limit: usize,
        category: Option<&str>,
    ) -> Result<Vec<HybridSearchHit>, VectorError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let lexical_hits = self.bm25_search(query, limit, category);
        let vector_hits = self.article_vector_hits(query, limit, category).await?;
        let lexical_ids = lexical_hits.iter().map(|hit| hit.id).collect::<Vec<_>>();
        let vector_ids = vector_hits.iter().map(|hit| hit.id).collect::<Vec<_>>();
        let fused = reciprocal_rank_fusion(&[&lexical_ids, &vector_ids], limit);
        Ok(fused
            .into_iter()
            .map(|FusedHit { id, score }| HybridSearchHit {
                entity: SearchEntity::Article(id),
                score,
                vector_similarity: vector_hits
                    .iter()
                    .find(|hit| hit.id == id)
                    .map(|hit| hit.score),
            })
            .collect())
    }

    /// Fuse article/document lexical and native vector rankings in their separate ID namespaces.
    pub(crate) async fn hybrid_search_all(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HybridSearchHit>, VectorError> {
        if limit == 0 || query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let article_lexical = self.bm25_search(query, limit, None);
        let document_lexical = if self.documents_loaded.load(Ordering::Acquire) {
            self.documents_bm25.search(query, limit, None)
        } else {
            Vec::new()
        };
        let query_vector = if self.index_loaded() || self.documents_loaded.load(Ordering::Acquire) {
            self.query_vector(query).await?
        } else {
            None
        };
        let article_vectors = if self.index_loaded() {
            match query_vector.as_deref() {
                Some(vector) => self.index.nearest(vector, limit, None).await?,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let document_vectors = if self.documents_loaded.load(Ordering::Acquire) {
            match query_vector.as_deref() {
                Some(vector) => self.documents_index.nearest(vector, limit, None).await?,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let article_lexical_ids = article_lexical.iter().map(|hit| hit.id).collect::<Vec<_>>();
        let document_lexical_ids = document_lexical
            .iter()
            .map(|hit| -hit.id)
            .collect::<Vec<_>>();
        let article_vector_ids = article_vectors.iter().map(|hit| hit.id).collect::<Vec<_>>();
        let document_vector_ids = document_vectors
            .iter()
            .map(|hit| -hit.id)
            .collect::<Vec<_>>();
        let fused = reciprocal_rank_fusion(
            &[
                &article_lexical_ids,
                &document_lexical_ids,
                &article_vector_ids,
                &document_vector_ids,
            ],
            limit,
        );
        Ok(fused
            .into_iter()
            .filter_map(|FusedHit { id, score }| {
                let (entity, vector_similarity) = if id > 0 {
                    (
                        SearchEntity::Article(id),
                        article_vectors
                            .iter()
                            .find(|hit| hit.id == id)
                            .map(|hit| hit.score),
                    )
                } else {
                    let document_id = id.checked_neg()?;
                    (
                        SearchEntity::ResearchDocument(document_id),
                        document_vectors
                            .iter()
                            .find(|hit| hit.id == document_id)
                            .map(|hit| hit.score),
                    )
                };
                Some(HybridSearchHit {
                    entity,
                    score,
                    vector_similarity,
                })
            })
            .collect())
    }

    /// Persisted RAG documents enter the lexical and vector namespaces only after the DB write.
    pub(crate) async fn index_research_documents(
        &self,
        documents: &[ResearchDocumentRecord],
    ) -> Result<(), VectorError> {
        let lexical = documents.iter().map(|document| {
            let mut text = String::with_capacity(document.title.len() + document.content.len() + 1);
            text.push_str(&document.title);
            text.push(' ');
            text.push_str(&document.content);
            Bm25Document {
                id: document.id,
                text,
                category: None,
            }
        });
        self.documents_bm25.upsert(lexical);
        let mut stale_ids = Vec::new();
        let vectors = documents
            .iter()
            .filter_map(|document| {
                if document.model == MODEL_NAME {
                    Some(VectorItem {
                        id: document.id,
                        vector: document.vector.clone(),
                        category: None,
                    })
                } else {
                    stale_ids.push(document.id);
                    None
                }
            })
            .collect::<Vec<_>>();
        if !stale_ids.is_empty() {
            self.documents_index.delete(&stale_ids).await?;
        }
        if !vectors.is_empty() {
            self.documents_index.upsert(vectors).await?;
        }
        self.documents_loaded.store(true, Ordering::Release);
        Ok(())
    }

    async fn article_vector_hits(
        &self,
        query: &str,
        limit: usize,
        category: Option<&str>,
    ) -> Result<Vec<thesis_search::vector::Hit>, VectorError> {
        if !self.index_loaded() || query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let Some(query_vector) = self.query_vector(query).await? else {
            return Ok(Vec::new());
        };
        self.index.nearest(&query_vector, limit, category).await
    }

    async fn query_vector(&self, query: &str) -> Result<Option<Vec<f32>>, VectorError> {
        let texts = [query.to_owned()];
        match self.embedder.embed(&texts).await {
            Ok(mut vectors) if vectors.len() == 1 => Ok(vectors.pop()),
            Ok(_) => Err(VectorError::Backend(
                "embedder returned an invalid result count".to_owned(),
            )),
            Err(VectorError::Unavailable(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// Build one article's lexical representation.
fn bm25_document(row: SearchIndexArticle) -> Bm25Document {
    let summary = row.summary.as_deref().unwrap_or_default().trim();
    let mut text = String::with_capacity(row.title.len() + summary.len() + 1);
    text.push_str(row.title.trim());
    if !summary.is_empty() {
        text.push(' ');
        text.push_str(summary);
    }
    Bm25Document {
        id: row.id,
        text,
        category: row.category,
    }
}

fn revision_document(row: SearchIndexArticleWithRevision) -> Bm25Document {
    bm25_document(SearchIndexArticle {
        id: row.id,
        title: row.title,
        summary: row.summary,
        category: row.category,
    })
}
/// Select revisions beyond the stored cursor, even when multiple rows share a timestamp.
fn revision_needs_vector_refresh(
    cursor: RevisionCursor,
    row: &SearchIndexArticleWithRevision,
) -> bool {
    (row.updated_at, row.id) > (cursor.updated_after, cursor.after_id)
}

/// Replace one reconciled lexical page and return ids that no longer exist in Postgres.
fn reconcile_bm25_page(
    index: &Bm25Index,
    ids: &[i64],
    documents: impl IntoIterator<Item = Bm25Document>,
) -> Vec<i64> {
    let documents = documents.into_iter().collect::<Vec<_>>();
    let current_ids = documents
        .iter()
        .map(|document| document.id)
        .collect::<HashSet<_>>();
    let removed = ids
        .iter()
        .copied()
        .filter(|id| !current_ids.contains(id))
        .collect::<Vec<_>>();
    index.upsert(documents);
    index.delete(&removed);
    removed
}

async fn refresh_revision_vectors(
    database: &Database,
    search: &SearchIndex,
    updates: &[(i64, Option<String>)],
) -> Result<(), JobError> {
    if updates.is_empty() {
        return Ok(());
    }
    let ids = updates.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    search.index.delete(&ids).await.map_err(|error| JobError {
        message: error.to_string(),
        retryable: false,
    })?;
    let article_ids = updates
        .iter()
        .filter_map(|(id, _)| i32::try_from(*id).ok())
        .collect::<Vec<_>>();
    let category_by_id = updates
        .iter()
        .filter_map(|(id, category)| {
            i32::try_from(*id)
                .ok()
                .map(|article_id| (article_id, category.clone()))
        })
        .collect::<HashMap<_, _>>();
    let vectors = database
        .embeddings_by_ids(MODEL_NAME, &article_ids)
        .await
        .map_err(retryable)?;
    let items = vectors
        .into_iter()
        .map(|(id, vector)| VectorItem {
            id: i64::from(id),
            vector,
            category: category_by_id.get(&id).cloned().flatten(),
        })
        .collect::<Vec<_>>();
    if !items.is_empty() {
        search.index.upsert(items).await.map_err(|error| JobError {
            message: error.to_string(),
            retryable: false,
        })?;
    }
    Ok(())
}

fn record_document(row: SearchArticleRecord) -> Bm25Document {
    let summary = row.summary.as_deref().unwrap_or_default().trim();
    let mut text = String::with_capacity(row.title.len() + summary.len() + 1);
    text.push_str(row.title.trim());
    if !summary.is_empty() {
        text.push(' ');
        text.push_str(summary);
    }
    Bm25Document {
        id: row.id,
        text,
        category: row.category,
    }
}

/// Title plus summary, cut to what the model can use.
fn embedding_text(row: &EmbeddingBacklogRow) -> String {
    let summary = row.summary.as_deref().unwrap_or_default().trim();
    let text = if summary.is_empty() {
        row.title.trim().to_owned()
    } else {
        format!("{}. {summary}", row.title.trim())
    };
    text.chars().take(MAX_TEXT_CHARS).collect()
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

/// Load every stored vector of this model into the index, once per process.
async fn load_index(database: &Database, search: &SearchIndex) -> Result<usize, JobError> {
    let (mut after, mut loaded) = (0, 0);
    loop {
        let page = database
            .load_embeddings(MODEL_NAME, after, LOAD_PAGE)
            .await
            .map_err(retryable)?;
        let Some(last) = page.last().map(|row| row.article_id) else {
            break;
        };
        after = last;
        loaded += page.len();
        let items = page
            .into_iter()
            .map(|row| VectorItem {
                id: i64::from(row.article_id),
                vector: row.vector,
                category: row.category,
            })
            .collect();
        search.index.upsert(items).await.map_err(|error| JobError {
            message: error.to_string(),
            retryable: false,
        })?;
    }
    Ok(loaded)
}
/// Build the lexical corpus from persisted articles and documents once per process.
async fn load_bm25_index(database: &Database, search: &SearchIndex) -> Result<usize, JobError> {
    let watermark = Utc::now().naive_utc();
    *search
        .revision_cursor
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = RevisionCursor {
        updated_after: watermark,
        after_id: 0,
    };
    let (mut after, mut article_count) = (0_i64, 0);
    loop {
        let page = database
            .search_index_page(after, LOAD_PAGE)
            .await
            .map_err(retryable)?;
        let Some(last) = page.last().map(|row| row.id) else {
            break;
        };
        after = last;
        article_count += page.len();
        search.bm25.upsert(page.into_iter().map(bm25_document));
    }

    let (mut document_after, mut documents) = (0_i64, Vec::new());
    loop {
        let page = database
            .load_research_documents(document_after, LOAD_PAGE)
            .await
            .map_err(retryable)?;
        let Some(last) = page.last().map(|document| document.id) else {
            break;
        };
        document_after = last;
        documents.extend(page);
    }
    let document_count = documents.len();
    search
        .index_research_documents(&documents)
        .await
        .map_err(|error| JobError {
            message: error.to_string(),
            retryable: false,
        })?;
    search.bm25_loaded.store(true, Ordering::Release);
    Ok(article_count + document_count)
}

/// Replay revisions with a bounded time overlap to catch edits and recently committed rows.
async fn refresh_bm25_index(database: &Database, search: &SearchIndex) -> Result<usize, JobError> {
    let initial = *search
        .revision_cursor
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let overlap = initial
        .updated_after
        .checked_sub_signed(chrono::Duration::minutes(REVISION_OVERLAP_MINUTES))
        .unwrap_or(NaiveDateTime::MIN);
    let mut cursor = RevisionCursor {
        updated_after: overlap,
        after_id: 0,
    };
    let mut refreshed = 0;
    loop {
        let page = database
            .search_index_changes_page(cursor.updated_after, cursor.after_id, LOAD_PAGE)
            .await
            .map_err(retryable)?;
        let Some(last) = page.last().map(|row| RevisionCursor {
            updated_after: row.updated_at,
            after_id: row.id,
        }) else {
            break;
        };
        let vector_updates = page
            .iter()
            .filter(|row| revision_needs_vector_refresh(initial, row))
            .map(|row| (row.id, row.category.clone()))
            .collect::<Vec<_>>();
        refreshed += page.len();
        search.bm25.upsert(page.into_iter().map(revision_document));
        refresh_revision_vectors(database, search, &vector_updates).await?;
        cursor = last;
    }
    let mut stored = search
        .revision_cursor
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if (cursor.updated_after, cursor.after_id) > (stored.updated_after, stored.after_id) {
        *stored = cursor;
    }
    Ok(refreshed)
}

/// Scan one bounded live-article page so late commits and newly assigned ids are eventually seen.
async fn refresh_article_scan_page(
    database: &Database,
    search: &SearchIndex,
) -> Result<usize, JobError> {
    let after = search.article_scan_after_id.load(Ordering::Acquire);
    let page = database
        .search_index_page(after, RECONCILE_PAGE as i64)
        .await
        .map_err(retryable)?;
    let Some(last) = page.last().map(|row| row.id) else {
        search.article_scan_after_id.store(0, Ordering::Release);
        return Ok(0);
    };
    let count = page.len();
    search.bm25.upsert(page.into_iter().map(bm25_document));
    search.article_scan_after_id.store(last, Ordering::Release);
    Ok(count)
}

/// Reconcile a bounded slice of existing ids to remove deleted rows and repair missed revisions.
async fn reconcile_existing_articles(
    database: &Database,
    search: &SearchIndex,
) -> Result<usize, JobError> {
    let after = search.reconcile_after_id.load(Ordering::Acquire);
    let ids = search.bm25.ids_page(after, RECONCILE_PAGE);
    let Some(last) = ids.last().copied() else {
        search.reconcile_after_id.store(0, Ordering::Release);
        return Ok(0);
    };
    let records = database
        .load_news_articles_by_ids(&ids)
        .await
        .map_err(retryable)?;
    let removed = reconcile_bm25_page(&search.bm25, &ids, records.into_iter().map(record_document));
    if !removed.is_empty() {
        search
            .index
            .delete(&removed)
            .await
            .map_err(|error| JobError {
                message: error.to_string(),
                retryable: false,
            })?;
    }
    search.reconcile_after_id.store(last, Ordering::Release);
    Ok(ids.len())
}

pub(crate) async fn embedding_run(
    database: Database,
    search: SearchIndex,
) -> Result<JobReport, JobError> {
    // Build lexical state from Postgres independently of model availability.
    let mut report = json!({});
    if !search.bm25_loaded.load(Ordering::Acquire) {
        let loaded = load_bm25_index(&database, &search).await?;
        report["bm25_index_loaded"] = json!(loaded);
    } else {
        let added = refresh_bm25_index(&database, &search).await?;
        if added > 0 {
            report["bm25_index_added"] = json!(added);
        }
    }
    // Repair late commits and deleted ids independently from vector-model availability.
    let scanned = refresh_article_scan_page(&database, &search).await?;
    if scanned > 0 {
        report["bm25_scan_page"] = json!(scanned);
    }
    let reconciled = reconcile_existing_articles(&database, &search).await?;
    if reconciled > 0 {
        report["bm25_reconciled"] = json!(reconciled);
    }
    // Loading stored vectors needs no model, so related-article lookups work while it loads.
    if !search.index_loaded() {
        let loaded = load_index(&database, &search).await?;
        search.loaded.store(true, Ordering::Release);
        report["index_loaded"] = json!(loaded);
    }
    if let Some(reason) = search.embedder.unavailable_reason() {
        if search.bm25.count() == 0 {
            return Ok(JobReport::skipped(reason));
        }
        report["embedding_unavailable"] = json!(reason);
        return Ok(JobReport::success(report));
    }
    let backlog = database
        .articles_needing_embedding(MODEL_NAME, RUN_LIMIT)
        .await
        .map_err(retryable)?;
    let mut embedded = 0;
    for chunk in backlog.chunks(CALL_SIZE) {
        let revised_ids = chunk
            .iter()
            .map(|row| i64::from(row.id))
            .collect::<Vec<_>>();
        search
            .index
            .delete(&revised_ids)
            .await
            .map_err(|error| JobError {
                message: error.to_string(),
                retryable: false,
            })?;
        let texts: Vec<String> = chunk.iter().map(embedding_text).collect();
        let vectors = search
            .embedder
            .embed(&texts)
            .await
            .map_err(|error| JobError {
                message: error.to_string(),
                retryable: true,
            })?;
        if vectors.len() != chunk.len() {
            return Err(JobError {
                message: "embedder returned an incomplete batch".to_owned(),
                retryable: true,
            });
        }
        let rows: Vec<(i32, Vec<f32>, i64)> = chunk
            .iter()
            .zip(vectors)
            .map(|(row, vector)| (row.id, vector, row.text_revision))
            .collect();
        let stored_ids = database
            .store_embeddings(MODEL_NAME, &rows)
            .await
            .map_err(retryable)?;
        embedded += stored_ids.len();
        let stored_ids = stored_ids.into_iter().collect::<HashSet<_>>();
        let items = chunk
            .iter()
            .zip(rows)
            .filter_map(|(row, (id, vector, _))| {
                stored_ids.contains(&id).then_some(VectorItem {
                    id: i64::from(id),
                    vector,
                    category: row.category.clone(),
                })
            })
            .collect();
        search.index.upsert(items).await.map_err(|error| JobError {
            message: error.to_string(),
            retryable: false,
        })?;
    }
    if embedded == 0 && report.as_object().is_some_and(|object| object.is_empty()) {
        return Ok(JobReport::skipped("every article has an embedding"));
    }
    report["embedded"] = json!(embedded);
    report["index_size"] = json!(search.index.count().await.map_err(|error| JobError {
        message: error.to_string(),
        retryable: false,
    })?);
    Ok(JobReport::success(report))
}

#[cfg(test)]
mod tests {
    use thesis_db::EmbeddingBacklogRow;

    use super::{embedding_text, MAX_TEXT_CHARS};

    #[test]
    fn text_is_title_then_summary_cut_to_the_model_limit() {
        let row = |summary: Option<&str>| EmbeddingBacklogRow {
            id: 1,
            title: " Headline ".to_owned(),
            summary: summary.map(str::to_owned),
            category: None,
            text_revision: 0,
        };
        assert_eq!(embedding_text(&row(None)), "Headline");
        assert_eq!(embedding_text(&row(Some("  "))), "Headline");
        assert_eq!(
            embedding_text(&row(Some("Body text"))),
            "Headline. Body text"
        );
        let long = "x".repeat(2000);
        assert_eq!(
            embedding_text(&row(Some(&long))).chars().count(),
            MAX_TEXT_CHARS
        );
    }

    #[test]
    fn revision_cursor_uses_id_to_break_equal_timestamp_boundaries() {
        use chrono::NaiveDate;
        use thesis_db::SearchIndexArticleWithRevision;

        let timestamp = NaiveDate::from_ymd_opt(2026, 10, 1)
            .expect("date")
            .and_hms_opt(12, 0, 0)
            .expect("time");
        let cursor = super::RevisionCursor {
            updated_after: timestamp,
            after_id: 5,
        };
        let row = |id, updated_at| SearchIndexArticleWithRevision {
            id,
            title: "Headline".to_owned(),
            summary: None,
            category: None,
            updated_at,
        };

        assert!(!super::revision_needs_vector_refresh(
            cursor,
            &row(4, timestamp)
        ));
        assert!(!super::revision_needs_vector_refresh(
            cursor,
            &row(5, timestamp)
        ));
        assert!(super::revision_needs_vector_refresh(
            cursor,
            &row(6, timestamp)
        ));
        assert!(super::revision_needs_vector_refresh(
            cursor,
            &row(1, timestamp + chrono::Duration::seconds(1))
        ));
    }

    #[test]
    fn lexical_reconciliation_replaces_corrections_and_removes_deleted_ids() {
        use thesis_search::bm25::{Bm25Document, Bm25Index};

        let index = Bm25Index::new();
        let document = |id, text: &str| Bm25Document {
            id,
            text: text.to_owned(),
            category: None,
        };
        index.upsert([
            document(1, "obsolete correction text"),
            document(2, "deleted article text"),
            document(3, "retained article text"),
        ]);

        let removed = super::reconcile_bm25_page(
            &index,
            &[1, 2, 3],
            [
                document(1, "corrected article text"),
                document(3, "retained article text"),
            ],
        );
        assert_eq!(removed, [2]);
        assert!(index.search("obsolete", 5, None).is_empty());
        assert!(index.search("deleted", 5, None).is_empty());
        assert_eq!(index.search("corrected", 5, None)[0].id, 1);
        assert_eq!(index.search("retained", 5, None)[0].id, 3);
        assert_eq!(index.count(), 2);
    }
    #[tokio::test]
    async fn lexical_hybrid_search_survives_unavailable_native_embeddings() {
        use thesis_search::bm25::Bm25Document;

        let search = super::SearchIndex::new(crate::embedder::LocalEmbedder::unavailable(
            "test model unavailable",
        ));
        search.bm25.upsert([Bm25Document {
            id: 18,
            text: "corrected article headline".to_owned(),
            category: None,
        }]);
        search
            .bm25_loaded
            .store(true, std::sync::atomic::Ordering::Release);
        search
            .loaded
            .store(true, std::sync::atomic::Ordering::Release);

        let hits = search
            .hybrid_search("corrected headline", 5, None)
            .await
            .expect("the unavailable model leaves lexical retrieval usable");
        assert_eq!(
            hits.iter().map(|hit| hit.entity).collect::<Vec<_>>(),
            [super::SearchEntity::Article(18)]
        );
        assert_eq!(hits[0].vector_similarity, None);

        let diagnostics = search.diagnostic_snapshot().await;
        assert_eq!(diagnostics["available"], false);
        assert!(diagnostics["healthy"].is_null());
        assert_eq!(diagnostics["article_lexical"]["count"], 1);
        assert_eq!(diagnostics["article_vectors"]["count"], 0);
    }
}
