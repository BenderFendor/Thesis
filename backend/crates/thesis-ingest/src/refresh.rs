//! Pure RSS refresh policy ported from `app/services/rss_ingestion.py`: adaptive fetch
//! deadlines, per-source poll scheduling, image normalization, and cache publication rules.

use serde_json::Value;
use url::Url;

/// Base per-source poll interval.
pub const DEFAULT_POLL_INTERVAL_SECONDS: i64 = 600;
/// Shortest allowed poll interval.
pub const MIN_POLL_INTERVAL_SECONDS: i64 = 300;
/// Longest allowed poll interval.
pub const MAX_POLL_INTERVAL_SECONDS: i64 = 14_400;

/// Fetch deadline when no prior success is known.
pub const DEFAULT_FETCH_TIMEOUT_MS: i64 = 5_000;
/// Shortest adaptive fetch deadline.
pub const MIN_FETCH_TIMEOUT_MS: i64 = 2_000;
/// Longest adaptive fetch deadline.
pub const MAX_FETCH_TIMEOUT_MS: i64 = 25_000;
/// Margin added to the slowest prior success.
pub const FETCH_TIMEOUT_MARGIN_MS: i64 = 1_000;

const IDLE_BACKOFF_THRESHOLDS: [(i64, i64); 3] = [(5, 1_800), (10, 3_600), (20, 14_400)];

/// Result of `_poll_schedule`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollSchedule {
    /// Seconds until the next check.
    pub interval_seconds: i64,
    /// Why this interval was chosen.
    pub reason: &'static str,
    /// Consecutive failures after this poll.
    pub failures: i64,
    /// Consecutive idle checks after this poll.
    pub idle_checks: i64,
}

/// Recent-activity summary of one source (`_get_source_activity_snapshot`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Activity {
    /// Articles published in the last 24 hours.
    pub recent_count: i64,
    /// Age of the newest article in hours.
    pub freshest_age_hours: Option<f64>,
}

/// Poll interval after a number of consecutive idle checks.
pub fn idle_poll_interval(consecutive_idle_checks: i64) -> i64 {
    IDLE_BACKOFF_THRESHOLDS
        .iter()
        .rev()
        .find(|(threshold, _)| consecutive_idle_checks >= *threshold)
        .map_or(DEFAULT_POLL_INTERVAL_SECONDS, |(_, seconds)| *seconds)
}

fn clamp_poll_interval(seconds: i64) -> i64 {
    seconds.clamp(MIN_POLL_INTERVAL_SECONDS, MAX_POLL_INTERVAL_SECONDS)
}

/// Next poll interval and counters for one source (`_poll_schedule`).
pub fn poll_schedule(
    status: &str,
    article_count: i64,
    activity: Activity,
    previous_failures: i64,
    previous_idle: i64,
    base_interval_seconds: i64,
) -> PollSchedule {
    if status == "error" {
        let failures = previous_failures + 1;
        return PollSchedule {
            interval_seconds: clamp_poll_interval(
                base_interval_seconds.saturating_mul(1 << failures.min(2)),
            ),
            reason: "error_backoff",
            failures,
            idle_checks: previous_idle,
        };
    }
    if status == "not_modified" || article_count <= 0 {
        let idle_checks = previous_idle + 1;
        return PollSchedule {
            interval_seconds: clamp_poll_interval(idle_poll_interval(idle_checks)),
            reason: "idle_backoff",
            failures: 0,
            idle_checks,
        };
    }
    let fresh_within = |hours: f64| activity.freshest_age_hours.is_some_and(|age| age <= hours);
    let (interval_seconds, reason) = if activity.recent_count >= 8 || fresh_within(2.0) {
        (MIN_POLL_INTERVAL_SECONDS, "high_activity")
    } else if activity.recent_count >= 3 || fresh_within(6.0) {
        (
            clamp_poll_interval(base_interval_seconds),
            "steady_activity",
        )
    } else {
        (
            clamp_poll_interval(base_interval_seconds.saturating_mul(2)),
            "low_activity",
        )
    };
    PollSchedule {
        interval_seconds,
        reason,
        failures: 0,
        idle_checks: 0,
    }
}

/// Python `_coerce_int`: integers pass through, integral floats truncate, everything else is 0.
pub fn coerce_int(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|float| float as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

fn sub_feeds(stat: &Value) -> &[Value] {
    stat.get("sub_feeds")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

/// Positive fetch durations of successful sub-feeds.
pub fn successful_fetch_durations_ms(stats: &[Value]) -> Vec<i64> {
    stats
        .iter()
        .flat_map(sub_feeds)
        .filter(|sub| sub.get("status").and_then(Value::as_str) == Some("success"))
        .map(|sub| coerce_int(sub.get("fetch_duration_ms")))
        .filter(|duration| *duration > 0)
        .collect()
}

/// Main-pass deadline: slowest prior success plus one second, within fixed bounds.
pub fn adaptive_fetch_timeout_ms(stats: &[Value]) -> i64 {
    successful_fetch_durations_ms(stats)
        .into_iter()
        .max()
        .map_or(DEFAULT_FETCH_TIMEOUT_MS, |slowest| {
            (slowest + FETCH_TIMEOUT_MARGIN_MS).clamp(MIN_FETCH_TIMEOUT_MS, MAX_FETCH_TIMEOUT_MS)
        })
}

/// Whether any sub-feed of the source timed out.
pub fn source_stat_timed_out(stat: &Value) -> bool {
    sub_feeds(stat)
        .iter()
        .any(|sub| sub.get("timed_out") == Some(&Value::Bool(true)))
}

/// Whether a source's fresh articles may replace its cached ones.
pub fn source_stat_can_replace_articles(stat: &Value) -> bool {
    matches!(
        stat.get("status").and_then(Value::as_str),
        Some("success" | "warning")
    ) && !source_stat_timed_out(stat)
}

/// `_preserve_incomplete_source_articles`: keep the previous articles of sources that failed
/// or timed out, and take fresh articles for everyone else.
pub fn preserve_incomplete_source_articles(
    fresh: Vec<Value>,
    stats: &[Value],
    previous: &[Value],
) -> Vec<Value> {
    let incomplete: Vec<&str> = stats
        .iter()
        .filter(|stat| !source_stat_can_replace_articles(stat))
        .filter_map(|stat| stat.get("name").and_then(Value::as_str))
        .filter(|name| !name.is_empty())
        .collect();
    if incomplete.is_empty() {
        return fresh;
    }
    let is_incomplete = |article: &Value| {
        article
            .get("source")
            .and_then(Value::as_str)
            .is_some_and(|source| incomplete.contains(&source))
    };
    let mut retained: Vec<Value> = fresh
        .into_iter()
        .filter(|article| !is_incomplete(article))
        .collect();
    retained.extend(previous.iter().filter(|a| is_incomplete(a)).cloned());
    retained
}

/// `_normalize_article_image` plus `is_valid_image_url`.
pub fn normalize_article_image(image: Option<&str>, article_url: &str) -> Option<String> {
    let image = image.filter(|value| !value.is_empty())?;
    let absolute = if let Some(rest) = image.strip_prefix("//") {
        format!("https://{rest}")
    } else if image.starts_with("http://") || image.starts_with("https://") {
        image.to_owned()
    } else {
        Url::parse(article_url).ok()?.join(image).ok()?.to_string()
    };
    is_valid_image_url(&absolute).then(|| secure_image_url(&absolute))
}

/// The image over HTTPS. Browsers upgrade plain-HTTP images on secure pages anyway, and the
/// release Android app allows plain HTTP only to its own loopback server.
pub fn secure_image_url(url: &str) -> String {
    match url.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("http://") => format!("https://{}", &url[7..]),
        _ => url.to_owned(),
    }
}

/// Python `is_valid_image_url`: reject data URIs, placeholders, and SVG.
pub fn is_valid_image_url(url: &str) -> bool {
    let lowered = url.trim().to_lowercase();
    !lowered.is_empty()
        && !lowered.starts_with("data:")
        && !lowered.contains("placeholder")
        && !lowered.ends_with(".svg")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plain_http_images_are_requested_over_https() {
        assert_eq!(
            normalize_article_image(Some("http://images.euronews.com/a.jpg"), "https://e.org/x"),
            Some("https://images.euronews.com/a.jpg".to_owned())
        );
        assert_eq!(
            secure_image_url("HTTP://e.org/a.jpg"),
            "https://e.org/a.jpg"
        );
        assert_eq!(
            secure_image_url("https://e.org/a.jpg"),
            "https://e.org/a.jpg"
        );
        assert_eq!(
            normalize_article_image(Some("/a.jpg"), "http://e.org/story"),
            Some("https://e.org/a.jpg".to_owned()),
            "a relative image on a plain-HTTP page"
        );
    }

    fn quiet() -> Activity {
        Activity {
            recent_count: 0,
            freshest_age_hours: None,
        }
    }

    #[test]
    fn idle_interval_steps_up_at_thresholds() {
        let seen: Vec<i64> = [0, 4, 5, 9, 10, 19, 20, 99]
            .into_iter()
            .map(idle_poll_interval)
            .collect();
        assert_eq!(seen, [600, 600, 1800, 1800, 3600, 3600, 14400, 14400]);
    }

    #[test]
    fn error_backoff_doubles_then_caps_at_four_times() {
        let first = poll_schedule("error", 0, quiet(), 0, 3, 600);
        assert_eq!(
            (first.interval_seconds, first.failures, first.idle_checks),
            (1200, 1, 3)
        );
        let third = poll_schedule("error", 0, quiet(), 2, 0, 600);
        assert_eq!((third.interval_seconds, third.failures), (2400, 3));
        assert_eq!(
            poll_schedule("error", 0, quiet(), 9, 0, 6000).interval_seconds,
            14_400
        );
    }

    #[test]
    fn empty_or_not_modified_sources_count_as_idle() {
        let schedule = poll_schedule("success", 0, quiet(), 4, 4, 600);
        assert_eq!(
            (schedule.reason, schedule.interval_seconds),
            ("idle_backoff", 1800)
        );
        assert_eq!((schedule.failures, schedule.idle_checks), (0, 5));
        assert_eq!(
            poll_schedule("not_modified", 9, quiet(), 0, 0, 600).idle_checks,
            1
        );
    }

    #[test]
    fn activity_selects_interval() {
        let busy = Activity {
            recent_count: 8,
            freshest_age_hours: None,
        };
        assert_eq!(
            poll_schedule("success", 5, busy, 0, 0, 600).reason,
            "high_activity"
        );
        let fresh = Activity {
            recent_count: 0,
            freshest_age_hours: Some(2.0),
        };
        assert_eq!(
            poll_schedule("success", 5, fresh, 0, 0, 900).interval_seconds,
            300
        );
        let steady = Activity {
            recent_count: 3,
            freshest_age_hours: Some(20.0),
        };
        let schedule = poll_schedule("success", 5, steady, 0, 0, 900);
        assert_eq!(
            (schedule.reason, schedule.interval_seconds),
            ("steady_activity", 900)
        );
        let low = Activity {
            recent_count: 1,
            freshest_age_hours: Some(30.0),
        };
        let schedule = poll_schedule("success", 5, low, 0, 0, 900);
        assert_eq!(
            (schedule.reason, schedule.interval_seconds),
            ("low_activity", 1800)
        );
    }

    #[test]
    fn adaptive_timeout_tracks_slowest_success() {
        assert_eq!(adaptive_fetch_timeout_ms(&[]), 5000);
        let stats = vec![json!({"sub_feeds": [
            {"status": "success", "fetch_duration_ms": 1200},
            {"status": "success", "fetch_duration_ms": 3400},
            {"status": "error", "fetch_duration_ms": 90000},
        ]})];
        assert_eq!(adaptive_fetch_timeout_ms(&stats), 4400);
        let fast = vec![json!({"sub_feeds": [{"status": "success", "fetch_duration_ms": 10}]})];
        assert_eq!(adaptive_fetch_timeout_ms(&fast), 2000);
        let slow = vec![json!({"sub_feeds": [{"status": "success", "fetch_duration_ms": 99000}]})];
        assert_eq!(adaptive_fetch_timeout_ms(&slow), 25000);
    }

    #[test]
    fn timed_out_sources_keep_their_previous_articles() {
        let stats = vec![
            json!({"name": "A", "status": "success", "sub_feeds": [{"timed_out": true}]}),
            json!({"name": "B", "status": "success"}),
            json!({"name": "C", "status": "error"}),
        ];
        let fresh = vec![
            json!({"source": "A", "title": "new-a"}),
            json!({"source": "B", "title": "new-b"}),
        ];
        let previous = vec![
            json!({"source": "A", "title": "old-a"}),
            json!({"source": "B", "title": "old-b"}),
            json!({"source": "C", "title": "old-c"}),
        ];
        let kept = preserve_incomplete_source_articles(fresh, &stats, &previous);
        let titles: Vec<&str> = kept.iter().map(|a| a["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["new-b", "old-a", "old-c"]);
    }

    #[test]
    fn image_urls_resolve_and_reject_placeholders() {
        let base = "https://news.example/a/b.html";
        assert_eq!(
            normalize_article_image(Some("//cdn.example/x.jpg"), base).as_deref(),
            Some("https://cdn.example/x.jpg")
        );
        assert_eq!(
            normalize_article_image(Some("/img/x.jpg"), base).as_deref(),
            Some("https://news.example/img/x.jpg")
        );
        assert_eq!(
            normalize_article_image(Some("x.jpg"), base).as_deref(),
            Some("https://news.example/a/x.jpg")
        );
        assert_eq!(
            normalize_article_image(Some("https://a/placeholder.png"), base),
            None
        );
        assert_eq!(
            normalize_article_image(Some("https://a/logo.SVG"), base),
            None
        );
        assert_eq!(normalize_article_image(Some(""), base), None);
        assert_eq!(normalize_article_image(None, base), None);
    }
}
