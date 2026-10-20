//! Select USD SEC company facts using the captured funding-research precedence rules.

use serde_json::Value;

/// Select the first nonempty fact value in the configured tag order.
pub fn first_sec_fact<T: AsRef<str>>(facts: &Value, tags: &[T]) -> Option<String> {
    tags.iter()
        .filter_map(|tag| latest_sec_fact(facts, tag.as_ref()))
        .find(|value| !value.is_empty())
}

/// Prefer annual facts, then dated facts, then the greatest `(end, filed)` pair.
///
/// If every eligible fact lacks an end date, use the filing date. Equal keys
/// retain the first input row. A selected null/missing value returns `None`.
pub fn latest_sec_fact(facts: &Value, tag: &str) -> Option<String> {
    let entries = facts.get(tag)?.get("units")?.get("USD")?.as_array()?;
    let annual_only = entries.iter().any(is_annual);
    let eligible = || {
        entries
            .iter()
            .filter(|entry| !annual_only || is_annual(entry))
    };
    let dated_only = eligible().any(|entry| !date_field(entry, "end").is_empty());
    let selected = eligible()
        .filter(|entry| !dated_only || !date_field(entry, "end").is_empty())
        .reduce(|current, next| {
            if fact_key(next) > fact_key(current) {
                next
            } else {
                current
            }
        })?;
    match selected.get("val")? {
        Value::Null => None,
        Value::String(value) => Some(value.clone()),
        Value::Bool(true) => Some("True".to_owned()),
        Value::Bool(false) => Some("False".to_owned()),
        value => Some(value.to_string()),
    }
}

fn is_annual(entry: &Value) -> bool {
    entry.get("form").and_then(Value::as_str) == Some("10-K")
}

fn date_field<'a>(entry: &'a Value, key: &str) -> &'a str {
    entry.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn fact_key(entry: &Value) -> (&str, &str) {
    (date_field(entry, "end"), date_field(entry, "filed"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{first_sec_fact, latest_sec_fact};

    #[test]
    fn annual_without_end_uses_latest_filing_date_not_a_quarterly_row() {
        let facts = json!({
            "Assets": {"units": {"USD": [
                {"form": "10-Q", "end": "2026-01-01", "filed": "2026-03-01", "val": 900},
                {"form": "10-K", "filed": "2024-03-01", "val": 100},
                {"form": "10-K", "filed": "2025-03-01", "val": 200}
            ]}}
        });
        assert_eq!(latest_sec_fact(&facts, "Assets"), Some("200".to_owned()));
    }

    #[test]
    fn date_then_filing_order_preserves_first_tie_and_annual_precedence() {
        let facts = json!({
            "Revenues": {"units": {"USD": [
                {"form": "10-K", "end": "2023-12-31", "filed": "2024-04-01", "val": 100},
                {"form": "10-K", "end": "2024-12-31", "filed": "2025-02-01", "val": "200.50"},
                {"form": "10-K", "end": "2024-12-31", "filed": "2025-03-01", "val": "210.50"},
                {"form": "10-K", "end": "2024-12-31", "filed": "2025-03-01", "val": "tie-loses"},
                {"form": "10-Q", "end": "2025-06-30", "filed": "2025-08-01", "val": 900},
                {"form": "10-K", "filed": "2026-03-01", "val": 999}
            ]}}
        });
        assert_eq!(
            latest_sec_fact(&facts, "Revenues"),
            Some("210.50".to_owned())
        );
    }

    #[test]
    fn tag_priority_skips_null_or_empty_values_and_preserves_zero() {
        let facts = json!({
            "Missing": {"units": {"USD": [{"val": 10}, {"filed": "2025-01-01", "val": null}]}},
            "Empty": {"units": {"USD": [{"val": ""}]}},
            "Zero": {"units": {"USD": [{"val": 0}]}},
            "Later": {"units": {"USD": [{"val": 999}]}},
            "Euros": {"units": {"EUR": [{"val": 1}]}}
        });
        assert_eq!(latest_sec_fact(&facts, "Missing"), None);
        assert_eq!(latest_sec_fact(&facts, "Euros"), None);
        assert_eq!(
            first_sec_fact(&facts, &["Missing", "Empty", "Zero", "Later"]),
            Some("0".to_owned())
        );
        assert_eq!(first_sec_fact::<&str>(&facts, &[]), None);
    }
}
