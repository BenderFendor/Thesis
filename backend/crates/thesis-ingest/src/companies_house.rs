//! Normalize captured Companies House company, PSC, and officer responses.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

/// Normalize company, persons-with-significant-control, and officer API responses.
///
/// The result preserves the adapter's record shape and ordering: company first, then PSCs,
/// then officers. Non-object list entries are ignored.
pub fn parse_companies_house_api(company: &Value, psc: &Value, officers: &Value) -> Vec<Value> {
    let company_number = string_field(company, "company_number").unwrap_or_default();
    let company_name = string_field(company, "company_name")
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| company_number.clone());
    let mut records = vec![company_record(company, &company_number, &company_name)];
    records.extend(
        psc.get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| item.is_object())
            .map(|item| psc_record(&company_number, &company_name, item)),
    );
    records.extend(
        officers
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| item.is_object())
            .map(|item| officer_record(&company_number, &company_name, item)),
    );
    records
}

fn company_record(company: &Value, number: &str, name: &str) -> Value {
    json!({
        "company_number": number,
        "company_name": name,
        "record_type": "company",
        "company_status": field_value(company, "company_status"),
        "company_type": field_value(company, "type"),
        "jurisdiction": field_value(company, "jurisdiction"),
    })
}

fn psc_record(number: &str, name: &str, item: &Value) -> Value {
    let natures = item
        .get("natures_of_control")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(display_value)
        .collect::<Vec<_>>();
    let interests = interest_ranges(&natures);
    json!({
        "company_number": number,
        "company_name": name,
        "record_type": "psc",
        "record_id": psc_record_id(item),
        "name": field_value(item, "name"),
        "kind": field_value(item, "kind"),
        "natures_of_control": natures,
        "interests": interests,
        "notified_on": field_value(item, "notified_on"),
        "ceased_on": field_value(item, "ceased_on"),
    })
}

fn officer_record(number: &str, name: &str, item: &Value) -> Value {
    json!({
        "company_number": number,
        "company_name": name,
        "record_type": "officer",
        "record_id": field_value(item, "etag"),
        "name": field_value(item, "name"),
        "officer_role": field_value(item, "officer_role"),
        "ceased_on": field_value(item, "resigned_on"),
    })
}

fn psc_record_id(item: &Value) -> Value {
    item.get("links")
        .and_then(|links| links.get("self"))
        .filter(|value| is_truthy(value))
        .or_else(|| item.get("etag"))
        .cloned()
        .unwrap_or(Value::Null)
}

fn field_value(record: &Value, field: &str) -> Value {
    record.get(field).cloned().unwrap_or(Value::Null)
}

fn string_field(record: &Value, field: &str) -> Option<String> {
    record.get(field).and_then(|value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(boolean) => Some(boolean.to_string()),
        _ => None,
    })
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Null => "None".to_owned(),
        other => other.to_string(),
    }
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

fn interest_ranges(natures: &[String]) -> Value {
    let mut ranges = Map::new();
    for nature in natures {
        let Some(captures) = interest_range_pattern().captures(nature) else {
            continue;
        };
        let Some(kind) = captures.get(1).map(|value| value.as_str()) else {
            continue;
        };
        let (Some(minimum), Some(maximum)) = (captures.get(2), captures.get(3)) else {
            continue;
        };
        let prefix = if kind == "shares" {
            "economic"
        } else {
            "voting"
        };
        ranges.insert(
            format!("{prefix}_min"),
            Value::String(minimum.as_str().to_owned()),
        );
        ranges.insert(
            format!("{prefix}_max"),
            Value::String(maximum.as_str().to_owned()),
        );
    }
    Value::Object(ranges)
}

fn interest_range_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(shares|voting-rights)-(\d+)-to-(\d+)-percent")
            .expect("Companies House interest-range pattern is valid")
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::parse_companies_house_api;

    #[test]
    fn normalizes_company_psc_and_officer_records() {
        let records = parse_companies_house_api(
            &json!({
                "company_number": "0123",
                "company_name": "News Ltd",
                "company_status": "active",
                "type": "ltd",
                "jurisdiction": "england-wales"
            }),
            &json!({
                "items": [{
                    "links": {"self": "/company/0123/persons-with-significant-control/individual/psc-1"},
                    "etag": "fallback-id",
                    "name": "Jane Owner",
                    "kind": "individual-person-with-significant-control",
                    "natures_of_control": [
                        "ownership-of-shares-25-to-50-percent",
                        "voting-rights-75-to-100-percent"
                    ],
                    "notified_on": "2025-03-01"
                }]
            }),
            &json!({
                "items": [{
                    "etag": "officer-1",
                    "name": "Jane Director",
                    "officer_role": "director",
                    "resigned_on": "2025-04-01"
                }]
            }),
        );

        assert_eq!(records.len(), 3);
        assert_eq!(records[0]["record_type"], "company");
        assert_eq!(records[0]["company_status"], "active");
        assert_eq!(records[0]["company_type"], "ltd");
        assert_eq!(records[1]["record_type"], "psc");
        assert_eq!(
            records[1]["record_id"],
            "/company/0123/persons-with-significant-control/individual/psc-1"
        );
        assert_eq!(
            records[1]["natures_of_control"].as_array().unwrap().len(),
            2
        );
        assert_eq!(
            records[1]["interests"],
            json!({
                "economic_min": "25",
                "economic_max": "50",
                "voting_min": "75",
                "voting_max": "100"
            })
        );
        assert_eq!(records[1]["ceased_on"], Value::Null);
        assert_eq!(records[2]["record_type"], "officer");
        assert_eq!(records[2]["record_id"], "officer-1");
        assert_eq!(records[2]["ceased_on"], "2025-04-01");
    }

    #[test]
    fn later_interest_ranges_replace_earlier_ranges_and_ignore_unrecognized_values() {
        let records = parse_companies_house_api(
            &json!({"company_number":"0123"}),
            &json!({
                "items": [{
                    "links": {"self": ""},
                    "etag": "fallback-id",
                    "name": "Owner Ltd",
                    "natures_of_control": [
                        "ownership-of-shares-25-to-50-percent",
                        "ownership-of-shares-50-to-75-percent",
                        "some-unrecognized-control"
                    ]
                }, null]
            }),
            &json!({"items": []}),
        );

        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["company_name"], "0123");
        assert_eq!(
            records[1]["interests"],
            json!({"economic_min": "50", "economic_max": "75"})
        );
        assert_eq!(records[1]["record_id"], "fallback-id");
    }

    #[test]
    fn empty_or_non_object_lists_still_emit_the_company_record() {
        let records =
            parse_companies_house_api(&json!({}), &json!({"items": "invalid"}), &json!({}));

        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["company_number"], "");
        assert_eq!(records[0]["company_name"], "");
        assert_eq!(records[0]["company_status"], Value::Null);
    }
}
