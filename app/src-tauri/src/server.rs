//! The Scoop server, run inside the app process (`thesis_server::run`).
//!
//! It listens on a free loopback port chosen at launch, keeps its database and models in
//! the app's data directory and its caches in the app's cache directory, and stops when the
//! app exits.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};

use thesis_server::{ApiToken, Profile, RuntimeConfig};
use tokio::sync::oneshot;

/// Pages the app serves come from these origins (Linux and macOS, then Windows and Android),
/// so the server must allow them to call it.
const APP_ORIGINS: &str = "tauri://localhost,http://tauri.localhost,https://tauri.localhost";

/// Where the server keeps its files.
pub struct Directories {
    /// Database, embedding model and downloaded bulk data.
    pub data: PathBuf,
    /// Image, source-research and debug-log caches the system may clear.
    pub cache: PathBuf,
}

/// A running server and the handle that stops it.
pub struct Server {
    stop: Option<oneshot::Sender<()>>,
}

impl Server {
    /// Ask the server to drain requests and stop its jobs.
    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

/// The work profile for this platform: one job at a time on a phone.
fn profile() -> Profile {
    if cfg!(target_os = "android") {
        Profile::PHONE
    } else {
        Profile::DESKTOP
    }
}

/// A loopback port nothing listens on now. The server binds it after migrating, so another
/// process could take it first; the start then fails and the splash page says so.
pub fn free_address() -> std::io::Result<SocketAddr> {
    let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    probe.local_addr()
}

/// Settings read from the process environment by the server's providers rather than from
/// `RuntimeConfig`. The defaults put caches in `/tmp`, which Android apps cannot write.
fn set_process_environment(directories: &Directories) {
    let cache = |name: &str| directories.cache.join(name).into_os_string();
    let values = [
        ("SCOOP_DATA_DIR", directories.data.clone().into_os_string()),
        ("IMAGE_CACHE_DIR", cache("images")),
        ("SOURCE_RESEARCH_CACHE_DIR", cache("source-research")),
        ("DEBUG_LOG_DIR", cache("debug-logs")),
        ("CORS_ORIGINS", APP_ORIGINS.into()),
    ];
    for (name, value) in values {
        // The app sets these once, during setup and before the server or any job reads the
        // environment.
        std::env::set_var(name, value);
    }
}

/// The server's settings; `listen` adds the address and route token for serving.
fn runtime_config(
    database: &Path,
    listen: Option<(SocketAddr, &ApiToken)>,
) -> Result<RuntimeConfig, String> {
    let mut settings = HashMap::from([
        ("THESIS_RUST_DATABASE_URL", database.display().to_string()),
        ("THESIS_PROFILE", profile().name.to_string()),
    ]);
    if let Some((address, token)) = listen {
        settings.insert("THESIS_RUST_BIND", address.to_string());
        settings.insert("THESIS_RUST_API_TOKEN", token.as_str().to_owned());
    }
    RuntimeConfig::from_lookup(|name| settings.get(name).cloned())
        .map(|config| config.with_job_control(crate::background::job_control().clone()))
        .map_err(|error| format!("server settings are invalid: {error}"))
}

impl Directories {
    /// The server's SQLite database.
    pub fn database(&self) -> PathBuf {
        self.data.join("thesis.sqlite")
    }

    /// Create both directories and point the server's environment settings at them.
    pub fn prepare(&self) -> Result<(), String> {
        for directory in [&self.data, &self.cache] {
            std::fs::create_dir_all(directory)
                .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
        }
        set_process_environment(self);
        Ok(())
    }
}

/// Start the server on `address`, every route under `/<token>`, on the Tauri async runtime.
/// `on_exit` receives the error if
/// it stops on its own. Call [`Directories::prepare`] first.
pub fn start(
    directories: &Directories,
    address: SocketAddr,
    token: &ApiToken,
    on_exit: impl FnOnce(Result<(), String>) + Send + 'static,
) -> Result<Server, String> {
    let config = runtime_config(&directories.database(), Some((address, token)))?;
    let log_level = crate::background::log_level();
    let (stop, stopped) = oneshot::channel::<()>();
    tauri::async_runtime::spawn(async move {
        crate::background::claim_database_for_server().await;
        let shutdown = async move {
            let _ = stopped.await;
        };
        let result = thesis_server::run(config, log_level, shutdown)
            .await
            .map_err(|error| error.to_string());
        if let Err(error) = &result {
            tracing::error!(%error, "the server stopped");
        }
        on_exit(result);
    });
    Ok(Server { stop: Some(stop) })
}

/// Refresh news once with no server running (the WorkManager worker in a process the
/// activity has not started). True when refreshed, or when there is no database yet: first
/// run has not chosen a snapshot.
#[cfg(target_os = "android")]
pub async fn refresh_once(directories: &Directories) -> Result<bool, String> {
    if !directories.database().exists() {
        return Ok(true);
    }
    directories.prepare()?;
    let config = runtime_config(&directories.database(), None)?;
    thesis_server::refresh_news(&config)
        .await
        .map_err(|error| error.to_string())
}
