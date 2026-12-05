//! The SQLite schema: applying migrations and checking that a database is ready.
//!
//! SQLx migrations in `migrations/` are the only schema authority. `migrate` is an
//! explicit operator action; server startup only calls `check_schema_readiness`.

use sqlx::{FromRow, SqliteConnection, SqlitePool};

pub(crate) static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Tables the application cannot run without.
const REQUIRED_TABLES: &[&str] = &[
    "accepted_relationships",
    "adjudication_items",
    "archive_requests",
    "article_authors",
    "article_edges",
    "articles",
    "bookmarks",
    "calculation_traces",
    "claim_edges",
    "claim_evidence_links",
    "commodity_prices",
    "corpus_coverage_windows",
    "corrections",
    "country_resources",
    "document_snapshots",
    "entity_external_ids",
    "entity_resolutions",
    "event_clusters",
    "evidence_claims",
    "evidence_documents",
    "evidence_entities",
    "evidence_ingest_runs",
    "evidence_observations",
    "external_material_events",
    "extracted_claims",
    "gdelt_events",
    "highlights",
    "identity_edges",
    "image_cache",
    "liked_articles",
    "material_interest_analyses",
    "measurement_validation_cards",
    "organizations",
    "preferences",
    "preregistrations",
    "proof_runs",
    "reading_queue",
    "reading_shelves",
    "relationship_claim_links",
    "reporter_claims",
    "reporters",
    "search_history",
    "source_analysis_scores",
    "source_catalog",
    "source_claim_evidence",
    "source_claims",
    "source_coverage_stats",
    "source_credibility",
    "source_lineage",
    "source_metadata",
    "story_clusters",
    "topic_blind_spots",
    "topic_cluster_snapshots",
    "trade_flows",
    "verification_cache",
    "wiki_index_status",
];

/// Schema state found before a migration run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MigrationSource {
    /// The database file had no tables.
    Empty,
    /// The database already had SQLx migration history.
    Sqlx,
}

/// Result of applying the current SQLx migration set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MigrationReport {
    pub source: MigrationSource,
    pub latest_version: i64,
}

/// A rejected database state or failure while applying SQLx migrations.
#[derive(Debug)]
pub enum MigrationError {
    Database(sqlx::Error),
    Runner(sqlx::migrate::MigrateError),
    Readiness(SchemaReadinessError),
    UnsupportedState(&'static str),
}

impl std::fmt::Display for MigrationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => {
                write!(formatter, "database migration preflight failed: {error}")
            }
            Self::Runner(error) => write!(formatter, "SQLx migration runner failed: {error}"),
            Self::Readiness(error) => write!(
                formatter,
                "schema readiness failed after migration: {error}"
            ),
            Self::UnsupportedState(reason) => {
                write!(formatter, "unsupported database schema state: {reason}")
            }
        }
    }
}

impl std::error::Error for MigrationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::Runner(error) => Some(error),
            Self::Readiness(error) => Some(error),
            Self::UnsupportedState(_) => None,
        }
    }
}

/// Why an already-running application cannot use the current schema.
#[derive(Debug)]
pub enum SchemaReadinessError {
    Database(sqlx::Error),
    MigrationHistoryMissing,
    MigrationHistoryMismatch,
    /// Every applied migration is known, but newer ones have not been applied yet.
    MigrationsPending,
    RequiredTableMissing,
}

impl std::fmt::Display for SchemaReadinessError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Database(error) => {
                return write!(formatter, "schema readiness query failed: {error}")
            }
            Self::MigrationHistoryMissing => "SQLx migration history is missing",
            Self::MigrationHistoryMismatch => "SQLx migration history is incomplete or unknown",
            Self::MigrationsPending => {
                "database schema is behind this build; run `thesis-server migrate`"
            }
            Self::RequiredTableMissing => "one or more required application tables are missing",
        })
    }
}

impl std::error::Error for SchemaReadinessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug, FromRow)]
struct AppliedMigrationRow {
    version: i64,
    success: bool,
    checksum: Vec<u8>,
}

/// How much of the migration set the applied history must cover.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryRule {
    /// Every known migration applied: the schema is ready for use.
    Complete,
    /// A known prefix is enough: migrating brings the schema up to date.
    KnownPrefix,
}

pub(crate) async fn migrate(pool: &SqlitePool) -> Result<MigrationReport, MigrationError> {
    let mut connection = pool.acquire().await.map_err(MigrationError::Database)?;
    let source = inspect_source(&mut connection).await?;
    let latest_version = MIGRATOR
        .iter()
        .last()
        .map(|migration| migration.version)
        .ok_or(MigrationError::UnsupportedState(
            "the SQLx migration set is empty",
        ))?;
    MIGRATOR
        .run_direct(&mut *connection)
        .await
        .map_err(MigrationError::Runner)?;
    check_on(&mut connection, HistoryRule::Complete)
        .await
        .map_err(MigrationError::Readiness)?;
    Ok(MigrationReport {
        source,
        latest_version,
    })
}

pub(crate) async fn check_readiness(pool: &SqlitePool) -> Result<(), SchemaReadinessError> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(SchemaReadinessError::Database)?;
    check_on(&mut connection, HistoryRule::Complete).await
}

async fn inspect_source(
    connection: &mut SqliteConnection,
) -> Result<MigrationSource, MigrationError> {
    if table_exists(connection, "_sqlx_migrations")
        .await
        .map_err(MigrationError::Database)?
    {
        check_on(connection, HistoryRule::KnownPrefix)
            .await
            .map_err(MigrationError::Readiness)?;
        return Ok(MigrationSource::Sqlx);
    }
    let tables = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(MigrationError::Database)?;
    if tables != 0 {
        return Err(MigrationError::UnsupportedState(
            "the database has tables but no SQLx migration history",
        ));
    }
    Ok(MigrationSource::Empty)
}

async fn table_exists(connection: &mut SqliteConnection, name: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = $1)",
    )
    .bind(name)
    .fetch_one(&mut *connection)
    .await
}

async fn check_on(
    connection: &mut SqliteConnection,
    rule: HistoryRule,
) -> Result<(), SchemaReadinessError> {
    if !history_is_complete(connection, rule).await? {
        return Ok(());
    }
    let missing = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM json_each($1) AS expected \
         WHERE NOT EXISTS (SELECT 1 FROM sqlite_schema \
             WHERE type = 'table' AND name = expected.value)",
    )
    .bind(sqlx::types::Json(REQUIRED_TABLES))
    .fetch_one(&mut *connection)
    .await
    .map_err(SchemaReadinessError::Database)?;
    if missing != 0 {
        return Err(SchemaReadinessError::RequiredTableMissing);
    }
    Ok(())
}

async fn history_is_complete(
    connection: &mut SqliteConnection,
    rule: HistoryRule,
) -> Result<bool, SchemaReadinessError> {
    if !table_exists(connection, "_sqlx_migrations")
        .await
        .map_err(SchemaReadinessError::Database)?
    {
        return Err(SchemaReadinessError::MigrationHistoryMissing);
    }
    let applied = sqlx::query_as::<_, AppliedMigrationRow>(
        "SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version",
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(SchemaReadinessError::Database)?;
    let known = MIGRATOR.iter().len();
    let matches_known = applied
        .iter()
        .zip(MIGRATOR.iter())
        .all(|(record, migration)| {
            record.version == migration.version
                && record.success
                && record.checksum.as_slice() == migration.checksum.as_ref()
        });
    if applied.len() > known || !matches_known {
        return Err(SchemaReadinessError::MigrationHistoryMismatch);
    }
    if applied.len() < known {
        return match rule {
            HistoryRule::Complete => Err(SchemaReadinessError::MigrationsPending),
            HistoryRule::KnownPrefix => Ok(false),
        };
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{MigrationError, MigrationSource, SchemaReadinessError, MIGRATOR};
    use crate::Database;
    use sqlx::SqlitePool;

    #[sqlx::test(migrations = false)]
    async fn empty_database_migrates_completely_and_is_idempotent(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        let first = database.migrate().await.expect("empty database migrates");
        assert_eq!(first.source, MigrationSource::Empty);
        assert_eq!(
            first.latest_version,
            MIGRATOR.iter().last().expect("a migration").version
        );
        database
            .check_schema_readiness()
            .await
            .expect("migrated schema is ready");

        let required_article_columns = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM pragma_table_info('articles') \
             WHERE name IN ('title', 'source', 'published_at', 'url') AND \"notnull\" = 1",
        )
        .fetch_one(&pool)
        .await
        .expect("article columns are inspectable");
        assert_eq!(required_article_columns, 4);
        let seeded = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM source_credibility")
            .fetch_one(&pool)
            .await
            .expect("seeded credibility rows are readable");
        assert_eq!(seeded, 21);

        let second = database.migrate().await.expect("repeat migration is safe");
        assert_eq!(second.source, MigrationSource::Sqlx);
    }

    #[sqlx::test(migrations = false)]
    async fn source_catalog_conflicts_only_on_exact_name(pool: SqlitePool) {
        Database::from_pool(pool.clone())
            .migrate()
            .await
            .expect("database migrates");
        let insert = "INSERT INTO source_catalog \
            (name, url, category, country, source_type, funding_type, bias_rating, \
             ownership_label, factual_reporting) \
            VALUES ($1, $2, 'news', 'US', 'rss', 'private', 'center', 'owner', 'unknown')";
        for name in ["Wire A", "Wire B", "wire a"] {
            sqlx::query(insert)
                .bind(name)
                .bind("https://shared.example/feed")
                .execute(&pool)
                .await
                .expect("same URL and case-distinct names are allowed");
        }
        let duplicate = sqlx::query(insert)
            .bind("Wire A")
            .bind("https://different.example/feed")
            .execute(&pool)
            .await;
        assert!(
            matches!(duplicate, Err(sqlx::Error::Database(error)) if error.is_unique_violation())
        );
    }

    #[sqlx::test(migrations = false)]
    async fn tables_without_history_are_rejected(pool: SqlitePool) {
        sqlx::query("CREATE TABLE stray (id INTEGER)")
            .execute(&pool)
            .await
            .expect("stray table is created");
        assert!(matches!(
            Database::from_pool(pool).migrate().await,
            Err(MigrationError::UnsupportedState(_))
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn readiness_rejects_migration_checksum_drift(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        database.migrate().await.expect("database migrates");
        sqlx::query("UPDATE _sqlx_migrations SET checksum = zeroblob(48) WHERE version = $1")
            .bind(MIGRATOR.iter().next().expect("a migration").version)
            .execute(&pool)
            .await
            .expect("checksum is changed");
        assert!(matches!(
            database.check_schema_readiness().await,
            Err(SchemaReadinessError::MigrationHistoryMismatch)
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn migrate_upgrades_a_schema_that_is_behind_this_build(pool: SqlitePool) {
        let behind = sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(MIGRATOR.iter().take(1).cloned().collect()),
            ..sqlx::migrate::Migrator::DEFAULT
        };
        behind.run(&pool).await.expect("older migrations apply");
        let database = Database::from_pool(pool);
        assert!(matches!(
            database.check_schema_readiness().await,
            Err(SchemaReadinessError::MigrationsPending)
        ));
        let report = database.migrate().await.expect("behind schema upgrades");
        assert_eq!(report.source, MigrationSource::Sqlx);
        database
            .check_schema_readiness()
            .await
            .expect("upgraded schema is ready");
    }

    #[sqlx::test(migrations = false)]
    async fn readiness_rejects_missing_required_table(pool: SqlitePool) {
        let database = Database::from_pool(pool.clone());
        database.migrate().await.expect("database migrates");
        sqlx::query("DROP TABLE source_catalog")
            .execute(&pool)
            .await
            .expect("a required table is removed");
        assert!(matches!(
            database.check_schema_readiness().await,
            Err(SchemaReadinessError::RequiredTableMissing)
        ));
    }

    /// One text form for every timestamp column: a bound chrono value is stored with six fraction
    /// digits, reads back equal whatever its type, and any other form is
    /// refused.
    #[sqlx::test(migrations = "./migrations")]
    async fn timestamps_have_one_text_form(pool: SqlitePool) {
        let whole_second = chrono::NaiveDate::from_ymd_opt(2026, 10, 2)
            .and_then(|date| date.and_hms_nano_opt(8, 0, 0, 0))
            .expect("time");
        let insert =
            "INSERT INTO articles (title, source, url, published_at) VALUES ('T', 'S', $1, $2)";
        sqlx::query(insert)
            .bind("https://e.org/bound")
            .bind(whole_second)
            .execute(&pool)
            .await
            .expect("bound value");
        let (stored, back): (String, chrono::NaiveDateTime) = sqlx::query_as(
            "SELECT published_at, published_at FROM articles WHERE url = 'https://e.org/bound'",
        )
        .fetch_one(&pool)
        .await
        .expect("stored");
        assert_eq!(stored, "2026-10-02 08:00:00.000000");
        let equal: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM articles WHERE published_at = $1")
                .bind(back)
                .fetch_one(&pool)
                .await
                .expect("rebound");
        assert_eq!(equal, 1, "a value read back and bound again compares equal");
        let zoned = whole_second.and_utc();
        let (same, before): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE published_at = $1), \
                    COUNT(*) FILTER (WHERE published_at < $1) FROM articles",
        )
        .bind(zoned)
        .fetch_one(&pool)
        .await
        .expect("zoned bind");
        assert_eq!(
            (same, before),
            (1, 0),
            "a DateTime<Utc> compares with a NaiveDateTime by time"
        );

        for other_form in [
            "2026-10-02 08:00:00",
            "2026-10-02 08:00:00.000",
            "2026-10-02T08:00:00.000000",
            "2026-10-02 08:00:00.000000+00:00",
            "2026-10-02",
        ] {
            let refused = sqlx::query(insert)
                .bind(format!("https://e.org/{other_form}"))
                .bind(other_form)
                .execute(&pool)
                .await
                .expect_err(other_form);
            assert!(
                refused.to_string().contains("CHECK"),
                "{other_form}: {refused}"
            );
        }
    }

    /// Methods that only read use the reader pool; a write sent there fails instead of
    /// queueing behind the single writer connection unnoticed.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_reader_pool_refuses_writes(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let refused = sqlx::query("DELETE FROM articles")
            .execute(&database.reader)
            .await
            .expect_err("the reader is read-only");
        assert!(refused.to_string().contains("readonly"), "{refused}");
    }
}
