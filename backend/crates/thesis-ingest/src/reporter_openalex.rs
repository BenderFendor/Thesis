//! OpenAlex author normalization and cited reporter-candidate claims.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

/// A normalized OpenAlex author record, retained only as a research candidate.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Author {
    /// OpenAlex author URL when present in the response.
    #[serde(default)]
    pub id: Option<String>,
    /// Provider-supplied author display name.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Provider-supplied total works count.
    #[serde(default)]
    pub works_count: Option<u64>,
    /// Provider-supplied total citation count.
    #[serde(default)]
    pub cited_by_count: Option<u64>,
    /// First available provider-supplied institution display name.
    #[serde(default)]
    pub last_known_institution: Option<String>,
    /// Provider-supplied topic display names, in response order.
    #[serde(default)]
    pub topics: Vec<String>,
    /// Up to five valid provider-supplied yearly-count records, in response order.
    #[serde(default)]
    pub counts_by_year: Vec<Value>,
}

/// A legacy-shaped claim supported by a citable OpenAlex author record.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Claim {
    /// Legacy reporter claim category.
    pub claim_type: &'static str,
    /// Provider-supplied claim value.
    pub claim_value: String,
    /// Provider that supplied the assertion.
    pub source_type: &'static str,
    /// OpenAlex author URL citation.
    pub source_url: String,
    /// Captured legacy confidence, not an identity decision.
    pub confidence: f64,
}

/// Normalize provider-shaped author results, skipping malformed records without filling gaps.
pub fn parse_authors(payload: &Value) -> Vec<Author> {
    payload
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse_author)
        .collect()
}

fn parse_author(record: &Value) -> Option<Author> {
    let author = record.as_object()?;
    Some(Author {
        id: author.get("id").and_then(Value::as_str).map(str::to_owned),
        display_name: author
            .get("display_name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        works_count: author.get("works_count").and_then(Value::as_u64),
        cited_by_count: author.get("cited_by_count").and_then(Value::as_u64),
        last_known_institution: institution_name(record),
        topics: topic_names(record),
        counts_by_year: yearly_counts(record),
    })
}

fn institution_name(author: &Value) -> Option<String> {
    author
        .get("last_known_institutions")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|institution| {
            institution
                .get("display_name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
}

fn topic_names(author: &Value) -> Vec<String> {
    author
        .get("topics")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|topic| {
            topic
                .get("display_name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect()
}

fn yearly_counts(author: &Value) -> Vec<Value> {
    author
        .get("counts_by_year")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|record| valid_yearly_record(record))
        .take(5)
        .cloned()
        .collect()
}

fn valid_yearly_record(record: &Value) -> bool {
    let Some(fields) = record.as_object() else {
        return false;
    };
    if fields.get("year").and_then(Value::as_u64).is_none() {
        return false;
    }
    ["works_count", "cited_by_count"].iter().all(|field| {
        fields
            .get(*field)
            .is_none_or(|count| count.as_u64().is_some())
    })
}

/// Convert normalized OpenAlex evidence to legacy claim candidates.
///
/// Claims cite only an HTTP(S) OpenAlex author identifier; missing or malformed identifiers yield
/// no claims even when normalized fields remain available on [`Author`].
pub fn claims_from_author(author: &Author) -> Vec<Claim> {
    let Some(source_url) = author.id.as_deref().filter(|id| is_openalex_author_id(id)) else {
        return Vec::new();
    };

    let mut claims = Vec::with_capacity(4 + author.topics.len());
    if let Some(institution) = author
        .last_known_institution
        .as_deref()
        .filter(|institution| !institution.is_empty())
    {
        claims.push(make_claim("affiliation", institution, source_url, 0.7));
    }
    claims.extend(
        author
            .topics
            .iter()
            .map(|topic| make_claim("topic", topic, source_url, 0.6)),
    );
    if let Some(works_count) = author.works_count {
        claims.push(make_claim(
            "work_count",
            &works_count.to_string(),
            source_url,
            0.8,
        ));
    }
    if let Some(cited_by_count) = author.cited_by_count {
        claims.push(make_claim(
            "citation_count",
            &cited_by_count.to_string(),
            source_url,
            0.8,
        ));
    }
    claims
}

fn make_claim(kind: &'static str, value: &str, source_url: &str, confidence: f64) -> Claim {
    Claim {
        claim_type: kind,
        claim_value: value.to_owned(),
        source_type: "openalex",
        source_url: source_url.to_owned(),
        confidence,
    }
}

fn is_openalex_author_id(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https")
        || url
            .host_str()
            .is_none_or(|host| !host.eq_ignore_ascii_case("openalex.org"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let mut segments = url.path_segments().into_iter().flatten();
    let Some(id) = segments.next() else {
        return false;
    };
    let mut chars = id.chars();
    chars.next() == Some('A')
        && chars.next().is_some_and(|digit| digit.is_ascii_digit())
        && chars.all(|digit| digit.is_ascii_digit())
        && segments.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_provider_order_skips_malformed_values_and_keeps_only_source_counts() {
        let payload = json!({
            "results": [
                null,
                {
                    "id": 7,
                    "display_name": null,
                    "works_count": 0,
                    "cited_by_count": "12",
                    "last_known_institutions": [
                        {},
                        {"display_name": false},
                        {"display_name": "First institution"},
                        {"display_name": "Later institution"}
                    ],
                    "topics": [
                        null,
                        {"display_name": "Climate"},
                        {"display_name": 8},
                        {"display_name": "Policy"}
                    ],
                    "counts_by_year": [
                        null,
                        {"year": "2026", "works_count": 1, "cited_by_count": 1},
                        {"year": 2025, "works_count": 0, "cited_by_count": 2},
                        {"year": 2024, "works_count": 4, "cited_by_count": 0},
                        {"year": 2023, "works_count": "3", "cited_by_count": 1},
                        {"year": 2022, "works_count": 2, "cited_by_count": 1},
                        {"year": 2021, "works_count": 1, "cited_by_count": 0},
                        {"year": 2020, "works_count": 6, "cited_by_count": 3},
                        {"year": 2019, "works_count": 9, "cited_by_count": 2}
                    ]
                },
                {
                    "id": "https://openalex.org/A2",
                    "works_count": "5",
                    "cited_by_count": -1,
                    "topics": "not a list",
                    "counts_by_year": "not a list"
                }
            ]
        });

        let authors = parse_authors(&payload);
        assert_eq!(authors.len(), 2);
        assert_eq!(authors[0].id, None);
        assert_eq!(authors[0].display_name, None);
        assert_eq!(authors[0].works_count, Some(0));
        assert_eq!(authors[0].cited_by_count, None);
        assert_eq!(
            authors[0].last_known_institution.as_deref(),
            Some("First institution")
        );
        assert_eq!(authors[0].topics, ["Climate", "Policy"]);
        assert_eq!(
            authors[0].counts_by_year,
            [
                json!({"year": 2025, "works_count": 0, "cited_by_count": 2}),
                json!({"year": 2024, "works_count": 4, "cited_by_count": 0}),
                json!({"year": 2022, "works_count": 2, "cited_by_count": 1}),
                json!({"year": 2021, "works_count": 1, "cited_by_count": 0}),
                json!({"year": 2020, "works_count": 6, "cited_by_count": 3})
            ]
        );
        assert_eq!(authors[1].display_name, None);
        assert_eq!(authors[1].works_count, None);
        assert_eq!(authors[1].cited_by_count, None);
        assert_eq!(authors[1].last_known_institution, None);
        assert!(authors[1].topics.is_empty());
        assert!(authors[1].counts_by_year.is_empty());
    }

    #[test]
    fn deserialization_defaults_missing_normalized_fields() {
        let author: Author = serde_json::from_value(json!({
            "display_name": "Ada Lovelace"
        }))
        .expect("partial normalized author");
        assert_eq!(author.display_name.as_deref(), Some("Ada Lovelace"));
        assert!(author.id.is_none());
        assert!(author.works_count.is_none());
        assert!(author.cited_by_count.is_none());
        assert!(author.topics.is_empty());
        assert!(author.counts_by_year.is_empty());
    }

    #[test]
    fn claims_keep_legacy_order_confidences_and_zero_counts() {
        let author = Author {
            id: Some("http://openalex.org/A123".into()),
            display_name: None,
            works_count: Some(0),
            cited_by_count: Some(0),
            last_known_institution: Some("University".into()),
            topics: vec!["Climate".into(), "Policy".into()],
            counts_by_year: Vec::new(),
        };
        assert_eq!(
            claims_from_author(&author),
            [
                Claim {
                    claim_type: "affiliation",
                    claim_value: "University".into(),
                    source_type: "openalex",
                    source_url: "http://openalex.org/A123".into(),
                    confidence: 0.7,
                },
                Claim {
                    claim_type: "topic",
                    claim_value: "Climate".into(),
                    source_type: "openalex",
                    source_url: "http://openalex.org/A123".into(),
                    confidence: 0.6,
                },
                Claim {
                    claim_type: "topic",
                    claim_value: "Policy".into(),
                    source_type: "openalex",
                    source_url: "http://openalex.org/A123".into(),
                    confidence: 0.6,
                },
                Claim {
                    claim_type: "work_count",
                    claim_value: "0".into(),
                    source_type: "openalex",
                    source_url: "http://openalex.org/A123".into(),
                    confidence: 0.8,
                },
                Claim {
                    claim_type: "citation_count",
                    claim_value: "0".into(),
                    source_type: "openalex",
                    source_url: "http://openalex.org/A123".into(),
                    confidence: 0.8,
                }
            ]
        );
        assert!(claims_from_author(&Author {
            id: None,
            display_name: None,
            works_count: Some(4),
            cited_by_count: Some(2),
            last_known_institution: Some("University".into()),
            topics: vec!["Climate".into()],
            counts_by_year: Vec::new(),
        })
        .is_empty());
    }

    #[test]
    fn claims_reject_non_openalex_and_malformed_author_urls() {
        for id in [
            "ftp://openalex.org/A123",
            "https://example.com/A123",
            "https://openalex.org/not-an-author",
            "https://user@openalex.org/A123",
            "https://openalex.org/A123?redirect=https://example.com",
        ] {
            let author = Author {
                id: Some(id.into()),
                display_name: None,
                works_count: Some(1),
                cited_by_count: None,
                last_known_institution: None,
                topics: Vec::new(),
                counts_by_year: Vec::new(),
            };
            assert!(claims_from_author(&author).is_empty(), "accepted {id}");
        }
    }
}
