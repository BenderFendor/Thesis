//! Process-owned tracing filter shared with the loopback debug controller.

use thesis_api::debug::{DebugLogLevelProvider, DebugProviderError};
use tracing_subscriber::{prelude::*, reload, EnvFilter, Registry};

/// Handle to the process log filter; the loopback debug routes read and change the level.
#[derive(Clone)]
pub struct LogLevelController {
    handle: reload::Handle<EnvFilter, Registry>,
}

pub(crate) fn init() -> LogLevelController {
    let (filter, handle) = reload::Layer::new(default_filter());
    let registry = tracing_subscriber::registry().with(filter);
    // Android discards stdout: events go to logcat (tag `scoop`), which adds its own time.
    #[cfg(target_os = "android")]
    registry
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .without_time()
                .with_writer(android::Logcat),
        )
        .init();
    #[cfg(not(target_os = "android"))]
    registry.with(tracing_subscriber::fmt::layer()).init();
    LogLevelController { handle }
}

/// `RUST_LOG`, else errors only; on Android, where an app has no environment to set it in,
/// else warnings and progress.
fn default_filter() -> EnvFilter {
    if cfg!(target_os = "android") {
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
    } else {
        EnvFilter::from_default_env()
    }
}

/// A `tracing` writer that sends each formatted event to logcat at the event's priority.
#[cfg(target_os = "android")]
mod android {
    use std::ffi::{c_char, c_int, CStr, CString};
    use std::io;

    use tracing::{Level, Metadata};
    use tracing_subscriber::fmt::MakeWriter;

    #[link(name = "log")]
    extern "C" {
        fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    const TAG: &CStr = c"scoop";
    /// `ANDROID_LOG_INFO`; the others follow from `android/log.h`.
    const INFO: c_int = 4;

    pub(super) struct Logcat;

    /// One event's formatted text, written to logcat when the formatter drops it.
    pub(super) struct Event {
        priority: c_int,
        text: Vec<u8>,
    }

    impl io::Write for Event {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.text.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for Event {
        fn drop(&mut self) {
            let mut text = std::mem::take(&mut self.text);
            text.retain(|byte| *byte != 0);
            while text.last() == Some(&b'\n') {
                text.pop();
            }
            if text.is_empty() {
                return;
            }
            let Ok(text) = CString::new(text) else {
                return;
            };
            // SAFETY: both arguments are NUL-terminated strings that outlive the call, which
            // only reads them.
            unsafe {
                __android_log_write(self.priority, TAG.as_ptr(), text.as_ptr());
            }
        }
    }

    impl<'a> MakeWriter<'a> for Logcat {
        type Writer = Event;

        fn make_writer(&'a self) -> Event {
            Event {
                priority: INFO,
                text: Vec::new(),
            }
        }

        fn make_writer_for(&'a self, meta: &Metadata<'_>) -> Event {
            let priority = match *meta.level() {
                Level::ERROR => 6,
                Level::WARN => 5,
                Level::INFO => INFO,
                Level::DEBUG => 3,
                Level::TRACE => 2,
            };
            Event {
                priority,
                text: Vec::new(),
            }
        }
    }
}

impl DebugLogLevelProvider for LogLevelController {
    fn current_level(&self) -> Result<String, DebugProviderError> {
        self.handle
            .with_current(|filter| {
                match filter
                    .max_level_hint()
                    .unwrap_or(tracing::level_filters::LevelFilter::TRACE)
                {
                    tracing::level_filters::LevelFilter::OFF => "OFF".to_owned(),
                    tracing::level_filters::LevelFilter::ERROR => "ERROR".to_owned(),
                    tracing::level_filters::LevelFilter::WARN => "WARNING".to_owned(),
                    tracing::level_filters::LevelFilter::INFO => "INFO".to_owned(),
                    tracing::level_filters::LevelFilter::DEBUG => "DEBUG".to_owned(),
                    tracing::level_filters::LevelFilter::TRACE => "TRACE".to_owned(),
                }
            })
            .map_err(|error| DebugProviderError::Failed(error.to_string()))
    }

    fn set_level(&self, level: &str) -> Result<(), DebugProviderError> {
        // Rust has no CRITICAL severity; ERROR is its highest event severity.
        let directive = match level {
            "DEBUG" => "debug",
            "INFO" => "info",
            "WARNING" => "warn",
            "ERROR" | "CRITICAL" => "error",
            _ => {
                return Err(DebugProviderError::Failed(
                    "unsupported log level".to_owned(),
                ))
            }
        };
        self.handle
            .reload(EnvFilter::new(directive))
            .map_err(|error| DebugProviderError::Failed(error.to_string()))
    }
}
