use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use feed_rs::model::Content;
use feed_rs::parser;
use rayon::prelude::*;
use regex::Regex;

use super::fetcher::fetch_all;
use super::types::{
    FetchError, FetchResult, ParseResult, ParsedArticle, RawFeed, SourceRequest, SourceStats,
    SubFeedStat,
};
use crate::cleaner::clean_html;

#[derive(Debug, Default)]
struct RssItemMetadata {
    title: Option<String>,
    link: Option<String>,
    authors: Vec<String>,
    author_urls: Vec<String>,
}

/// Article fields used by reporter source verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReporterFeedArticle {
    /// First publisher-supplied feed author, or an empty string when absent.
    pub author: String,
    /// Article URL selected from the feed entry.
    pub link: String,
    /// Feed title, or an empty string when absent.
    pub title: String,
}

fn push_unique_author(value: &str, seen: &mut HashSet<String>, authors: &mut Vec<String>) {
    let cleaned = clean_html(value).trim().to_string();
    if cleaned.is_empty() {
        return;
    }

    let lowered = cleaned.to_lowercase();
    if seen.insert(lowered) {
        authors.push(cleaned);
    }
}

fn looks_like_email(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return false;
    }

    let Some((_, domain)) = trimmed.rsplit_once('@') else {
        return false;
    };

    !domain.is_empty() && domain.contains('.')
}

fn normalize_rss_author_value(value: &str) -> Option<String> {
    let cleaned = clean_html(value).trim().to_string();
    if cleaned.is_empty() {
        return None;
    }

    if let Some((prefix, suffix)) = cleaned.rsplit_once('(') {
        let prefix = prefix.trim();
        let maybe_name = suffix.trim_end_matches(')').trim();
        if looks_like_email(prefix) && !maybe_name.is_empty() {
            return Some(maybe_name.to_string());
        }
    }

    if looks_like_email(&cleaned) {
        return None;
    }

    Some(cleaned)
}

fn extract_entry_authors(entry: &feed_rs::model::Entry) -> (Vec<String>, Vec<String>) {
    let mut authors = Vec::new();
    let mut author_urls = Vec::new();
    let mut seen = HashSet::new();

    for person in &entry.authors {
        let name = person.name.trim();
        if !name.is_empty() {
            for split in split_author_name(name) {
                push_unique_author(&split, &mut seen, &mut authors);
            }
        }
        if let Some(uri) = &person.uri {
            let trimmed = uri.trim();
            if !trimmed.is_empty() && !author_urls.contains(&trimmed.to_string()) {
                author_urls.push(trimmed.to_string());
            }
        }
    }

    (authors, author_urls)
}

fn extract_tag_value(item_xml: &str, regex: &Regex) -> Option<String> {
    let captures = regex.captures(item_xml)?;
    let value = captures
        .name("cdata")
        .or_else(|| captures.name("plain"))?
        .as_str();
    let cleaned = clean_html(value).trim().to_string();
    if cleaned.is_empty() {
        return None;
    }
    Some(cleaned)
}

fn split_author_name(value: &str) -> Vec<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<String> = trimmed
        .split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    let separators = [" and ", " & ", " e ", " y ", " und ", " et "];
    for sep in &separators {
        parts = parts
            .iter()
            .flat_map(|p| {
                p.split(sep)
                    .map(|s| s.trim().to_string())
                    .collect::<Vec<_>>()
            })
            .filter(|p| !p.is_empty())
            .collect();
    }
    parts
}

fn collect_name_matches(
    item_xml: &str,
    regex: &Regex,
    seen: &mut HashSet<String>,
    authors: &mut Vec<String>,
) {
    for captures in regex.captures_iter(item_xml) {
        let value = captures
            .name("cdata")
            .or_else(|| captures.name("plain"))
            .map(|item| item.as_str())
            .unwrap_or_default();
        for name in split_author_name(value) {
            push_unique_author(&name, seen, authors);
        }
    }
}

fn collect_rss_author_names(
    item_xml: &str,
    regex: &Regex,
    seen: &mut HashSet<String>,
    authors: &mut Vec<String>,
) {
    for captures in regex.captures_iter(item_xml) {
        let value = captures
            .name("cdata")
            .or_else(|| captures.name("plain"))
            .map(|item| item.as_str())
            .unwrap_or_default();
        if value.contains('<') {
            continue;
        }
        if let Some(normalized) = normalize_rss_author_value(value) {
            for name in split_author_name(&normalized) {
                push_unique_author(&name, seen, authors);
            }
        }
    }
}

fn collect_url_matches(item_xml: &str, regex: &Regex, author_urls: &mut Vec<String>) {
    for captures in regex.captures_iter(item_xml) {
        let value = captures
            .name("plain")
            .map(|item| item.as_str())
            .unwrap_or_default()
            .trim()
            .to_string();
        if !value.is_empty() && !author_urls.contains(&value) {
            author_urls.push(value);
        }
    }
}

fn extract_rss_item_metadata(xml: &str) -> Vec<RssItemMetadata> {
    let item_re = Regex::new(r#"(?is)<item\b.*?</item>"#).expect("valid item regex");
    let title_re = Regex::new(
        r#"(?is)<title[^>]*><!\[CDATA\[(?P<cdata>.*?)\]\]></title>|<title[^>]*>(?P<plain>.*?)</title>"#,
    )
    .expect("valid title regex");
    let link_re = Regex::new(
        r#"(?is)<link[^>]*><!\[CDATA\[(?P<cdata>.*?)\]\]></link>|<link[^>]*>(?P<plain>.*?)</link>"#,
    )
    .expect("valid link regex");
    let creator_re = Regex::new(
        r#"(?is)<dc:creator[^>]*><!\[CDATA\[(?P<cdata>.*?)\]\]></dc:creator>|<dc:creator[^>]*>(?P<plain>.*?)</dc:creator>"#,
    )
    .expect("valid creator regex");
    let dc_author_re = Regex::new(
        r#"(?is)<dc:author[^>]*><!\[CDATA\[(?P<cdata>.*?)\]\]></dc:author>|<dc:author[^>]*>(?P<plain>.*?)</dc:author>"#,
    )
    .expect("valid dc:author regex");
    let rss_author_re = Regex::new(
        r#"(?is)<author[^>]*><!\[CDATA\[(?P<cdata>.*?)\]\]></author>|<author[^>]*>(?P<plain>.*?)</author>"#,
    )
    .expect("valid author regex");
    let itunes_author_re = Regex::new(r#"(?is)<itunes:author[^>]*>(?P<plain>.*?)</itunes:author>"#)
        .expect("valid itunes:author regex");
    let media_credit_author_re = Regex::new(
        r#"(?is)<media:credit[^>]*role\s*=\s*["']author["'][^>]*>(?P<plain>.*?)</media:credit>"#,
    )
    .expect("valid media:credit regex");
    let atom_author_name_re = Regex::new(
        r#"(?is)<(?:atom:)?author[^>]*>\s*<(?:atom:)?name[^>]*>(?P<plain>.*?)</(?:atom:)?name>"#,
    )
    .expect("valid atom:author/name regex");
    let atom_uri_re = Regex::new(r#"(?is)<(?:atom:)?uri[^>]*>(?P<plain>.*?)</(?:atom:)?uri>"#)
        .expect("valid atom:uri regex");
    let link_author_re = Regex::new(
        r#"(?is)<link[^>]*rel\s*=\s*["']author["'][^>]*href\s*=\s*["'](?P<plain>[^"']+)["'][^>]*>"#,
    )
    .expect("valid link rel=author regex");

    item_re
        .find_iter(xml)
        .map(|item_match| {
            let item_xml = item_match.as_str();
            let mut authors = Vec::new();
            let mut author_urls = Vec::new();
            let mut seen = HashSet::new();

            collect_name_matches(item_xml, &creator_re, &mut seen, &mut authors);
            collect_name_matches(item_xml, &dc_author_re, &mut seen, &mut authors);
            collect_rss_author_names(item_xml, &rss_author_re, &mut seen, &mut authors);
            collect_name_matches(item_xml, &itunes_author_re, &mut seen, &mut authors);
            collect_name_matches(item_xml, &media_credit_author_re, &mut seen, &mut authors);
            collect_name_matches(item_xml, &atom_author_name_re, &mut seen, &mut authors);
            collect_url_matches(item_xml, &atom_uri_re, &mut author_urls);
            collect_url_matches(item_xml, &link_author_re, &mut author_urls);

            RssItemMetadata {
                title: extract_tag_value(item_xml, &title_re),
                link: extract_tag_value(item_xml, &link_re),
                authors,
                author_urls,
            }
        })
        .collect()
}

fn find_closing_tag_case_insensitive(xml: &str, lower_end: usize, tag_len: usize) -> Option<&str> {
    // Scan around the lower-case match position to find the real closing tag.
    let start = lower_end.saturating_sub(2);
    let end = (lower_end + tag_len + 2).min(xml.len());
    let window = &xml[start..end];
    for search_tag in &["</rss>", "</RSS>", "</feed>", "</FEED>"] {
        if let Some(offset) = window.find(search_tag) {
            return Some(&xml[..start + offset + search_tag.len()]);
        }
    }
    None
}

fn trim_to_feed_document(xml: &str) -> &str {
    let lower = xml.to_lowercase();
    for closing_tag in ["</rss>", "</feed>"] {
        if let Some(end) = xml.rfind(closing_tag) {
            return &xml[..end + closing_tag.len()];
        }
        // Also try case-insensitive search for mixed-case XML.
        if let Some(lower_end) = lower.rfind(closing_tag) {
            if let Some(trimmed) =
                find_closing_tag_case_insensitive(xml, lower_end, closing_tag.len())
            {
                return trimmed;
            }
        }
    }
    xml
}

/// Count feed entries using the same RSS/Atom parser as ingestion.
pub fn count_feed_items(xml: &[u8]) -> Result<usize, String> {
    parser::parse(xml)
        .map(|feed| feed.entries.len())
        .map_err(|error| error.to_string())
}

/// Extract bounded article candidates for reporter source verification.
pub fn extract_reporter_feed_articles(
    xml: &[u8],
    limit: usize,
) -> Result<Vec<ReporterFeedArticle>, String> {
    let feed = parser::parse(xml).map_err(|error| error.to_string())?;
    if limit == 0 {
        return Ok(Vec::new());
    }

    let xml_text = String::from_utf8_lossy(xml);
    let item_metadata = extract_rss_item_metadata(&xml_text);
    let inspection_limit = limit.saturating_mul(5).max(10);
    let mut articles = Vec::new();

    for (index, entry) in feed.entries.into_iter().take(inspection_limit).enumerate() {
        let title = entry
            .title
            .as_ref()
            .map(|value| clean_html(&value.content))
            .unwrap_or_default();
        let link = entry
            .links
            .iter()
            .find(|value| {
                value
                    .rel
                    .as_deref()
                    .is_none_or(|rel| rel.is_empty() || rel == "alternate")
            })
            .map(|value| value.href.clone())
            .unwrap_or_default();
        if link.is_empty() {
            continue;
        }

        let mut authors = find_rss_item_authors(&item_metadata, &link, &title, index).0;
        if authors.is_empty() {
            authors = extract_entry_authors(&entry).0;
        }
        articles.push(ReporterFeedArticle {
            author: authors.into_iter().next().unwrap_or_default(),
            link,
            title,
        });
        if articles.len() >= limit {
            break;
        }
    }
    Ok(articles)
}

fn find_rss_item_authors(
    item_metadata: &[RssItemMetadata],
    link: &str,
    title: &str,
    index: usize,
) -> (Vec<String>, Vec<String>) {
    if let Some(metadata) = item_metadata
        .iter()
        .find(|item| item.link.as_deref() == Some(link) || item.title.as_deref() == Some(title))
    {
        return (metadata.authors.clone(), metadata.author_urls.clone());
    }

    item_metadata
        .get(index)
        .map(|item| (item.authors.clone(), item.author_urls.clone()))
        .unwrap_or_default()
}

/// Fetches all requested sources concurrently, then parses the returned
/// RSS/Atom XML into [`ParsedArticle`] entries with per-source statistics
/// and timing metrics.
///
/// Concurrency is bounded by `max_concurrent` using a semaphore.
pub async fn parse_sources(
    sources: Vec<SourceRequest>,
    max_concurrent: usize,
    request_timeout: Duration,
) -> ParseResult {
    let start = Instant::now();

    let fetch_start = Instant::now();
    let fetch_results = fetch_all(sources.clone(), max_concurrent, request_timeout).await;
    let fetch_duration = fetch_start.elapsed();
    let fetch_attempts = fetch_results.len();
    let fetch_completed_within_2s = fetch_results
        .iter()
        .filter(|result| fetch_result_duration_ms(result) <= 2_000)
        .count();
    let fetch_completed_within_5s = fetch_results
        .iter()
        .filter(|result| fetch_result_duration_ms(result) <= 5_000)
        .count();
    let fetch_timed_out = fetch_results
        .iter()
        .filter(|result| matches!(result, FetchResult::Error(err) if err.timed_out))
        .count();
    let fetch_max_request_ms = fetch_results
        .iter()
        .map(fetch_result_duration_ms)
        .max()
        .unwrap_or_default();

    let parse_start = Instant::now();
    let (articles, source_stats) = parse_results(fetch_results, sources);
    let parse_duration = parse_start.elapsed();

    ParseResult {
        metrics: super::types::RustMetrics {
            total_duration_ms: start.elapsed().as_millis(),
            fetch_duration_ms: fetch_duration.as_millis(),
            parse_duration_ms: parse_duration.as_millis(),
            articles_parsed: articles.len(),
            fetch_attempts,
            fetch_completed_within_2s,
            fetch_completed_within_5s,
            fetch_timed_out,
            fetch_max_request_ms,
        },
        articles,
        source_stats,
    }
}

fn fetch_result_duration_ms(result: &FetchResult) -> u128 {
    match result {
        FetchResult::Success(raw) => raw.duration_ms,
        FetchResult::Error(err) => err.duration_ms,
    }
}

fn parse_results(
    fetch_results: Vec<FetchResult>,
    original_sources: Vec<SourceRequest>,
) -> (Vec<ParsedArticle>, HashMap<String, SourceStats>) {
    let mut grouped: HashMap<String, Vec<FetchResult>> = HashMap::new();
    for result in fetch_results {
        match &result {
            FetchResult::Success(raw) => {
                grouped
                    .entry(raw.source_name.clone())
                    .or_default()
                    .push(result);
            }
            FetchResult::Error(err) => {
                grouped
                    .entry(err.source_name.clone())
                    .or_default()
                    .push(result);
            }
        }
    }

    let articles_stats: Vec<_> = grouped
        .par_iter()
        .map(|(source_name, results)| parse_source_group(source_name, results))
        .collect();

    let mut articles = Vec::new();
    let mut stats = HashMap::new();
    for (mut source_articles, stat) in articles_stats {
        articles.append(&mut source_articles);
        stats.insert(stat.name.clone(), stat);
    }

    // Ensure sources without fetch attempt still have stats
    for source in original_sources {
        stats
            .entry(source.name.clone())
            .or_insert_with(|| SourceStats {
                name: source.name,
                status: "warning".to_string(),
                article_count: 0,
                error_message: Some("No fetch attempts".to_string()),
                sub_feeds: None,
            });
    }

    (articles, stats)
}

/// Parse a captured feed with the same article projection used by scheduled ingestion.
pub fn parse_captured_feed(xml: &str, source_name: &str) -> Result<Vec<ParsedArticle>, String> {
    let xml = trim_to_feed_document(xml);
    let feed = parser::parse(xml.as_bytes()).map_err(|error| error.to_string())?;
    Ok(extract_articles(feed.entries, xml, source_name))
}

fn append_successful_feed(
    source_name: &str,
    raw: &RawFeed,
    articles: &mut Vec<ParsedArticle>,
    sub_stats: &mut Vec<SubFeedStat>,
    top_status: &mut String,
    errors: &mut Vec<String>,
) {
    match parse_captured_feed(&raw.xml, source_name) {
        Ok(parsed_articles) => {
            let count = parsed_articles.len();
            articles.extend(parsed_articles);
            sub_stats.push(SubFeedStat {
                url: raw.url.clone(),
                status: "success".to_string(),
                article_count: count,
                error_message: None,
                fetch_duration_ms: raw.duration_ms,
                timed_out: false,
            });
        }
        Err(err) => {
            *top_status = "warning".to_string();
            let msg = format!("Parse error: {err}");
            errors.push(msg.clone());
            sub_stats.push(SubFeedStat {
                url: raw.url.clone(),
                status: "error".to_string(),
                article_count: 0,
                error_message: Some(msg),
                fetch_duration_ms: raw.duration_ms,
                timed_out: false,
            });
        }
    }
}

fn append_fetch_error(
    err: &FetchError,
    sub_stats: &mut Vec<SubFeedStat>,
    top_status: &mut String,
    errors: &mut Vec<String>,
) {
    *top_status = "warning".to_string();
    errors.push(err.message.clone());
    sub_stats.push(SubFeedStat {
        url: err.url.clone(),
        status: "error".to_string(),
        article_count: 0,
        error_message: Some(err.message.clone()),
        fetch_duration_ms: err.duration_ms,
        timed_out: err.timed_out,
    });
}

fn parse_source_group(
    source_name: &str,
    results: &[FetchResult],
) -> (Vec<ParsedArticle>, SourceStats) {
    let mut articles = Vec::new();
    let mut sub_stats = Vec::new();
    let mut top_status = "success".to_string();
    let mut errors = Vec::new();

    for result in results {
        match result {
            FetchResult::Success(raw) => append_successful_feed(
                source_name,
                raw,
                &mut articles,
                &mut sub_stats,
                &mut top_status,
                &mut errors,
            ),
            FetchResult::Error(err) => {
                append_fetch_error(err, &mut sub_stats, &mut top_status, &mut errors);
            }
        }
    }

    let stat = SourceStats {
        name: source_name.to_string(),
        status: top_status,
        article_count: articles.len(),
        error_message: if errors.is_empty() {
            None
        } else {
            Some(errors.join("; "))
        },
        sub_feeds: if sub_stats.is_empty() {
            None
        } else {
            Some(sub_stats)
        },
    };

    (articles, stat)
}

fn extract_articles(
    entries: Vec<feed_rs::model::Entry>,
    raw_xml: &str,
    source_name: &str,
) -> Vec<ParsedArticle> {
    let item_metadata = extract_rss_item_metadata(raw_xml);
    entries
        .into_par_iter()
        .enumerate()
        .filter_map(|entry| {
            let (index, entry) = entry;
            let title = clean_html(entry.title.as_ref()?.content.as_ref());
            let link = entry.links.first()?.href.clone();

            let description = pick_description(&entry).unwrap_or_default();
            let description = clean_html(&description);

            let published = entry
                .published
                .or(entry.updated)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());

            let image = pick_image(&entry);
            let category = entry
                .categories
                .first()
                .and_then(|c| c.label.clone())
                .or_else(|| entry.categories.first().map(|c| c.term.clone()));

            let (mut authors, mut author_urls) = extract_entry_authors(&entry);
            if authors.is_empty() {
                (authors, author_urls) =
                    find_rss_item_authors(&item_metadata, &link, &title, index);
            }

            Some(ParsedArticle {
                title,
                link,
                description,
                published,
                source: source_name.to_string(),
                authors,
                author_urls,
                image,
                category,
            })
        })
        .collect()
}

fn pick_description(entry: &feed_rs::model::Entry) -> Option<String> {
    if let Some(summary) = &entry.summary {
        return Some(summary.content.clone());
    }

    if let Some(Content {
        body: Some(body), ..
    }) = &entry.content
    {
        return Some(body.clone());
    }

    entry
        .links
        .first()
        .map(|link| link.title.clone().unwrap_or_default())
}

fn pick_image(entry: &feed_rs::model::Entry) -> Option<String> {
    let media_url = entry
        .media
        .iter()
        .flat_map(|media| &media.content)
        .filter(|content| {
            content
                .content_type
                .as_ref()
                .is_none_or(|media_type| matches_media_image(Some(media_type.as_str())))
        })
        .find_map(|content| content.url.as_ref());
    if let Some(url) = media_url {
        return Some(url.to_string());
    }

    entry
        .links
        .iter()
        .find(|link| matches_media_image(link.media_type.as_deref()))
        .map(|link| link.href.clone())
}

fn matches_media_image(media_type: Option<&str>) -> bool {
    media_type
        .map(|t| t.starts_with("image/") || t == "application/octet-stream")
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::{
        count_feed_items, extract_reporter_feed_articles, extract_rss_item_metadata,
        split_author_name, trim_to_feed_document,
    };

    #[test]
    fn extracts_dc_creator_authors_from_rss_items() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Example One</title>
            <link>https://example.com/one</link>
            <dc:creator><![CDATA[Jane Reporter]]></dc:creator>
          </item>
          <item>
            <title>Example Two</title>
            <link>https://example.com/two</link>
            <dc:creator>John Analyst</dc:creator>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);

        assert_eq!(items.len(), 2);
        assert_eq!(items[0].authors, vec!["Jane Reporter"]);
        assert_eq!(items[1].authors, vec!["John Analyst"]);
    }

    #[test]
    fn extracts_rss_author_name_from_email_wrapper() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Example</title>
            <link>https://example.com/item</link>
            <author>editor@example.com (Taylor Smith)</author>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);

        assert_eq!(items.len(), 1);
        assert_eq!(items[0].authors, vec!["Taylor Smith"]);
    }

    #[test]
    fn ignores_plain_rss_author_email_addresses() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Example</title>
            <link>https://example.com/item</link>
            <author>editor@example.com</author>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);

        assert_eq!(items.len(), 1);
        assert!(items[0].authors.is_empty());
    }

    #[test]
    fn splits_multi_author_dc_creator() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Multi</title>
            <link>https://example.com/multi</link>
            <dc:creator>Motoko Rich, Elisabetta Povoledo and Elizabeth Dias</dc:creator>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(
            items[0].authors,
            vec!["Motoko Rich", "Elisabetta Povoledo", "Elizabeth Dias",]
        );
    }

    #[test]
    fn splits_name_with_ampersand() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Amp</title>
            <link>https://example.com/amp</link>
            <dc:creator>Alice Smith & Bob Jones</dc:creator>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(items[0].authors, vec!["Alice Smith", "Bob Jones"]);
    }

    #[test]
    fn extracts_dc_author_tag() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>DCA</title>
            <link>https://example.com/dca</link>
            <dc:author>Francis Writer</dc:author>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(items[0].authors, vec!["Francis Writer"]);
    }

    #[test]
    fn extracts_itunes_author() {
        let xml = r#"
        <rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel>
          <item>
            <title>Podcast</title>
            <link>https://example.com/pod</link>
            <itunes:author>Marco Hostman</itunes:author>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(items[0].authors, vec!["Marco Hostman"]);
    }

    #[test]
    fn extracts_media_credit_author() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Media</title>
            <link>https://example.com/media</link>
            <media:credit role="author">Photo Journalist</media:credit>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(items[0].authors, vec!["Photo Journalist"]);
    }

    #[test]
    fn extracts_atom_author_name_in_rss() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Atom</title>
            <link>https://example.com/atom</link>
            <atom:author><atom:name>Namespace Author</atom:name></atom:author>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(items[0].authors, vec!["Namespace Author"]);
    }

    #[test]
    fn extracts_atom_author_uri() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>URI</title>
            <link>https://example.com/uri</link>
            <author>
              <name>Linked Author</name>
              <uri>https://example.com/authors/linked-author</uri>
            </author>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(items[0].authors, vec!["Linked Author"]);
        assert_eq!(
            items[0].author_urls,
            vec!["https://example.com/authors/linked-author"]
        );
    }

    #[test]
    fn extracts_link_rel_author_href() {
        let xml = r#"
        <rss><channel>
          <item>
            <title>Link</title>
            <link>https://example.com/link</link>
            <link rel="author" href="https://example.com/staff/jane"/>
          </item>
        </channel></rss>
        "#;

        let items = extract_rss_item_metadata(xml);
        assert_eq!(items[0].author_urls, vec!["https://example.com/staff/jane"]);
    }

    #[test]
    fn reporter_feed_parser_uses_rss_creator_and_counts_items() {
        let xml = br#"
        <rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
          <channel>
            <title>Example News</title>
            <link>https://example.com</link>
            <description>Example feed</description>
            <item>
              <title>Example story</title>
              <link>https://example.com/story</link>
              <dc:creator>Jane Reporter</dc:creator>
              <author>wrong-priority@example.com</author>
            </item>
          </channel>
        </rss>
        "#;

        assert_eq!(count_feed_items(xml).unwrap(), 1);
        assert_eq!(
            extract_reporter_feed_articles(xml, 5).unwrap(),
            [super::ReporterFeedArticle {
                author: "Jane Reporter".to_owned(),
                link: "https://example.com/story".to_owned(),
                title: "Example story".to_owned(),
            }]
        );
    }

    #[test]
    fn reporter_atom_parser_selects_alternate_link_and_respects_limit() {
        let xml = br#"
        <feed xmlns="http://www.w3.org/2005/Atom">
          <entry>
            <author><name>Jane Reporter</name></author>
            <title>First story</title>
            <link href="https://example.com/feed" rel="self" />
            <link href="https://example.com/first" rel="alternate" />
          </entry>
          <entry>
            <author><name>John Reporter</name></author>
            <title>Second story</title>
            <link href="https://example.com/second" rel="alternate" />
          </entry>
        </feed>
        "#;

        assert_eq!(count_feed_items(xml).unwrap(), 2);
        assert_eq!(
            extract_reporter_feed_articles(xml, 1).unwrap(),
            [super::ReporterFeedArticle {
                author: "Jane Reporter".to_owned(),
                link: "https://example.com/first".to_owned(),
                title: "First story".to_owned(),
            }]
        );
        assert!(extract_reporter_feed_articles(xml, 0).unwrap().is_empty());
    }
    #[test]
    fn split_author_name_basic() {
        assert_eq!(split_author_name("Alice, Bob"), vec!["Alice", "Bob"]);
        assert_eq!(split_author_name("Alice and Bob"), vec!["Alice", "Bob"]);
        assert_eq!(split_author_name("Alice & Bob"), vec!["Alice", "Bob"]);
    }

    #[test]
    fn split_author_name_compound() {
        let result = split_author_name("A, B and C & D");
        assert_eq!(result, vec!["A", "B", "C", "D"]);
    }

    #[test]
    fn trims_junk_after_complete_rss_document() {
        let xml = "<rss><channel><item><title>One</title></item></channel></rss><html>junk</html>";

        assert_eq!(
            trim_to_feed_document(xml),
            "<rss><channel><item><title>One</title></item></channel></rss>"
        );
    }
}

#[cfg(test)]
#[path = "parser_contract_tests.rs"]
mod contract_tests;
