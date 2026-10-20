//! Wikipedia summaries belong to the selected organization identity, not the first search hit.

use super::super::http::{api_url, get_json};
use super::{extract_parent, normalize_organization_name, WIKIPEDIA_API};
use crate::providers::SafeHttpFetcher;
use serde_json::Value;

#[derive(Default)]
pub(super) struct WikipediaData {
    pub(super) description: Option<String>,
    pub(super) url: Option<String>,
    pub(super) parent: Option<String>,
    pub(super) funding_type: Option<String>,
}

fn exact_title(search: &Value, name: &str) -> Option<String> {
    let normalized = normalize_organization_name(name);
    if normalized.is_empty() {
        return None;
    }
    let mut chosen = None;
    for result in search.get("query")?.get("search")?.as_array()? {
        let Some(title) = result.get("title").and_then(Value::as_str) else {
            continue;
        };
        if normalize_organization_name(title) != normalized {
            continue;
        }
        if chosen.is_some_and(|previous| previous != title) {
            return None;
        }
        chosen = Some(title);
    }
    chosen.map(str::to_owned)
}

pub(super) async fn search_wikipedia(
    fetcher: &SafeHttpFetcher,
    name: &str,
    identity_title: Option<&str>,
) -> Option<WikipediaData> {
    let title = match identity_title {
        Some(title) => title.to_owned(),
        None => {
            let search_url = api_url(
                WIKIPEDIA_API,
                &[
                    ("action", "query"),
                    ("list", "search"),
                    ("srsearch", name),
                    ("format", "json"),
                    ("srlimit", "3"),
                ],
            );
            exact_title(&get_json(fetcher, &search_url).await?, name)?
        }
    };
    let url = api_url(
        WIKIPEDIA_API,
        &[
            ("action", "query"),
            ("titles", &title),
            ("prop", "extracts|info"),
            ("exintro", "true"),
            ("explaintext", "true"),
            ("format", "json"),
            ("inprop", "url"),
        ],
    );
    let extract = get_json(fetcher, &url).await?;
    let pages = extract.get("query")?.get("pages")?.as_object()?;
    let page = pages.iter().find(|(id, _)| id.as_str() != "-1")?.1;
    let text = page
        .get("extract")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let lower = text.to_lowercase();
    let funding = if lower.contains("non-profit") || lower.contains("nonprofit") {
        Some("non-profit")
    } else if lower.contains("public broadcasting") {
        Some("public")
    } else if lower.contains("state-owned") || lower.contains("government-funded") {
        Some("state-funded")
    } else {
        None
    };
    Some(WikipediaData {
        description: (!text.is_empty()).then(|| text.chars().take(500).collect()),
        url: page
            .get("fullurl")
            .and_then(Value::as_str)
            .map(str::to_owned),
        funding_type: funding.map(str::to_owned),
        parent: extract_parent(text),
    })
}

#[cfg(test)]
mod tests {
    use super::exact_title;
    use serde_json::json;

    #[test]
    fn search_never_substitutes_a_related_service_for_the_requested_organization() {
        let search = json!({"query":{"search":[{"title":"EBC World Service"}]}});
        assert_eq!(exact_title(&search, "EBC"), None);
    }

    #[test]
    fn exact_title_can_follow_unrelated_ranked_results() {
        let search = json!({"query":{"search":[{"title":"EBC World Service"},{"title":"EBC"}]}});
        assert_eq!(exact_title(&search, "EBC").as_deref(), Some("EBC"));
    }
}
