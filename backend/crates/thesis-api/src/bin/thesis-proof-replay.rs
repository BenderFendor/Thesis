//! Offline proof replay. Creates and removes only a new, uniquely named database.

use std::path::PathBuf;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, Executor, PgConnection, PgPool};
use thesis_api::proof_replay::{seed_catalog_publications, verify_projections};
use thesis_db::proof_corpus_replay::{replay_corpus_on_pool, ReplayMode};
use thesis_db::Database;
use thesis_evidence::corpus::{
    default_corpus_path, validate_corpus, validate_corpus_for_development,
};

type CommandResult<T> = Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "Usage: thesis-proof-replay [--corpus DIR] [--output FILE] [--development-replay]\n\
Requires DATABASE_URL for a PostgreSQL role permitted to create databases.\n\
Validates immutable captures before creating an isolated database, applies SQLx migrations,\n\
replays adapters and policy/materialization, then checks counts, measurements and the CNN dossier.\n\
The new database is removed on success and handled failures; the supplied database is never replayed into.\n\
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

async fn replay(pool: &PgPool, options: &Options) -> CommandResult<serde_json::Value> {
    let database = Database::from_pool(pool.clone());
    let schema = database.migrate().await?;
    seed_catalog_publications(&database).await?;
    let report = replay_corpus_on_pool(pool, &options.corpus, replay_mode(options)).await?;
    let projection = verify_projections(database).await?;
    Ok(json!({
        "status": if options.development { "development_passed" } else { "passed" },
        "release_eligible": !options.development && report.release_eligible,
        "network_access": false,
        "database": "disposable_postgresql",
        "migrations": schema.latest_version,
        "replay": report,
        "projection": projection,
    }))
}

async fn with_disposable_database(options: &Options) -> CommandResult<serde_json::Value> {
    let database_url = std::env::var("DATABASE_URL")
        .map_err(|_| "set DATABASE_URL to a PostgreSQL database-creation role")?;
    let connect = PgConnectOptions::from_str(&database_url)?;
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    // Only internally generated ASCII identifiers enter the two database DDL statements.
    let name = format!("scoop_proof_{}_{nonce:x}", std::process::id());
    let mut admin = PgConnection::connect_with(&connect).await?;
    admin
        .execute(format!("CREATE DATABASE \"{name}\"").as_str())
        .await?;
    let result = run_created_database(connect.database(&name), options).await;
    // The role owns this freshly created database. No caller-supplied database name is dropped.
    let cleanup = admin
        .execute(format!("DROP DATABASE \"{name}\"").as_str())
        .await;
    match (result, cleanup) {
        (Ok(report), Ok(_)) => Ok(report),
        (Err(error), Ok(_)) => Err(error),
        (result, Err(error)) => Err(format!(
            "isolated replay database {name} needs cleanup: {error}; replay outcome: {}",
            result
                .err()
                .map_or_else(|| "passed".to_owned(), |error| error.to_string())
        )
        .into()),
    }
}

async fn run_created_database(
    options: PgConnectOptions,
    command: &Options,
) -> CommandResult<serde_json::Value> {
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await?;
    let result = replay(&pool, command).await;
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
