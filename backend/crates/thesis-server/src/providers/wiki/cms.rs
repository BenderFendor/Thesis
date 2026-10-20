use std::collections::HashSet;

use reqwest::Url;
use serde_json::Value;
use thesis_db::Database;
use thesis_ingest::reporter_cms::{parse_claims, Claim, Platform};
use tokio::task::JoinSet;

use crate::providers::SafeHttpFetcher;

const MAX_OUTLETS: usize = 6;

pub(super) async fn discover(
    database: &Database,
    fetcher: SafeHttpFetcher,
    reporter_name: &str,
    articles: &[Value],
) -> Vec<Claim> {
    if reporter_name.trim().is_empty() {
        return Vec::new();
    }
    let bases = publisher_bases(articles);
    let mut tasks = JoinSet::new();
    for (index, base) in bases.iter().enumerate() {
        let base = base.clone();
        let name = reporter_name.to_owned();
        let database = database.clone();
        tasks.spawn(async move { (index, discover_at(&database, fetcher, &base, &name).await) });
    }
    let mut claims = vec![Vec::new(); bases.len()];
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok((index, records)) => claims[index] = records,
            Err(error) => tracing::warn!(%error, "publisher CMS discovery task failed"),
        }
    }
    claims.into_iter().flatten().collect()
}

async fn discover_at(
    database: &Database,
    fetcher: SafeHttpFetcher,
    base: &Url,
    name: &str,
) -> Vec<Claim> {
    let mut claims = Vec::new();
    for platform in [Platform::Wordpress, Platform::Drupal] {
        let Some(url) = platform.search_url(base, name) else {
            continue;
        };
        if let Some((payload, citation)) =
            super::cms_cache::fetch_json(database, fetcher, &url).await
        {
            claims.extend(parse_claims(platform, &payload, base, name, &citation));
        }
    }
    claims
}

fn publisher_bases(articles: &[Value]) -> Vec<Url> {
    let mut seen = HashSet::new();
    articles
        .iter()
        .filter_map(|article| article.get("url").and_then(Value::as_str))
        .filter_map(|url| Url::parse(url).ok())
        .filter(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
        .map(|url| url.origin().ascii_serialization())
        .filter(|origin| seen.insert(origin.clone()))
        .filter_map(|origin| Url::parse(&origin).ok())
        .take(MAX_OUTLETS)
        .collect()
}

/// Only HTTP(S) candidate links are safe to expose as clickable author pages.
pub(super) fn author_link(claim: &Claim) -> Option<&str> {
    if claim.claim_type != "sameAs" {
        return None;
    }
    let url = Url::parse(&claim.claim_value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(claim.claim_value.as_str())
}
fn author_pages<'a>(observed: impl Iterator<Item = &'a str>, claims: &'a [Claim]) -> Vec<Value> {
    let mut seen = HashSet::new();
    let observed = observed.map(|url| (url, "article-page", None));
    let discovered = claims.iter().filter_map(|claim| {
        author_link(claim).map(|url| (url, claim.source_type, Some(claim.source_url.as_str())))
    });
    observed
        .chain(discovered)
        .filter(|(url, _, _)| seen.insert(*url))
        .take(8)
        .map(|(url, source, citation)| {
            serde_json::json!({
                "url": url,
                "domain": Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_owned)),
                "source": source,
                "citation": citation,
            })
        })
        .collect()
}

pub(super) fn apply_candidates(summary: &mut Value, claims: Vec<Claim>) {
    let observed = summary["author_pages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|page| page.get("url").and_then(Value::as_str));
    let pages = author_pages(observed, &claims);
    summary["author_pages"] = serde_json::json!(pages);
    summary["cms_claims"] = serde_json::json!(claims);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn discovery_is_bounded_by_unique_outlet_origins_not_article_count() {
        let mut articles = vec![
            json!({"url":"https://publisher.test/news/one?x=1"}),
            json!({"url":"https://publisher.test/news/two"}),
            json!({"url":"https://user@private.test/"}),
            json!({"url":"file:///tmp/article"}),
            json!({"url":null}),
        ];
        articles.extend((0..12).map(|i| json!({"url":format!("https://outlet{i}.test/article")})));
        let bases = publisher_bases(&articles);
        assert_eq!(bases.len(), MAX_OUTLETS);
        assert_eq!(bases[0].as_str(), "https://publisher.test/");
        assert_eq!(bases[5].as_str(), "https://outlet4.test/");
    }

    #[test]
    fn cms_descriptions_and_unsafe_urls_never_become_clickable_profiles() {
        let mut record = Claim {
            claim_type: "sameAs",
            claim_value: "https://publisher.test/author/ana".into(),
            source_type: "cms_wordpress",
            source_url: "https://publisher.test/wp-json/wp/v2/users?search=Ana".into(),
            confidence: 0.8,
        };
        assert_eq!(
            author_link(&record),
            Some("https://publisher.test/author/ana")
        );
        for unsafe_url in [
            "javascript:alert(1)",
            "https://user:password@publisher.test/",
            "relative/author",
        ] {
            record.claim_value = unsafe_url.into();
            assert!(author_link(&record).is_none());
        }
        record.claim_value = "https://publisher.test/bio".into();
        record.claim_type = "bio";
        assert!(author_link(&record).is_none());
    }

    #[test]
    fn observed_pages_keep_priority_and_cms_candidates_keep_their_citation() {
        let base = Url::parse("https://publisher.test/").unwrap();
        let claims = parse_claims(
            Platform::Wordpress,
            &json!([
                {"name":"Ana", "link":"https://publisher.test/author/ana"},
                {"name":"Ana Jones", "link":"https://publisher.test/people/ana"},
                {"name":"Ana", "link":"javascript:alert(1)"}
            ]),
            &base,
            "Ana",
            "https://publisher.test/wp-json/wp/v2/users?search=Ana&per_page=3",
        );
        let pages = author_pages(["https://publisher.test/author/ana"].into_iter(), &claims);
        assert_eq!(pages, json!([
            {"url":"https://publisher.test/author/ana","domain":"publisher.test","source":"article-page","citation":null},
            {"url":"https://publisher.test/people/ana","domain":"publisher.test","source":"cms_wordpress","citation":"https://publisher.test/wp-json/wp/v2/users?search=Ana&per_page=3"}
        ]).as_array().unwrap().as_slice());
    }
}
