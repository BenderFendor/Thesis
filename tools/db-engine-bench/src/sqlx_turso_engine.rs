//! Turso MVCC through SQLx 0.9 and the vendored `sqlx-turso-core` adapter: the
//! code path the backend would use, so adapter overhead shows up here.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sqlx09::{Executor, Row};
use sqlx_turso_core::{Turso, TursoConnectOptions, TursoPool, TursoPoolOptions};

use crate::workload::{self, ArticleRow, EntityRow, Kind, Session, Step};

/// Retries before a step is reported as failed.
const MAX_ATTEMPTS: u64 = 1_000;

#[derive(Clone)]
pub struct SqlxTursoSession {
    pool: TursoPool,
    body: Arc<str>,
}

type Transaction = sqlx09::Transaction<'static, Turso>;

pub async fn open(path: &Path) -> Result<SqlxTursoSession, String> {
    let options = TursoConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .mvcc(true)
        .pragma("synchronous", Some("NORMAL".to_owned()))
        .busy_timeout(Duration::from_secs(30));
    let pool = TursoPoolOptions::new()
        .max_connections(12)
        .connect_with(options)
        .await
        .map_err(text)?;
    for statement in workload::SCHEMA {
        pool.execute(statement).await.map_err(text)?;
    }
    let session = SqlxTursoSession {
        pool,
        body: Arc::from(workload::body()),
    };
    let seed: Vec<ArticleRow> = (0..workload::SEED_ARTICLES)
        .map(|key| workload::article(key, &session.body))
        .collect();
    for chunk in seed.chunks(1_000) {
        session.write_articles(chunk).await?;
    }
    Ok(session)
}

impl SqlxTursoSession {
    /// Stored (articles, entities) after the run.
    pub async fn counts(&self) -> Result<(u64, u64), String> {
        let mut counts = [0_u64; 2];
        for (slot, sql) in counts
            .iter_mut()
            .zip([workload::COUNT_ARTICLES, workload::COUNT_ENTITIES])
        {
            let count: i64 = sqlx09::query_scalar(sql)
                .fetch_one(&self.pool)
                .await
                .map_err(text)?;
            *slot = u64::try_from(count).unwrap_or(0);
        }
        Ok((counts[0], counts[1]))
    }

    async fn begin(&self) -> Result<Transaction, sqlx09::Error> {
        self.pool.begin_with("BEGIN CONCURRENT").await
    }

    async fn write_articles(&self, rows: &[ArticleRow]) -> Result<Step, String> {
        for attempt in 0..MAX_ATTEMPTS {
            match self.try_articles(rows).await {
                Ok(()) => return Ok(Step { rows: rows.len() as u64, retries: attempt }),
                Err(error) if retryable(&error) => tokio::task::yield_now().await,
                Err(error) => return Err(text(error)),
            }
        }
        Err(format!("gave up after {MAX_ATTEMPTS} conflicting attempts"))
    }

    async fn try_articles(&self, rows: &[ArticleRow]) -> Result<(), sqlx09::Error> {
        let mut transaction = self.begin().await?;
        for (url, title, source, published_at, body) in rows {
            sqlx09::query(workload::UPSERT_ARTICLE)
                .bind(url.as_str())
                .bind(title.as_str())
                .bind(source.as_str())
                .bind(*published_at)
                .bind(body.as_str())
                .execute(&mut *transaction)
                .await?;
        }
        transaction.commit().await
    }

    async fn write_entities(&self, rows: &[EntityRow]) -> Result<Step, String> {
        for attempt in 0..MAX_ATTEMPTS {
            match self.try_entities(rows).await {
                Ok(()) => return Ok(Step { rows: rows.len() as u64, retries: attempt }),
                Err(error) if retryable(&error) => tokio::task::yield_now().await,
                Err(error) => return Err(text(error)),
            }
        }
        Err(format!("gave up after {MAX_ATTEMPTS} conflicting attempts"))
    }

    async fn try_entities(&self, rows: &[EntityRow]) -> Result<(), sqlx09::Error> {
        let mut transaction = self.begin().await?;
        for (id, name, kind, payload) in rows {
            sqlx09::query(workload::INSERT_ENTITY)
                .bind(id.as_str())
                .bind(name.as_str())
                .bind(kind.as_str())
                .bind(payload.as_str())
                .execute(&mut *transaction)
                .await?;
        }
        transaction.commit().await
    }

    async fn write_progress(&self, seq: u64) -> Result<Step, String> {
        let progress = i64::try_from(seq).unwrap_or(i64::MAX);
        for attempt in 0..MAX_ATTEMPTS {
            let result = sqlx09::query(workload::UPDATE_PROGRESS)
                .bind(progress)
                .bind(workload::now_millis())
                .execute(&self.pool)
                .await;
            match result {
                Ok(_) => return Ok(Step { rows: 1, retries: attempt }),
                Err(error) if retryable(&error) => tokio::task::yield_now().await,
                Err(error) => return Err(text(error)),
            }
        }
        Err(format!("gave up after {MAX_ATTEMPTS} conflicting attempts"))
    }

    async fn read_recent(&self) -> Result<Step, String> {
        let rows = sqlx09::query(workload::READ_RECENT)
            .fetch_all(&self.pool)
            .await
            .map_err(text)?;
        let checksum: i64 = rows.iter().map(|row| row.get::<i64, _>(3)).sum();
        std::hint::black_box(checksum);
        Ok(Step { rows: rows.len() as u64, retries: 0 })
    }
}

impl Session for SqlxTursoSession {
    async fn step(&mut self, kind: Kind, seq: u64) -> Result<Step, String> {
        match kind {
            Kind::Rss => self.write_articles(&workload::rss_batch(seq, &self.body)).await,
            Kind::ImportA | Kind::ImportB => {
                self.write_entities(&workload::import_batch(kind, seq)).await
            }
            Kind::Progress => self.write_progress(seq).await,
            Kind::Reader => self.read_recent().await,
        }
    }
}

fn retryable(error: &sqlx09::Error) -> bool {
    let sqlx09::Error::Database(database) = error else {
        return false;
    };
    let busy = database
        .code()
        .is_some_and(|code| code.starts_with("SQLITE_BUSY"));
    busy || database.message().to_ascii_lowercase().contains("conflict")
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
