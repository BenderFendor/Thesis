//! Concurrent-write benchmark for the Thesis database engine decision.
//!
//! Runs one job-shaped workload (an RSS upsert writer, two bulk-import writers, a
//! progress writer and a UI reader, all at once) against SQLite through SQLx and
//! against Turso, then prints per-worker throughput and latency as Markdown.
//! See `docs/plans/android/00-plan.md`.
//!
//! Usage: `cargo run --release -- [--seconds N] [--pace-ms N] [--dir PATH] [ENGINE ...]`
//! `--pace-ms` makes each batch writer sleep between transactions (0 = saturate).
//! Engines: sqlite-pool, sqlite-single-writer, turso-wal, turso-mvcc, turso-mvcc-passive,
//! sqlx-turso-mvcc (default: all).

mod sqlite_engine;
mod sqlx_turso_engine;
mod turso_engine;
mod workload;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sqlite_engine::WriteMode;
use turso_engine::TxMode;
use workload::{Kind, WorkerReport};

const ENGINES: [&str; 6] = [
    "sqlite-pool",
    "sqlite-single-writer",
    "turso-wal",
    "turso-mvcc",
    "turso-mvcc-passive",
    "sqlx-turso-mvcc",
];

struct Options {
    seconds: u64,
    pace: Duration,
    dir: PathBuf,
    engines: Vec<String>,
}

fn parse_options() -> Result<Options, String> {
    let mut options = Options {
        seconds: 10,
        pace: Duration::ZERO,
        dir: PathBuf::from("target/bench-db"),
        engines: Vec::new(),
    };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--seconds" => {
                let value = arguments.next().ok_or("--seconds needs a value")?;
                options.seconds = value.parse().map_err(|_| "--seconds must be a number")?;
            }
            "--pace-ms" => {
                let value = arguments.next().ok_or("--pace-ms needs a value")?;
                let millis = value.parse().map_err(|_| "--pace-ms must be a number")?;
                options.pace = Duration::from_millis(millis);
            }
            "--dir" => options.dir = PathBuf::from(arguments.next().ok_or("--dir needs a path")?),
            engine if ENGINES.contains(&engine) => options.engines.push(engine.to_owned()),
            other => return Err(format!("unknown argument `{other}`; engines: {ENGINES:?}")),
        }
    }
    if options.engines.is_empty() {
        options.engines = ENGINES.iter().map(|engine| (*engine).to_owned()).collect();
    }
    Ok(options)
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), String> {
    let options = parse_options()?;
    std::fs::create_dir_all(&options.dir).map_err(|error| error.to_string())?;
    let window = Duration::from_secs(options.seconds);
    let shape = Shape { window, pace: options.pace };
    println!(
        "Window: {} s per engine. Writer pace: {} ms. Seed: {} articles.\n",
        options.seconds,
        options.pace.as_millis(),
        workload::SEED_ARTICLES
    );
    for engine in &options.engines {
        let path = fresh_path(&options.dir, engine)?;
        let run = run_engine(engine, &path, shape).await?;
        print_reports(engine, &run, window);
    }
    Ok(())
}

fn fresh_path(dir: &Path, engine: &str) -> Result<PathBuf, String> {
    let path = dir.join(format!("{engine}.db"));
    for suffix in ["", "-wal", "-shm", "-log"] {
        let file = PathBuf::from(format!("{}{suffix}", path.display()));
        if file.exists() {
            std::fs::remove_file(&file).map_err(|error| error.to_string())?;
        }
    }
    Ok(path)
}

/// How long each engine runs and how hard the batch writers push.
#[derive(Clone, Copy)]
struct Shape {
    window: Duration,
    pace: Duration,
}

/// One engine's measured window plus the rows actually stored afterwards.
struct Run {
    settings: String,
    reports: Vec<WorkerReport>,
    stored: (u64, u64),
}

async fn run_engine(engine: &str, path: &Path, shape: Shape) -> Result<Run, String> {
    match engine {
        "sqlite-pool" => run_sqlite(path, WriteMode::Pool, shape).await,
        "sqlite-single-writer" => run_sqlite(path, WriteMode::SingleWriter, shape).await,
        "turso-wal" => run_turso(path, TxMode::Wal, shape).await,
        "sqlx-turso-mvcc" => run_sqlx_turso(path, shape).await,
        "turso-mvcc-passive" => run_turso(path, TxMode::MvccPassive, shape).await,
        _ => run_turso(path, TxMode::Mvcc, shape).await,
    }
}

async fn run_sqlite(path: &Path, mode: WriteMode, shape: Shape) -> Result<Run, String> {
    let session = sqlite_engine::open(path, mode).await?;
    let deadline = Instant::now() + shape.window;
    let tasks: Vec<_> = Kind::ALL
        .into_iter()
        .map(|kind| tokio::spawn(workload::drive(session.clone(), kind, deadline, shape.pace)))
        .collect();
    let reports = join(tasks).await?;
    Ok(Run {
        settings: "journal_mode=wal synchronous=NORMAL pool=12 busy_timeout=30s".to_owned(),
        reports,
        stored: session.counts().await?,
    })
}

async fn run_sqlx_turso(path: &Path, shape: Shape) -> Result<Run, String> {
    let session = sqlx_turso_engine::open(path).await?;
    let deadline = Instant::now() + shape.window;
    let tasks: Vec<_> = Kind::ALL
        .into_iter()
        .map(|kind| tokio::spawn(workload::drive(session.clone(), kind, deadline, shape.pace)))
        .collect();
    let reports = join(tasks).await?;
    Ok(Run {
        settings: "journal_mode=mvcc synchronous=NORMAL pool=12 BEGIN CONCURRENT via SQLx 0.9".to_owned(),
        reports,
        stored: session.counts().await?,
    })
}

async fn run_turso(path: &Path, mode: TxMode, shape: Shape) -> Result<Run, String> {
    let engine = turso_engine::open(path, mode).await?;
    let settings = engine.settings().await?;
    let mut sessions = Vec::new();
    for kind in Kind::ALL {
        sessions.push((kind, engine.session().await?));
    }
    let deadline = Instant::now() + shape.window;
    let tasks: Vec<_> = sessions
        .into_iter()
        .map(|(kind, session)| tokio::spawn(workload::drive(session, kind, deadline, shape.pace)))
        .collect();
    let reports = join(tasks).await?;
    Ok(Run {
        settings,
        reports,
        stored: engine.counts().await?,
    })
}

async fn join(tasks: Vec<tokio::task::JoinHandle<WorkerReport>>) -> Result<Vec<WorkerReport>, String> {
    let mut reports = Vec::new();
    for task in tasks {
        reports.push(task.await.map_err(|error| error.to_string())?);
    }
    Ok(reports)
}

fn print_reports(engine: &str, run: &Run, window: Duration) {
    let seconds = window.as_secs_f64();
    let reports = &run.reports;
    println!("## {engine}\n\n{}\n", run.settings);
    println!("| worker | steps | rows/s | p50 ms | p99 ms | max ms | retries | errors |");
    println!("|---|---:|---:|---:|---:|---:|---:|---:|");
    let mut written = 0;
    for report in reports {
        if report.kind != Kind::Reader {
            written += report.rows;
        }
        println!(
            "| {} | {} | {:.0} | {:.2} | {:.2} | {:.2} | {} | {} |",
            report.kind.label(),
            report.steps(),
            report.rows as f64 / seconds,
            report.quantile_ms(0.5),
            report.quantile_ms(0.99),
            report.quantile_ms(1.0),
            report.retries,
            report.errors,
        );
    }
    println!("\nRows written per second, all writers: {:.0}", written as f64 / seconds);
    println!("{}", integrity(run));
    for report in reports.iter().filter(|report| report.errors > 0) {
        println!("First error ({}): {}", report.kind.label(), report.first_error.as_deref().unwrap_or(""));
    }
    println!();
}

/// Compare stored rows with what the writers reported committing.
fn integrity(run: &Run) -> String {
    let report = |kind| run.reports.iter().find(|report| report.kind == kind);
    let rss_steps = report(Kind::Rss).map_or(0, |report| report.steps() as u64);
    let expected_articles = workload::expected_articles(rss_steps);
    let expected_entities: u64 = [Kind::ImportA, Kind::ImportB]
        .into_iter()
        .filter_map(report)
        .map(|report| report.rows)
        .sum();
    let (articles, entities) = run.stored;
    let verdict = if (articles, entities) == (expected_articles, expected_entities) {
        "OK"
    } else {
        "MISMATCH"
    };
    format!(
        "Integrity {verdict}: articles {articles} (expected {expected_articles}), \
         entities {entities} (expected {expected_entities})"
    )
}
