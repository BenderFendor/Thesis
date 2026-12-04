//! The job-shaped workload shared by every engine, and per-worker measurements.

use std::future::Future;
use std::time::{Duration, Instant};

/// Rows written per RSS refresh transaction.
pub const RSS_BATCH: u64 = 200;
/// Rows written per bulk-import transaction.
pub const IMPORT_BATCH: u64 = 500;
/// Articles present before the measured window starts.
pub const SEED_ARTICLES: u64 = 20_000;

pub const SCHEMA: [&str; 5] = [
    "CREATE TABLE articles (id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, \
     title TEXT NOT NULL, source TEXT NOT NULL, published_at INTEGER NOT NULL, body TEXT NOT NULL)",
    "CREATE INDEX articles_published ON articles (published_at)",
    "CREATE TABLE entities (id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, \
     payload TEXT NOT NULL)",
    "CREATE TABLE job_runs (id INTEGER PRIMARY KEY, progress INTEGER NOT NULL, \
     updated_at INTEGER NOT NULL)",
    "INSERT INTO job_runs (id, progress, updated_at) VALUES (1, 0, 0)",
];

pub const UPSERT_ARTICLE: &str = "INSERT INTO articles (url, title, source, published_at, body) \
     VALUES (?1, ?2, ?3, ?4, ?5) \
     ON CONFLICT (url) DO UPDATE SET title = excluded.title, published_at = excluded.published_at";
pub const INSERT_ENTITY: &str =
    "INSERT INTO entities (id, name, kind, payload) VALUES (?1, ?2, ?3, ?4)";
pub const UPDATE_PROGRESS: &str = "UPDATE job_runs SET progress = ?1, updated_at = ?2 WHERE id = 1";
pub const READ_RECENT: &str =
    "SELECT id, url, title, published_at FROM articles ORDER BY published_at DESC LIMIT 50";

/// One concurrent participant in the workload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// RSS refresh: batched article upserts, about one in five already stored.
    Rss,
    /// Bulk import (EDGAR, LittleSis and similar): batched inserts, own key range.
    ImportA,
    ImportB,
    /// Job progress: one-row autocommit updates every 5 ms.
    Progress,
    /// UI: the 50 most recent articles, back to back.
    Reader,
}

impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Rss,
        Self::ImportA,
        Self::ImportB,
        Self::Progress,
        Self::Reader,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rss => "rss upsert x200",
            Self::ImportA => "import A x500",
            Self::ImportB => "import B x500",
            Self::Progress => "progress update",
            Self::Reader => "reader top-50",
        }
    }

    /// Sleep after each step: progress every 5 ms, other writers every `pace`.
    fn pause(self, pace: Duration) -> Option<Duration> {
        match self {
            Self::Progress => Some(Duration::from_millis(5)),
            Self::Reader => None,
            _ => (!pace.is_zero()).then_some(pace),
        }
    }

    pub fn import_tag(self) -> &'static str {
        if self == Self::ImportA {
            "a"
        } else {
            "b"
        }
    }
}

/// An article row: (url, title, source, published_at, body).
pub type ArticleRow = (String, String, String, i64, String);
/// An entity row: (id, name, kind, payload).
pub type EntityRow = (String, String, String, String);

const BODY_UNIT: &str = "Reporters said the agency would publish the full filing next week. ";

pub fn body() -> String {
    BODY_UNIT.repeat(22)
}

/// The RSS batch for a sequence number. Every fifth row re-sends an article the
/// previous batch stored (its neighbour position), so the upsert path is exercised.
pub fn rss_batch(seq: u64, body: &str) -> Vec<ArticleRow> {
    (0..RSS_BATCH)
        .map(|index| {
            let key = if index % 5 == 0 && seq > 0 {
                (seq - 1) * RSS_BATCH + index + 1
            } else {
                seq * RSS_BATCH + index
            };
            article(SEED_ARTICLES + key, body)
        })
        .collect()
}

pub fn article(key: u64, body: &str) -> ArticleRow {
    (
        format!("https://news.example.test/story/{key}"),
        format!("Story {key}"),
        format!("source-{}", key % 400),
        i64::try_from(key).unwrap_or(i64::MAX),
        body.to_owned(),
    )
}

pub fn import_batch(kind: Kind, seq: u64) -> Vec<EntityRow> {
    let tag = kind.import_tag();
    (0..IMPORT_BATCH)
        .map(|index| {
            (
                format!("{tag}-{seq}-{index}"),
                format!("Entity {tag} {seq} {index}"),
                "organization".to_owned(),
                format!(
                    "{{\"source\":\"{tag}\",\"jurisdiction\":\"US\",\"filings\":[{seq},{index}],\
                     \"note\":\"bulk import row for the concurrency benchmark\"}}"
                ),
            )
        })
        .collect()
}

/// Article rows that must exist after `steps` committed RSS batches: batch 0
/// adds 200 new keys and each later batch adds 160 (40 rows are repeats).
pub fn expected_articles(steps: u64) -> u64 {
    let repeats_per_batch = RSS_BATCH / 5;
    match steps {
        0 => SEED_ARTICLES,
        _ => SEED_ARTICLES + RSS_BATCH + (steps - 1) * (RSS_BATCH - repeats_per_batch),
    }
}

pub const COUNT_ARTICLES: &str = "SELECT COUNT(*) FROM articles";
pub const COUNT_ENTITIES: &str = "SELECT COUNT(*) FROM entities";

/// What one successful step did.
#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    pub rows: u64,
    pub retries: u64,
}

/// One engine session, owned by one worker task.
pub trait Session: Send + 'static {
    fn step(&mut self, kind: Kind, seq: u64) -> impl Future<Output = Result<Step, String>> + Send;
}

/// Measurements for one worker over the window.
#[derive(Debug)]
pub struct WorkerReport {
    pub kind: Kind,
    pub rows: u64,
    pub retries: u64,
    pub errors: u64,
    pub first_error: Option<String>,
    latencies: Vec<Duration>,
}

impl WorkerReport {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            rows: 0,
            retries: 0,
            errors: 0,
            first_error: None,
            latencies: Vec::new(),
        }
    }

    pub fn steps(&self) -> usize {
        self.latencies.len()
    }

    /// Latency at a quantile in milliseconds, or 0 when nothing succeeded.
    pub fn quantile_ms(&self, quantile: f64) -> f64 {
        let mut sorted = self.latencies.clone();
        sorted.sort_unstable();
        let Some(last) = sorted.len().checked_sub(1) else {
            return 0.0;
        };
        let index = ((last as f64) * quantile).round() as usize;
        sorted[index.min(last)].as_secs_f64() * 1_000.0
    }
}

/// Run one session against one workload kind until the deadline.
pub async fn drive<S: Session>(
    mut session: S,
    kind: Kind,
    deadline: Instant,
    pace: Duration,
) -> WorkerReport {
    let mut report = WorkerReport::new(kind);
    let mut seq = 0;
    while Instant::now() < deadline {
        let started = Instant::now();
        match session.step(kind, seq).await {
            Ok(step) => {
                report.latencies.push(started.elapsed());
                report.rows += step.rows;
                report.retries += step.retries;
            }
            Err(error) => {
                report.errors += 1;
                report.first_error.get_or_insert(error);
            }
        }
        seq += 1;
        if let Some(pause) = kind.pause(pace) {
            tokio::time::sleep(pause).await;
        }
    }
    report
}

pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
}
