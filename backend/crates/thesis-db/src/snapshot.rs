//! Whole-database snapshots. A desktop install writes one; a new install (the Android app)
//! starts from it (`docs/plans/android/00-plan.md`, phase 7).

use std::path::Path;

use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection};

use crate::Database;

/// What a snapshot file holds, read before it is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotSummary {
    /// The newest migration applied to it.
    pub latest_migration: i64,
    pub articles: i64,
}

impl Database {
    /// Write a compact, consistent copy of the database to `path`, which must not exist yet.
    /// It runs on a reader connection, so writers carry on meanwhile.
    pub async fn snapshot_into(&self, path: &Path) -> Result<(), sqlx::Error> {
        let target = path.to_str().ok_or_else(|| {
            sqlx::Error::Configuration(
                format!("snapshot path {} is not UTF-8", path.display()).into(),
            )
        })?;
        sqlx::query("VACUUM INTO ?1")
            .bind(target)
            .execute(&self.reader)
            .await?;
        Ok(())
    }
}

/// The newest migration this build applies. A snapshot past it came from a newer build,
/// whose schema this one cannot run.
pub fn newest_migration() -> i64 {
    crate::schema::MIGRATOR
        .iter()
        .last()
        .map_or(0, |migration| migration.version)
}

/// Open `path` read-only, check its integrity and read its schema version and article count.
/// Refuses files that are not SQLite, fail `quick_check`, or were never migrated.
pub async fn inspect_snapshot(path: &Path) -> Result<SnapshotSummary, sqlx::Error> {
    let mut connection = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await?;
    let check: String = sqlx::query_scalar("PRAGMA quick_check")
        .fetch_one(&mut connection)
        .await?;
    if check != "ok" {
        return Err(sqlx::Error::Protocol(format!(
            "the snapshot failed its integrity check: {check}"
        )));
    }
    let latest_migration: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success")
            .fetch_one(&mut connection)
            .await?;
    let articles: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM articles")
        .fetch_one(&mut connection)
        .await?;
    connection.close().await?;
    Ok(SnapshotSummary {
        latest_migration,
        articles,
    })
}
