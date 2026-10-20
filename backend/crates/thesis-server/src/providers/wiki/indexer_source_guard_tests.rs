use serde_json::json;

use super::build_source_url_guard;

#[test]
fn source_guards_preserve_scope_alias_and_mismatch_precedence() {
    let cases = [
        (
            "https://news.google.com/rss/search?q=world&q=site%3Aexample.test",
            "https://example.test",
            "ok",
            "site_scoped_aggregator_matches_inferred_website",
        ),
        (
            "https://news.google.com/rss/search?q=world+site%3Aexample.test%29",
            "https://example.test",
            "ok",
            "site_scoped_aggregator_matches_inferred_website",
        ),
        (
            "https://news.google.com/rss/search?q=world",
            "https://example.test",
            "mismatch",
            "configured_feed_is_aggregator",
        ),
        (
            "https://feeds.example.test/rss.xml",
            "https://www.example.test",
            "ok",
            "configured_host_matches_inferred_website",
        ),
        (
            "https://feeds.example.test/rss.xml",
            "https://other.test",
            "mismatch",
            "configured_host_differs_from_inferred_website",
        ),
        (
            "https://asiaplustj.info/rss.xml",
            "https://asiaplus.news",
            "ok",
            "configured_host_matches_inferred_website",
        ),
    ];
    for (feed, website, status, reason) in cases {
        let guard = build_source_url_guard(&json!(feed), Some(website));
        assert_eq!(guard["status"], status, "{feed}");
        assert_eq!(guard["reason"], reason, "{feed}");
    }
    let guard = build_source_url_guard(&json!(null), Some("https://example.test"));
    assert_eq!(guard["status"], "unknown");
    assert_eq!(guard["reason"], serde_json::Value::Null);
}
