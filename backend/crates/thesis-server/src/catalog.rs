//! The checked-in RSS source catalog, flattened the way `get_rss_sources()` does.

use std::collections::BTreeMap;

use serde_json::Value;

const RSS_SOURCE_CATALOG: &str = include_str!("../../../app/data/rss_sources.json");

/// Flatten the catalog like `get_rss_sources()`: list URLs become `"Name - N"` entries
/// unless the source is consolidated.
pub(crate) fn flattened_sources() -> BTreeMap<String, Value> {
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
