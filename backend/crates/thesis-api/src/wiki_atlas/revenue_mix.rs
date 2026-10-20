//! Revenue mix for an outlet (plan 05 section 4.4): the accepted `revenue_share` claims of its
//! latest period, as streams with exact shares of a known total and an explicit unknown share.
//! Nothing here estimates: a stream is shown only when an accepted claim carries its amount.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use thesis_db::AtlasEvidenceClaimRecord;

const PREDICATE: &str = "revenue_share";

/// One accepted stream claim.
struct Stream<'a> {
    claim: &'a AtlasEvidenceClaimRecord,
    name: &'a str,
    amount: i64,
    total: i64,
}

fn stream(claim: &AtlasEvidenceClaimRecord) -> Option<Stream<'_>> {
    let value = claim.object_value.as_ref()?.0.as_object()?;
    Some(Stream {
        claim,
        name: value.get("stream")?.as_str()?,
        amount: value.get("amount")?.as_i64()?,
        total: value
            .get("total_revenue")?
            .as_i64()
            .filter(|total| *total > 0)?,
    })
}

fn period(claim: &AtlasEvidenceClaimRecord) -> Option<&str> {
    claim.qualifiers.0.get("period")?.as_str()
}

fn percent(part: i64, whole: i64) -> f64 {
    let whole = i128::from(whole);
    let exact = (i128::from(part) * 10_000 + whole / 2) / whole;
    f64::from(i32::try_from(exact).unwrap_or(i32::MAX)) / 100.0
}

/// The mix for the latest period that has accepted claims, or `Null` when there are none.
pub(super) fn revenue_mix(claims: &[AtlasEvidenceClaimRecord]) -> Value {
    let mut periods = BTreeMap::<&str, Vec<Stream<'_>>>::new();
    for claim in claims.iter().filter(|claim| claim.predicate == PREDICATE) {
        if let (Some(period), Some(stream)) = (period(claim), stream(claim)) {
            periods.entry(period).or_default().push(stream);
        }
    }
    let Some((period, streams)) = periods.into_iter().next_back() else {
        return Value::Null;
    };
    let total = streams[0].total;
    let known: i64 = streams.iter().map(|stream| stream.amount).sum();
    let currency = streams[0]
        .claim
        .qualifiers
        .0
        .get("currency")
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "period": period,
        "currency": currency,
        "total_revenue": total,
        "streams": streams.iter().map(|stream| json!({
            "stream": stream.name,
            "amount": stream.amount,
            "share_pct": percent(stream.amount, total),
            "tier": "verified",
            "claim_id": stream.claim.id,
            "evidence_class": stream.claim.evidence_class,
        })).collect::<Vec<_>>(),
        "unknown_share_pct": percent((total - known).max(0), total),
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use serde_json::json;
    use sqlx::types::Json;
    use thesis_db::AtlasEvidenceClaimRecord;

    use super::{percent, revenue_mix};

    fn claim(
        id: &str,
        predicate: &str,
        period: &str,
        stream: &str,
        amount: i64,
    ) -> AtlasEvidenceClaimRecord {
        AtlasEvidenceClaimRecord {
            id: id.to_owned(),
            subject_entity_id: "ent".to_owned(),
            predicate: predicate.to_owned(),
            object_entity_id: None,
            object_value: Some(Json(
                json!({ "stream": stream, "amount": amount, "total_revenue": 1000 }),
            )),
            qualifiers: Json(json!({ "period": period, "currency": "USD" })),
            valid_from: None,
            valid_to: None,
            recorded_at: NaiveDate::from_ymd_opt(2026, 1, 1)
                .expect("date")
                .and_hms_opt(0, 0, 0)
                .expect("time"),
            retracted_at: None,
            asserted_by: "test".to_owned(),
            evidence_class: "government_record".to_owned(),
            status: "accepted".to_owned(),
            method_version: "1".to_owned(),
        }
    }

    #[test]
    fn the_latest_period_is_shown_with_exact_shares_and_no_unknown_when_streams_add_up() {
        let claims = [
            claim("a", "revenue_share", "FY2022", "advertising", 1000),
            claim(
                "b",
                "revenue_share",
                "FY2023",
                "contributions_and_grants",
                333,
            ),
            claim(
                "c",
                "revenue_share",
                "FY2023",
                "program_service_revenue",
                667,
            ),
            claim("d", "funding_type", "FY2023", "x", 1),
        ];
        let mix = revenue_mix(&claims);
        assert_eq!(mix["period"], "FY2023");
        assert_eq!(mix["streams"].as_array().expect("streams").len(), 2);
        assert_eq!(mix["streams"][0]["share_pct"], 33.3);
        assert_eq!(mix["streams"][1]["share_pct"], 66.7);
        assert_eq!(percent(197_005_395, 302_474_004), 65.13);
        assert_eq!(percent(98_568_123, 302_474_004), 32.59);
        assert_eq!(mix["unknown_share_pct"], 0.0);
        assert_eq!(mix["streams"][0]["tier"], "verified");
    }

    #[test]
    fn missing_streams_appear_as_an_explicit_unknown_share_and_no_claims_give_null() {
        let mix = revenue_mix(&[claim("a", "revenue_share", "FY2023", "advertising", 250)]);
        assert_eq!(mix["unknown_share_pct"], 75.0);
        assert!(revenue_mix(&[]).is_null());
        assert!(revenue_mix(&[claim("a", "bias_rating", "FY2023", "x", 1)]).is_null());
    }
}
