//! Work while the app is out of sight. On Android the server's jobs pause when the activity
//! pauses and resume with it (`lib.rs`), and WorkManager's `RefreshWorker` refreshes news on a
//! schedule through `refreshNews` below: in the server already running in this process when
//! there is one, else with no server at all.

use std::sync::OnceLock;

use thesis_server::{JobControl, LogLevelController};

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

    fn refresh(directories: &Directories) -> bool {
        let _ = super::log_level();
        tauri::async_runtime::block_on(async {
            if let Some(refreshed) = super::job_control().refresh_now().await {
                tracing::info!(refreshed, "background refresh ran in the app's server");
                return refreshed;
            }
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
}
