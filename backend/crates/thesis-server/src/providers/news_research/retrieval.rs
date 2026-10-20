use super::*;
use crate::embedding_job::{HybridSearchHit, SearchEntity, SearchIndex};
use chrono::NaiveDateTime;
use thesis_db::{ResearchDocumentRecord, SearchArticleRecord};
use thesis_search::bm25::Bm25Hit;
pub(super) async fn internal_search_matches(
    database: &Database,
    search: &SearchIndex,
    query: &str,
    limit: usize,
) -> Result<Vec<Value>, String> {
    let hits = search
        .hybrid_search_all(query, limit)
        .await
        .map_err(|error| error.to_string())?;
    let article_ids = hits
        .iter()
        .filter_map(|hit| match hit.entity {
            SearchEntity::Article(id) => Some(id),
            SearchEntity::ResearchDocument(_) => None,
        })
        .collect::<Vec<_>>();
    let document_ids = hits
        .iter()
        .filter_map(|hit| match hit.entity {
            SearchEntity::ResearchDocument(id) => Some(id),
            SearchEntity::Article(_) => None,
        })
        .collect::<Vec<_>>();
    let articles = database
        .load_news_articles_by_ids(&article_ids)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|article| (article.id, article))
        .collect::<HashMap<_, _>>();
    let documents = database
        .research_documents_by_ids(&document_ids)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|document| (document.id, document))
        .collect::<HashMap<_, _>>();
    Ok(hits
        .iter()
        .filter_map(|hit| match hit.entity {
            SearchEntity::Article(id) => articles.get(&id).map(|record| {
                let mut value = article_record_to_value(record);
                add_retrieval_metadata(&mut value, hit);
                value
            }),
            SearchEntity::ResearchDocument(id) => documents.get(&id).map(|record| {
                let mut value = research_document_to_value(record);
                add_retrieval_metadata(&mut value, hit);
                value
            }),
        })
        .collect())
}

fn add_retrieval_metadata(value: &mut Value, hit: &HybridSearchHit) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    object.insert(
        "retrieval_method".to_owned(),
        json!(if hit.vector_similarity.is_some() {
            "hybrid_search"
        } else {
            "bm25"
        }),
    );
    object.insert("hybrid_score".to_owned(), json!(hit.score));
    if let Some(similarity) = hit.vector_similarity {
        object.insert("semantic_score".to_owned(), json!(similarity));
        object.insert(
            "semantic_distance".to_owned(),
            json!(1.0 - f64::from(similarity)),
        );
    }
}

fn research_document_to_value(record: &ResearchDocumentRecord) -> Value {
    let summary = record
        .metadata
        .get("summary")
        .cloned()
        .unwrap_or_else(|| Value::String(take_chars(&record.content, ARTICLE_SUMMARY_CHARS)));
    let description = record
        .metadata
        .get("description")
        .cloned()
        .unwrap_or_else(|| Value::String(take_chars(&record.content, ARTICLE_SUMMARY_CHARS)));
    let published = record.published_at.as_ref().map(|date| date.to_rfc3339());
    let mut value = json!({
        "id": format!("research_document_{}", record.id),
        "research_document_id": record.id,
        "title": &record.title,
        "source": &record.source,
        "provider": "internal",
        "url": &record.url,
        "link": &record.url,
        "content": &record.content,
        "summary": summary,
        "description": description,
        "published": published,
        "published_at": published,
        "metadata": &record.metadata,
        "category": record.metadata.get("category").cloned().unwrap_or(Value::Null),
    });
    if let (Some(metadata), Some(object)) = (record.metadata.as_object(), value.as_object_mut()) {
        for (key, metadata_value) in metadata {
            if !object.contains_key(key) {
                object.insert(key.clone(), metadata_value.clone());
            }
        }
    }
    value
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RetrievalSummary {
    pub(super) semantic_count: usize,
    pub(super) keyword_count: usize,
    pub(super) recent_count: usize,
    pub(super) total: usize,
    pub(super) vector_enabled: bool,
}

pub(super) struct RetrievalResult {
    pub(super) articles: Vec<Value>,
    pub(super) summary: RetrievalSummary,
}

#[derive(Clone)]
pub(crate) struct NewsResearchProviderImpl {
    pub(super) database: Database,
    pub(super) clients: ProviderClients,
    pub(super) search: SearchIndex,
    pub(super) catalog: ResearchModelCatalog,
}

impl NewsResearchProviderImpl {
    pub(crate) fn new(database: Database, clients: ProviderClients, search: SearchIndex) -> Self {
        Self {
            database,
            clients,
            search,
            catalog: ResearchModelCatalog::from_environment(),
        }
    }

    pub(super) async fn retrieve(&self, query: &str) -> Result<RetrievalResult, NewsResearchError> {
        let (vector_enabled, hybrid_hits) = hybrid_retrieval(&self.search, query).await;
        let keyword_hits = self.search.bm25_search(query, KEYWORD_LIMIT as usize, None);
        let records_by_id =
            load_search_records(&self.database, &hybrid_hits, &keyword_hits).await?;
        let keyword_floor = 25_i64.max(KEYWORD_LIMIT / 2) as usize;
        let recent_records = if keyword_hits.len() < keyword_floor {
            self.database
                .list_recent_news_research_articles(RECENT_LIMIT)
                .await
                .map_err(|error| {
                    provider_failed(format!("recent article search failed: {error}"))
                })?
        } else {
            Vec::new()
        };
        let hybrid_articles = project_hybrid_articles(&hybrid_hits, &records_by_id);
        let keyword_articles = project_keyword_articles(&keyword_hits, &records_by_id);
        let recent_articles = project_recent_articles(&recent_records);
        let mut deduper = ArticleDeduper::new(MAX_RETRIEVED_ARTICLES);
        deduper.add_bucket(&hybrid_articles);
        deduper.add_bucket(&keyword_articles);
        if keyword_articles.len() < keyword_floor {
            deduper.add_bucket(&recent_articles);
        }
        let articles = deduper.finish();
        Ok(RetrievalResult {
            summary: RetrievalSummary {
                semantic_count: hybrid_articles.len(),
                keyword_count: keyword_articles.len(),
                recent_count: if keyword_articles.len() < keyword_floor {
                    recent_articles.len()
                } else {
                    0
                },
                total: articles.len(),
                vector_enabled,
            },
            articles,
        })
    }

    pub(super) fn resolve_model(
        &self,
        model_id: Option<&str>,
    ) -> Result<ResearchModelOption, NewsResearchError> {
        if self.catalog.models.is_empty() {
            return Err(provider_failed(
                "No research model is configured on the backend.",
            ));
        }
        let selected_id = match model_id {
            Some(id) => id,
            None => self.catalog.default.as_deref().ok_or_else(|| {
                provider_failed("No research model is configured on the backend.")
            })?,
        };
        self.catalog
            .models
            .iter()
            .find(|model| model.id == selected_id)
            .cloned()
            .ok_or_else(|| provider_failed("That research model is not configured on the backend."))
    }

    pub(super) fn chat_client(&self) -> Result<ChatCompletionClient, NewsResearchError> {
        self.clients
            .chat
            .clone()
            .ok_or(NewsResearchError::ProviderUnavailable)
    }
}

async fn hybrid_retrieval(search: &SearchIndex, query: &str) -> (bool, Vec<HybridSearchHit>) {
    let mut vector_enabled =
        search.embedder.unavailable_reason().is_none() && search.index_loaded();
    if query.trim().is_empty() {
        return (vector_enabled, Vec::new());
    }
    match search.hybrid_search(query, SEMANTIC_LIMIT, None).await {
        Ok(hits) => (vector_enabled, hits),
        Err(error) => {
            warn!(%error, "news research native vector retrieval failed; retaining lexical results");
            vector_enabled = false;
            let hits = search
                .bm25_search(query, SEMANTIC_LIMIT, None)
                .into_iter()
                .map(|hit| HybridSearchHit {
                    entity: SearchEntity::Article(hit.id),
                    score: hit.score,
                    vector_similarity: None,
                })
                .collect();
            (vector_enabled, hits)
        }
    }
}

async fn load_search_records(
    database: &Database,
    hybrid_hits: &[HybridSearchHit],
    keyword_hits: &[Bm25Hit],
) -> Result<HashMap<i64, SearchArticleRecord>, NewsResearchError> {
    let mut ids = Vec::with_capacity(hybrid_hits.len() + keyword_hits.len());
    let mut seen = HashSet::with_capacity(ids.capacity());
    for id in hybrid_hits
        .iter()
        .filter_map(|hit| match hit.entity {
            SearchEntity::Article(id) => Some(id),
            SearchEntity::ResearchDocument(_) => None,
        })
        .chain(keyword_hits.iter().map(|hit| hit.id))
    {
        if seen.insert(id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let records = database
        .load_news_articles_by_ids(&ids)
        .await
        .map_err(|error| provider_failed(format!("article lookup failed: {error}")))?;
    Ok(records
        .into_iter()
        .map(|record| (record.id, record))
        .collect())
}

fn project_hybrid_articles(
    hits: &[HybridSearchHit],
    records: &HashMap<i64, SearchArticleRecord>,
) -> Vec<Value> {
    hits.iter()
        .filter_map(|hit| {
            let SearchEntity::Article(id) = hit.entity else {
                return None;
            };
            let record = records.get(&id)?;
            let mut article = article_record_to_value(record);
            let object = article
                .as_object_mut()
                .expect("article projection is an object");
            object.insert(
                "retrieval_method".to_owned(),
                json!(if hit.vector_similarity.is_some() {
                    "hybrid_search"
                } else {
                    "bm25"
                }),
            );
            object.insert("hybrid_score".to_owned(), json!(hit.score));
            if let Some(similarity) = hit.vector_similarity {
                object.insert("semantic_score".to_owned(), json!(similarity));
                object.insert(
                    "semantic_distance".to_owned(),
                    json!(1.0 - f64::from(similarity)),
                );
            }
            let preview = record
                .summary
                .as_deref()
                .or(record.content.as_deref())
                .unwrap_or_default();
            object.insert("preview".to_owned(), json!(take_chars(preview, 200)));
            Some(article)
        })
        .collect()
}

fn project_keyword_articles(
    hits: &[Bm25Hit],
    records: &HashMap<i64, SearchArticleRecord>,
) -> Vec<Value> {
    hits.iter()
        .filter_map(|hit| records.get(&hit.id))
        .map(|record| {
            let mut article = article_record_to_value(record);
            article
                .as_object_mut()
                .expect("article projection is an object")
                .insert("retrieval_method".to_owned(), json!("bm25"));
            article
        })
        .collect()
}

fn project_recent_articles(records: &[SearchArticleRecord]) -> Vec<Value> {
    records
        .iter()
        .map(|record| {
            let mut article = article_record_to_value(record);
            article
                .as_object_mut()
                .expect("article projection is an object")
                .insert(
                    "retrieval_method".to_owned(),
                    Value::String("recent_postgres".to_owned()),
                );
            article
        })
        .collect()
}
#[derive(Clone)]
pub(super) struct ArticleDeduper {
    max_total: usize,
    articles: Vec<Value>,
    seen_ids: HashSet<String>,
    seen_urls: HashSet<String>,
}

impl ArticleDeduper {
    pub(super) fn new(max_total: usize) -> Self {
        Self {
            max_total,
            articles: Vec::new(),
            seen_ids: HashSet::new(),
            seen_urls: HashSet::new(),
        }
    }

    pub(super) fn add_bucket(&mut self, bucket: &[Value]) {
        for article in bucket {
            if self.articles.len() >= self.max_total {
                return;
            }
            self.add_article(article);
        }
    }

    fn add_article(&mut self, article: &Value) {
        let Some(source) = article.as_object() else {
            return;
        };
        if source.is_empty() || self.articles.len() >= self.max_total {
            return;
        }
        let mut payload = source.clone();
        payload
            .entry("title".to_owned())
            .or_insert_with(|| Value::String("Untitled article".to_owned()));
        let summary = payload.get("summary").cloned().unwrap_or(Value::Null);
        payload.entry("description".to_owned()).or_insert(summary);
        payload
            .entry("category".to_owned())
            .or_insert_with(|| Value::String("general".to_owned()));

        let article_id = truthy_value(payload.get("id"))
            .or_else(|| truthy_value(payload.get("article_id")))
            .map(value_to_string);
        let url = truthy_string(payload.get("url"))
            .or_else(|| truthy_string(payload.get("link")))
            .map(|url| url.trim_end_matches('/').to_owned());
        if article_id
            .as_ref()
            .is_some_and(|id| self.seen_ids.contains(id))
            || url.as_ref().is_some_and(|url| self.seen_urls.contains(url))
        {
            return;
        }
        if let Some(id) = article_id {
            self.seen_ids.insert(id);
        }
        if let Some(url) = url {
            self.seen_urls.insert(url);
        }
        self.articles.push(Value::Object(payload));
    }

    pub(super) fn finish(self) -> Vec<Value> {
        self.articles
    }
}

pub(super) fn article_record_to_value(record: &SearchArticleRecord) -> Value {
    let published = naive_datetime_to_value(Some(record.published_at));
    let image = optional_string_value(record.image_url.as_deref());
    let summary = optional_string_value(record.summary.as_deref());
    let content = optional_string_value(record.content.as_deref());
    let description = record
        .summary
        .as_deref()
        .or(record.content.as_deref())
        .map(|value| Value::String(value.to_owned()))
        .unwrap_or(Value::Null);
    let category = record
        .category
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("general");
    let title = if record.title.is_empty() {
        "Untitled article"
    } else {
        &record.title
    };
    let source = if record.source.is_empty() {
        "Unknown"
    } else {
        &record.source
    };
    json!({
        "id": record.id,
        "title": title,
        "source": source,
        "provider": "internal",
        "source_id": record.source_id,
        "country": record.country,
        "credibility": record.credibility,
        "bias": record.bias,
        "summary": summary,
        "content": content,
        "description": description,
        "image": image,
        "image_url": image,
        "published": published,
        "published_at": published,
        "category": category,
        "url": record.url,
        "link": record.url,
        "author": record.author,
        "authors": record.authors,
        "tags": record.tags,
        "original_language": record.original_language,
        "translated": record.translated,
        "embedding_generated": record.embedding_generated,
        "created_at": naive_datetime_to_value(record.created_at),
        "updated_at": naive_datetime_to_value(record.updated_at),
        "source_country": record.country,
        "mentioned_countries": record.mentioned_countries,
    })
}

fn naive_datetime_to_value(value: Option<NaiveDateTime>) -> Value {
    value
        .map(|date| Value::String(date.format("%Y-%m-%dT%H:%M:%S%.f").to_string()))
        .unwrap_or(Value::Null)
}

fn optional_string_value(value: Option<&str>) -> Value {
    value
        .map(|value| Value::String(value.to_owned()))
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use serde_json::{json, Value};
    use thesis_db::{ResearchDocumentRecord, SearchArticleRecord};

    use super::{article_record_to_value, research_document_to_value};

    #[test]
    fn article_projection_uses_persisted_native_article_fields() {
        let published_at = NaiveDate::from_ymd_opt(2026, 10, 16)
            .expect("valid date")
            .and_hms_opt(0, 0, 0)
            .expect("valid time");
        let article = SearchArticleRecord {
            id: 7,
            title: "Native search".to_owned(),
            source: "Example News".to_owned(),
            source_id: Some("example-news".to_owned()),
            country: None,
            credibility: None,
            bias: None,
            summary: Some("Persisted summary".to_owned()),
            content: None,
            image_url: None,
            published_at,
            category: Some("technology".to_owned()),
            url: "https://example.test/native-search".to_owned(),
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
            original_language: None,
            translated: None,
            chroma_id: Some("obsolete-vector-id".to_owned()),
            embedding_generated: Some(true),
            created_at: None,
            updated_at: None,
        };

        let projected = article_record_to_value(&article);
        assert_eq!(projected["id"], 7);
        assert_eq!(projected["summary"], "Persisted summary");
        assert!(projected.get("chroma_id").is_none());
    }
    #[test]
    fn research_document_projection_preserves_citations_and_unknown_dates() {
        let document = ResearchDocumentRecord {
            id: 11,
            url: "https://example.test/reference".to_owned(),
            title: "Reference record".to_owned(),
            content: "A source excerpt with useful detail.".to_owned(),
            source: Some("Example Archive".to_owned()),
            published_at: None,
            metadata: json!({
                "citation": "archive-record-11",
                "summary": "Stored source summary"
            }),
            model: "all-MiniLM-L6-v2".to_owned(),
            vector: vec![1.0, 0.0],
        };

        let projected = research_document_to_value(&document);
        assert_eq!(projected["id"], "research_document_11");
        assert_eq!(projected["published"], Value::Null);
        assert_eq!(projected["published_at"], Value::Null);
        assert_eq!(projected["citation"], "archive-record-11");
        assert_eq!(projected["metadata"]["citation"], "archive-record-11");
        assert_eq!(projected["summary"], "Stored source summary");
    }
}
