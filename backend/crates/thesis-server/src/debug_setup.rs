//! Debug-route configuration, mirroring the FastAPI settings the `/debug` routes read.

use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use thesis_api::debug::{DebugConfig, DebugProviders};
use thesis_search::country_mentions::CountryAliases;

use crate::providers::ProviderClients;

const RSS_SOURCE_CATALOG: &str = include_str!("../../../app/data/rss_sources.json");
const COUNTRY_ALIASES: &str = include_str!("../../../app/data/country_aliases.json");
const DEFAULT_DEBUG_LOG_DIR: &str = "/tmp/scoop_debug_logs";

/// Python's `_env_enabled`: anything except `0`, `false`, `False`, or empty is on.
fn env_enabled(name: &str, default: &str) -> bool {
    let raw = env::var(name).unwrap_or_else(|_| default.to_owned());
    !matches!(raw.as_str(), "0" | "false" | "False" | "")
}

fn env_number<T: std::str::FromStr>(name: &str, default: T) -> T {
    env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// Flatten the catalog like `get_rss_sources()`: list URLs become `"Name - N"` entries
/// unless the source is consolidated.
fn flattened_sources() -> BTreeMap<String, Value> {
    let catalog: BTreeMap<String, Value> =
        serde_json::from_str(RSS_SOURCE_CATALOG).expect("checked-in RSS catalog is valid JSON");
    let mut flattened = BTreeMap::new();
    for (name, config) in catalog {
        let Some(fields) = config.as_object() else {
            continue;
        };
        match fields.get("url") {
            Some(Value::String(url)) if !url.trim().is_empty() => {
                flattened.insert(name, config.clone());
            }
            Some(Value::Array(urls)) if fields.get("consolidate") == Some(&Value::Bool(true)) => {
                if !urls.is_empty() {
                    flattened.insert(name, config.clone());
                }
            }
            Some(Value::Array(urls)) => {
                for (index, url) in urls.iter().enumerate() {
                    let Some(url) = url.as_str().filter(|url| !url.trim().is_empty()) else {
                        continue;
                    };
                    let mut entry = fields.clone();
                    entry.insert("url".to_owned(), Value::String(url.trim().to_owned()));
                    flattened.insert(format!("{name} - {}", index + 1), Value::Object(entry));
                }
            }
            _ => {}
        }
    }
    flattened
}

/// Debug configuration and the providers that already have Rust implementations.
///
/// Runtime introspection, parser tests, image backfill, and log-level control have no
/// Rust provider yet, so those routes answer 503 rather than inventing data.
pub(crate) fn debug_sidecar(clients: &ProviderClients) -> (DebugConfig, DebugProviders) {
    let session_log_directory = clients.llm_logs.session_directory();
    let config = DebugConfig {
        debug_log_directory: PathBuf::from(
            env::var("DEBUG_LOG_DIR").unwrap_or_else(|_| DEFAULT_DEBUG_LOG_DIR.to_owned()),
        ),
        session_log_directory,
        rss_sources: Arc::new(flattened_sources()),
        debug_mode: env_enabled("DEBUG", "0"),
        enable_database: env_enabled("ENABLE_DATABASE", "1"),
        enable_incremental_cache: env_enabled("ENABLE_INCREMENTAL_CACHE", "1"),
        embedding_batch_size: env_number("EMBEDDING_BATCH_SIZE", 64),
        embedding_max_per_minute: env_number("EMBEDDING_MAX_PER_MINUTE", 240),
        chroma_host: env::var("CHROMA_HOST").ok(),
        chroma_port: env::var("CHROMA_PORT")
            .ok()
            .and_then(|port| port.parse().ok()),
    };
    let aliases: std::collections::HashMap<String, Vec<String>> =
        serde_json::from_str(COUNTRY_ALIASES).expect("checked-in country aliases are valid JSON");
    let providers = DebugProviders {
        country_aliases: Some(Arc::new(CountryAliases::new(&aliases))),
        chroma: Some(Arc::new(clients.chroma.clone())),
        ..DebugProviders::default()
    };
    (config, providers)
}
