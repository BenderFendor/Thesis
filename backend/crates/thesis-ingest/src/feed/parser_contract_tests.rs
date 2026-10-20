use super::{extract_articles, parse_captured_feed, parse_results};
use crate::feed::types::{FetchResult, RawFeed, SourceRequest};

#[test]
fn rss_publication_time_and_image_enclosure_survive_article_projection() {
    let xml = r#"<rss version="2.0"><channel><title>Example</title><link>https://example.test</link><description>News</description>
        <item><guid>story</guid><title>One &amp; Two</title><link>https://example.test/story</link>
            <pubDate>Wed, 02 Oct 2024 15:30:00 +0200</pubDate>
            <description>&lt;p&gt;Summary&lt;/p&gt;</description>
            <enclosure url="https://example.test/image.jpg" type="image/jpeg" length="128"/>
        </item></channel></rss>"#;
    let articles = parse_captured_feed(xml, "Example - Science").expect("captured feed");

    assert_eq!(articles.len(), 1);
    let article = &articles[0];
    assert_eq!(article.title, "One & Two");
    assert_eq!(article.description, "Summary");
    assert_eq!(article.published, "2024-10-02T13:30:00+00:00");
    assert_eq!(
        article.image.as_deref(),
        Some("https://example.test/image.jpg")
    );
    assert_eq!(article.source, "Example - Science");
    assert_eq!(article.link, "https://example.test/story");
}

#[test]
fn atom_updated_is_the_fallback_date_and_published_takes_precedence() {
    let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><id>example</id><title>Example</title><updated>2025-01-03T00:00:00Z</updated>
        <entry><id>one</id><title>Published</title><link href="https://example.test/one"/>
            <published>2024-12-01T00:00:00Z</published><updated>2025-01-02T00:00:00Z</updated></entry>
        <entry><id>two</id><title>Updated only</title><link href="https://example.test/two"/>
            <updated>2025-01-02T00:00:00Z</updated></entry></feed>"#;
    let entries = feed_rs::parser::parse(xml.as_bytes()).unwrap().entries;
    let articles = extract_articles(entries, xml, "Example");

    assert_eq!(articles[0].published, "2024-12-01T00:00:00+00:00");
    assert_eq!(articles[1].published, "2025-01-02T00:00:00+00:00");
}

#[test]
fn non_image_enclosures_do_not_become_lead_images() {
    let xml = r#"<rss version="2.0"><channel><title>Example</title><link>https://example.test</link><description>News</description>
        <item><title>Podcast</title><link>https://example.test/podcast</link>
            <pubDate>Wed, 02 Oct 2024 15:30:00 +0200</pubDate>
            <enclosure url="https://example.test/podcast.mp3" type="audio/mpeg" length="128"/>
        </item></channel></rss>"#;
    let entries = feed_rs::parser::parse(xml.as_bytes()).unwrap().entries;
    let articles = extract_articles(entries, xml, "Example");

    assert_eq!(articles[0].image, None);
    assert_eq!(articles[0].link, "https://example.test/podcast");
}

#[test]
fn lead_image_selection_skips_video_and_retains_untyped_media() {
    let xml = r#"<rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/"><channel><title>Example</title><link>https://example.test</link><description>News</description>
        <item><title>Mixed media</title><link>https://example.test/mixed</link>
            <pubDate>Wed, 02 Oct 2024 15:30:00 +0200</pubDate>
            <media:content url="https://example.test/video.mp4" type="video/mp4"/>
            <media:content url="https://example.test/photo.jpg" type="image/jpeg"/>
        </item>
        <item><title>Untyped media</title><link>https://example.test/untyped</link>
            <pubDate>Wed, 02 Oct 2024 15:30:00 +0200</pubDate>
            <media:content url="https://example.test/untyped.jpg"/>
        </item></channel></rss>"#;
    let entries = feed_rs::parser::parse(xml.as_bytes()).unwrap().entries;
    let articles = extract_articles(entries, xml, "Example");

    assert_eq!(
        articles[0].image.as_deref(),
        Some("https://example.test/photo.jpg")
    );
    assert_eq!(
        articles[1].image.as_deref(),
        Some("https://example.test/untyped.jpg")
    );
}

#[test]
fn parser_keeps_all_entries_and_distinct_source_variant_names() {
    let items = (0..137)
        .map(|index| format!("<item><guid>{index}</guid><title>Story {index}</title><link>https://example.test/story/{index}</link><pubDate>Wed, 02 Oct 2024 15:30:00 +0200</pubDate></item>"))
        .collect::<String>();
    let xml = format!("<rss version=\"2.0\"><channel><title>Example</title><link>https://example.test</link><description>News</description>{items}</channel></rss>");
    let names = ["Example - Science", "Example - World"];
    let feeds = names
        .iter()
        .map(|name| {
            FetchResult::Success(RawFeed {
                source_name: (*name).to_owned(),
                url: format!(
                    "https://example.test/{}.xml",
                    name.rsplit(' ').next().unwrap()
                ),
                xml: xml.clone(),
                duration_ms: 1,
            })
        })
        .collect();
    let requests = names
        .iter()
        .map(|name| SourceRequest {
            name: (*name).to_owned(),
            urls: vec![],
        })
        .collect();
    let (articles, stats) = parse_results(feeds, requests);

    for name in names {
        let articles = articles
            .iter()
            .filter(|article| article.source == name)
            .collect::<Vec<_>>();
        assert_eq!(articles.len(), 137);
        assert_eq!(
            articles.first().unwrap().link,
            "https://example.test/story/0"
        );
        assert_eq!(
            articles.last().unwrap().link,
            "https://example.test/story/136"
        );
        assert_eq!(stats[name].article_count, 137);
        assert_eq!(stats[name].status, "success");
    }
}
