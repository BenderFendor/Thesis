//! Offline proof replay into a private in-memory SQLite database.

use std::path::PathBuf;
use std::str::FromStr;

use serde_json::json;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use thesis_api::proof_replay::{seed_catalog_publications, verify_projections};
use thesis_db::proof_corpus_replay::{replay_corpus_on_pool, ReplayMode};
use thesis_db::Database;
use thesis_evidence::corpus::{
    default_corpus_path, validate_corpus, validate_corpus_for_development,
};

type CommandResult<T> = Result<T, Box<dyn std::error::Error>>;

const USAGE: &str =
    "Usage: thesis-proof-replay [--corpus DIR] [--output FILE] [--development-replay]\n\
Validates immutable captures before creating a private in-memory SQLite database, applies\n\
SQLx migrations, replays adapters and policy/materialization, then checks counts, measurements\n\
and the CNN dossier. The database exists only for the run; no other database is touched.\n\
Release mode requires independent corpus reviewer approval. --development-replay exercises\n\
the pipeline with unapproved captures and always reports release_eligible=false.";

struct Options {
    corpus: PathBuf,
    output: Option<PathBuf>,
    development: bool,
}

fn parse_options() -> CommandResult<Option<Options>> {
    let mut options = Options {
        corpus: default_corpus_path(),
        output: None,
        development: false,
    };
    let mut args = std::env::args_os().skip(1);
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--help" | "-h") => {
                println!("{USAGE}");
                return Ok(None);
            }
            Some("--corpus") => {
                options.corpus = args.next().ok_or("--corpus requires a directory")?.into();
            }
            Some("--output") => {
                options.output = Some(args.next().ok_or("--output requires a file")?.into());
            }
            Some("--development-replay") => options.development = true,
            _ => return Err("unknown option; run thesis-proof-replay --help".into()),
        }
    }
    Ok(Some(options))
}

fn replay_mode(options: &Options) -> ReplayMode {
    if options.development {
        ReplayMode::Development
    } else {
        ReplayMode::Release
    }
}

fn validate(options: &Options) -> CommandResult<()> {
    if options.development {
        validate_corpus_for_development(&options.corpus)?;
    } else {
        validate_corpus(&options.corpus)?;
    }
    Ok(())
}

async fn replay(pool: &SqlitePool, options: &Options) -> CommandResult<serde_json::Value> {
    let database = Database::from_pool(pool.clone());
    let schema = database.migrate().await?;
    seed_catalog_publications(&database).await?;
    let report = replay_corpus_on_pool(pool, &options.corpus, replay_mode(options)).await?;
    let projection = verify_projections(database).await?;
    Ok(json!({
        "status": if options.development { "development_passed" } else { "passed" },
        "release_eligible": !options.development && report.release_eligible,
        "network_access": false,
        "database": "disposable_sqlite_memory",
        "migrations": schema.latest_version,
        "replay": report,
        "projection": projection,
    }))
}

/// Replay into a private in-memory database: it exists only while its single connection is
/// open, so nothing outside this process is read or written, and closing the pool removes it.
async fn with_disposable_database(options: &Options) -> CommandResult<serde_json::Value> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_with(SqliteConnectOptions::from_str("sqlite::memory:")?)
        .await?;
    let result = replay(&pool, options).await;
    pool.close().await;
    result
}

async fn run() -> CommandResult<()> {
    let Some(options) = parse_options()? else {
        return Ok(());
    };
    // Missing review approval or a changed capture must not even create a database.
    validate(&options)?;
    let report = with_disposable_database(&options).await?;
    let payload = serde_json::to_string_pretty(&report)? + "\n";
    if let Some(path) = options.output {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, payload)?;
    } else {
        print!("{payload}");
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("evidence replay blocked: {error}");
        std::process::exit(2);
    }
}
