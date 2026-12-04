//! USAspending federal awards for outlets with an exact UEI.

use chrono::Utc;
use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, SpineDocument, SpineStatement, StatementObject};

use crate::jobs::JobError;

use super::http_cache::{request_cached, FundingCacheRequest};
use super::{
    adapter_error, materialize, parse_amount, retryable, string_field, Tally, ASSERTED_BY,
    EXTRACTOR, MAX_RESPONSE_BYTES, METHOD_VERSION,
};

const MAX_UEIS: i64 = 12;
const USA_SPENDING_SOURCE: &str = "usaspending";
const USA_SPENDING_API: &str = "https://api.usaspending.gov/api/v2/search/spending_by_award/";

#[derive(Clone, Debug, PartialEq)]
struct Award {
    award_id: String,
    recipient_name: String,
    recipient_uei: String,
    agency_id: String,
    agency_name: String,
    amount: String,
    start_date: Option<String>,
    end_date: Option<String>,
    description: Option<String>,
}

struct AwardRecord<'a> {
    subject_id: &'a str,
    uei: &'a str,
    source_url: &'a str,
    document_id: &'a str,
    response_body: &'a [u8],
    award: &'a Award,
}

pub(super) fn normalize_uei(raw: &str) -> Option<String> {
    let uei = raw.trim().to_ascii_uppercase();
    (uei.len() == 12 && uei.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(uei)
}

fn parse_usa_awards(payload: &Value, expected_uei: &str) -> Vec<Award> {
    let Some(expected_uei) = normalize_uei(expected_uei) else {
        return Vec::new();
    };
    let Some(rows) = payload["results"].as_array() else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let recipient_uei = normalize_uei(&string_field(row, &["Recipient UEI"])?)?;
            if recipient_uei != expected_uei {
                return None;
            }
            let agency = &row["Awarding Agency"];
            let agency_id = string_field(agency, &["id"])
                .or_else(|| string_field(row, &["Awarding Agency Code"]))?;
            let agency_name = string_field(agency, &["name"])
                .or_else(|| string_field(row, &["Awarding Agency Name"]))?;
            Some(Award {
                award_id: string_field(row, &["Award ID"])?,
                recipient_name: string_field(row, &["Recipient Name"]).unwrap_or_default(),
                recipient_uei,
                agency_id,
                agency_name,
                amount: parse_amount(&row["Award Amount"])?,
                start_date: string_field(row, &["Start Date", "Period of Performance Start Date"]),
                end_date: string_field(
                    row,
                    &["End Date", "Period of Performance Current End Date"],
                ),
                description: string_field(row, &["Description"]),
            })
        })
        .collect()
}

fn usa_spending_query(uei: &str) -> Value {
    json!({
        "filters": {
            "recipient_search_text": [uei],
            "time_period": [{"start_date": "2007-10-01", "end_date": Utc::now().format("%Y-%m-%d").to_string()}],
            "award_type_codes": ["A", "B", "C", "D"]
        },
        "fields": ["Award ID", "Recipient Name", "Recipient UEI", "Award Amount", "Start Date", "End Date", "Awarding Agency", "Description"],
        "page": 1,
        "limit": 100,
        "sort": "Award Amount",
        "order": "desc",
        "subawards": false
    })
}

fn usaspending_document_id(response_body: &[u8]) -> String {
    format!(
        "doc_usaspending_{}",
        &thesis_db::sha256_hex(response_body)[..32]
    )
}

async fn record_award(
    database: &Database,
    record: AwardRecord<'_>,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let AwardRecord {
        subject_id,
        uei,
        source_url,
        document_id,
        response_body,
        award,
    } = record;
    let funder_id = database
        .resolve_external_entity(
            "usaspending_agency_id",
            &award.agency_id,
            "organization",
            &award.agency_name,
        )
        .await
        .map_err(retryable)?;
    let qualifiers = json!({
        "amount": award.amount,
        "currency": "USD",
        "period_start": award.start_date,
        "period_end": award.end_date,
        "purpose": award.description,
        "award_id": award.award_id,
        "recipient_uei": uei,
    });
    let recorded = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: document_id.to_owned(),
                source_url: source_url.to_owned(),
                document_type: "usaspending_award_response".to_owned(),
                source_class: "government_record".to_owned(),
                title: Some(format!(
                    "USAspending award response for recipient UEI {uei}"
                )),
            },
            raw_snapshot: response_body.to_vec(),
            retriever: "funding_ingest.usaspending".to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/json".to_owned()),
            locator: json!({"award_id": award.award_id, "recipient_uei": uei}),
            structured_value: json!({
                "award_id": award.award_id,
                "recipient_name": award.recipient_name,
                "recipient_uei": award.recipient_uei,
                "agency_id": award.agency_id,
                "agency_name": award.agency_name,
                "amount": award.amount,
                "currency": "USD",
                "start_date": award.start_date,
                "end_date": award.end_date,
                "description": award.description,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: Some(ASSERTED_BY.to_owned()),
            subject_entity_id: subject_id.to_owned(),
            predicate: "funded_by".to_owned(),
            object: StatementObject::Entity(funder_id),
            qualifiers,
            asserted_by: ASSERTED_BY.to_owned(),
            evidence_class: "government_record".to_owned(),
            method_version: METHOD_VERSION.to_owned(),
        })
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    if materialize(database, &recorded.claim_id).await? {
        tally.accepted += 1;
    } else {
        tally.candidates += 1;
    }
    Ok(())
}

pub(super) async fn run_usaspending(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let targets = database
        .identifiers_to_check(USA_SPENDING_SOURCE, "uei", 30, MAX_UEIS)
        .await
        .map_err(retryable)?;
    for (subject_id, uei) in targets {
        let Some(uei) = normalize_uei(&uei) else {
            database
                .mark_checked(USA_SPENDING_SOURCE, &uei, "invalid_identifier", None)
                .await
                .map_err(retryable)?;
            continue;
        };
        let query = usa_spending_query(&uei);
        let request_url = USA_SPENDING_API.to_owned();
        let key = uei.clone();
        let response = request_cached(
            database,
            http.post(USA_SPENDING_API).json(&query),
            FundingCacheRequest {
                source: USA_SPENDING_SOURCE,
                cache_key: &key,
                request_url: &request_url,
                license: "us_government_public_data",
                max_bytes: MAX_RESPONSE_BYTES,
            },
        )
        .await?;
        tally.stale_cache += u64::from(response.stale);
        let payload: Value = serde_json::from_slice(&response.body).map_err(|error| {
            adapter_error(format!("USAspending returned invalid JSON: {error}"), true)
        })?;
        let document_id = usaspending_document_id(&response.body);
        let awards = parse_usa_awards(&payload, &uei);
        for award in &awards {
            record_award(
                database,
                AwardRecord {
                    subject_id: &subject_id,
                    uei: &uei,
                    source_url: USA_SPENDING_API,
                    document_id: &document_id,
                    response_body: &response.body,
                    award,
                },
                tally,
            )
            .await?;
        }
        database
            .mark_checked(
                USA_SPENDING_SOURCE,
                &uei,
                if awards.is_empty() {
                    "no_exact_uei_awards"
                } else {
                    "awards"
                },
                Some(&awards.len().to_string()),
            )
            .await
            .map_err(retryable)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{normalize_uei, parse_usa_awards, usaspending_document_id};

    #[test]
    fn usaspending_accepts_only_exact_recipient_uei_and_requires_stable_agency_id() {
        let payload = json!({"results":[
            {"Award ID":"A-1","Recipient Name":"Example News","Recipient UEI":"abc123def456","Award Amount":125.5,"Awarding Agency":{"id":"7500","name":"Department of Example"},"Description":"Printing services"},
            {"Award ID":"A-2","Recipient Name":"Name collision","Recipient UEI":"000000000000","Award Amount":500,"Awarding Agency":{"id":"7500","name":"Department of Example"}},
            {"Award ID":"A-3","Recipient Name":"Missing identifier","Recipient UEI":"ABC123DEF456","Award Amount":500},
            {"Award ID":"A-4","Recipient Name":"Exact UEI with formatted numeric amount","Recipient UEI":"ABC123DEF456","Award Amount":"12,500.50","Awarding Agency":{"id":"7500","name":"Department of Example"}},
            {"Award ID":"A-5","Recipient Name":"Negative award amount","Recipient UEI":"ABC123DEF456","Award Amount":-20,"Awarding Agency":{"id":"7500","name":"Department of Example"}}
        ]});
        let awards = parse_usa_awards(&payload, "abc123def456");
        assert_eq!(awards.len(), 2);
        assert_eq!(awards[0].award_id, "A-1");
        assert_eq!(awards[0].agency_id, "7500");
        assert_eq!(awards[0].amount, "125.5");
        assert_eq!(awards[1].award_id, "A-4");
        assert_eq!(awards[1].amount, "12500.5");
        assert_eq!(
            normalize_uei("ABC123DEF456").as_deref(),
            Some("ABC123DEF456")
        );
        assert!(normalize_uei("prefix ABC123DEF456").is_none());
        assert!(normalize_uei("name match only").is_none());
    }

    #[test]
    fn usaspending_preserves_decimal_tokens_beyond_binary_float_precision() {
        let payload: serde_json::Value = serde_json::from_slice(
            br#"{"results":[{"Award ID":"A-precision","Recipient Name":"Example News","Recipient UEI":"ABC123DEF456","Award Amount":9007199254740993.01,"Awarding Agency":{"id":"7500","name":"Department of Example"}}]}"#,
        )
        .expect("USAspending JSON");
        let awards = parse_usa_awards(&payload, "ABC123DEF456");
        assert_eq!(awards.len(), 1);
        assert_eq!(awards[0].amount, "9007199254740993.01");
    }

    #[test]
    fn usaspending_document_identity_tracks_the_cached_response_snapshot() {
        let response = br#"{"results":[{"Award ID":"A-1"}]}"#;
        let changed_response = br#"{"results":[{"Award ID":"A-2"}]}"#;
        assert_eq!(
            usaspending_document_id(response),
            usaspending_document_id(response)
        );
        assert_ne!(
            usaspending_document_id(response),
            usaspending_document_id(changed_response)
        );
    }
}
