//! Catalog ratings job: copy each catalog source's bias, factual rating, country and funding type
//! into `source_metadata`, where the blindspot viewer and the wiki read them. These are catalog
//! assessments, not verified facts; a source the catalog does not rate gets no rating at all.

use std::time::Duration;

use reqwest::Url;
use serde_json::{json, Value};
use thesis_db::{Database, SourceRatingWrite};

use crate::catalog::flattened_sources;
use crate::jobs::{JobError, JobReport, JobSpec};

pub(crate) const SOURCE_RATINGS_JOB: JobSpec = JobSpec {
    name: "source_ratings_sync",
    start_delay: Duration::from_secs(5),
    every: Duration::from_secs(86_400),
    timeout: Duration::from_secs(120),
    backoff_initial: Duration::from_secs(60),
    backoff_max: Duration::from_secs(3600),
};

/// Reviewed paywall models the catalog may state. Anything else is treated as unreviewed.
const PAYWALL_MODELS: [&str; 4] = ["hard", "metered", "freemium", "free"];

fn text(entry: &Value, key: &str) -> Option<String> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// The catalog's words for "no rating" and "no single country".
fn rated(value: Option<String>, none: &[&str]) -> Option<String> {
    value.filter(|text| !none.iter().any(|word| text.eq_ignore_ascii_case(word)))
}

fn domain(entry: &Value) -> Option<String> {
    let url = text(entry, "site_url").or_else(|| text(entry, "url"))?;
    let host = Url::parse(&url).ok()?.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

fn rating(name: &str, entry: &Value) -> SourceRatingWrite {
    SourceRatingWrite {
        source_name: name.to_owned(),
        normalized_name: name.to_lowercase(),
        domain: domain(entry),
        country: rated(text(entry, "country"), &["international"]),
        political_bias: rated(text(entry, "bias_rating"), &["none", "unknown"]),
        factual_rating: rated(text(entry, "factual_reporting"), &["none", "unknown"]),
        funding_type: text(entry, "funding_type"),
        paywall_model: text(entry, "paywall_model")
            .map(|model| model.to_ascii_lowercase())
            .filter(|model| PAYWALL_MODELS.contains(&model.as_str())),
        is_paywalled: entry
            .get("is_paywalled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

pub(crate) async fn source_ratings_run(database: Database) -> Result<JobReport, JobError> {
    let rows: Vec<SourceRatingWrite> = flattened_sources()
        .iter()
        .map(|(name, entry)| rating(name, entry))
        .collect();
    let changed = database
        .sync_source_ratings(&rows)
        .await
        .map_err(|error| JobError {
            message: error.to_string(),
            retryable: true,
        })?;
    Ok(JobReport::success(json!({
        "catalog_sources": rows.len(),
        "rows_written": changed,
        "with_bias": rows.iter().filter(|row| row.political_bias.is_some()).count(),
        "with_factual_rating": rows.iter().filter(|row| row.factual_rating.is_some()).count(),
    })))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::rating;

    #[test]
    fn missing_ratings_stay_missing_instead_of_becoming_unknown_labels() {
        let unrated = rating(
            "Wire",
            &json!({
                "url": "https://www.wire.example/rss.xml", "country": "International",
                "bias_rating": "None", "factual_reporting": "unknown", "funding_type": "Commercial",
            }),
        );
        assert_eq!(unrated.country, None);
        assert_eq!(unrated.political_bias, None);
        assert_eq!(unrated.factual_rating, None);
        assert_eq!(unrated.funding_type.as_deref(), Some("Commercial"));
        assert_eq!(unrated.domain.as_deref(), Some("wire.example"));
    }

    #[test]
    fn only_reviewed_paywall_models_are_kept() {
        let model = |value: &str| {
            rating(
                "S",
                &json!({ "url": "https://s.example/feed", "paywall_model": value }),
            )
            .paywall_model
        };
        assert_eq!(model("Metered").as_deref(), Some("metered"));
        assert_eq!(model("hard").as_deref(), Some("hard"));
        assert_eq!(model("paid"), None);
        assert_eq!(model(""), None);
        assert_eq!(
            rating("S", &json!({ "url": "https://s.example/feed" })).paywall_model,
            None
        );
    }

    #[test]
    fn rated_sources_keep_the_catalog_values() {
        let rated = rating(
            "Paper",
            &json!({
                "site_url": "https://paper.example", "url": "https://x/feed", "country": "GB",
                "bias_rating": "Left-Center", "factual_reporting": "high",
            }),
        );
        assert_eq!(rated.political_bias.as_deref(), Some("Left-Center"));
        assert_eq!(rated.factual_rating.as_deref(), Some("high"));
        assert_eq!(rated.country.as_deref(), Some("GB"));
        assert_eq!(rated.domain.as_deref(), Some("paper.example"));
    }
}
