//! Reader-facing entity context read from Wikidata, Wikimedia Commons and English Wikipedia.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::FromRow;

use crate::Database;

/// One labelled fact, such as "Born: 1931-03-11" or "Citizenship: Australia, United States".
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct ProfileFact {
    pub property: String,
    pub label: String,
    pub values: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityProfileWrite {
    pub entity_id: String,
    pub qid: String,
    pub description: Option<String>,
    pub image_file: Option<String>,
    pub image_thumb_url: Option<String>,
    pub image_page_url: Option<String>,
    pub image_artist: Option<String>,
    pub image_license: Option<String>,
    pub facts: Vec<ProfileFact>,
    pub official_website: Option<String>,
    pub wikipedia_title: Option<String>,
    pub wikipedia_extract: Option<String>,
}

#[derive(Clone, Debug, FromRow)]
pub struct EntityProfileRow {
    pub entity_id: String,
    pub qid: String,
    pub description: Option<String>,
    pub image_file: Option<String>,
    pub image_thumb_url: Option<String>,
    pub image_page_url: Option<String>,
    pub image_artist: Option<String>,
    pub image_license: Option<String>,
    pub facts: Json<Vec<ProfileFact>>,
    pub official_website: Option<String>,
    pub wikipedia_title: Option<String>,
    pub wikipedia_extract: Option<String>,
    pub fetched_at: DateTime<Utc>,
}

const PROFILE_COLUMNS: &str = "SELECT p.entity_id, p.qid, p.description, p.image_file, \
     p.image_thumb_url, p.image_page_url, p.image_artist, p.image_license, p.facts, \
     p.official_website, p.wikipedia_title, p.wikipedia_extract, p.fetched_at FROM entity_profiles p";

/// Photo and description for a list row, keyed by entity id or catalog source name.
#[derive(Clone, Debug, FromRow)]
pub struct ProfileSummaryRow {
    pub key: String,
    pub thumb_url: Option<String>,
    pub description: Option<String>,
}

impl Database {
    /// Profiles of the given evidence entities, and of the Wikidata items found for the given
    /// catalog outlets.
    pub async fn profile_summaries(
        &self,
        entity_ids: &[String],
        source_names: &[String],
    ) -> Result<Vec<ProfileSummaryRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT p.entity_id AS key, p.image_thumb_url AS thumb_url, p.description \
             FROM entity_profiles p WHERE p.entity_id IN (SELECT value FROM json_each($1)) \
             UNION ALL \
             SELECT o.source_name, p.image_thumb_url, p.description \
             FROM outlet_qids o JOIN entity_profiles p ON p.qid = o.qid \
             WHERE o.source_name IN (SELECT value FROM json_each($2))",
        )
        .bind(sqlx::types::Json(entity_ids))
        .bind(sqlx::types::Json(source_names))
        .fetch_all(&self.reader)
        .await
    }

    /// Entities with a Wikidata item whose profile is missing or older than `stale_days`, missing
    /// first: `(entity id, qid)`.
    pub async fn entities_needing_profile(
        &self,
        stale_days: i32,
        limit: i64,
    ) -> Result<Vec<(String, String)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT x.entity_id, min(x.value) FROM entity_external_ids x \
             LEFT JOIN entity_profiles p ON p.entity_id = x.entity_id \
             WHERE x.scheme = 'wikidata_qid' \
               AND (p.entity_id IS NULL OR p.fetched_at < strftime('%Y-%m-%d %H:%M:%f000', 'now', '-' || $1 || ' days')) \
             GROUP BY x.entity_id, p.fetched_at \
             ORDER BY p.fetched_at NULLS FIRST, x.entity_id LIMIT $2",
        )
        .bind(stale_days)
        .bind(limit)
        .fetch_all(&self.reader)
        .await
    }

    pub async fn store_entity_profile(
        &self,
        profile: &EntityProfileWrite,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO entity_profiles (entity_id, qid, description, image_file, image_thumb_url, \
                 image_page_url, image_artist, image_license, facts, official_website, \
                 wikipedia_title, wikipedia_extract) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (entity_id) DO UPDATE SET qid = EXCLUDED.qid, \
                 description = EXCLUDED.description, image_file = EXCLUDED.image_file, \
                 image_thumb_url = EXCLUDED.image_thumb_url, image_page_url = EXCLUDED.image_page_url, \
                 image_artist = EXCLUDED.image_artist, image_license = EXCLUDED.image_license, \
                 facts = EXCLUDED.facts, official_website = EXCLUDED.official_website, \
                 wikipedia_title = EXCLUDED.wikipedia_title, \
                 wikipedia_extract = EXCLUDED.wikipedia_extract, fetched_at = strftime('%Y-%m-%d %H:%M:%f000', 'now')",
        )
        .bind(&profile.entity_id)
        .bind(&profile.qid)
        .bind(&profile.description)
        .bind(&profile.image_file)
        .bind(&profile.image_thumb_url)
        .bind(&profile.image_page_url)
        .bind(&profile.image_artist)
        .bind(&profile.image_license)
        .bind(Json(&profile.facts))
        .bind(&profile.official_website)
        .bind(&profile.wikipedia_title)
        .bind(&profile.wikipedia_extract)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    pub async fn entity_profile(
        &self,
        entity_id: &str,
    ) -> Result<Option<EntityProfileRow>, sqlx::Error> {
        sqlx::query_as(&format!("{PROFILE_COLUMNS} WHERE p.entity_id = $1"))
            .bind(entity_id)
            .fetch_optional(&self.reader)
            .await
    }

    /// The profile of the Wikidata item found for a catalog outlet, if one was read.
    pub async fn source_profile(
        &self,
        source_name: &str,
    ) -> Result<Option<EntityProfileRow>, sqlx::Error> {
        sqlx::query_as(&format!(
            "{PROFILE_COLUMNS} JOIN outlet_qids o ON o.qid = p.qid \
             WHERE o.source_name = $1 ORDER BY p.fetched_at DESC LIMIT 1"
        ))
        .bind(source_name)
        .fetch_optional(&self.reader)
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::{EntityProfileWrite, ProfileFact};
    use crate::Database;

    async fn entity_with_qid(database: &Database, name: &str, qid: &str) -> String {
        database
            .resolve_external_entity("wikidata_qid", qid, "person", name)
            .await
            .expect("resolve entity")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn missing_profiles_come_first_and_a_stored_profile_reads_back(pool: sqlx::SqlitePool) {
        let database = Database::from_pool(pool);
        let first = entity_with_qid(&database, "Rupert Murdoch", "Q171730").await;
        let second = entity_with_qid(&database, "Lachlan Murdoch", "Q1386389").await;
        let due = database
            .entities_needing_profile(30, 10)
            .await
            .expect("due list");
        assert_eq!(due.len(), 2);

        let profile = EntityProfileWrite {
            entity_id: first.clone(),
            qid: "Q171730".to_owned(),
            description: Some("Australian-born American media proprietor".to_owned()),
            facts: vec![ProfileFact {
                property: "P569".to_owned(),
                label: "Born".to_owned(),
                values: vec!["1931-03-11".to_owned()],
            }],
            ..EntityProfileWrite::default()
        };
        database
            .store_entity_profile(&profile)
            .await
            .expect("store profile");

        let due = database
            .entities_needing_profile(30, 10)
            .await
            .expect("due list");
        assert_eq!(due, [(second.clone(), "Q1386389".to_owned())]);
        let stored = database
            .entity_profile(&first)
            .await
            .expect("read")
            .expect("profile");
        assert_eq!(stored.description, profile.description);
        assert_eq!(stored.facts.0, profile.facts);

        sqlx::query("INSERT INTO outlet_qids (source_name, state, qid, candidates) VALUES ('Fox News', 'catalog', 'Q171730', '[]')")
            .execute(&database.pool)
            .await
            .expect("outlet qid");
        let by_source = database
            .source_profile("Fox News")
            .await
            .expect("read by source")
            .expect("source profile");
        assert_eq!(by_source.entity_id, first);
        assert!(database
            .source_profile("CNN")
            .await
            .expect("read")
            .is_none());

        let summaries = database
            .profile_summaries(&[first.clone(), second], &["Fox News".to_owned()])
            .await
            .expect("summaries");
        let keys: Vec<&str> = summaries.iter().map(|row| row.key.as_str()).collect();

        let placeholder = entity_with_qid(&database, "Q49653", "Q49653").await;
        assert!(database
            .replace_placeholder_name(&placeholder, "Q49653", "ARD")
            .await
            .expect("rename"));
        assert!(
            !database
                .replace_placeholder_name(&first, "Q171730", "Someone else")
                .await
                .expect("keep"),
            "a real name is never replaced"
        );
        assert_eq!(
            keys,
            [first.as_str(), "Fox News"],
            "an entity with no profile is absent"
        );
    }
}
