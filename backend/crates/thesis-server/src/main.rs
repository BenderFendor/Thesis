//! `thesis-server [migrate | --openapi | snapshot export <file> | snapshot share [--bind <addr>]]`:
//! serve until Ctrl-C or SIGTERM, apply the migrations, print the OpenAPI contract, write a
//! snapshot of the database to a file, or serve a snapshot for the Android app to download
//! (`thesis_server::snapshot`). Settings come from the environment and `backend/.env`.

use std::env;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;

use thesis_server::snapshot::{self, SHARE_PORT};
use thesis_server::{RuntimeConfig, ServerError};

const USAGE: &str = "usage: thesis-server snapshot export <file> | snapshot share [--bind <addr>]";

async fn snapshot_command(arguments: &[String]) -> Result<(), ServerError> {
    let config = RuntimeConfig::from_env()?;
    match arguments {
        [command, file] if command == "export" => {
            let summary = snapshot::export(&config, Path::new(file)).await?;
            println!(
                "wrote {file}: {} articles, schema {}",
                summary.articles, summary.latest_migration
            );
            Ok(())
        }
        [command, rest @ ..] if command == "share" => {
            let bind = match rest {
                [] => SocketAddr::from((Ipv4Addr::UNSPECIFIED, SHARE_PORT)),
                [flag, address] if flag == "--bind" => address.parse()?,
                _ => return Err(USAGE.into()),
            };
            snapshot::share(&config, &thesis_server::data_dir(), bind, shutdown_signal()).await
        }
        _ => Err(USAGE.into()),
    }
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if arguments.iter().any(|argument| argument == "--openapi") {
        println!("{}", thesis_server::openapi_json()?);
        return Ok(());
    }
    // A `.env` file supplies defaults; variables already in the environment win.
    let _ = dotenvy::dotenv();
    if arguments
        .first()
        .is_some_and(|argument| argument == "migrate")
    {
        let report = thesis_server::migrate(&RuntimeConfig::from_env()?).await?;
        println!(
            "schema ready: source={:?} latest_version={}",
            report.source, report.latest_version
        );
        return Ok(());
    }

    if arguments
        .first()
        .is_some_and(|argument| argument == "snapshot")
    {
        return snapshot_command(&arguments[1..]).await;
    }

    let log_level = thesis_server::init_logging();
    let config = RuntimeConfig::from_env()?;
    thesis_server::run(config, log_level, shutdown_signal()).await
}

/// Resolves on Ctrl-C or, on Unix, SIGTERM, which is what `runlocal.sh` and service managers send.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            },
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
