//! SQLite through SQLx 0.8, configured the way the backend would use it.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Executor, Row, SqlitePool};
use tokio::sync::Mutex;

use crate::workload::{self, ArticleRow, EntityRow, Kind, Session, Step};

/// How write transactions reach the database.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteMode {
    /// Every worker writes on its own pooled connection; SQLite's busy handler waits.
    Pool,
    /// Writers queue on one application lock, so SQLite never sees two writers.
    SingleWriter,
}

#[derive(Clone)]
pub struct SqliteSession {
    pool: SqlitePool,
    writer: Option<Arc<Mutex<()>>>,
    body: Arc<str>,
}

pub async fn open(path: &Path, mode: WriteMode) -> Result<SqliteSession, String> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(30));
    let pool = SqlitePoolOptions::new()
        .max_connections(12)
        .connect_with(options)
        .await
        .map_err(|error| error.to_string())?;
    for statement in workload::SCHEMA {
        pool.execute(statement).await.map_err(|error| error.to_string())?;
    }
    let session = SqliteSession {
        pool,
        writer: (mode == WriteMode::SingleWriter).then(|| Arc::new(Mutex::new(()))),
        body: Arc::from(workload::body()),
    };
    session.seed().await?;
    Ok(session)
}

impl SqliteSession {
    async fn seed(&self) -> Result<(), String> {
        let rows: Vec<ArticleRow> = (0..workload::SEED_ARTICLES)
            .map(|key| workload::article(key, &self.body))
            .collect();
        for chunk in rows.chunks(1_000) {
            self.write_articles(chunk).await?;
        }
        Ok(())
    }

    async fn write_articles(&self, rows: &[ArticleRow]) -> Result<u64, String> {
        let _turn = self.writer_turn().await;
        let mut transaction = self.pool.begin().await.map_err(|error| error.to_string())?;
        for (url, title, source, published_at, body) in rows {
            sqlx::query(workload::UPSERT_ARTICLE)
                .bind(url)
                .bind(title)
                .bind(source)
                .bind(published_at)
                .bind(body)
                .execute(&mut *transaction)
                .await
                .map_err(|error| error.to_string())?;
        }
        transaction.commit().await.map_err(|error| error.to_string())?;
        Ok(rows.len() as u64)
    }

    async fn write_entities(&self, rows: &[EntityRow]) -> Result<u64, String> {
        let _turn = self.writer_turn().await;
        let mut transaction = self.pool.begin().await.map_err(|error| error.to_string())?;
        for (id, name, kind, payload) in rows {
            sqlx::query(workload::INSERT_ENTITY)
                .bind(id)
                .bind(name)
                .bind(kind)
                .bind(payload)
                .execute(&mut *transaction)
                .await
                .map_err(|error| error.to_string())?;
        }
        transaction.commit().await.map_err(|error| error.to_string())?;
        Ok(rows.len() as u64)
    }

    async fn write_progress(&self, seq: u64) -> Result<u64, String> {
        let _turn = self.writer_turn().await;
        sqlx::query(workload::UPDATE_PROGRESS)
            .bind(i64::try_from(seq).unwrap_or(i64::MAX))
            .bind(workload::now_millis())
            .execute(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
        Ok(1)
    }

    async fn read_recent(&self) -> Result<u64, String> {
        let rows = sqlx::query(workload::READ_RECENT)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
        let checksum: i64 = rows.iter().map(|row| row.get::<i64, _>(3)).sum();
        std::hint::black_box(checksum);
        Ok(rows.len() as u64)
    }

    /// Stored (articles, entities) after the run.
    pub async fn counts(&self) -> Result<(u64, u64), String> {
        let mut counts = [0_u64; 2];
        for (slot, sql) in counts
            .iter_mut()
            .zip([workload::COUNT_ARTICLES, workload::COUNT_ENTITIES])
        {
            let count: i64 = sqlx::query_scalar(sql)
                .fetch_one(&self.pool)
                .await
                .map_err(|error| error.to_string())?;
            *slot = u64::try_from(count).unwrap_or(0);
        }
        Ok((counts[0], counts[1]))
    }

    async fn writer_turn(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        match &self.writer {
            Some(lock) => Some(lock.lock().await),
            None => None,
        }
    }
}

impl Session for SqliteSession {
    async fn step(&mut self, kind: Kind, seq: u64) -> Result<Step, String> {
        let rows = match kind {
            Kind::Rss => self.write_articles(&workload::rss_batch(seq, &self.body)).await?,
            Kind::ImportA | Kind::ImportB => {
                self.write_entities(&workload::import_batch(kind, seq)).await?
            }
            Kind::Progress => self.write_progress(seq).await?,
            Kind::Reader => self.read_recent().await?,
        };
        Ok(Step { rows, retries: 0 })
    }
}
