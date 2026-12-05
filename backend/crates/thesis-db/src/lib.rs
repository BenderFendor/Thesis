mod alias_links;
mod alias_resolution;
mod analytics;
mod article_ingest;
mod article_persistence;
mod atlas;
mod byline_observations;
mod byline_reads;
mod capture;
mod claim_record;
mod corporate_ingest;
mod disclosure_ingest;
mod discovery;
mod embeddings;
mod entity_profiles;
mod fts;
mod funding;
mod funding_inputs;
mod head_metadata;
mod highlights;
mod image_cache;
mod ingest_runs;
mod job_runs;
mod library;
mod material_interest;
mod news;
mod news_by_country;
mod outlet_qids;
mod ownership_interest;
mod preferences;
pub mod proof_corpus_replay;
mod publications;
mod reading_queue;
mod relationships;
mod research_documents;
mod review;
mod schema;
mod search_index;
mod snapshot;
mod source_ratings;
mod spine;
mod verification_cache;
mod wiki;
mod wiki_jobs;
pub use alias_links::{
    AliasLinkWrite, AliasProfileRow, DecisionOutcome, ReviewItemRecord, ReviewItemWrite,
    ALIAS_LINK_REVIEW,
};
pub use alias_resolution::{ResolutionWrite, ResolveCandidate};
pub use analytics::{
    BlindspotArticleRecord, BlindspotSourceArticleRecord, DailyArticleCoverageRecord,
    GdeltArticleCountRecord, GdeltEventRecord, GdeltEventUpsert, GdeltStatsRecord,
    SourceCoverageStatsWrite, TopicClusterSnapshotRecord,
};
pub use article_persistence::ArticleUpsert;
pub use atlas::{
    AtlasDocumentRecord, AtlasEntityDetailData, AtlasEvidenceClaimRecord,
    AtlasLegacyOrganizationRecord, AtlasMediaMeasurementData, AtlasObservationRecord,
    AtlasProjectionData, AtlasReporterDetailRecord, AtlasReporterOwnershipEdgeRecord,
    AtlasSnapshotRecord, AtlasSourceClaimRecord, CalculationTraceRecord, CalculationTraceWrite,
    MaterializeClaimError, RelationshipProofClaim, RelationshipProofData,
    RelationshipProofEndpoint, RelationshipProofLoadError,
};
pub use byline_observations::{BylineBacklogRow, BylineCounts, BylineObservationWrite};
pub use byline_reads::{
    BylineArticleRow, BylineFilter, BylineRow, CoAuthorRow, LinkedAliasRow, ResolutionRow,
};
pub use capture::CapturedEvidence;
pub use claim_record::{ClaimEvidenceRecord, ClaimRecord};
pub use discovery::{
    ArticleRecordById, DiscoveryArticleRecord, PersistedStoryLineage,
    StoryLineageArticleEdgeRecord, StoryLineageArticleEdgeWrite, StoryLineageArticleRef,
    StoryLineageClaimEdgeRecord, StoryLineageClaimEdgeWrite, StoryLineageClaimKey,
    StoryLineageClaimRecord, StoryLineageClaimWrite, StoryLineageCorrectionRecord,
    StoryLineageRecord, StoryLineageWrite,
};
pub use embeddings::{decode_vector, encode_vector, EmbeddingBacklogRow, StoredEmbedding};
pub use entity_profiles::{EntityProfileRow, EntityProfileWrite, ProfileFact, ProfileSummaryRow};
pub use funding::{
    FunderDisclosureRecord, FundingEvidenceRecord, FundingSourceCacheRecord,
    FundingSourceCacheWrite,
};
pub use funding_inputs::{DominantStream, OwnershipInputs, OwnershipLinkRow};
pub use head_metadata::{HeadFetchCandidate, HeadMetadataWrite};
pub use highlights::{
    HighlightCreate, HighlightError, HighlightPatch, HighlightRecord, DEFAULT_HIGHLIGHT_USER_ID,
};
pub use image_cache::{ImageCacheRecord, ImageCacheStats};
pub use ingest_runs::WikiIngestRunRecord;
pub use job_runs::{JobRunOutcome, JobRunRecord, JobRunStatus};
pub use library::{LibraryError, SavedArticleCreateResult, SavedArticleItem, SavedArticleRecord};
pub use material_interest::{
    WikiMaterialAnalysisScore, WikiMaterialCommodityContext, WikiMaterialCountryResource,
    WikiMaterialGdeltContext, WikiMaterialInterestSnapshot, WikiMaterialOrganization,
    WikiMaterialSourceOwnerInterests, WikiMaterialTradeFlow, WikiMaterialTradePair,
    WikiMaterialTradeProduct,
};
pub use news::{
    ArticleChromaMapping, DebugArticlePage, DebugArticleRecord, DebugArticleRequest,
    ImageBackfillArticle, ImageBackfillSource, ImageBackfillUpdate, MentionedCountryArticle,
    MentionedCountryUpdate, NewsArticleRecord, NewsCursor, NewsFilter, NewsIndexRequest, NewsPage,
    NewsPageRequest, NewsSortOrder, RecentNewsRequest, SearchArticleRecord, SourceRating,
};
pub use news_by_country::{
    CountryArticlePage, CountryArticleRecord, CountryCountSnapshot, CountryMatchKind,
    CountrySummary, CountryView,
};
pub use outlet_qids::{OutletQidRow, OutletQidWrite, QidCounts, QID_MATCH_REVIEW};
pub use ownership_interest::OwnershipEdgeLoadError;
pub use publications::{publication_entity_id, PublicationCounts, PublicationWrite};
pub use reading_queue::{
    DailyDigestRecord, QueueOverviewRecord, ReadingQueueCreate, ReadingQueueError,
    ReadingQueueItemRecord, ReadingQueueUpdate, ReadingShelfCreate, ReadingShelfRecord,
    ReadingShelfUpdate,
};
pub use relationships::RelationshipRecord;
pub use research_documents::{ResearchDocumentRecord, ResearchDocumentWrite};
pub use review::{
    ClaimReviewOutcome, ClaimReviewResult, EntityMergeReviewOutcome, ReviewItemById,
    ReviewSnapshotRecord, CLAIM_REVIEW, ENTITY_MERGE_REVIEW,
};
pub use schema::{MigrationError, MigrationReport, MigrationSource, SchemaReadinessError};
pub use search_index::{SearchIndexArticle, SearchIndexArticleWithRevision};
pub use snapshot::{inspect_snapshot, newest_migration, SnapshotSummary};
pub use source_ratings::SourceRatingWrite;
pub use spine::{stable_hash, SpineDocument, SpineStatement, StatementObject, StatementOutcome};
/// The SQLx version whose types (`Error`, `types::Json`) appear in this crate's API.
pub use sqlx;
pub use verification_cache::{
    verification_claim_hash, VerificationCacheRecord, VerificationCacheWrite,
};
pub use wiki::{
    sha256_hex, FundingBiasCatalogOutlet, FundingBiasSample, PersistedSourceCatalogRecord,
    SourceCatalogPromotion, WikiArticleAuthorLinkInput, WikiArticleBehaviorStats,
    WikiCredibilityOrganizationRecord, WikiFundingBiasData, WikiFundingBiasTrace,
    WikiFundingPreregistration, WikiGdeltCredibilityStats, WikiIndexStatusRecord,
    WikiOrganizationRecord, WikiOrganizationResearchRecord, WikiOrganizationWriteRecord,
    WikiReporterArticleRecord, WikiReporterBylineSummaryRecord, WikiReporterCardRecord,
    WikiReporterDossierData, WikiReporterDossierRecord, WikiReporterProfileWriteRecord,
    WikiReporterResearchRecord, WikiSourceAnalysisScoreInput, WikiSourceAnalysisScoreRecord,
    WikiSourceClaimEvidenceInput, WikiSourceClaimEvidenceRecord, WikiSourceClaimInput,
    WikiSourceClaimRecord, WikiSourceClaimWithEvidence, WikiSourceCredibilityData,
    WikiSourceCredibilityMetadataRecord, WikiSourceCredibilityRecord,
    WikiSourceLedgerArticleRecord, WikiSourceLedgerData, WikiSourceLedgerRelationCount,
    WikiSourceMetadataRecord, WikiSourceOrganizationRecord, WikiSourceReporterSummaryRecord,
    WikiUnresolvedAuthorArticle, WikiUnresolvedAuthorCandidate,
};
pub use wiki_jobs::{WikiIndexJob, WikiIndexKind};

use chrono::{DateTime, NaiveDateTime, Utc};
use std::collections::{BTreeSet, HashMap};

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{FromRow, SqlitePool};
use thesis_evidence::ownership::OwnershipEdge;
use thesis_evidence::ObservationEvidence;

/// Read connections kept open besides the single writer.
const READER_CONNECTIONS: u32 = 8;
/// How long a statement waits for a lock before failing with `SQLITE_BUSY`.
const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The application's SQLite database.
///
/// SQLite runs one write transaction at a time, so writes share one connection
/// (`pool`) and queue in Rust instead of failing with `SQLITE_BUSY`. Queries that
/// only read use `reader`, whose connections are opened read-only, so a write sent
/// there fails with `SQLITE_READONLY`. In WAL mode readers do not wait for the
/// writer. See `docs/plans/android/00-plan.md`.
#[derive(Clone)]
pub struct Database {
    pool: SqlitePool,
    reader: SqlitePool,
}

pub(crate) fn empty_json_array() -> sqlx::types::Json<serde_json::Value> {
    sqlx::types::Json(serde_json::Value::Array(Vec::new()))
}

#[derive(Clone, Debug)]
pub struct ClaimEvidence {
    pub predicate: String,
    pub observations: Vec<ObservationEvidence>,
}

#[derive(Debug, FromRow)]
struct ClaimRow {
    predicate: String,
    evidence_class: String,
}

#[derive(Debug, FromRow)]
struct ObservationRow {
    observation_id: String,
    entailment: String,
    reviewed_by: Option<String>,
    evidence_class: Option<String>,
    document_id: Option<String>,
}

#[derive(Debug, FromRow)]
struct LineageRow {
    parent_document_id: String,
    child_document_id: String,
}

impl Database {
    /// Use `pool` as the writer and open a read-only reader pool on the same database, as
    /// [`Database::connect`] does, so a write sent to the reader fails in tests as well. (An
    /// in-memory database ignores the read-only flag.)
    pub fn from_pool(pool: SqlitePool) -> Self {
        let reader_options = (*pool.connect_options()).clone().read_only(true);
        let reader = SqlitePoolOptions::new()
            .max_connections(READER_CONNECTIONS)
            .connect_lazy_with(reader_options);
        Self { pool, reader }
    }

    /// Open (creating if needed) the database at a `sqlite:` URL or file path.
    pub async fn connect(database_url: &str) -> Result<Self, sqlx::Error> {
        let options = connect_options(database_url)?;
        // The writer opens first: it creates the file and switches it to WAL mode.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options.clone().create_if_missing(true))
            .await?;
        let reader = SqlitePoolOptions::new()
            .max_connections(READER_CONNECTIONS)
            .connect_with(options.read_only(true))
            .await?;
        Ok(Self { pool, reader })
    }

    /// A database whose connections open on first use.
    pub fn connect_lazy(database_url: &str) -> Result<Self, sqlx::Error> {
        let options = connect_options(database_url)?;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_lazy_with(options.clone().create_if_missing(true));
        let reader = SqlitePoolOptions::new()
            .max_connections(READER_CONNECTIONS)
            .connect_lazy_with(options.read_only(true));
        Ok(Self { pool, reader })
    }

    /// Probe the database with a read-only query.
    pub async fn ping(&self) -> Result<(), sqlx::Error> {
        sqlx::query("SELECT 1").execute(&self.reader).await?;
        Ok(())
    }

    /// Close every clone of this database's connection pools.
    pub async fn close(&self) {
        self.pool.close().await;
        self.reader.close().await;
    }

    /// Apply SQLx migrations to an empty or SQLx-migrated database.
    ///
    /// This is an explicit operator action; server startup must use
    /// `check_schema_readiness` and must not invoke this method automatically.
    pub async fn migrate(&self) -> Result<MigrationReport, MigrationError> {
        schema::migrate(&self.pool).await
    }

    /// Verify that the database has the schema this build expects.
    pub async fn check_schema_readiness(&self) -> Result<(), SchemaReadinessError> {
        schema::check_readiness(&self.reader).await
    }

    pub async fn load_ownership_edges(&self) -> Result<Vec<OwnershipEdge>, OwnershipEdgeLoadError> {
        ownership_interest::load_ownership_edges(&self.reader).await
    }

    pub async fn load_claim_evidence(
        &self,
        claim_id: &str,
    ) -> Result<Option<ClaimEvidence>, sqlx::Error> {
        let Some(claim) = sqlx::query_as::<_, ClaimRow>(
            "SELECT predicate, evidence_class FROM evidence_claims WHERE id = $1",
        )
        .bind(claim_id)
        .fetch_optional(&self.reader)
        .await?
        else {
            return Ok(None);
        };

        let observations = sqlx::query_as::<_, ObservationRow>(
            "SELECT o.id AS observation_id, o.entailment, o.reviewed_by, \
                d.source_class AS evidence_class, d.id AS document_id \
         FROM evidence_observations o \
         JOIN claim_evidence_links ce ON ce.observation_id = o.id \
         LEFT JOIN document_snapshots s ON s.id = o.snapshot_id \
         LEFT JOIN evidence_documents d ON d.id = s.document_id \
         WHERE ce.claim_id = $1",
        )
        .bind(claim_id)
        .fetch_all(&self.reader)
        .await?;

        let lineage = sqlx::query_as::<_, LineageRow>(
            "SELECT parent_document_id, child_document_id FROM source_lineage",
        )
        .fetch_all(&self.reader)
        .await?;
        let mut parents: HashMap<String, BTreeSet<String>> = HashMap::new();
        for row in lineage {
            parents
                .entry(row.child_document_id)
                .or_default()
                .insert(row.parent_document_id);
        }

        let evidence = observations
            .into_iter()
            .filter_map(|row| {
                let document_id = row.document_id?;
                Some(ObservationEvidence {
                    observation_id: row.observation_id,
                    evidence_class: row
                        .evidence_class
                        .unwrap_or_else(|| claim.evidence_class.clone()),
                    root_id: lineage_root(&document_id, &parents),
                    entailment: row.entailment,
                    reviewed_by: row.reviewed_by,
                })
            })
            .collect::<Vec<_>>();

        Ok(Some(ClaimEvidence {
            predicate: claim.predicate,
            observations: evidence,
        }))
    }

    pub async fn load_claim_record(
        &self,
        claim_id: &str,
    ) -> Result<Option<ClaimRecord>, sqlx::Error> {
        claim_record::load_claim_record(&self.pool, claim_id).await
    }

    pub async fn list_relationships(
        &self,
        as_of: NaiveDateTime,
        known_at: NaiveDateTime,
        predicates: Option<Vec<String>>,
        entity_id: Option<String>,
    ) -> Result<Vec<RelationshipRecord>, sqlx::Error> {
        relationships::list_relationships(&self.pool, as_of, known_at, predicates, entity_id).await
    }
    pub async fn list_news_page(&self, request: NewsPageRequest) -> Result<NewsPage, sqlx::Error> {
        news::list_news_page(&self.reader, request).await
    }

    pub async fn list_news_index(
        &self,
        request: NewsIndexRequest,
    ) -> Result<Vec<NewsArticleRecord>, sqlx::Error> {
        news::list_news_index(&self.reader, request).await
    }

    pub async fn list_recent_news(
        &self,
        request: RecentNewsRequest,
    ) -> Result<NewsPage, sqlx::Error> {
        news::list_recent_news(&self.reader, request).await
    }

    pub async fn list_source_ratings(
        &self,
    ) -> Result<std::collections::HashMap<String, SourceRating>, sqlx::Error> {
        news::list_source_ratings(&self.reader).await
    }

    pub async fn load_country_counts(
        &self,
        since: DateTime<Utc>,
    ) -> Result<CountryCountSnapshot, sqlx::Error> {
        news_by_country::load_country_counts(&self.reader, since).await
    }

    pub async fn load_country_articles(
        &self,
        code: &str,
        view: CountryView,
        since: Option<DateTime<Utc>>,
        limit: i64,
        offset: i64,
    ) -> Result<CountryArticlePage, sqlx::Error> {
        news_by_country::load_country_articles(&self.reader, code, view, since, limit, offset).await
    }

    pub async fn load_available_countries(&self) -> Result<Vec<CountrySummary>, sqlx::Error> {
        news_by_country::load_available_countries(&self.reader).await
    }
}

fn lineage_root(start: &str, parents: &HashMap<String, BTreeSet<String>>) -> String {
    let mut pending = vec![start.to_owned()];
    let mut visited = BTreeSet::new();
    let mut roots = BTreeSet::new();
    while let Some(document_id) = pending.pop() {
        if !visited.insert(document_id.clone()) {
            continue;
        }
        match parents.get(&document_id) {
            Some(upstream) if !upstream.is_empty() => pending.extend(upstream.iter().cloned()),
            _ => {
                roots.insert(document_id);
            }
        }
    }
    roots
        .into_iter()
        .next()
        // A cycle-only reachable component has no terminal root; choose its lexical member.
        .or_else(|| visited.into_iter().next())
        .unwrap_or_else(|| start.to_owned())
}

/// The text every timestamp column stores for `value` (UTC): the form the patched sqlx-sqlite
/// binds chrono values in (`backend/vendor/README.md`), for SQL that receives a timestamp
/// inside JSON instead of as a bound value.
pub(crate) fn timestamp_text(value: NaiveDateTime) -> String {
    value.format("%F %T%.6f").to_string()
}

/// Connection settings shared by the writer and reader pools.
fn connect_options(database_url: &str) -> Result<SqliteConnectOptions, sqlx::Error> {
    let options = if database_url.starts_with("sqlite:") {
        database_url.parse::<SqliteConnectOptions>()?
    } else {
        SqliteConnectOptions::new().filename(database_url)
    };
    Ok(options
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use super::lineage_root;

    #[test]
    fn lineage_uses_the_lexically_first_independent_root() {
        let mut parents = HashMap::new();
        parents.insert("copy-b".to_owned(), BTreeSet::from(["root-z".to_owned()]));
        parents.insert("copy-a".to_owned(), BTreeSet::from(["root-a".to_owned()]));
        parents.insert(
            "observation".to_owned(),
            BTreeSet::from(["copy-a".to_owned(), "copy-b".to_owned()]),
        );
        assert_eq!(lineage_root("observation", &parents), "root-a");
    }

    #[test]
    fn lineage_cycles_resolve_deterministically_without_recursion() {
        let mut parents = HashMap::new();
        parents.insert("a".to_owned(), BTreeSet::from(["b".to_owned()]));
        parents.insert("b".to_owned(), BTreeSet::from(["a".to_owned()]));
        assert_eq!(lineage_root("a", &parents), "a");
        assert_eq!(lineage_root("b", &parents), "a");
    }
}
