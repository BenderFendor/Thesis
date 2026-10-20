//! Per-source catalog ratings stored in `source_metadata`, read by the blindspot viewer and the
//! wiki source pages.

use serde::Serialize;
use sqlx::types::Json;

use crate::Database;

/// Origin marker kept in `source_metadata.research_sources` for rows this sync owns. A row without
/// it was written by something else (a reviewed profile, an indexer) and is never overwritten.
const CATALOG_ORIGIN: &str = "rss_catalog";

/// What the RSS catalog says about one source. `None` means the catalog gives no rating, which is
/// stored as a missing value rather than as a rating of "unknown".
#[derive(Clone, Debug, Serialize)]
pub struct SourceRatingWrite {
    pub source_name: String,
    pub normalized_name: String,
    pub domain: Option<String>,
    pub country: Option<String>,
    pub political_bias: Option<String>,
    pub factual_rating: Option<String>,
    pub funding_type: Option<String>,
    pub is_paywalled: bool,
    /// Reviewed paywall model: `hard`, `metered`, `freemium` or `free`. `None` when unreviewed.
    pub paywall_model: Option<String>,
}

impl Database {
    /// Insert or refresh catalog ratings. Existing rows not owned by this sync are left alone.
    /// Returns rows inserted or updated.
    pub async fn sync_source_ratings(
        &self,
        rows: &[SourceRatingWrite],
    ) -> Result<u64, sqlx::Error> {
        if rows.is_empty() {
            return Ok(0);
        }
        sqlx::query(
            "INSERT INTO source_metadata AS sm (source_name, normalized_name, domain, country, \
                 political_bias, factual_rating, funding_type, is_paywalled, paywall_model, research_sources, \
                 created_at, updated_at) \
             SELECT r.source_name, r.normalized_name, r.domain, r.country, r.political_bias, \
                    r.factual_rating, r.funding_type, r.is_paywalled, r.paywall_model, to_json(ARRAY[$2::text]), \
                    (now() AT TIME ZONE 'utc'), (now() AT TIME ZONE 'utc') \
             FROM jsonb_to_recordset($1::jsonb) AS r(source_name text, normalized_name text, \
                  domain text, country text, political_bias text, factual_rating text, \
                  funding_type text, is_paywalled boolean, paywall_model text) \
             ON CONFLICT (source_name) DO UPDATE SET \
                 normalized_name = EXCLUDED.normalized_name, domain = EXCLUDED.domain, \
                 country = EXCLUDED.country, political_bias = EXCLUDED.political_bias, \
                 factual_rating = EXCLUDED.factual_rating, funding_type = EXCLUDED.funding_type, \
                 is_paywalled = EXCLUDED.is_paywalled, paywall_model = EXCLUDED.paywall_model, \
                 updated_at = (now() AT TIME ZONE 'utc') \
             WHERE sm.research_sources::jsonb ? $2",
        )
        .bind(Json(rows))
        .bind(CATALOG_ORIGIN)
        .execute(&self.pool)
        .await
        .map(|done| done.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use sqlx::PgPool;

    use super::SourceRatingWrite;
    use crate::Database;

    fn rating(name: &str, bias: Option<&str>) -> SourceRatingWrite {
        SourceRatingWrite {
            source_name: name.to_owned(),
            normalized_name: name.to_lowercase(),
            domain: Some("example.org".to_owned()),
            country: Some("GB".to_owned()),
            political_bias: bias.map(str::to_owned),
            factual_rating: None,
            funding_type: Some("Public".to_owned()),
            is_paywalled: false,
            paywall_model: None,
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn catalog_rows_refresh_but_foreign_rows_are_left_alone(pool: PgPool) {
        let database = Database::from_pool(pool.clone());
        assert_eq!(
            database
                .sync_source_ratings(&[rating("BBC", Some("Center")), rating("Other", None)])
                .await
                .expect("insert"),
            2
        );
        database
            .sync_source_ratings(&[rating("BBC", Some("Left-Center"))])
            .await
            .expect("refresh");
        let (bias, factual): (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT political_bias, factual_rating FROM source_metadata WHERE source_name = 'BBC'",
        )
        .fetch_one(&pool)
        .await
        .expect("row");
        assert_eq!((bias.as_deref(), factual), (Some("Left-Center"), None));

        sqlx::query(
            "UPDATE source_metadata SET research_sources = '[\"reviewed\"]'::json, \
             political_bias = 'Right' WHERE source_name = 'Other'",
        )
        .execute(&pool)
        .await
        .expect("take ownership");
        let changed = database
            .sync_source_ratings(&[rating("Other", Some("Left"))])
            .await
            .expect("sync");
        assert_eq!(changed, 0, "a row written elsewhere is not overwritten");
        let kept: Option<String> = sqlx::query_scalar(
            "SELECT political_bias FROM source_metadata WHERE source_name = 'Other'",
        )
        .fetch_one(&pool)
        .await
        .expect("kept");
        assert_eq!(kept.as_deref(), Some("Right"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_blindspot_loader_prefers_observed_paywall_status_over_the_catalog_model(
        pool: PgPool,
    ) {
        let database = Database::from_pool(pool.clone());
        let mut metered = rating("Metered Paper", None);
        metered.paywall_model = Some("metered".to_owned());
        let mut freemium = rating("Freemium Paper", None);
        freemium.paywall_model = Some("freemium".to_owned());
        database
            .sync_source_ratings(&[metered, freemium])
            .await
            .expect("sync");
        let article = |url: &str, source: &str| crate::ArticleUpsert {
            url: url.to_owned(),
            title: "T".to_owned(),
            source: source.to_owned(),
            country: None,
            summary: None,
            image_url: None,
            published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, 2)
                .expect("date")
                .and_hms_opt(8, 0, 0)
                .expect("time"),
            category: None,
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
        };
        let ids = database
            .upsert_articles(&[
                article("https://e.org/a", "Metered Paper"),
                article("https://e.org/b", "Metered Paper"),
                article("https://e.org/c", "Freemium Paper"),
            ])
            .await
            .expect("articles");
        sqlx::query(
            "UPDATE articles SET paywall_status = 'free', paywall_source = 'markup' WHERE id = $1",
        )
        .bind(ids["https://e.org/b"])
        .execute(&pool)
        .await
        .expect("observed status");
        let wanted: Vec<i64> = ids.values().map(|id| i64::from(*id)).collect();
        let rows = database
            .load_blindspot_articles(&wanted)
            .await
            .expect("rows");
        let status = |url: &str| {
            rows.iter()
                .find(|row| row.id == i64::from(ids[url]))
                .expect("row")
                .paywall_status
                .clone()
        };
        assert_eq!(
            status("https://e.org/a").as_deref(),
            Some("metered"),
            "catalog fallback"
        );
        assert_eq!(
            status("https://e.org/b").as_deref(),
            Some("free"),
            "observed wins"
        );
        assert_eq!(
            status("https://e.org/c"),
            None,
            "freemium is neither paywalled nor free"
        );
    }
}
