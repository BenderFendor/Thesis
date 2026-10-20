//! Extract structured bylines and explicit correction or retraction notices.

use std::sync::OnceLock;

use regex::{Regex, RegexBuilder};
use serde_json::{json, Value};

/// Extract JSON-LD authors and explicit correction or retraction notices.
pub fn parse_article_html(
    html: &str,
    article_url: &str,
    outlet_name: &str,
    outlet_domain: &str,
) -> Vec<Value> {
    let mut records = Vec::new();
    for capture in jsonld_pattern().captures_iter(html) {
        let Some(block) = capture.get(1) else {
            continue;
        };
        let Ok(parsed) = serde_json::from_str::<Value>(block.as_str()) else {
            continue;
        };
        match parsed {
            Value::Array(nodes) => {
                for node in nodes.iter().filter(|node| node.is_object()) {
                    append_author_records(
                        node,
                        article_url,
                        outlet_name,
                        outlet_domain,
                        &mut records,
                    );
                }
            }
            node if node.is_object() => {
                append_author_records(&node, article_url, outlet_name, outlet_domain, &mut records)
            }
            _ => {}
        }
    }
    append_notice_records(
        &visible_text(html),
        article_url,
        outlet_name,
        outlet_domain,
        &mut records,
    );
    records
}

fn append_author_records(
    node: &Value,
    article_url: &str,
    outlet_name: &str,
    outlet_domain: &str,
    records: &mut Vec<Value>,
) {
    let Some(authors) = node.get("author").filter(|value| is_truthy(value)) else {
        return;
    };
    let author_list: Vec<&Value> = match authors {
        Value::Array(values) => values.iter().collect(),
        author => vec![author],
    };
    for author in author_list {
        let (name, author_url) = match author {
            Value::String(name) if !name.is_empty() => (Value::String(name.clone()), Value::Null),
            Value::String(_) => continue,
            Value::Object(_) => {
                let Some(name) = author.get("name").filter(|value| is_truthy(value)) else {
                    continue;
                };
                let author_url = author
                    .get("url")
                    .filter(|value| is_truthy(value))
                    .or_else(|| author.get("sameAs"))
                    .cloned()
                    .unwrap_or(Value::Null);
                (name.clone(), author_url)
            }
            _ => continue,
        };
        records.push(json!({
            "record_type": "jsonld_author",
            "article_url": article_url,
            "headline": node.get("headline").cloned().unwrap_or(Value::Null),
            "outlet_name": outlet_name,
            "outlet_domain": outlet_domain,
            "author_name": name,
            "author_url": author_url,
            "selector": "script[type=application/ld+json]",
        }));
    }
}

fn append_notice_records(
    visible: &str,
    article_url: &str,
    outlet_name: &str,
    outlet_domain: &str,
    records: &mut Vec<Value>,
) {
    for (notice_type, marker) in [
        ("correction", correction_pattern()),
        ("retraction", retraction_pattern()),
    ] {
        let Some(position) = marker.find(visible).map(|matched| matched.start()) else {
            continue;
        };
        records.push(json!({
            "record_type": notice_type,
            "article_url": article_url,
            "outlet_name": outlet_name,
            "outlet_domain": outlet_domain,
            "text": bounded_text(&visible[position..], 500),
        }));
    }
}

fn visible_text(html: &str) -> String {
    tag_pattern()
        .replace_all(html, " ")
        .split(python_whitespace)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn python_whitespace(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\u{001c}'..='\u{001f}')
}

fn bounded_text(text: &str, maximum_chars: usize) -> String {
    let end = text
        .char_indices()
        .nth(maximum_chars)
        .map_or(text.len(), |(offset, _)| offset);
    text[..end].to_owned()
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(boolean) => *boolean,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(values) => !values.is_empty(),
        Value::Object(values) => !values.is_empty(),
    }
}

fn jsonld_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        RegexBuilder::new(r#"<script[^>]+type=["']application/ld\+json["'][^>]*>(.*?)</script>"#)
            .case_insensitive(true)
            .dot_matches_new_line(true)
            .build()
            .expect("JSON-LD script pattern is valid")
    })
}

fn tag_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"<[^>]+>").expect("HTML tag pattern is valid"))
}

fn correction_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        RegexBuilder::new("Correction:")
            .case_insensitive(true)
            .build()
            .expect("correction marker pattern is valid")
    })
}

fn retraction_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        RegexBuilder::new("Retraction:")
            .case_insensitive(true)
            .build()
            .expect("retraction marker pattern is valid")
    })
}

#[cfg(test)]
mod tests {

    use super::parse_article_html;

    #[test]
    fn extracts_author_arrays_and_explicit_notices_in_stable_order() {
        let records = parse_article_html(
            r#"<script type="application/ld+json">[{"headline":"Story","author":["Jane Reporter",{"name":"Alex Editor","sameAs":"https://news.example/alex"}]},{"author":{"name":"Sam Writer","url":"/sam","sameAs":"https://news.example/sam"}}]</script><p>Retraction: the story was withdrawn.</p><p>Correction: a date was fixed.</p>"#,
            "https://news.example/story",
            "Example News",
            "news.example",
        );

        assert_eq!(records.len(), 5);
        assert_eq!(records[0]["record_type"], "jsonld_author");
        assert_eq!(records[0]["author_name"], "Jane Reporter");
        assert_eq!(records[1]["author_url"], "https://news.example/alex");
        assert_eq!(records[2]["author_url"], "/sam");
        assert_eq!(records[3]["record_type"], "correction");
        assert_eq!(records[4]["record_type"], "retraction");
        assert_eq!(
            records[4]["text"],
            "Retraction: the story was withdrawn. Correction: a date was fixed."
        );
    }

    #[test]
    fn ignores_invalid_json_ld_and_truncates_notice_at_unicode_character_boundary() {
        let body = format!(
            "<script type=\"application/ld+json\">{{bad}}</script><p>Correction: {} fin</p>",
            "界".repeat(510)
        );
        let records = parse_article_html(&body, "url", "outlet", "domain");

        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["record_type"], "correction");
        assert_eq!(records[0]["text"].as_str().unwrap().chars().count(), 500);
        assert_eq!(
            records[0]["text"].as_str().unwrap().chars().last(),
            Some('界')
        );
    }

    #[test]
    fn visible_notice_text_uses_python_whitespace_boundaries() {
        let records = parse_article_html(
            "<p>Correction:\u{001c} fixed</p>",
            "url",
            "outlet",
            "domain",
        );

        assert_eq!(records[0]["text"], "Correction: fixed");
    }
    #[test]
    fn malformed_or_non_author_nodes_do_not_create_author_records() {
        let records = parse_article_html(
            r#"<script type="application/ld+json">{"author":[null,{},""],"headline":"No authors"}</script>"#,
            "url",
            "outlet",
            "domain",
        );

        assert!(records.is_empty());
    }
}
