//! Structured facts from an article page's `<head>`: authors, paywall markup, publisher and the
//! Open Graph image. Everything here is observed markup; nothing is inferred.

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::html_extract::extract_og_image_from_html;

/// Where an author hint was found, so later identity matching can weigh it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorSource {
    /// A JSON-LD `author` entry.
    JsonLd,
    /// `<meta name="author">`.
    MetaAuthor,
    /// `<link rel="author">` or `<a rel="author">`.
    LinkRelAuthor,
    /// `<meta property="article:author">`.
    ArticleAuthor,
}

/// One author as the page states it. Any field may be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorRef {
    /// Display name as written.
    pub name: Option<String>,
    /// Profile URL.
    pub url: Option<String>,
    /// `sameAs` identity links (social profiles, Wikidata).
    pub same_as: Vec<String>,
}

/// An author hint together with where it was found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcedAuthor {
    /// Markup the hint came from.
    pub source: AuthorSource,
    /// The hint itself.
    #[serde(flatten)]
    pub author: AuthorRef,
}

/// The publisher the page names. An identity hint, never an ownership claim.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublisherRef {
    /// Publisher name.
    pub name: Option<String>,
    /// Publisher URL.
    pub url: Option<String>,
}

/// Everything observed in one article page head.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeadMetadata {
    /// Highest-priority social image URL.
    pub og_image: Option<String>,
    /// Author hints in page order, deduplicated.
    pub authors: Vec<SourcedAuthor>,
    /// `isAccessibleForFree` from the article's JSON-LD; `None` when the page does not say.
    pub accessible_for_free: Option<bool>,
    /// Publisher from JSON-LD.
    pub publisher: Option<PublisherRef>,
}

/// Parse the head metadata of an HTML document. Malformed markup yields fewer fields, never guesses.
pub fn parse_head_metadata(html: &str) -> HeadMetadata {
    let document = Html::parse_document(html);
    let mut metadata = HeadMetadata {
        og_image: extract_og_image_from_html(html).image_url,
        ..HeadMetadata::default()
    };
    for node in json_ld_nodes(&document) {
        collect_json_ld(&node, &mut metadata);
    }
    collect_markup_authors(&document, &mut metadata.authors);
    dedupe(&mut metadata.authors);
    metadata
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("static selector is valid")
}

/// Every JSON object in every JSON-LD block, flattening arrays and `@graph`.
fn json_ld_nodes(document: &Html) -> Vec<Value> {
    let mut nodes = Vec::new();
    for script in document.select(&selector("script[type='application/ld+json']")) {
        let text = script.text().collect::<String>();
        if let Ok(value) = serde_json::from_str::<Value>(text.trim()) {
            flatten(value, &mut nodes);
        }
    }
    nodes
}

fn flatten(value: Value, nodes: &mut Vec<Value>) {
    match value {
        Value::Array(items) => items.into_iter().for_each(|item| flatten(item, nodes)),
        Value::Object(mut object) => {
            if let Some(graph) = object.remove("@graph") {
                flatten(graph, nodes);
            }
            nodes.push(Value::Object(object));
        }
        _ => {}
    }
}

fn collect_json_ld(node: &Value, metadata: &mut HeadMetadata) {
    for author in entities(node.get("author")) {
        metadata.authors.push(SourcedAuthor {
            source: AuthorSource::JsonLd,
            author: author_ref(&author),
        });
    }
    if metadata.accessible_for_free.is_none() {
        metadata.accessible_for_free = node.get("isAccessibleForFree").and_then(truthiness);
    }
    if metadata.publisher.is_none() {
        metadata.publisher = entities(node.get("publisher")).first().map(|publisher| {
            let reference = author_ref(publisher);
            PublisherRef {
                name: reference.name,
                url: reference.url,
            }
        });
    }
}

/// JSON-LD allows a bare string, an object or an array of either for people and organizations.
fn entities(value: Option<&Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(items)) => items.iter().flat_map(|item| entities(Some(item))).collect(),
        Some(Value::String(name)) => vec![serde_json::json!({ "name": name })],
        Some(object @ Value::Object(_)) => vec![object.clone()],
        _ => Vec::new(),
    }
}

fn author_ref(entity: &Value) -> AuthorRef {
    let text = |key: &str| {
        entity
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let same_as = match entity.get("sameAs") {
        Some(Value::String(url)) => vec![url.clone()],
        Some(Value::Array(urls)) => urls
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    AuthorRef {
        name: text("name"),
        url: text("url"),
        same_as,
    }
}

fn truthiness(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) if text.eq_ignore_ascii_case("true") => Some(true),
        Value::String(text) if text.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn collect_markup_authors(document: &Html, authors: &mut Vec<SourcedAuthor>) {
    for content in contents(document, "meta[name='author']") {
        authors.push(named(AuthorSource::MetaAuthor, &content));
    }
    for content in contents(document, "meta[property='article:author']") {
        authors.push(named(AuthorSource::ArticleAuthor, &content));
    }
    for link in document.select(&selector("link[rel='author'], a[rel='author']")) {
        if let Some(href) = link
            .value()
            .attr("href")
            .map(str::trim)
            .filter(|h| !h.is_empty())
        {
            authors.push(SourcedAuthor {
                source: AuthorSource::LinkRelAuthor,
                author: AuthorRef {
                    url: Some(href.to_owned()),
                    ..AuthorRef::default()
                },
            });
        }
    }
}

fn contents(document: &Html, css: &str) -> Vec<String> {
    document
        .select(&selector(css))
        .filter_map(|element| element.value().attr("content"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `article:author` is a profile URL on many sites and a name on others.
fn named(source: AuthorSource, content: &str) -> SourcedAuthor {
    let is_url = content.starts_with("http://") || content.starts_with("https://");
    SourcedAuthor {
        source,
        author: AuthorRef {
            name: (!is_url).then(|| content.to_owned()),
            url: is_url.then(|| content.to_owned()),
            same_as: Vec::new(),
        },
    }
}

fn dedupe(authors: &mut Vec<SourcedAuthor>) {
    let mut seen = Vec::new();
    authors.retain(|entry| {
        let key = (
            entry.source,
            entry.author.name.clone(),
            entry.author.url.clone(),
        );
        let fresh = !seen.contains(&key);
        seen.push(key);
        fresh && (entry.author.name.is_some() || entry.author.url.is_some())
    });
}

#[cfg(test)]
mod tests {
    use super::{parse_head_metadata, AuthorSource};

    fn page(head: &str) -> String {
        format!("<html><head>{head}</head><body><p>text</p></body></html>")
    }

    #[test]
    fn reads_person_authors_with_profile_and_same_as_links() {
        let html = page(
            r#"<script type="application/ld+json">{
              "@context":"https://schema.org","@type":"NewsArticle",
              "author":[{"@type":"Person","name":"Ana Ruiz","url":"https://e.org/by/ana",
                         "sameAs":["https://twitter.com/ana","https://wikidata.org/entity/Q1"]},
                        {"@type":"Person","name":"Ben Cole"}]}</script>"#,
        );
        let metadata = parse_head_metadata(&html);
        assert_eq!(metadata.authors.len(), 2);
        assert_eq!(metadata.authors[0].source, AuthorSource::JsonLd);
        assert_eq!(metadata.authors[0].author.name.as_deref(), Some("Ana Ruiz"));
        assert_eq!(metadata.authors[0].author.same_as.len(), 2);
        assert_eq!(metadata.authors[1].author.url, None);
    }

    #[test]
    fn follows_graph_blocks_and_accepts_string_authors_and_publishers() {
        let html = page(
            r#"<script type="application/ld+json">{"@graph":[
              {"@type":"WebSite","name":"Example"},
              {"@type":"Article","author":"Cy Dunn",
               "publisher":{"@type":"Organization","name":"Example Wire","url":"https://e.org"},
               "isAccessibleForFree":"False"}]}</script>"#,
        );
        let metadata = parse_head_metadata(&html);
        assert_eq!(metadata.authors[0].author.name.as_deref(), Some("Cy Dunn"));
        assert_eq!(metadata.accessible_for_free, Some(false));
        let publisher = metadata.publisher.expect("publisher");
        assert_eq!(publisher.name.as_deref(), Some("Example Wire"));
        assert_eq!(publisher.url.as_deref(), Some("https://e.org"));
    }

    #[test]
    fn collects_markup_hints_and_dedupes_repeats() {
        let html = page(
            r#"<meta name="author" content="Di Evans">
               <meta name="author" content="Di Evans">
               <meta property="article:author" content="https://e.org/profile/di">
               <link rel="author" href="https://e.org/by/di">
               <meta property="og:image" content="https://e.org/i.jpg">"#,
        );
        let metadata = parse_head_metadata(&html);
        let sources: Vec<_> = metadata.authors.iter().map(|a| a.source).collect();
        assert_eq!(
            sources,
            [
                AuthorSource::MetaAuthor,
                AuthorSource::ArticleAuthor,
                AuthorSource::LinkRelAuthor
            ]
        );
        assert_eq!(
            metadata.authors[1].author.url.as_deref(),
            Some("https://e.org/profile/di")
        );
        assert_eq!(metadata.og_image.as_deref(), Some("https://e.org/i.jpg"));
        assert_eq!(metadata.accessible_for_free, None);
    }

    #[test]
    fn broken_json_ld_and_empty_pages_yield_nothing_instead_of_guesses() {
        let html = page(r#"<script type="application/ld+json">{not json</script>"#);
        let metadata = parse_head_metadata(&html);
        assert!(metadata.authors.is_empty());
        assert!(metadata.publisher.is_none() && metadata.og_image.is_none());
        assert_eq!(parse_head_metadata("").authors.len(), 0);
    }
}
