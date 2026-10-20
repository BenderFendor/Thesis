//! Organization name lookup accepts one exact label or published alias, never a fuzzy first hit.

use serde_json::Value;

use super::super::http::{api_url, get_json};
use super::{normalize_organization_name, WIKIDATA_API};
use crate::providers::SafeHttpFetcher;

pub(super) fn official_site_matches(requested: Option<&str>, recorded: Option<&str>) -> bool {
    let (Some(requested), Some(recorded)) = (requested, recorded) else {
        return true;
    };
    let (Some(requested), Some(recorded)) = (
        super::super::http::site_url(requested),
        super::super::http::site_url(recorded),
    ) else {
        return false;
    };
    match (requested.host_str(), recorded.host_str()) {
        (Some(requested), Some(recorded)) => {
            thesis_ingest::source_url_guard::hosts_match(requested, recorded)
        }
        _ => false,
    }
}

fn valid_qid(value: &str) -> bool {
    value.strip_prefix('Q').is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn exact_name(candidate: &Value, normalized: &str) -> bool {
    let label = candidate.get("label").and_then(Value::as_str);
    let matched = candidate
        .get("match")
        .filter(|matched| {
            matches!(
                matched.get("type").and_then(Value::as_str),
                Some("label" | "alias")
            )
        })
        .and_then(|matched| matched.get("text"))
        .and_then(Value::as_str);
    label
        .into_iter()
        .chain(matched)
        .chain(
            candidate
                .get("aliases")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .any(|name| normalize_organization_name(name) == normalized)
}

fn unique_exact_candidate(search: &Value, name: &str) -> Option<String> {
    let normalized = normalize_organization_name(name);
    if normalized.is_empty() {
        return None;
    }
    let mut chosen: Option<&str> = None;
    for candidate in search.get("search")?.as_array()? {
        let Some(qid) = candidate
            .get("id")
            .and_then(Value::as_str)
            .filter(|qid| valid_qid(qid))
        else {
            continue;
        };
        if !exact_name(candidate, &normalized) {
            continue;
        }
        if chosen.is_some_and(|previous| previous != qid) {
            return None;
        }
        chosen = Some(qid);
    }
    chosen.map(str::to_owned)
}

pub(super) async fn resolve_wikidata(fetcher: &SafeHttpFetcher, name: &str) -> Option<String> {
    let url = api_url(
        WIKIDATA_API,
        &[
            ("action", "wbsearchentities"),
            ("search", name),
            ("language", "en"),
            ("format", "json"),
            ("limit", "5"),
            ("type", "item"),
        ],
    );
    let search = get_json(fetcher, &url).await?;
    unique_exact_candidate(&search, name)
}

#[cfg(test)]
mod tests {
    use super::unique_exact_candidate;
    use serde_json::json;

    #[test]
    fn exact_published_alias_beats_a_partial_label_in_any_search_order() {
        let exact = json!({"id":"Q1","label":"Example Broadcasting Corporation", "match":{"type":"alias","text":"EBC"}});
        let partial = json!({"id":"Q2","label":"EBC World Service"});
        for candidates in [json!([exact, partial]), json!([partial, exact])] {
            assert_eq!(
                unique_exact_candidate(&json!({"search": candidates}), "EBC").as_deref(),
                Some("Q1")
            );
        }
    }

    #[test]
    fn ambiguous_exact_aliases_and_fuzzy_only_results_stay_unresolved() {
        assert_eq!(
            unique_exact_candidate(
                &json!({"search":[
                    {"id":"Q1","label":"First Company","aliases":["EBC"]},
                    {"id":"Q2","label":"Second Company","aliases":["EBC"]}
                ]}),
                "EBC"
            ),
            None
        );
        assert_eq!(
            unique_exact_candidate(
                &json!({"search":[
                    {"id":"Q2","label":"EBC World Service"}
                ]}),
                "EBC"
            ),
            None
        );
    }

    #[test]
    fn invalid_ids_and_duplicate_rows_do_not_create_false_ambiguity() {
        let response = json!({"search":[
            {"id":"not-an-item","label":"Example"},
            {"id":"Q7","label":"Example"},
            {"id":"Q7","label":"Example"}
        ]});
        assert_eq!(
            unique_exact_candidate(&response, "Example").as_deref(),
            Some("Q7")
        );
    }
}
