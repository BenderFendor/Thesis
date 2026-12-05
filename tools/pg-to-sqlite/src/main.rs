//! Copy a Thesis PostgreSQL database into a new SQLite file.
//!
//! Applies the SQLite migrations with SQLx's migrator (so the server sees the file
//! as migrated), copies every PostgreSQL table, then checks row counts and foreign
//! keys. The source is only read. See `docs/plans/android/00-plan.md`.
//!
//! Usage: `pg-to-sqlite --from POSTGRES_URL --to NEW.sqlite [--migrations DIR]`

mod cell;

use std::path::{Path, PathBuf};
use std::time::Instant;

use cell::Cell;
use futures_util::TryStreamExt;
use sqlx::migrate::Migrator;
use sqlx::postgres::PgConnection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use sqlx::{Connection, Row};

const BATCH_ROWS: usize = 500;
/// PostgreSQL tables the SQLite schema retired; their rows are not copied.
const RETIRED_TABLES: &[&str] = &["thesis_schema_authority"];

struct Options {
    from: String,
    to: PathBuf,
    migrations: PathBuf,
}

fn parse_options() -> Result<Options, String> {
    let mut from = None;
    let mut to = None;
    let mut migrations = PathBuf::from("backend/crates/thesis-db/migrations");
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let value = arguments
            .next()
            .ok_or_else(|| format!("{argument} needs a value"))?;
        match argument.as_str() {
            "--from" => from = Some(value),
            "--to" => to = Some(PathBuf::from(value)),
            "--migrations" => migrations = PathBuf::from(value),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(Options {
        from: from.ok_or("--from POSTGRES_URL is required")?,
        to: to.ok_or("--to NEW.sqlite is required")?,
        migrations,
    })
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let options = parse_options()?;
    check_source_is_postgres(&options.from)?;
    if options.to.exists() {
        return Err(format!("{} exists; give a new path", options.to.display()));
    }
    let sqlite = open_sqlite(&options.to, &options.migrations).await?;
    let mut postgres = PgConnection::connect(&options.from).await.map_err(text)?;
    sqlx::query("SET TIME ZONE 'UTC'")
        .execute(&mut postgres)
        .await
        .map_err(text)?;
    let mut mismatches = 0;
    for table in source_tables(&mut postgres).await? {
        let started = Instant::now();
        let copied = copy_table(&mut postgres, &sqlite, &table).await?;
        let stored = count(&sqlite, &table).await?;
        let status = if stored == copied {
            "ok"
        } else {
            "COUNT MISMATCH"
        };
        mismatches += usize::from(stored != copied);
        println!(
            "{table}: {copied} rows, {stored} stored, {:.1} s, {status}",
            started.elapsed().as_secs_f64()
        );
    }
    let orphans = foreign_key_violations(&sqlite).await?;
    println!("foreign key violations: {orphans}");
    sqlx::query("PRAGMA optimize")
        .execute(&sqlite)
        .await
        .map_err(text)?;
    sqlite.close().await;
    if mismatches > 0 || orphans > 0 {
        return Err(format!(
            "{mismatches} table count mismatches, {orphans} foreign key violations"
        ));
    }
    Ok(())
}

/// Guard against pointing `--from` at something other than PostgreSQL by mistake.
fn check_source_is_postgres(url: &str) -> Result<(), String> {
    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        return Ok(());
    }
    Err(format!("--from must be a postgres:// URL, got `{url:.30}`"))
}

async fn open_sqlite(path: &Path, migrations: &Path) -> Result<SqlitePool, String> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        // Rows arrive table by table, so references are checked once at the end.
        .foreign_keys(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(text)?;
    let migrator = Migrator::new(migrations).await.map_err(text)?;
    migrator.run(&pool).await.map_err(text)?;
    Ok(pool)
}

async fn source_tables(postgres: &mut PgConnection) -> Result<Vec<String>, String> {
    sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE' \
           AND table_name NOT LIKE '\\_sqlx%' ORDER BY table_name",
    )
    .fetch_all(postgres)
    .await
    .map(|tables: Vec<String>| {
        tables
            .into_iter()
            .filter(|table| !RETIRED_TABLES.contains(&table.as_str()))
            .collect()
    })
    .map_err(text)
}

/// (column, information_schema data type) for the columns both databases share.
async fn columns(
    postgres: &mut PgConnection,
    sqlite: &SqlitePool,
    table: &str,
) -> Result<Vec<(String, String)>, String> {
    let source: Vec<(String, String)> = sqlx::query_as(
        "SELECT column_name::text, data_type::text FROM information_schema.columns \
         WHERE table_schema = 'public' AND table_name = $1 ORDER BY ordinal_position",
    )
    .bind(table)
    .fetch_all(&mut *postgres)
    .await
    .map_err(text)?;
    let target: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?1)")
        .bind(table)
        .fetch_all(sqlite)
        .await
        .map_err(text)?;
    if target.is_empty() {
        return Err(format!("SQLite schema has no table `{table}`"));
    }
    if let Some(missing) = source.iter().find(|(name, _)| !target.contains(name)) {
        return Err(format!(
            "SQLite table `{table}` has no column `{}`",
            missing.0
        ));
    }
    Ok(source)
}

async fn copy_table(
    postgres: &mut PgConnection,
    sqlite: &SqlitePool,
    table: &str,
) -> Result<u64, String> {
    let columns = columns(postgres, sqlite, table).await?;
    // Migrations seed some tables; the source database's rows replace those seeds.
    sqlx::query(&format!("DELETE FROM \"{table}\""))
        .execute(sqlite)
        .await
        .map_err(text)?;
    let names: Vec<String> = columns
        .iter()
        .map(|(name, _)| format!("\"{name}\""))
        .collect();
    let placeholders: Vec<String> = (1..=columns.len())
        .map(|index| format!("?{index}"))
        .collect();
    let insert = format!(
        "INSERT INTO \"{table}\" ({}) VALUES ({})",
        names.join(", "),
        placeholders.join(", ")
    );
    let select = format!("SELECT to_jsonb(t) FROM public.\"{table}\" t");
    let mut rows = sqlx::query_scalar::<_, serde_json::Value>(&select).fetch(&mut *postgres);
    let mut batch = Vec::with_capacity(BATCH_ROWS);
    let mut copied = 0;
    while let Some(row) = rows.try_next().await.map_err(text)? {
        batch.push(cells(&columns, &row).map_err(|error| format!("{table}: {error}"))?);
        if batch.len() == BATCH_ROWS {
            copied += write_batch(sqlite, &insert, &mut batch).await?;
        }
    }
    copied += write_batch(sqlite, &insert, &mut batch).await?;
    Ok(copied)
}

fn cells(columns: &[(String, String)], row: &serde_json::Value) -> Result<Vec<Cell>, String> {
    columns
        .iter()
        .map(|(name, data_type)| {
            let value = row.get(name).unwrap_or(&serde_json::Value::Null);
            cell::convert(data_type, value).map_err(|error| format!("column {name}: {error}"))
        })
        .collect()
}

async fn write_batch(
    sqlite: &SqlitePool,
    insert: &str,
    batch: &mut Vec<Vec<Cell>>,
) -> Result<u64, String> {
    let mut transaction = sqlite.begin().await.map_err(text)?;
    for row in batch.iter() {
        let mut query = sqlx::query(insert);
        for value in row {
            query = match value {
                Cell::Null => query.bind(None::<String>),
                Cell::Int(number) => query.bind(*number),
                Cell::Real(number) => query.bind(*number),
                Cell::Text(text) => query.bind(text.as_str()),
                Cell::Blob(bytes) => query.bind(bytes.as_slice()),
            };
        }
        query
            .execute(&mut *transaction)
            .await
            .map_err(|error| format!("{insert:.60}: {error}"))?;
    }
    transaction.commit().await.map_err(text)?;
    let written = batch.len() as u64;
    batch.clear();
    Ok(written)
}

async fn count(sqlite: &SqlitePool, table: &str) -> Result<u64, String> {
    let rows: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM \"{table}\""))
        .fetch_one(sqlite)
        .await
        .map_err(text)?;
    Ok(u64::try_from(rows).unwrap_or(0))
}

async fn foreign_key_violations(sqlite: &SqlitePool) -> Result<usize, String> {
    let rows = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(sqlite)
        .await
        .map_err(text)?;
    for row in rows.iter().take(10) {
        let table: String = row.get(0);
        let parent: String = row.get(2);
        println!("  orphan row in {table} referencing {parent}");
    }
    Ok(rows.len())
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
