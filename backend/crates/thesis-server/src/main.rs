//! `thesis-server [migrate | --openapi]`: serve until Ctrl-C or SIGTERM, apply the migrations,
//! or print the OpenAPI contract. Settings come from the environment and `backend/.env`.

use std::env;

use thesis_server::{RuntimeConfig, ServerError};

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
