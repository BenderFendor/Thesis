//! Turso through its own Rust crate: MVCC with BEGIN CONCURRENT, or its SQLite-style WAL.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use turso::{Builder, Connection, Database, Error};

use crate::workload::{self, ArticleRow, EntityRow, Kind, Session, Step};

/// Turso's transaction model for the run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TxMode {
    /// `journal_mode = 'mvcc'`; writers use BEGIN CONCURRENT and retry on conflict.
    Mvcc,
    /// As `Mvcc`, with the experimental passive (non-blocking) MVCC checkpoint.
    MvccPassive,
    /// The default WAL journal; one writer at a time, like SQLite.
    Wal,
}

/// Retries before a step is reported as failed.
const MAX_ATTEMPTS: u64 = 1_000;

pub struct TursoSession {
    connection: Connection,
    mode: TxMode,
    body: Arc<str>,
}

pub struct TursoEngine {
    database: Database,
    mode: TxMode,
    body: Arc<str>,
}

pub async fn open(path: &Path, mode: TxMode) -> Result<TursoEngine, String> {
    let path = path.to_str().ok_or("database path is not UTF-8")?;
    let database = Builder::new_local(path)
        .experimental_mvcc_passive_checkpoint(mode == TxMode::MvccPassive)
        .build()
        .await
        .map_err(text)?;
    let engine = TursoEngine {
        database,
        mode,
        body: Arc::from(workload::body()),
    };
    let setup = engine.session().await?;
    if mode != TxMode::Wal {
        setup
            .connection
            .pragma_update("journal_mode", "'mvcc'")
            .await
            .map_err(text)?;
    }
    for statement in workload::SCHEMA {
        setup.connection.execute(statement, ()).await.map_err(text)?;
    }
    setup.seed().await?;
    Ok(engine)
}

impl TursoEngine {
    pub async fn session(&self) -> Result<TursoSession, String> {
        let connection = self.database.connect().map_err(text)?;
        connection
            .busy_timeout(Duration::from_secs(30))
            .map_err(text)?;
        connection
            .pragma_update("synchronous", "NORMAL")
            .await
            .map_err(text)?;
        Ok(TursoSession {
            connection,
            mode: self.mode,
            body: Arc::clone(&self.body),
        })
    }

    /// Stored (articles, entities) after the run.
    pub async fn counts(&self) -> Result<(u64, u64), String> {
        let session = self.session().await?;
        let mut counts = [0_u64; 2];
        for (slot, sql) in counts
            .iter_mut()
            .zip([workload::COUNT_ARTICLES, workload::COUNT_ENTITIES])
        {
            let mut rows = session.connection.query(sql, ()).await.map_err(text)?;
            let row = rows.next().await.map_err(text)?.ok_or("COUNT returned no row")?;
            let count: i64 = row.get(0).map_err(text)?;
            *slot = u64::try_from(count).unwrap_or(0);
        }
        Ok((counts[0], counts[1]))
    }

    /// Effective journal and synchronous settings, as Turso reports them.
    pub async fn settings(&self) -> Result<String, String> {
        let session = self.session().await?;
        let mut parts = Vec::new();
        for pragma in ["journal_mode", "synchronous"] {
            let mut rows = session
                .connection
                .query(format!("PRAGMA {pragma}"), ())
                .await
                .map_err(text)?;
            if let Some(row) = rows.next().await.map_err(text)? {
                parts.push(format!("{pragma}={:?}", row.get_value(0).map_err(text)?));
            }
        }
        Ok(parts.join(" "))
    }
}

impl TursoSession {
    async fn seed(&self) -> Result<(), String> {
        let rows: Vec<ArticleRow> = (0..workload::SEED_ARTICLES)
            .map(|key| workload::article(key, &self.body))
            .collect();
        for chunk in rows.chunks(1_000) {
            self.with_retry(|| self.insert_articles(chunk)).await?;
        }
        Ok(())
    }

    fn begin(&self) -> &'static str {
        match self.mode {
            TxMode::Mvcc | TxMode::MvccPassive => "BEGIN CONCURRENT",
            TxMode::Wal => "BEGIN IMMEDIATE",
        }
    }

    /// Run one transaction, rolling back and retrying on conflict or busy.
    async fn with_retry<F, Fut>(&self, mut body: F) -> Result<Step, String>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<u64, Error>>,
    {
        for attempt in 0..MAX_ATTEMPTS {
            match self.transaction(&mut body).await {
                Ok(rows) => return Ok(Step { rows, retries: attempt }),
                Err(error) if retryable(&error) => {
                    let _ = self.connection.execute("ROLLBACK", ()).await;
                    tokio::task::yield_now().await;
                }
                Err(error) => {
                    let _ = self.connection.execute("ROLLBACK", ()).await;
                    return Err(error.to_string());
                }
            }
        }
        Err(format!("gave up after {MAX_ATTEMPTS} conflicting attempts"))
    }

    async fn transaction<F, Fut>(&self, body: &mut F) -> Result<u64, Error>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<u64, Error>>,
    {
        self.connection.execute(self.begin(), ()).await?;
        let rows = body().await?;
        self.connection.execute("COMMIT", ()).await?;
        Ok(rows)
    }

    async fn insert_articles(&self, rows: &[ArticleRow]) -> Result<u64, Error> {
        let mut statement = self
            .connection
            .prepare_cached(workload::UPSERT_ARTICLE)
            .await?;
        for (url, title, source, published_at, body) in rows {
            statement
                .execute((
                    url.as_str(),
                    title.as_str(),
                    source.as_str(),
                    *published_at,
                    body.as_str(),
                ))
                .await?;
        }
        Ok(rows.len() as u64)
    }

    async fn insert_entities(&self, rows: &[EntityRow]) -> Result<u64, Error> {
        let mut statement = self.connection.prepare_cached(workload::INSERT_ENTITY).await?;
        for (id, name, kind, payload) in rows {
            statement
                .execute((id.as_str(), name.as_str(), kind.as_str(), payload.as_str()))
                .await?;
        }
        Ok(rows.len() as u64)
    }

    async fn update_progress(&self, seq: u64) -> Result<u64, Error> {
        let progress = i64::try_from(seq).unwrap_or(i64::MAX);
        self.connection
            .execute(workload::UPDATE_PROGRESS, (progress, workload::now_millis()))
            .await?;
        Ok(1)
    }

    async fn read_recent(&self) -> Result<u64, String> {
        let mut rows = self
            .connection
            .query(workload::READ_RECENT, ())
            .await
            .map_err(text)?;
        let mut count = 0;
        while let Some(row) = rows.next().await.map_err(text)? {
            std::hint::black_box(row.get_value(3).map_err(text)?);
            count += 1;
        }
        Ok(count)
    }
}

impl Session for TursoSession {
    async fn step(&mut self, kind: Kind, seq: u64) -> Result<Step, String> {
        match kind {
            Kind::Rss => {
                let batch = workload::rss_batch(seq, &self.body);
                self.with_retry(|| self.insert_articles(&batch)).await
            }
            Kind::ImportA | Kind::ImportB => {
                let batch = workload::import_batch(kind, seq);
                self.with_retry(|| self.insert_entities(&batch)).await
            }
            Kind::Progress => self.with_retry(|| self.update_progress(seq)).await,
            Kind::Reader => Ok(Step {
                rows: self.read_recent().await?,
                retries: 0,
            }),
        }
    }
}

fn retryable(error: &Error) -> bool {
    match error {
        Error::Busy(_) | Error::BusySnapshot(_) => true,
        Error::Error(message) => message.to_ascii_lowercase().contains("conflict"),
        _ => false,
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
