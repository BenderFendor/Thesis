//! Normalize captured GLEIF, USAspending, FCC, and sellers.json records.

use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Normalize GLEIF entity or relationship resources.
pub fn parse_gleif_api(payload: &Value) -> Vec<Value> {
    let Some(data) = payload.get("data") else {
        return Vec::new();
    };
    match data {
        Value::Array(items) => items
            .iter()
            .filter(|item| item.is_object())
            .map(gleif_item_record)
            .collect(),
        item if item.is_object() => vec![gleif_item_record(item)],
        _ => Vec::new(),
    }
}

fn gleif_item_record(item: &Value) -> Value {
    let attributes = object_field(item, "attributes");
    let entity = attributes.and_then(|value| object_field(value, "entity"));
    let relationship = attributes.and_then(|value| object_field(value, "relationship"));
    let start = relationship.and_then(|value| object_field(value, "startNode"));
    let end = relationship.and_then(|value| object_field(value, "endNode"));
    let lei = first_truthy(&[
        attributes.and_then(|value| value.get("lei")),
        item.get("id"),
        start.and_then(|value| value.get("nodeId")),
    ])
    .map(python_string)
    .unwrap_or_default();
    let child_lei = first_truthy(&[start.and_then(|value| value.get("nodeId"))])
        .map(python_string)
        .unwrap_or_else(|| lei.clone());
    let child_name = first_truthy(&[
        entity
            .and_then(|value| value.get("legalName"))
            .and_then(|value| value.get("name")),
        attributes.and_then(|value| value.get("child_name")),
    ])
    .map(python_string)
    .unwrap_or_else(|| lei.clone());
    let parent_lei = first_truthy(&[
        end.and_then(|value| value.get("nodeId")),
        attributes.and_then(|value| value.get("parent_lei")),
    ])
    .map(python_string)
    .unwrap_or_default();
    let parent_name = first_truthy(&[
        attributes.and_then(|value| value.get("parent_name")),
        end.and_then(|value| value.get("nodeId")),
    ])
    .map(python_string)
    .unwrap_or_default();
    let periods = relationship
        .and_then(|value| value.get("periods"))
        .and_then(Value::as_array);
    let reporting_date = periods
        .and_then(|values| values.last())
        .and_then(|value| value.get("startDate"))
        .filter(|value| is_truthy(value))
        .or_else(|| attributes.and_then(|value| value.get("lastUpdateDate")))
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "child_lei": child_lei,
        "child_name": child_name,
        "parent_lei": parent_lei,
        "parent_name": parent_name,
        "legal_form": entity
            .and_then(|value| value.get("legalForm"))
            .and_then(|value| value.get("id"))
            .cloned()
            .unwrap_or(Value::Null),
        "relationship_type": relationship
            .and_then(|value| value.get("relationshipType"))
            .cloned()
            .unwrap_or(Value::Null),
        "relationship_status": relationship
            .and_then(|value| value.get("relationshipStatus"))
            .cloned()
            .unwrap_or(Value::Null),
        "reporting_date": reporting_date,
    })
}

const USASPENDING_FIELDS: [(&str, &[&str]); 9] = [
    ("award_id", &["Award ID", "generated_unique_award_id"]),
    ("recipient_id", &["recipient_id", "Recipient UEI"]),
    ("recipient_name", &["Recipient Name", "recipient_name"]),
    (
        "awarding_agency_id",
        &["Awarding Agency Code", "awarding_agency_id"],
    ),
    (
        "awarding_agency_name",
        &["Awarding Agency", "awarding_agency_name"],
    ),
    ("award_type", &["Award Type", "award_type"]),
    (
        "contract_ceiling",
        &["Potential Award Amount", "potential_total_value_of_award"],
    ),
    ("obligation", &["Award Amount", "obligation"]),
    ("outlay", &["Outlayed Amount", "outlay"]),
];

/// Normalize spending-by-award results using the first truthy export/API field.
pub fn parse_usaspending_api(payload: &Value) -> Vec<Value> {
    payload
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.is_object())
        .map(|item| {
            let fields = USASPENDING_FIELDS.iter().map(|(field, aliases)| {
                let value = aliases
                    .iter()
                    .filter_map(|key| item.get(*key))
                    .find(|value| is_truthy(value))
                    .cloned()
                    .unwrap_or(Value::Null);
                ((*field).to_owned(), value)
            });
            Value::Object(fields.collect::<Map<_, _>>())
        })
        .collect()
}

/// Select FCC ownership or political-file records, preferring a truthy `records` field.
pub fn parse_fcc_records(payload: &Value) -> Vec<Value> {
    let records = payload
        .get("records")
        .filter(|value| is_truthy(value))
        .or_else(|| payload.get("results"));
    records
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.is_object())
        .cloned()
        .collect()
}

/// Parse sellers.json and preserve first-seen seller order with last-value wins.
///
/// The returned `ordered_sellers` array is an internal PyO3 transport shape. The
/// Python boundary reconstructs the public `sellers_by_id` mapping.
pub fn parse_sellers_json(raw: &str) -> Option<Value> {
    let payload: Value = serde_json::from_str(raw).ok()?;
    let sellers = payload.get("sellers")?.as_array()?;
    let mut order = Vec::new();
    let mut indexed = HashMap::<String, Value>::new();
    let mut confidential_sellers = 0;

    for seller in sellers {
        let Some(seller) = seller.as_object() else {
            continue;
        };
        let seller_id = seller_field(seller.get("seller_id"));
        if seller_id.is_empty() {
            continue;
        }
        let is_confidential = seller.get("is_confidential").is_some_and(is_truthy);
        if is_confidential {
            confidential_sellers += 1;
        }
        let id = seller_id.clone();
        let record = json!({
            "seller_id": seller_id,
            "seller_type": seller_field(seller.get("seller_type")),
            "name": seller_field(seller.get("name")),
            "domain": seller_field(seller.get("domain")),
            "is_confidential": is_confidential.to_string(),
        });
        if !indexed.contains_key(&id) {
            order.push(id.clone());
        }
        indexed.insert(id, record);
    }

    let ordered_sellers = order
        .into_iter()
        .filter_map(|seller_id| indexed.remove(&seller_id))
        .collect::<Vec<_>>();
    Some(json!({
        "seller_count": ordered_sellers.len(),
        "confidential_sellers": confidential_sellers,
        "ordered_sellers": ordered_sellers,
    }))
}

fn seller_field(value: Option<&Value>) -> String {
    value
        .filter(|value| is_truthy(value))
        .map(python_string)
        .unwrap_or_default()
        .trim()
        .to_owned()
}
fn object_field<'a>(record: &'a Value, key: &str) -> Option<&'a Value> {
    record.get(key).filter(|value| value.is_object())
}

fn first_truthy<'a>(values: &[Option<&'a Value>]) -> Option<&'a Value> {
    values
        .iter()
        .filter_map(|value| *value)
        .find(|value| is_truthy(value))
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

fn python_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Null => "None".to_owned(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::{parse_fcc_records, parse_gleif_api, parse_sellers_json, parse_usaspending_api};

    #[test]
    fn gleif_normalization_uses_entity_names_and_latest_relationship_period() {
        let records = parse_gleif_api(&json!({
            "data": [{
                "id": "CHILD-1",
                "attributes": {
                    "entity": {
                        "legalName": {"name": "Child Ltd"},
                        "legalForm": {"id": "LTD"}
                    },
                    "relationship": {
                        "startNode": {"nodeId": "CHILD-1"},
                        "endNode": {"nodeId": "PARENT-1"},
                        "relationshipType": "IS_DIRECTLY_CONSOLIDATED_BY",
                        "relationshipStatus": "ACTIVE",
                        "periods": [{"startDate": "2023-01-01"}, {"startDate": "2025-01-01"}]
                    }
                }
            }]
        }));

        assert_eq!(
            records,
            vec![json!({
                "child_lei": "CHILD-1",
                "child_name": "Child Ltd",
                "parent_lei": "PARENT-1",
                "parent_name": "PARENT-1",
                "legal_form": "LTD",
                "relationship_type": "IS_DIRECTLY_CONSOLIDATED_BY",
                "relationship_status": "ACTIVE",
                "reporting_date": "2025-01-01"
            })]
        );
    }

    #[test]
    fn usaspending_prefers_truthy_export_aliases_and_keeps_raw_types() {
        let records = parse_usaspending_api(&json!({
            "results": [{
                "Award ID": "",
                "generated_unique_award_id": "AWARD-1",
                "Recipient Name": "Foundation",
                "Potential Award Amount": 0,
                "potential_total_value_of_award": "0.00",
                "Award Amount": 12.5
            }, null]
        }));

        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["award_id"], "AWARD-1");
        assert_eq!(records[0]["recipient_name"], "Foundation");
        assert_eq!(records[0]["contract_ceiling"], "0.00");
        assert_eq!(records[0]["obligation"], 12.5);
        assert_eq!(records[0]["outlay"], Value::Null);
    }

    #[test]
    fn fcc_empty_records_fall_back_to_results_and_ignore_non_objects() {
        let records = parse_fcc_records(&json!({
            "records": [],
            "results": [{"facility_id": "100"}, null]
        }));

        assert_eq!(records, vec![json!({"facility_id": "100"})]);
    }
    #[test]
    fn sellers_json_counts_confidential_rows_and_preserves_duplicate_order() {
        let parsed = parse_sellers_json(
            r#"{"sellers":[{"seller_id":" b ","name":"First","is_confidential":true},{"seller_id":"a","name":"Alpha"},{"seller_id":"b","name":"Last","is_confidential":false},{"seller_id":"","name":"Ignored"},null]}"#,
        )
        .unwrap();

        assert_eq!(parsed["seller_count"], 2);
        assert_eq!(parsed["confidential_sellers"], 1);
        assert_eq!(
            parsed["ordered_sellers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|seller| seller["seller_id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["b", "a"]
        );
        assert_eq!(parsed["ordered_sellers"][0]["name"], "Last");
        assert_eq!(parse_sellers_json(r#"{"sellers":null}"#), None);
    }
}
