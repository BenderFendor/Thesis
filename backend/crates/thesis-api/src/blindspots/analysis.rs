//! Relevance-based source coverage from persisted cluster snapshots and article observations.
//! This analysis uses the same story identities as discovery and needs no embedding service.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{Duration, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use thesis_db::{BlindspotSourceArticleRecord, Database, SourceCoverageStatsWrite};

use super::{
    BlindspotAnalysisError, BlindspotAnalysisFuture, BlindspotAnalysisProvider,
    BlindspotAnalysisState, CoverageReportResponse, SourceBlindSpotsResponse,
    TopicBlindSpotResponse,
};

/// Production analysis over the Rust snapshot worker's persisted output.
#[derive(Clone)]
pub struct LiveBlindspotAnalysisProvider {
    database: Database,
}

impl BlindspotAnalysisState {
    /// Attach the shared database; topic analysis reads precomputed lexical snapshots.
    pub fn with_live_integrations(database: Database) -> Self {
        Self::with_provider(LiveBlindspotAnalysisProvider { database })
    }
}

#[derive(Debug, Deserialize)]
struct SnapshotTopic {
    cluster_id: i64,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    member_article_ids: Vec<i64>,
}

#[derive(Debug)]
struct Topic {
    id: i64,
    label: String,
    keywords: Vec<String>,
    ids: BTreeSet<i64>,
    covering: BTreeSet<String>,
    expected: BTreeSet<String>,
}

fn failure(error: impl std::fmt::Display) -> BlindspotAnalysisError {
    BlindspotAnalysisError::Failed(error.to_string())
}

fn category(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn topic_from_snapshot(
    snapshot: SnapshotTopic,
    articles: &BTreeMap<i64, &BlindspotSourceArticleRecord>,
    sources_by_category: &BTreeMap<&str, BTreeSet<String>>,
) -> Option<Topic> {
    let rows = snapshot
        .member_article_ids
        .iter()
        .filter_map(|id| articles.get(id));
    let mut ids = BTreeSet::new();
    let mut covering = BTreeSet::new();
    let mut expected = BTreeSet::new();
    for row in rows {
        ids.insert(row.id);
        if let Some(source) = row
            .source
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            covering.insert(source.to_owned());
        }
        if let Some(peers) =
            category(row.category.as_deref()).and_then(|key| sources_by_category.get(key))
        {
            expected.extend(peers.iter().cloned());
        }
    }
    if ids.len() < 2 || covering.is_empty() {
        return None;
    }
    expected.extend(covering.iter().cloned());
    Some(Topic {
        id: snapshot.cluster_id,
        label: snapshot
            .label
            .unwrap_or_else(|| "Untitled story".to_owned()),
        keywords: snapshot.keywords,
        ids,
        covering,
        expected,
    })
}

fn categories(articles: &[BlindspotSourceArticleRecord]) -> BTreeMap<&str, BTreeSet<String>> {
    let mut categories = BTreeMap::new();
    for article in articles {
        if let (Some(category), Some(source)) = (
            category(article.category.as_deref()),
            article
                .source
                .as_deref()
                .filter(|value| !value.trim().is_empty()),
        ) {
            categories
                .entry(category)
                .or_insert_with(BTreeSet::new)
                .insert(source.to_owned());
        }
    }
    categories
}

impl LiveBlindspotAnalysisProvider {
    async fn topics(
        &self,
        articles: &[BlindspotSourceArticleRecord],
    ) -> Result<Vec<Topic>, BlindspotAnalysisError> {
        let snapshot = self
            .database
            .load_latest_topic_snapshot("1w")
            .await
            .map_err(failure)?
            .ok_or(BlindspotAnalysisError::Unavailable)?;
        let clusters: Vec<SnapshotTopic> =
            serde_json::from_value(snapshot.clusters_json).map_err(failure)?;
        if clusters
            .iter()
            .any(|cluster| cluster.member_article_ids.is_empty())
        {
            return Err(BlindspotAnalysisError::Unavailable);
        }
        let rows = articles.iter().map(|row| (row.id, row)).collect();
        let categories = categories(articles);
        Ok(clusters
            .into_iter()
            .filter_map(|cluster| topic_from_snapshot(cluster, &rows, &categories))
            .collect())
    }

    async fn data(
        &self,
        days: i64,
    ) -> Result<(Vec<BlindspotSourceArticleRecord>, Vec<Topic>), BlindspotAnalysisError> {
        let since = Utc::now().naive_utc() - Duration::days(days);
        let articles = self
            .database
            .list_blindspot_source_articles(None, since)
            .await
            .map_err(failure)?;
        let topics = self.topics(&articles).await?;
        Ok((articles, topics))
    }

    async fn source(
        &self,
        source: &str,
        days: i64,
    ) -> Result<SourceBlindSpotsResponse, BlindspotAnalysisError> {
        let (articles, topics) = self.data(days).await?;
        let source_articles = articles
            .iter()
            .filter(|row| row.source.as_deref() == Some(source))
            .collect::<Vec<_>>();
        let relevant = topics
            .iter()
            .filter(|topic| topic.expected.contains(source))
            .collect::<Vec<_>>();
        let covered = relevant
            .iter()
            .filter(|topic| topic.covering.contains(source))
            .count();
        Ok(SourceBlindSpotsResponse {
            source: source.to_owned(),
            article_count: source_articles.len() as i64,
            topics_covered: covered as i64,
            total_active_topics: relevant.len() as i64,
            coverage_ratio: ratio(covered, relevant.len()),
            blind_spots: source_gaps(source, &relevant),
            coverage_gaps: publication_gaps(&source_articles),
        })
    }

    async fn topic_gaps(
        &self,
        minimum: i64,
    ) -> Result<Vec<TopicBlindSpotResponse>, BlindspotAnalysisError> {
        let (_, topics) = self.data(7).await?;
        Ok(topic_gaps(&topics, minimum))
    }

    async fn report(&self, days: i64) -> Result<CoverageReportResponse, BlindspotAnalysisError> {
        let (articles, topics) = self.data(days).await?;
        let mut counts = BTreeMap::<&str, usize>::new();
        for row in &articles {
            if let Some(source) = row
                .source
                .as_deref()
                .filter(|value| !value.trim().is_empty())
            {
                *counts.entry(source).or_default() += 1;
            }
        }
        let mut rankings = Vec::new();
        let mut underperforming = Vec::new();
        let mut total_coverage = 0.0;
        let mut total_articles = 0;
        for (source, count) in &counts {
            let relevant = topics
                .iter()
                .filter(|topic| topic.expected.contains(*source))
                .collect::<Vec<_>>();
            let covered = relevant
                .iter()
                .filter(|topic| topic.covering.contains(*source))
                .count();
            let coverage = ratio(covered, relevant.len());
            let gaps = source_gaps(source, &relevant);
            rankings.push(json!({"source": source, "article_count": count, "topics_covered": covered,
                "total_active_topics": relevant.len(), "coverage_ratio": coverage, "blind_spot_count": gaps.len(),
                "expected_basis": "same_category_recent_coverage", "snapshot_window": "1w"}));
            if !relevant.is_empty() && coverage < 0.5 {
                underperforming.push(json!({"source": source, "coverage_ratio": coverage, "blind_spots": gaps.into_iter().take(5).collect::<Vec<_>>()}));
            }
            total_coverage += coverage;
            total_articles += count;
        }
        let systemic = topic_gaps(&topics, 4)
            .into_iter()
            .take(10)
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(failure)?;
        Ok(CoverageReportResponse {
            report_period_days: days,
            generated_at: Utc::now().to_rfc3339(),
            total_sources: counts.len() as i64,
            average_coverage_ratio: if counts.is_empty() {
                0.0
            } else {
                total_coverage / counts.len() as f64
            },
            average_articles_per_source: ratio(total_articles, counts.len()),
            source_rankings: rankings,
            systemic_blind_spots: systemic,
            underperforming_sources: underperforming,
        })
    }

    async fn persist_stats(&self) -> Result<i64, BlindspotAnalysisError> {
        let today = Utc::now().date_naive();
        let daily = self
            .database
            .list_daily_article_coverage(today)
            .await
            .map_err(failure)?;
        if daily.is_empty() {
            return Ok(0);
        }
        let (_, topics) = self.data(7).await?;
        let records = daily
            .into_iter()
            .map(|row| {
                let ids = row.article_ids.into_iter().collect::<HashSet<_>>();
                let clusters = topics
                    .iter()
                    .filter(|topic| topic.ids.iter().any(|id| ids.contains(id)))
                    .map(|topic| topic.id)
                    .collect::<Vec<_>>();
                SourceCoverageStatsWrite {
                    source_name: row.source_name,
                    date: today,
                    article_count: row.article_count,
                    article_count_by_category: row.article_count_by_category,
                    topics_covered: clusters.len() as i64,
                    cluster_ids: json!(clusters),
                }
            })
            .collect::<Vec<_>>();
        let updated = self
            .database
            .upsert_source_coverage_stats(&records)
            .await
            .map_err(failure)?;
        i64::try_from(updated).map_err(failure)
    }
}

fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}

fn severity(articles: usize) -> &'static str {
    if articles >= 20 {
        "high"
    } else if articles >= 10 {
        "medium"
    } else {
        "low"
    }
}

fn source_gaps(source: &str, topics: &[&Topic]) -> Vec<Value> {
    let mut missing = topics
        .iter()
        .filter(|topic| !topic.covering.contains(source))
        .copied()
        .collect::<Vec<_>>();
    missing.sort_by_key(|topic| (std::cmp::Reverse(topic.ids.len()), topic.id));
    missing.into_iter().take(20).map(|topic| json!({
        "cluster_id": topic.id, "cluster_label": topic.label, "topic_keywords": topic.keywords,
        "total_articles": topic.ids.len(), "severity": severity(topic.ids.len()),
        "expected_basis": "same_category_recent_coverage", "snapshot_window": "1w",
    })).collect()
}

fn topic_gaps(topics: &[Topic], minimum: i64) -> Vec<TopicBlindSpotResponse> {
    topics
        .iter()
        .filter(|topic| topic.covering.len() as i64 >= minimum)
        .filter_map(|topic| {
            let missing = topic
                .expected
                .difference(&topic.covering)
                .cloned()
                .collect::<Vec<_>>();
            if missing.is_empty() {
                return None;
            }
            let blind_ratio = ratio(missing.len(), topic.expected.len());
            let severity =
                if topic.ids.len() >= 15 && topic.covering.len() >= 6 && blind_ratio >= 0.4 {
                    "high"
                } else if topic.ids.len() >= 8 && blind_ratio >= 0.25 {
                    "medium"
                } else {
                    "low"
                };
            Some(TopicBlindSpotResponse {
                cluster_id: topic.id,
                cluster_label: topic.label.clone(),
                keywords: topic.keywords.clone(),
                article_count: topic.ids.len() as i64,
                covering_sources: topic.covering.iter().cloned().collect(),
                covering_count: topic.covering.len() as i64,
                blind_spot_count: missing.len() as i64,
                blind_spot_sources: missing,
                severity: severity.to_owned(),
                date_identified: Utc::now().to_rfc3339(),
            })
        })
        .take(200)
        .collect()
}

fn publication_gaps(articles: &[&BlindspotSourceArticleRecord]) -> Vec<Value> {
    let mut dates = articles
        .iter()
        .filter_map(|article| article.published_at)
        .collect::<Vec<NaiveDateTime>>();
    dates.sort_unstable();
    dates
        .windows(2)
        .filter_map(|pair| {
            let hours = (pair[1] - pair[0]).num_seconds() as f64 / 3_600.0;
            (hours > 24.0).then(|| {
                json!({"start": pair[0].and_utc().to_rfc3339(),
            "end": pair[1].and_utc().to_rfc3339(), "duration_hours": hours})
            })
        })
        .take(5)
        .collect()
}

impl BlindspotAnalysisProvider for LiveBlindspotAnalysisProvider {
    fn analyze_source_coverage(
        &self,
        source: String,
        days: i64,
    ) -> BlindspotAnalysisFuture<SourceBlindSpotsResponse> {
        let provider = self.clone();
        Box::pin(async move { provider.source(&source, days).await })
    }
    fn identify_topic_blind_spots(
        &self,
        minimum: i64,
    ) -> BlindspotAnalysisFuture<Vec<TopicBlindSpotResponse>> {
        let provider = self.clone();
        Box::pin(async move { provider.topic_gaps(minimum).await })
    }
    fn generate_source_coverage_report(
        &self,
        days: i64,
    ) -> BlindspotAnalysisFuture<CoverageReportResponse> {
        let provider = self.clone();
        Box::pin(async move { provider.report(days).await })
    }
    fn update_daily_coverage_stats(&self) -> BlindspotAnalysisFuture<i64> {
        let provider = self.clone();
        Box::pin(async move { provider.persist_stats().await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, source: &str, category: &str) -> BlindspotSourceArticleRecord {
        BlindspotSourceArticleRecord {
            id,
            source: Some(source.to_owned()),
            published_at: None,
            category: Some(category.to_owned()),
        }
    }

    #[test]
    fn unrelated_categories_do_not_create_false_blindspots() {
        let rows = vec![
            row(1, "A", "science"),
            row(2, "B", "science"),
            row(3, "C", "science"),
            row(4, "Regional sport", "sport"),
        ];
        let categories = categories(&rows);
        let by_id = rows.iter().map(|row| (row.id, row)).collect();
        let snapshot = SnapshotTopic {
            cluster_id: 9,
            label: Some("A discovery".into()),
            keywords: vec![],
            member_article_ids: vec![1, 2],
        };
        let topic = topic_from_snapshot(snapshot, &by_id, &categories).expect("story");
        let gaps = topic_gaps(&[topic], 2);
        assert_eq!(gaps[0].blind_spot_sources, vec!["C"]);
        assert_eq!(gaps[0].covering_count, 2);
        assert_eq!(gaps[0].article_count, 2);
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn native_analysis_uses_persisted_story_ids_and_writes_daily_topic_counts(
        pool: sqlx::SqlitePool,
    ) {
        sqlx::query(
            "INSERT INTO articles (id,title,url,source,category,published_at) VALUES \
            (1,'A science story','https://a.test/1','A','science',strftime('%Y-%m-%d %H:%M:%f000', 'now')),\
            (2,'The same science story','https://b.test/2','B','science',strftime('%Y-%m-%d %H:%M:%f000', 'now')),\
            (3,'Another science story','https://c.test/3','C','science',strftime('%Y-%m-%d %H:%M:%f000', 'now')),\
            (4,'A sport story','https://s.test/4','Sport','sport',strftime('%Y-%m-%d %H:%M:%f000', 'now'))",
        )
        .execute(&pool)
        .await
        .expect("articles");
        let database = Database::from_pool(pool.clone());
        database.save_topic_cluster_snapshot("1w",&[json!({"cluster_id":99,"label":"Science","keywords":["science"],"member_article_ids":[1,2],"articles":[{"id":1}]})])
            .await.expect("snapshot");
        let provider = LiveBlindspotAnalysisProvider { database };
        let missing = provider.source("C", 7).await.expect("coverage");
        assert_eq!(missing.total_active_topics, 1);
        assert_eq!(missing.topics_covered, 0);
        assert_eq!(missing.blind_spots[0]["cluster_id"], 99);
        let unrelated = provider
            .source("Sport", 7)
            .await
            .expect("regional coverage");
        assert_eq!(unrelated.total_active_topics, 0);
        assert!(unrelated.blind_spots.is_empty());
        assert_eq!(provider.persist_stats().await.expect("statistics"), 4);
        let counts: Vec<i32> = sqlx::query_scalar(
            "SELECT topics_covered FROM source_coverage_stats ORDER BY source_name",
        )
        .fetch_all(&pool)
        .await
        .expect("persisted counts");
        assert_eq!(counts, vec![1, 1, 0, 0]);
    }
}
