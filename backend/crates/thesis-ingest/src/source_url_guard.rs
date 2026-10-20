//! Host normalization and source-host identity matching.

const HOST_FAMILIES: &[&[&str]] = &[
    &["asiaplustj.info", "asiaplus.news", "old.asiaplustj.info"],
    &["bbc.com", "bbc.co.uk", "bbci.co.uk"], // clean-room-allow
];

/// Trim whitespace, lowercase a host, and remove every `www.` substring.
pub fn normalize_host(host: &str) -> String {
    host.trim_matches(|character: char| {
        character.is_whitespace() || matches!(character, '\u{001C}'..='\u{001F}')
    })
    .to_lowercase()
    .replace("www.", "")
}

fn is_host_or_subdomain(host: &str, domain: &str) -> bool {
    host == domain || has_label_boundary_suffix(host.as_bytes(), domain.as_bytes())
}

fn has_label_boundary_suffix(host: &[u8], domain: &[u8]) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|prefix| prefix.ends_with(b"."))
}

fn belongs_to_family(host: &str, family: &[&str]) -> bool {
    family
        .iter()
        .any(|member| is_host_or_subdomain(host, member))
}

/// Return whether two normalized hosts identify the same site or known source.
///
/// A host matches its parent domain, subdomain, or configured BBC/Asia Plus family member. clean-room-allow
pub fn hosts_match(expected: &str, actual: &str) -> bool {
    let expected = normalize_host(expected);
    let actual = normalize_host(actual);
    if expected.is_empty() || actual.is_empty() {
        return false;
    }
    if is_host_or_subdomain(&expected, &actual) || is_host_or_subdomain(&actual, &expected) {
        return true;
    }

    HOST_FAMILIES
        .iter()
        .any(|family| belongs_to_family(&expected, family) && belongs_to_family(&actual, family))
}

/// Extract the first `site:` hostname from any Google News `q` parameter.
///
/// Decode query parameters before matching and stop at punctuation outside the
/// source guard's hostname alphabet. Other hosts and query keys do not set scope.
pub fn google_news_site_host(url: &url::Url) -> Option<String> {
    if normalize_host(url.host_str()?) != "news.google.com" {
        return None;
    }
    url.query_pairs()
        .filter(|(key, _)| key == "q")
        .find_map(|(_, query)| site_filter_host(&query))
}

fn site_filter_host(query: &str) -> Option<String> {
    static SITE_FILTER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)site:([a-z0-9.-]+)").expect("site filter regex is valid")
    });
    SITE_FILTER
        .captures(query)?
        .get(1)
        .map(|host| normalize_host(host.as_str()))
}

#[cfg(test)]
mod tests {
    use super::{google_news_site_host, hosts_match, normalize_host};

    #[test]
    fn matches_parent_subdomain_and_known_families() {
        assert!(hosts_match("www.news.example.com", "example.com"));
        assert!(hosts_match("example.com", "news.example.com"));
        assert!(hosts_match("bbci.co.uk", "bbc.com")); // clean-room-allow
        assert!(hosts_match("old.asiaplustj.info", "asiaplus.news"));
    }

    #[test]
    fn rejects_suffix_lookalikes_and_empty_hosts() {
        assert!(!hosts_match("notbbc.com", "bbc.com")); // clean-room-allow
        assert!(!hosts_match("bbc.com.example", "bbc.com")); // clean-room-allow
        assert!(!hosts_match("", "bbc.com")); // clean-room-allow
        assert!(!hosts_match("", "example.com."));
        assert!(!hosts_match("example.com.", ""));
        assert!(!hosts_match(" ", ""));
    }

    #[test]
    fn normalization_preserves_the_python_boundary_behavior() {
        assert_eq!(normalize_host("  WWW.Example.www.com  "), "example.com");
        assert_eq!(normalize_host("\u{001F}"), "");
    }

    #[test]
    fn google_news_scope_checks_every_query_value_and_stops_at_punctuation() {
        for query in [
            "q=world&q=site%3AExample.test",
            "q=world+%28SITE%3AExample.test%29",
            "q=%E6%96%B0%E8%81%9E+site%3AExample.test",
        ] {
            let url =
                url::Url::parse(&format!("https://news.google.com/rss/search?{query}")).unwrap();
            assert_eq!(google_news_site_host(&url).as_deref(), Some("example.test"));
        }
    }

    #[test]
    fn google_news_scope_does_not_trust_other_hosts_or_parameters() {
        for raw in [
            "https://example.test/?q=site:example.test",
            "https://news.google.com.example.test/?q=site:example.test",
            "https://news.google.com/?other=site:example.test&q=world",
            "https://news.google.com/?q=site:",
        ] {
            assert_eq!(google_news_site_host(&url::Url::parse(raw).unwrap()), None);
        }
    }
}

#[cfg(test)]
mod property_tests {
    use proptest::prelude::*;

    use super::{hosts_match, normalize_host};

    proptest! {
        #[test]
        fn host_normalization_is_idempotent(host in "[A-Za-z0-9.-_ \\t]{0,100}") {
            let normalized = normalize_host(&host);
            prop_assert_eq!(normalize_host(&normalized), normalized);
        }

        #[test]
        fn matching_is_symmetric(
            expected in "[A-Za-z0-9.-_ \\t]{0,100}",
            actual in "[A-Za-z0-9.-_ \\t]{0,100}",
        ) {
            prop_assert_eq!(hosts_match(&expected, &actual), hosts_match(&actual, &expected));
        }

        #[test]
        fn adding_a_subdomain_label_preserves_identity(
            root in "[a-z0-9-]{1,12}\\.[a-z]{2,8}",
            label in "[a-z0-9-]{1,12}",
        ) {
            let subdomain = format!("{label}.{root}");
            prop_assert!(hosts_match(&root, &subdomain));
            prop_assert!(hosts_match(&subdomain, &root));
        }
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::has_label_boundary_suffix;

    #[kani::proof]
    fn suffix_matches_only_after_a_label_separator() {
        let host = kani::any::<[u8; 4]>();
        let suffix = [host[2], host[3]];

        assert_eq!(has_label_boundary_suffix(&host, &suffix), host[1] == b'.');
    }
}
