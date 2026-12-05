//! Publication entities for catalog outlets and their identifier bridges (plan 05 sections 4.2
//! and 4.3). One entity per catalog base name, keyed by the outlet's stable catalog key.

use crate::{sha256_hex, Database};

/// One catalog outlet to write as a `publication` entity.
#[derive(Clone, Debug)]
pub struct PublicationWrite {
    pub source_name: String,
    /// The stable `outlet:` key of the catalog name.
    pub catalog_key: String,
    pub domain: Option<String>,
    /// A Wikidata item for the outlet, if one was stated, matched or reviewed.
    pub qid: Option<String>,
}

/// What a sync changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PublicationCounts {
    pub entities_created: u64,
    pub identifiers_added: u64,
    /// A Wikidata item already belongs to another entity; a merge candidate was proposed instead.
    pub qid_collisions: u64,
}

/// Deterministic entity id for a catalog key.
pub fn publication_entity_id(catalog_key: &str) -> String {
    let digest = sha256_hex(format!("publication|{catalog_key}").as_bytes());
    format!("ent_{}", &digest[..16])
}

impl Database {
    /// Create or refresh publication entities and attach `rss_catalog_key`, `domain` and
    /// `wikidata_qid` identifiers. Entities never merge by name: an identifier that already
    /// belongs to another entity is left there and recorded as a candidate resolution.
    pub async fn sync_catalog_publications(
        &self,
        rows: &[PublicationWrite],
    ) -> Result<PublicationCounts, sqlx::Error> {
        let mut counts = PublicationCounts::default();
        let mut transaction = self.pool.begin().await?;
        for row in rows {
            let entity_id = publication_entity_id(&row.catalog_key);
            // The transaction holds the only writer connection, so this check cannot race.
            let existed: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM evidence_entities WHERE id = $1)")
                    .bind(&entity_id)
                    .fetch_one(&mut *transaction)
                    .await?;
            sqlx::query(
                "INSERT INTO evidence_entities (id, record_kind, entity_kind, canonical_name, \
                     status, privacy_scope, created_at, updated_at) \
                 VALUES ($1, 'publication', 'publication', $2, 'accepted', 'public', \
                     strftime('%Y-%m-%d %H:%M:%f000', 'now'), strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
                 ON CONFLICT (id) DO UPDATE SET canonical_name = EXCLUDED.canonical_name, \
                     updated_at = strftime('%Y-%m-%d %H:%M:%f000', 'now')",
            )
            .bind(&entity_id)
            .bind(&row.source_name)
            .execute(&mut *transaction)
            .await?;
            counts.entities_created += u64::from(!existed);

            let identifiers = [
                ("rss_catalog_key", Some(row.catalog_key.as_str())),
                ("domain", row.domain.as_deref()),
                ("wikidata_qid", row.qid.as_deref()),
            ];
            for (scheme, value) in identifiers {
                let Some(value) = value else { continue };
                let added = sqlx::query(
                    "INSERT INTO entity_external_ids (entity_id, scheme, value, merge_authority, created_at) \
                     VALUES ($1, $2, $3, 'candidate_only', strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
                     ON CONFLICT (scheme, value) DO NOTHING",
                )
                .bind(&entity_id)
                .bind(scheme)
                .bind(value)
                .execute(&mut *transaction)
                .await?
                .rows_affected();
                counts.identifiers_added += added;
                if added == 0 && scheme == "wikidata_qid" {
                    let owner: Option<String> = sqlx::query_scalar(
                        "SELECT entity_id FROM entity_external_ids WHERE scheme = $1 AND value = $2",
                    )
                    .bind(scheme)
                    .bind(value)
                    .fetch_optional(&mut *transaction)
                    .await?;
                    if let Some(owner) = owner.filter(|owner| *owner != entity_id) {
                        let (left, right) = if owner < entity_id {
                            (owner, entity_id.clone())
                        } else {
                            (entity_id.clone(), owner)
                        };
                        let proposed = sqlx::query(
                            "INSERT INTO entity_resolutions (id, left_entity_id, right_entity_id, \
                                 decision, status, created_at) \
                             VALUES ($1, $2, $3, 'same_wikidata_item', 'candidate', \
                                 strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
                             ON CONFLICT DO NOTHING",
                        )
                        .bind(format!(
                            "res_{}",
                            &sha256_hex(format!("{left}|{right}|{value}").as_bytes())[..16]
                        ))
                        .bind(&left)
                        .bind(&right)
                        .execute(&mut *transaction)
                        .await?
                        .rows_affected();
                        counts.qid_collisions += proposed;
                    }
                }
            }
        }
        transaction.commit().await?;
        Ok(counts)
    }

    /// The publication entity holding the `rss_catalog_key` identifier `catalog_key`, if the
    /// publication entities job has created it.
    pub async fn publication_entity_for_catalog_key(
        &self,
        catalog_key: &str,
    ) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT entity_id FROM entity_external_ids \
             WHERE scheme = 'rss_catalog_key' AND value = $1",
        )
        .bind(catalog_key)
        .fetch_optional(&self.reader)
        .await
    }

    /// Publication entities and how many carry a Wikidata item.
    pub async fn publication_counts(&self) -> Result<(i64, i64), sqlx::Error> {
        sqlx::query_as(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE EXISTS (SELECT 1 FROM entity_external_ids x \
                 WHERE x.entity_id = e.id AND x.scheme = 'wikidata_qid')) \
             FROM evidence_entities e WHERE e.record_kind = 'publication'",
        )
        .fetch_one(&self.reader)
        .await
    }
}

#[cfg(test)]
mod tests {
    use sqlx::SqlitePool;

    use super::{publication_entity_id, PublicationCounts, PublicationWrite};
    use crate::Database;

    fn outlet(name: &str, key: &str, qid: Option<&str>) -> PublicationWrite {
        PublicationWrite {
            source_name: name.to_owned(),
            catalog_key: key.to_owned(),
            domain: Some(format!("{}.org", name.to_lowercase())),
            qid: qid.map(str::to_owned),
        }
    }

    #[test]
    fn entity_ids_are_deterministic_and_distinct_per_catalog_key() {
        assert_eq!(
            publication_entity_id("outlet:a"),
            publication_entity_id("outlet:a")
        );
        assert_ne!(
            publication_entity_id("outlet:a"),
            publication_entity_id("outlet:b")
        );
        assert!(publication_entity_id("outlet:a").starts_with("ent_"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn sync_is_idempotent_and_a_shared_item_becomes_a_candidate_not_a_merge(
        pool: SqlitePool,
    ) {
        let database = Database::from_pool(pool.clone());
        let rows = [
            outlet("Alpha", "outlet:1", Some("Q1")),
            outlet("Beta", "outlet:2", Some("Q1")),
            outlet("Gamma", "outlet:3", None),
        ];
        let first = database
            .sync_catalog_publications(&rows)
            .await
            .expect("first");
        assert_eq!(first.entities_created, 3);
        assert_eq!(first.qid_collisions, 1);
        assert_eq!(
            first.identifiers_added,
            3 + 3 + 1,
            "keys, domains, and one winning item"
        );

        let again = database
            .sync_catalog_publications(&rows)
            .await
            .expect("again");
        assert_eq!(again, PublicationCounts::default());
        let (publications, with_qid) = database.publication_counts().await.expect("counts");
        assert_eq!((publications, with_qid), (3, 1));
        let proposals: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM entity_resolutions WHERE status = 'candidate'",
        )
        .fetch_one(&pool)
        .await
        .expect("proposals");
        assert_eq!(proposals, 1);
        let entities: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM evidence_entities")
            .fetch_one(&pool)
            .await
            .expect("entities");
        assert_eq!(entities, 3, "nothing merged by name or by shared item");
        assert_eq!(
            database
                .publication_entity_for_catalog_key("outlet:3")
                .await
                .expect("lookup"),
            Some(publication_entity_id("outlet:3"))
        );
        assert_eq!(
            database
                .publication_entity_for_catalog_key("outlet:missing")
                .await
                .expect("lookup"),
            None
        );
    }
}
