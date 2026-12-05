//! Article reads for search and news research: keyword search over `articles_fts`, articles by
//! id in request order, the newest articles, and the search history log.

use chrono::NaiveDateTime;
use sqlx::{FromRow, SqlitePool};

use crate::fts::{self, QuerySyntax};

#[derive(Clone, Debug)]
pub struct SearchArticleRecord {
    pub id: i64,
    pub title: String,
    pub source: String,
    pub source_id: Option<String>,
    pub country: Option<String>,
    pub credibility: Option<String>,
    pub bias: Option<String>,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub image_url: Option<String>,
    pub published_at: NaiveDateTime,
    pub category: Option<String>,
    pub url: String,
    pub author: Option<String>,
    pub authors: Vec<String>,
    pub author_urls: Vec<String>,
    pub tags: Vec<String>,
    pub mentioned_countries: Vec<String>,
    pub original_language: Option<String>,
    pub translated: Option<bool>,
    pub chroma_id: Option<String>,
    pub embedding_generated: Option<bool>,
    pub created_at: Option<NaiveDateTime>,
    pub updated_at: Option<NaiveDateTime>,
}

#[derive(Debug, FromRow)]
struct SearchArticleRow {
    id: i64,
    title: String,
    source: String,
    source_id: Option<String>,
    country: Option<String>,
    credibility: Option<String>,
    bias: Option<String>,
    summary: Option<String>,
    content: Option<String>,
    image_url: Option<String>,
    published_at: NaiveDateTime,
    category: Option<String>,
    url: String,
    author: Option<String>,
    #[sqlx(json(nullable))]
    authors: Option<Vec<String>>,
    #[sqlx(json(nullable))]
    author_urls: Option<Vec<String>>,
    #[sqlx(json(nullable))]
    tags: Option<Vec<String>>,
    #[sqlx(json(nullable))]
    mentioned_countries: Option<Vec<String>>,
    original_language: Option<String>,
    translated: Option<bool>,
    chroma_id: Option<String>,
    embedding_generated: Option<bool>,
    created_at: Option<NaiveDateTime>,
    updated_at: Option<NaiveDateTime>,
}

fn search_article_from_row(row: SearchArticleRow) -> SearchArticleRecord {
    SearchArticleRecord {
        id: row.id,
        title: row.title,
        source: row.source,
        source_id: row.source_id,
        country: row.country,
        credibility: row.credibility,
        bias: row.bias,
        summary: row.summary,
        content: row.content,
        image_url: row.image_url,
        published_at: row.published_at,
        category: row.category,
        url: row.url,
        author: row.author,
        authors: row.authors.unwrap_or_default(),
        author_urls: row.author_urls.unwrap_or_default(),
        tags: row.tags.unwrap_or_default(),
        mentioned_countries: row.mentioned_countries.unwrap_or_default(),
        original_language: row.original_language,
        translated: row.translated,
        chroma_id: row.chroma_id,
        embedding_generated: row.embedding_generated,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

const SEARCH_ARTICLE_SELECT: &str = "SELECT \
    id AS id, title, source, source_id, country, credibility, bias, \
    summary, content, image_url, published_at, category, url, author, \
    COALESCE(authors, '[]') AS authors, \
    COALESCE(author_urls, '[]') AS author_urls, \
    COALESCE(tags, '[]') AS tags, \
    COALESCE(mentioned_countries, '[]') AS mentioned_countries, \
    original_language, translated, chroma_id, embedding_generated, created_at, updated_at \
    FROM articles";

async fn load_news_articles_by_ids(
    pool: &SqlitePool,
    article_ids: &[i64],
) -> Result<Vec<SearchArticleRecord>, sqlx::Error> {
    if article_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, SearchArticleRow>(
        "SELECT article.id AS id, article.title, article.source, \
                article.source_id, article.country, article.credibility, article.bias, \
                article.summary, article.content, article.image_url, article.published_at, \
                article.category, article.url, article.author, \
                COALESCE(article.authors, '[]') AS authors, \
                COALESCE(article.author_urls, '[]') AS author_urls, \
                COALESCE(article.tags, '[]') AS tags, \
                COALESCE(article.mentioned_countries, '[]') AS mentioned_countries, \
                article.original_language, article.translated, article.chroma_id, \
                article.embedding_generated, article.created_at, article.updated_at \
         FROM json_each($1) AS requested \
         JOIN articles AS article ON article.id = requested.value \
         ORDER BY requested.key",
    )
    .bind(sqlx::types::Json(article_ids))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(search_article_from_row).collect())
}

async fn insert_search_history(
    pool: &SqlitePool,
    query: &str,
    search_type: &str,
    results_count: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO search_history (query, search_type, results_count) VALUES ($1, $2, $3)",
    )
    .bind(query)
    .bind(search_type)
    .bind(results_count)
    .execute(pool)
    .await?;
    Ok(())
}

async fn search_news_articles_by_keyword(
    pool: &SqlitePool,
    query: &str,
    limit: i64,
) -> Result<Vec<SearchArticleRecord>, sqlx::Error> {
    let Some(expression) = fts::match_expression(query, QuerySyntax::Web) else {
        return Ok(Vec::new());
    };
    let sql = format!(
        "{SEARCH_ARTICLE_SELECT} JOIN (SELECT rowid AS hit_id, {} AS hit_rank \
         FROM articles_fts WHERE articles_fts MATCH $1) AS hit ON hit.hit_id = articles.id \
         ORDER BY hit.hit_rank, published_at DESC, id DESC LIMIT $2",
        fts::RANK
    );
    let rows = sqlx::query_as::<_, SearchArticleRow>(&sql)
        .bind(expression)
        .bind(limit)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(search_article_from_row).collect())
}

async fn list_recent_news_research_articles(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<SearchArticleRecord>, sqlx::Error> {
    let rows = sqlx::query_as::<_, SearchArticleRow>(
        "SELECT id AS id, title, source, source_id, country, credibility, bias, \
                summary, content, image_url, published_at, category, url, author, \
                COALESCE(authors, '[]') AS authors, \
                COALESCE(author_urls, '[]') AS author_urls, \
                COALESCE(tags, '[]') AS tags, \
                COALESCE(mentioned_countries, '[]') AS mentioned_countries, \
                original_language, translated, chroma_id, embedding_generated, \
                created_at, updated_at \
         FROM articles ORDER BY published_at DESC, id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(search_article_from_row).collect())
}

impl crate::Database {
    pub async fn load_news_articles_by_ids(
        &self,
        article_ids: &[i64],
    ) -> Result<Vec<SearchArticleRecord>, sqlx::Error> {
        load_news_articles_by_ids(&self.reader, article_ids).await
    }

    pub async fn insert_search_history(
        &self,
        query: &str,
        search_type: &str,
        results_count: i64,
    ) -> Result<(), sqlx::Error> {
        insert_search_history(&self.pool, query, search_type, results_count).await
    }

    pub async fn search_news_articles_by_keyword(
        &self,
        query: &str,
        limit: i64,
    ) -> Result<Vec<SearchArticleRecord>, sqlx::Error> {
        search_news_articles_by_keyword(&self.reader, query, limit).await
    }

    pub async fn list_recent_news_research_articles(
        &self,
        limit: i64,
    ) -> Result<Vec<SearchArticleRecord>, sqlx::Error> {
        list_recent_news_research_articles(&self.reader, limit).await
    }
}

#[cfg(test)]
mod tests {
    use sqlx::SqlitePool;

    use crate::{ArticleUpsert, Database};

    fn article(url: &str, title: &str, summary: &str, day: u32) -> ArticleUpsert {
        ArticleUpsert {
            url: url.to_owned(),
            title: title.to_owned(),
            source: "Fixture".to_owned(),
            country: None,
            summary: Some(summary.to_owned()),
            image_url: None,
            published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, day)
                .and_then(|date| date.and_hms_opt(8, 0, 0))
                .expect("time"),
            category: None,
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn keyword_search_stems_ranks_titles_first_and_excludes(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        database
            .upsert_articles(&[
                article(
                    "https://e.org/summary",
                    "Markets",
                    "New climate policies announced",
                    3,
                ),
                article(
                    "https://e.org/title",
                    "Climate policy debate",
                    "Parliament",
                    1,
                ),
                article("https://e.org/oil", "Climate and oil", "Policy on oil", 2),
                article("https://e.org/other", "Football", "Cup final", 4),
            ])
            .await
            .expect("articles");
        let urls = |records: Vec<super::SearchArticleRecord>| {
            records
                .into_iter()
                .map(|record| record.url)
                .collect::<Vec<_>>()
        };

        let found = database
            .search_news_articles_by_keyword("the climate policy", 10)
            .await
            .expect("search");
        assert_eq!(
            found.len(),
            3,
            "stemming joins policy and policies; 'the' is dropped"
        );
        assert_eq!(
            found.last().map(|record| record.url.as_str()),
            Some("https://e.org/summary"),
            "a title match outranks a summary-only match"
        );
        assert_eq!(
            urls(
                database
                    .search_news_articles_by_keyword("climate -oil", 10)
                    .await
                    .expect("exclusion")
            )
            .len(),
            2
        );
        assert!(database
            .search_news_articles_by_keyword("the of", 10)
            .await
            .expect("stop words only")
            .is_empty());
    }
}
