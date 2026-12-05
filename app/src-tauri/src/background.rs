//! Work while the app is out of sight. On Android the server's jobs pause when the activity
//! pauses and resume with it (`lib.rs`), and WorkManager's `RefreshWorker` refreshes news on a
//! schedule through `refreshNews` below: in the server started in this process when there is
//! one, else with no server at all.
//!
//! Only one of them may open the database at a time: two migrations at once fail. A refresh
//! without a server holds [`database`] throughout; the server takes it before it starts, so
//! opening the app during such a refresh waits for it to finish.

use std::sync::OnceLock;

use thesis_server::{JobControl, LogLevelController};
use tokio::sync::Mutex;

/// Whether this process has started its server, guarded by the database lock.
pub struct Database {
    server_started: bool,
}

/// The process's database lock.
pub fn database() -> &'static Mutex<Database> {
    static DATABASE: OnceLock<Mutex<Database>> = OnceLock::new();
    DATABASE.get_or_init(|| {
        Mutex::new(Database {
            server_started: false,
        })
    })
}

/// Wait until no refresh without a server has the database, and keep later ones from opening
/// it: from now on the worker asks this process's server instead.
pub async fn claim_database_for_server() {
    database().lock().await.server_started = true;
}

/// The process's one job control, shared by the server, the activity events and the worker.
pub fn job_control() -> &'static JobControl {
    static CONTROL: OnceLock<JobControl> = OnceLock::new();
    CONTROL.get_or_init(JobControl::default)
}

/// The process log filter, installed on first use: either the worker or the activity can
/// start the process, and a second installation would panic.
pub fn log_level() -> LogLevelController {
    static LEVEL: OnceLock<LogLevelController> = OnceLock::new();
    LEVEL.get_or_init(thesis_server::init_logging).clone()
}

#[cfg(target_os = "android")]
mod worker {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::PathBuf;
    use std::time::Duration;

    use jni::objects::{JObject, JString};
    use jni::sys::{jboolean, JNI_FALSE};
    use jni::JNIEnv;

    use crate::server::{self, Directories};

    /// `RefreshWorker.refreshNews(dataDir, cacheDir)`: true when news was refreshed or there
    /// was nothing to refresh (no database yet), false when the refresh failed and should be
    /// retried.
    #[no_mangle]
    pub extern "system" fn Java_dev_thesis_scoop_RefreshWorker_refreshNews<'local>(
        mut env: JNIEnv<'local>,
        _worker: JObject<'local>,
        data: JString<'local>,
        cache: JString<'local>,
    ) -> jboolean {
        let directories = match (env.get_string(&data), env.get_string(&cache)) {
            (Ok(data), Ok(cache)) => Directories {
                data: PathBuf::from(String::from(data)),
                cache: PathBuf::from(String::from(cache)),
            },
            _ => return JNI_FALSE,
        };
        // A panic must not unwind into the JVM.
        let refreshed = catch_unwind(AssertUnwindSafe(|| refresh(&directories))).unwrap_or(false);
        jboolean::from(refreshed)
    }

    /// How long the worker waits for a server that is starting to offer its refresh.
    const SERVER_WAIT: Duration = Duration::from_secs(120);
    const SERVER_POLL: Duration = Duration::from_secs(1);

    fn refresh(directories: &Directories) -> bool {
        let _ = super::log_level();
        tauri::async_runtime::block_on(async {
            let database = super::database().lock().await;
            if database.server_started {
                drop(database);
                return refresh_in_server().await;
            }
            // The lock stays held: a server starting now waits for this refresh.
            match server::refresh_once(directories).await {
                Ok(refreshed) => {
                    tracing::info!(refreshed, "background refresh ran without a server");
                    refreshed
                }
                Err(error) => {
                    tracing::warn!(%error, "background refresh failed");
                    false
                }
            }
        })
    }

    /// Refresh in this process's server, waiting while it migrates and loads its cache. False
    /// when it offers no refresh in time (it failed to start, or ingestion is off).
    async fn refresh_in_server() -> bool {
        let started = tokio::time::Instant::now();
        loop {
            if let Some(refreshed) = super::job_control().refresh_now().await {
                tracing::info!(refreshed, "background refresh ran in the app's server");
                return refreshed;
            }
            if started.elapsed() >= SERVER_WAIT {
                tracing::warn!("the app's server offered no refresh; retrying later");
                return false;
            }
            tokio::time::sleep(SERVER_POLL).await;
        }
    }
}
