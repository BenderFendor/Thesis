//! Writes the refreshed article cache to Postgres and gives cached articles their row ids.

use std::collections::HashMap;

use serde_json::{json, Value};
use thesis_api::cache_stream::{CacheSnapshot, CacheStreamState};
use thesis_db::{
    sqlx, ArticleUpsert, BylineObservationWrite, Database, NewsArticleRecord, RecentNewsRequest,
};
use thesis_reporters::observation::{observe_rss_bylines, outlet_scope};
use thesis_reporters::BYLINE_PARSER_VERSION;

use crate::ingest::parse_published;

const BATCH_SIZE: usize = 500;
/// Plan 01: articles loaded into the cache at start (`STARTUP_CACHE_ARTICLE_LIMIT`).
const STARTUP_CACHE_ARTICLES: usize = 10_000;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PersistCounts {
    pub(crate) persisted: usize,
    /// Byline observations written for the stored articles.
    pub(crate) observations: usize,
    /// Articles whose feed gave no parseable publication time. They stay in the cache but are not
    /// stored, because a stored date would have to be invented.
    pub(crate) skipped_undated: usize,
}

fn text(article: &Value, key: &str) -> Option<String> {
    article
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn text_list(article: &Value, key: &str) -> Vec<String> {
    article
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn to_upsert(article: &Value) -> Option<ArticleUpsert> {
    let published = parse_published(&text(article, "published")?)?;
    Some(ArticleUpsert {
        url: text(article, "link")?,
        title: text(article, "title")?,
        source: text(article, "source")?,
        country: text(article, "country"),
        summary: text(article, "description"),
        image_url: text(article, "image"),
        published_at: published.naive_utc(),
        category: text(article, "category"),
        author: text(article, "author"),
        authors: text_list(article, "authors"),
        author_urls: text_list(article, "author_urls"),
        tags: text_list(article, "tags"),
        mentioned_countries: text_list(article, "mentioned_countries"),
    })
}

/// Rows to store and the number of articles skipped for lacking a publication time.
fn upsert_rows(articles: &[Value]) -> (Vec<ArticleUpsert>, usize) {
    let rows: Vec<ArticleUpsert> = articles.iter().filter_map(to_upsert).collect();
    let skipped = articles.len() - rows.len();
    (rows, skipped)
}

fn with_ids(articles: &[Value], ids: &HashMap<String, i32>) -> Vec<Value> {
    articles
        .iter()
        .map(|article| {
            let mut article = article.clone();
            if let Some(id) = text(&article, "link").and_then(|link| ids.get(&link).copied()) {
                article["id"] = json!(id);
            }
            article
        })
        .collect()
}

/// Feed author strings of one cached article: the `authors` list, else the single `author`.
fn raw_authors(article: &Value) -> Vec<String> {
    let listed = text_list(article, "authors");
    if listed.is_empty() {
        text(article, "author").into_iter().collect()
    } else {
        listed
    }
}

/// Observation rows for one article's feed author strings.
pub(crate) fn rows_for_article(
    article_id: i32,
    source: &str,
    raw_authors: &[String],
) -> Vec<BylineObservationWrite> {
    let scope = outlet_scope(source);
    observe_rss_bylines(raw_authors)
        .into_iter()
        .enumerate()
        .map(|(ordinal, observation)| BylineObservationWrite {
            article_id,
            outlet_scope: scope.clone(),
            ordinal: i32::try_from(ordinal).unwrap_or(i32::MAX),
            raw_text: observation.raw_text,
            name: observation.name,
            normalized_name: observation.normalized_name,
            agency_context: observation.agency_context,
            is_collective: observation.is_collective,
            author_url: None,
            same_as: Vec::new(),
        })
        .collect()
}

/// Byline observation rows per stored article of this refresh, in article order. The same URL
/// can appear under several sources and is one stored article; as in the upsert, the later
/// duplicate wins.
fn observation_rows(
    articles: &[Value],
    ids: &HashMap<String, i32>,
) -> Vec<(i32, Vec<BylineObservationWrite>)> {
    let mut grouped: Vec<(i32, Vec<BylineObservationWrite>)> = articles
        .iter()
        .filter_map(|article| {
            let article_id = text(article, "link").and_then(|link| ids.get(&link).copied())?;
            let source = text(article, "source").unwrap_or_default();
            Some((
                article_id,
                rows_for_article(article_id, &source, &raw_authors(article)),
            ))
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    grouped.reverse();
    grouped.retain(|(article_id, _)| seen.insert(*article_id));
    grouped.reverse();
    grouped
}

async fn store_observations(
    database: &Database,
    articles: &[Value],
    ids: &HashMap<String, i32>,
) -> Result<usize, sqlx::Error> {
    let mut stored = 0;
    for batch in observation_rows(articles, ids).chunks(BATCH_SIZE) {
        let article_ids: Vec<i32> = batch.iter().map(|(id, _)| *id).collect();
        let rows: Vec<BylineObservationWrite> =
            batch.iter().flat_map(|(_, rows)| rows.clone()).collect();
        stored += database
            .replace_byline_observations("rss_byline", &article_ids, &rows)
            .await?;
        database
            .mark_bylines_parsed(&article_ids, BYLINE_PARSER_VERSION)
            .await?;
    }
    database.prune_orphan_aliases().await?;
    Ok(stored)
}

/// Store the current cache and put the assigned ids back into it.
pub(crate) async fn persist_cache(
    state: &CacheStreamState,
    database: &Database,
) -> Result<PersistCounts, sqlx::Error> {
    let snapshot = state.snapshot();
    let (rows, skipped_undated) = upsert_rows(&snapshot.articles);
    let mut ids = HashMap::with_capacity(rows.len());
    for batch in rows.chunks(BATCH_SIZE) {
        ids.extend(database.upsert_articles(batch).await?);
    }
    let observations = store_observations(database, &snapshot.articles, &ids).await?;
    state.replace_cache(CacheSnapshot::new(
        with_ids(&snapshot.articles, &ids),
        snapshot.source_stats.clone(),
        snapshot.cache_age_seconds,
        snapshot.last_updated.clone(),
    ));
    Ok(PersistCounts {
        persisted: ids.len(),
        observations,
        skipped_undated,
    })
}

fn cached_article(record: &NewsArticleRecord) -> Value {
    json!({
        "id": record.id,
        "title": record.title,
        "link": record.url,
        "description": record.summary.clone().unwrap_or_default(),
        "published": record.published_at.to_rfc3339(),
        "source": record.source,
        "author": record.author,
        "authors": record.authors,
        "author_urls": record.author_urls,
        "tags": record.tags,
        "category": record.category,
        "country": record.country,
        "image": record.image_url,
        "mentioned_countries": record.mentioned_countries,
    })
}

/// Fill the cache with the newest stored articles so a restart serves data before the first
/// refresh ends. Source stats stay empty until a refresh measures them, and `last_updated` is the
/// newest row's update time, not the present.
pub(crate) async fn load_cache(
    state: &CacheStreamState,
    database: &Database,
) -> Result<usize, sqlx::Error> {
    let mut articles = Vec::new();
    let mut last_updated = None;
    let mut cursor = None;
    while articles.len() < STARTUP_CACHE_ARTICLES {
        let page = database
            .list_recent_news(RecentNewsRequest {
                limit: 500,
                cursor,
                category: None,
                source: None,
            })
            .await?;
        for record in &page.articles {
            last_updated = last_updated.max(record.updated_at);
            articles.push(cached_article(record));
        }
        cursor = page.next_cursor;
        if !page.has_more || cursor.is_none() {
            break;
        }
    }
    articles.truncate(STARTUP_CACHE_ARTICLES);
    let loaded = articles.len();
    if let Some(last_updated) = last_updated {
        state.replace_cache(CacheSnapshot::new(
            articles,
            Vec::new(),
            0.0,
            last_updated.to_rfc3339(),
        ));
    }
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use super::{observation_rows, upsert_rows, with_ids};

    fn cached(link: &str, published: Option<&str>) -> serde_json::Value {
        json!({
            "id": null, "title": "Headline", "link": link, "description": " ",
            "published": published, "source": "Wire", "author": "A. Reporter",
            "authors": ["A. Reporter"], "author_urls": [], "category": "world",
            "country": "US", "image": null, "mentioned_countries": ["France"],
        })
    }

    #[test]
    fn undated_articles_are_skipped_not_dated_by_guess() {
        let articles = [
            cached("https://e.org/a", Some("2026-10-02T09:30:00+00:00")),
            cached("https://e.org/b", Some("Fri, 02 Oct 2026 09:30:00 +0200")),
            cached("https://e.org/c", None),
            cached("https://e.org/d", Some("not a date")),
        ];
        let (rows, skipped) = upsert_rows(&articles);
        assert_eq!(skipped, 2);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].published_at.to_string(), "2026-10-02 09:30:00");
        assert_eq!(rows[1].published_at.to_string(), "2026-10-02 07:30:00");
        assert_eq!(
            rows[0].summary, None,
            "blank description is stored as absent"
        );
        assert_eq!(rows[0].mentioned_countries, vec!["France".to_owned()]);
    }

    #[test]
    fn feed_authors_become_scoped_observations_per_stored_article() {
        let mut stored = cached("https://e.org/a", None);
        stored["source"] = json!("The Guardian - UK");
        stored["authors"] = json!(["Ana Ruiz and Ben Cole", "AP"]);
        let mut unstored = cached("https://e.org/zzz", None);
        unstored["source"] = json!("The Guardian");
        let ids = HashMap::from([("https://e.org/a".to_owned(), 5)]);
        let grouped = observation_rows(&[stored, unstored], &ids);
        assert_eq!(grouped.len(), 1, "articles without a stored id are skipped");
        let (article_id, rows) = &grouped[0];
        assert_eq!(*article_id, 5);
        let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["Ana Ruiz", "Ben Cole", "AP"]);
        assert!(rows.iter().all(|row| row.outlet_scope == "The Guardian"));
        assert_eq!(rows[2].ordinal, 2);
        assert!(rows[2].is_collective && !rows[0].is_collective);
    }

    #[test]
    fn a_url_cached_under_two_sources_yields_one_set_of_observations() {
        let mut first = cached("https://e.org/a", None);
        first["authors"] = json!(["Old Name"]);
        let mut second = cached("https://e.org/a", None);
        second["authors"] = json!(["New Name"]);
        let ids = HashMap::from([("https://e.org/a".to_owned(), 5)]);
        let grouped = observation_rows(&[first, second], &ids);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].1.len(), 1);
        assert_eq!(grouped[0].1[0].name, "New Name");
    }

    #[test]
    fn stored_ids_are_written_back_by_link() {
        let articles = [
            cached("https://e.org/a", None),
            cached("https://e.org/b", None),
        ];
        let ids = HashMap::from([("https://e.org/a".to_owned(), 41)]);
        let updated = with_ids(&articles, &ids);
        assert_eq!(updated[0]["id"], 41);
        assert!(updated[1]["id"].is_null());
    }
}
