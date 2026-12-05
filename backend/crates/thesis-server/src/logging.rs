//! Process-owned tracing filter shared with the loopback debug controller.

use thesis_api::debug::{DebugLogLevelProvider, DebugProviderError};
use tracing_subscriber::{prelude::*, reload, EnvFilter, Registry};

/// Handle to the process log filter; the loopback debug routes read and change the level.
pub struct LogLevelController {
    handle: reload::Handle<EnvFilter, Registry>,
}

pub(crate) fn init() -> LogLevelController {
    let (filter, handle) = reload::Layer::new(EnvFilter::from_default_env());
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .init();
    LogLevelController { handle }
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
