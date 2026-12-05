//! Read side of the byline layers: lists and profiles of outlet-scoped aliases.

use chrono::NaiveDateTime;
use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::Database;

/// Filters for the alias list. `alias_id` narrows it to one alias.
#[derive(Clone, Debug, Default)]
pub struct BylineFilter {
    pub alias_id: Option<i64>,
    pub search: Option<String>,
    pub outlet: Option<String>,
    pub include_collective: bool,
    pub limit: i64,
    pub offset: i64,
}

/// One alias with the counts and evidence its tier is computed from.
#[derive(Clone, Debug, FromRow)]
pub struct BylineRow {
    pub alias_id: i64,
    pub display_name: String,
    pub outlet_scope: String,
    pub is_collective: bool,
    pub reporter_id: Option<i32>,
    pub articles: i64,
    pub first_article: Option<NaiveDateTime>,
    pub last_article: Option<NaiveDateTime>,
    #[sqlx(json)]
    pub author_urls: Vec<String>,
    #[sqlx(json)]
    pub same_as: Vec<String>,
    pub resolution_state: Option<String>,
    pub qid: Option<String>,
}

#[derive(Clone, Debug, FromRow)]
pub struct CoAuthorRow {
    pub alias_id: i64,
    pub display_name: String,
    pub outlet_scope: String,
    pub shared_articles: i64,
}

#[derive(Clone, Debug, FromRow)]
pub struct BylineArticleRow {
    pub id: i32,
    pub title: String,
    pub url: String,
    pub source: String,
    pub published_at: NaiveDateTime,
}

#[derive(Clone, Debug, FromRow)]
pub struct LinkedAliasRow {
    pub alias_id: i64,
    pub display_name: String,
    pub outlet_scope: String,
    pub reason: String,
}

#[derive(Clone, Debug, FromRow)]
pub struct ResolutionRow {
    pub state: String,
    pub qid: Option<String>,
    pub score: Option<f64>,
    pub explanation: Option<String>,
    pub candidates: Json<Value>,
}

impl Database {
    pub async fn byline_aliases(
        &self,
        filter: &BylineFilter,
    ) -> Result<Vec<BylineRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT a.id AS alias_id, a.display_name, a.outlet_scope, a.is_collective, a.reporter_id, \
                    COUNT(DISTINCT o.article_id) AS articles, \
                    MIN(ar.published_at) AS first_article, MAX(ar.published_at) AS last_article, \
                    json_group_array(DISTINCT o.author_url ORDER BY o.author_url) \
                        FILTER (WHERE o.author_url IS NOT NULL) AS author_urls, \
                    (SELECT json_group_array(DISTINCT s.value ORDER BY s.value) \
                        FROM byline_observations o2, json_each(o2.same_as) s \
                        WHERE o2.alias_id = a.id) AS same_as, \
                    r.state AS resolution_state, r.qid \
             FROM author_aliases a \
             JOIN byline_observations o ON o.alias_id = a.id \
             JOIN articles ar ON ar.id = o.article_id \
             LEFT JOIN alias_resolutions r ON r.alias_id = a.id \
             WHERE ($1 IS NULL OR a.id = $1) \
               AND ($2 IS NULL OR a.normalized_name LIKE '%' || lower($2) || '%') \
               AND ($3 IS NULL OR a.outlet_scope = $3) \
               AND ($4 OR NOT a.is_collective) \
             GROUP BY a.id, r.state, r.qid \
             ORDER BY articles DESC, a.id \
             LIMIT $5 OFFSET $6",
        )
        .bind(filter.alias_id)
        .bind(filter.search.as_deref())
        .bind(filter.outlet.as_deref())
        .bind(filter.include_collective)
        .bind(filter.limit)
        .bind(filter.offset)
        .fetch_all(&self.reader)
        .await
    }

    /// Aliases credited on the same articles, most shared articles first.
    pub async fn byline_co_authors(
        &self,
        alias_id: i64,
        limit: i64,
    ) -> Result<Vec<CoAuthorRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT c.id AS alias_id, c.display_name, c.outlet_scope, \
                    COUNT(DISTINCT o2.article_id) AS shared_articles \
             FROM byline_observations o \
             JOIN byline_observations o2 ON o2.article_id = o.article_id AND o2.alias_id <> o.alias_id \
             JOIN author_aliases c ON c.id = o2.alias_id \
             WHERE o.alias_id = $1 AND NOT c.is_collective \
             GROUP BY c.id ORDER BY shared_articles DESC, c.id LIMIT $2",
        )
        .bind(alias_id)
        .bind(limit)
        .fetch_all(&self.reader)
        .await
    }

    pub async fn byline_recent_articles(
        &self,
        alias_id: i64,
        limit: i64,
    ) -> Result<Vec<BylineArticleRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT DISTINCT ar.id, ar.title, ar.url, ar.source, ar.published_at \
             FROM byline_observations o JOIN articles ar ON ar.id = o.article_id \
             WHERE o.alias_id = $1 ORDER BY ar.published_at DESC, ar.id DESC LIMIT $2",
        )
        .bind(alias_id)
        .bind(limit)
        .fetch_all(&self.reader)
        .await
    }

    /// Aliases linked to this one on evidence or by review, in either direction.
    pub async fn byline_linked_aliases(
        &self,
        alias_id: i64,
    ) -> Result<Vec<LinkedAliasRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT c.id AS alias_id, c.display_name, c.outlet_scope, l.reason \
             FROM alias_links l \
             JOIN author_aliases c ON c.id = CASE WHEN l.low_alias_id = $1 \
                 THEN l.high_alias_id ELSE l.low_alias_id END \
             WHERE l.low_alias_id = $1 OR l.high_alias_id = $1 \
             ORDER BY c.outlet_scope, c.id",
        )
        .bind(alias_id)
        .fetch_all(&self.reader)
        .await
    }

    pub async fn byline_resolution(
        &self,
        alias_id: i64,
    ) -> Result<Option<ResolutionRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT state, qid, score, explanation, candidates FROM alias_resolutions \
             WHERE alias_id = $1",
        )
        .bind(alias_id)
        .fetch_optional(&self.reader)
        .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;

    use super::BylineFilter;
    use crate::{AliasLinkWrite, ArticleUpsert, BylineObservationWrite, Database, ResolutionWrite};

    fn article(url: &str, title: &str, day: u32) -> ArticleUpsert {
        ArticleUpsert {
            url: url.to_owned(),
            title: title.to_owned(),
            source: "The Guardian - UK".to_owned(),
            country: None,
            summary: None,
            image_url: None,
            published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, day)
                .expect("date")
                .and_hms_opt(8, 0, 0)
                .expect("time"),
            category: None,
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
        }
    }

    fn observation(
        article_id: i32,
        scope: &str,
        ordinal: i32,
        name: &str,
    ) -> BylineObservationWrite {
        BylineObservationWrite {
            article_id,
            outlet_scope: scope.to_owned(),
            ordinal,
            raw_text: name.to_owned(),
            name: name.to_owned(),
            normalized_name: name.to_lowercase(),
            agency_context: None,
            is_collective: name == "Reuters",
            author_url: (name == "Ana Ruiz").then(|| "https://g.com/profile/ana".to_owned()),
            same_as: if name == "Ana Ruiz" {
                vec!["https://x.com/ana".to_owned()]
            } else {
                Vec::new()
            },
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn list_and_profile_queries_agree_on_one_set_of_articles(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let ids = database
            .upsert_articles(&[
                article("https://e.org/1", "First", 1),
                article("https://e.org/2", "Second", 2),
            ])
            .await
            .expect("articles");
        let (one, two) = (ids["https://e.org/1"], ids["https://e.org/2"]);
        let rows = vec![
            observation(one, "The Guardian", 0, "Ana Ruiz"),
            observation(one, "The Guardian", 1, "Ben Cole"),
            observation(two, "The Guardian", 0, "Ana Ruiz"),
            observation(two, "The Guardian", 1, "Reuters"),
        ];
        database
            .replace_byline_observations("rss_byline", &[one, two], &rows)
            .await
            .expect("obs");

        let all = database
            .byline_aliases(&BylineFilter {
                limit: 10,
                ..BylineFilter::default()
            })
            .await
            .expect("list");
        let names: Vec<_> = all.iter().map(|r| r.display_name.as_str()).collect();
        assert_eq!(
            names,
            ["Ana Ruiz", "Ben Cole"],
            "most articles first, collectives hidden"
        );
        let ana = &all[0];
        assert_eq!(ana.articles, 2);
        assert_eq!(ana.author_urls, ["https://g.com/profile/ana"]);
        assert_eq!(ana.same_as, ["https://x.com/ana"]);
        assert!(ana.first_article < ana.last_article);

        let with_collective = database
            .byline_aliases(&BylineFilter {
                limit: 10,
                include_collective: true,
                ..BylineFilter::default()
            })
            .await
            .expect("with collectives");
        assert_eq!(with_collective.len(), 3);
        let searched = database
            .byline_aliases(&BylineFilter {
                limit: 10,
                search: Some("COLE".to_owned()),
                ..BylineFilter::default()
            })
            .await
            .expect("search");
        assert_eq!(searched.len(), 1);

        let co_authors = database
            .byline_co_authors(ana.alias_id, 5)
            .await
            .expect("co-authors");
        assert_eq!(co_authors.len(), 1, "the wire credit is not a co-author");
        assert_eq!(
            (
                co_authors[0].display_name.as_str(),
                co_authors[0].shared_articles
            ),
            ("Ben Cole", 1)
        );
        let recent = database
            .byline_recent_articles(ana.alias_id, 5)
            .await
            .expect("recent");
        assert_eq!(
            recent.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(),
            ["Second", "First"]
        );

        let ben = all[1].alias_id;
        let (low, high) = (ana.alias_id.min(ben), ana.alias_id.max(ben));
        database
            .store_alias_links(&[AliasLinkWrite {
                low,
                high,
                reason: "same_as".to_owned(),
                evidence: "x".to_owned(),
            }])
            .await
            .expect("link");
        let linked = database
            .byline_linked_aliases(ana.alias_id)
            .await
            .expect("linked");
        assert_eq!(
            (linked[0].alias_id, linked[0].reason.as_str()),
            (ben, "same_as")
        );

        assert!(database
            .byline_resolution(ana.alias_id)
            .await
            .expect("none")
            .is_none());
        database
            .store_resolution(&ResolutionWrite {
                alias_id: ana.alias_id,
                state: "ambiguous",
                qid: None,
                score: Some(0.5),
                explanation: Some("two candidates".to_owned()),
                candidates: json!([{ "qid": "Q1" }]),
            })
            .await
            .expect("resolution");
        let resolution = database
            .byline_resolution(ana.alias_id)
            .await
            .expect("res")
            .expect("row");
        assert_eq!(
            (
                resolution.state.as_str(),
                resolution.candidates.0[0]["qid"].as_str()
            ),
            ("ambiguous", Some("Q1"))
        );
        let listed = database
            .byline_aliases(&BylineFilter {
                alias_id: Some(ana.alias_id),
                limit: 1,
                ..BylineFilter::default()
            })
            .await
            .expect("one");
        assert_eq!(listed[0].resolution_state.as_deref(), Some("ambiguous"));
    }
}
