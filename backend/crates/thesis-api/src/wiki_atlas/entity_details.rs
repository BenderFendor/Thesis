//! The per-type `details` block of the Atlas entity inspector.
//!
//! Mirrors `_outlet_entity_details`, `_organization_entity_details`, `_person_entity_details`,
//! `_reporter_entity_details`, and `_funding_and_bias_block` in
//! `backend/app/services/atlas_entity.py`. Pure over the rows `thesis-db` loaded.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDateTime;
use serde_json::{json, Map, Value};
use thesis_db::{
    AtlasDocumentRecord, AtlasEntityDetailData, AtlasEvidenceClaimRecord,
    AtlasLegacyOrganizationRecord, AtlasObservationRecord, AtlasReporterDetailRecord,
    AtlasSnapshotRecord, AtlasSourceClaimRecord,
};

use super::dossier::truthy;
use super::graph::projection::legacy::{catalog_config_for, CatalogConfig};
use super::{AtlasConnectionResponse, AtlasEvidenceRefResponse};

const FUNDING_BIAS_PREDICATES: [&str; 3] = ["funding_type", "bias_rating", "factual_reporting"];
const INTERNAL_SCHEMES: [&str; 3] = ["rss_catalog_key", "legacy_organization_id", "domain"];

/// A finished details block with the kind and verification time the record also needs.
pub(super) struct EntityDetails {
    pub details: Map<String, Value>,
    pub entity_kind: Option<String>,
    pub last_verified_at: Option<NaiveDateTime>,
}

/// Python's naive `datetime.isoformat()`.
pub(super) fn py_iso(value: NaiveDateTime) -> String {
    if value.and_utc().timestamp_subsec_micros() == 0 {
        value.format("%Y-%m-%dT%H:%M:%S").to_string()
    } else {
        value.format("%Y-%m-%dT%H:%M:%S%.6f").to_string()
    }
}

fn iso(value: Option<NaiveDateTime>) -> Value {
    value.map_or(Value::Null, |value| Value::String(py_iso(value)))
}

fn text(value: &Option<String>) -> Value {
    value.as_ref().map_or(Value::Null, |text| json!(text))
}

/// `value or []`: a falsy JSON value becomes an empty list.
fn list_or_empty(value: Option<&Value>) -> Value {
    match value {
        Some(value) if truthy(value) => value.clone(),
        _ => json!([]),
    }
}

/// Python `a or b` over optional strings: an empty string falls through.
fn text_or(first: Option<&str>, second: Option<&str>) -> Option<String> {
    first
        .filter(|value| !value.is_empty())
        .or(second)
        .map(str::to_owned)
}

fn claim_value_text(claim: &AtlasEvidenceClaimRecord) -> Option<String> {
    let value = claim.object_value.as_ref()?.0.as_object()?;
    ["rating", "funding_type", "value"].iter().find_map(|key| {
        let raw = value.get(*key)?.as_str()?.trim();
        (!raw.is_empty()).then(|| raw.to_owned())
    })
}

/// The latest accepted claim per predicate; an equal `recorded_at` keeps the earlier row.
fn latest_claims(claims: &[AtlasEvidenceClaimRecord]) -> HashMap<&str, &AtlasEvidenceClaimRecord> {
    let mut latest = HashMap::<&str, &AtlasEvidenceClaimRecord>::new();
    for claim in claims {
        if !FUNDING_BIAS_PREDICATES.contains(&claim.predicate.as_str()) {
            continue;
        }
        let newer = latest
            .get(claim.predicate.as_str())
            .is_none_or(|current| claim.recorded_at > current.recorded_at);
        if newer {
            latest.insert(claim.predicate.as_str(), claim);
        }
    }
    latest
}

fn observation_ref(
    observation: &AtlasObservationRecord,
    snapshot: Option<&AtlasSnapshotRecord>,
    document: Option<&AtlasDocumentRecord>,
) -> AtlasEvidenceRefResponse {
    let locator = if truthy(&observation.locator.0) {
        observation.locator.0.clone()
    } else {
        json!({})
    };
    AtlasEvidenceRefResponse {
        id: format!("evidence-observation:{}", observation.id),
        source_type: document.map_or_else(|| "snapshot".to_owned(), |row| row.source_class.clone()),
        source_name: document.and_then(|row| row.title.clone()),
        source_url: document.map(|row| row.source_url.clone()),
        retrieved_at: snapshot.map(|row| row.retrieved_at),
        excerpt: observation.quoted_text.clone(),
        snapshot_sha256: snapshot.map(|row| row.sha256_raw.clone()),
        locator,
        entailment: Some(observation.entailment.clone()),
        evidence_class: None,
        policy_version: None,
        acceptance_decision: None,
        contradictions: Vec::new(),
    }
}

fn claim_refs(data: &AtlasEntityDetailData, claim_id: &str) -> Vec<AtlasEvidenceRefResponse> {
    let mut observation_ids = data
        .claim_evidence_links
        .iter()
        .filter(|link| link.claim_id == claim_id)
        .map(|link| link.observation_id.as_str())
        .collect::<Vec<_>>();
    observation_ids.sort_unstable();
    observation_ids.dedup();
    observation_ids
        .into_iter()
        .filter_map(|observation_id| {
            let observation = data
                .observations
                .iter()
                .find(|row| row.id == observation_id)?;
            let snapshot = data
                .snapshots
                .iter()
                .find(|row| row.id == observation.snapshot_id);
            let document = snapshot.and_then(|snapshot| {
                data.documents
                    .iter()
                    .find(|row| row.id == snapshot.document_id)
            });
            Some(observation_ref(observation, snapshot, document))
        })
        .collect()
}

fn legacy_field(value: Option<&str>) -> Value {
    json!({
        "value": value.map(str::trim).filter(|value| !value.is_empty()),
        "origin": value.map(str::trim).filter(|value| !value.is_empty()).map(|_| "legacy"),
        "asserted_by": null,
        "source": null,
        "claim_ids": [],
        "evidence_count": 0,
        "evidence": [],
    })
}

fn funding_field(
    data: &AtlasEntityDetailData,
    claim: Option<&AtlasEvidenceClaimRecord>,
    legacy: Option<&str>,
) -> Value {
    let Some((claim, value)) = claim.and_then(|claim| Some((claim, claim_value_text(claim)?)))
    else {
        return legacy_field(legacy);
    };
    let refs = claim_refs(data, &claim.id);
    let source = claim
        .object_value
        .as_ref()
        .and_then(|value| value.0.get("source"))
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "value": value,
        "origin": "claim",
        "asserted_by": claim.asserted_by,
        "source": source,
        "claim_ids": [claim.id],
        "evidence_count": refs.len(),
        "evidence": refs,
    })
}

fn funding_and_bias(
    data: &AtlasEntityDetailData,
    funding: Option<&str>,
    bias: Option<&str>,
    factual: Option<&str>,
) -> Value {
    let latest = latest_claims(&data.accepted_attribute_claims);
    json!({
        "funding_type": funding_field(data, latest.get("funding_type").copied(), funding),
        "bias_rating": funding_field(data, latest.get("bias_rating").copied(), bias),
        "factual_reporting": funding_field(data, latest.get("factual_reporting").copied(), factual),
    })
}

fn source_claim_payload(claim: &AtlasSourceClaimRecord) -> Value {
    json!({
        "id": claim.id,
        "type": claim.claim_type,
        "value": claim.claim_value.0,
        "kind": claim.claim_kind,
        "confidence": claim.confidence,
        "valid_from": iso(claim.valid_from),
        "valid_to": iso(claim.valid_to),
    })
}

struct OutletFields {
    funding_type: Option<String>,
    bias_rating: Option<String>,
    factual_reporting: Option<String>,
}

fn outlet_details(
    data: &AtlasEntityDetailData,
    source_name: &str,
    config: Option<&CatalogConfig>,
) -> (Map<String, Value>, OutletFields) {
    let metadata = data.source_metadata.as_ref();
    let from_config = |pick: fn(&CatalogConfig) -> &Option<String>| {
        config.and_then(|config| pick(config).as_deref())
    };
    let fields = OutletFields {
        funding_type: text_or(
            metadata.and_then(|row| row.funding_type.as_deref()),
            from_config(|config| &config.funding_type),
        ),
        bias_rating: text_or(
            metadata.and_then(|row| row.political_bias.as_deref()),
            from_config(|config| &config.bias_rating),
        ),
        factual_reporting: text_or(
            metadata.and_then(|row| row.factual_rating.as_deref()),
            from_config(|config| &config.factual_reporting),
        ),
    };
    let analysis_scores = data
        .source_analysis_scores
        .iter()
        .map(|row| (row.axis_name.clone(), row.score))
        .collect::<BTreeMap<_, _>>();
    let mut details = Map::new();
    details.insert("source_name".into(), json!(source_name));
    details.insert(
        "website".into(),
        config.map_or(Value::Null, |config| text(&config.website)),
    );
    details.insert(
        "source_type".into(),
        metadata.map_or(Value::Null, |row| text(&row.source_type)),
    );
    details.insert(
        "category".into(),
        config.map_or(Value::Null, |config| text(&config.category)),
    );
    details.insert("funding_type".into(), text(&fields.funding_type));
    details.insert("bias_rating".into(), text(&fields.bias_rating));
    details.insert("factual_reporting".into(), text(&fields.factual_reporting));
    details.insert(
        "credibility_score".into(),
        metadata.map_or(Value::Null, |row| json!(row.credibility_score)),
    );
    details.insert(
        "parent_company".into(),
        metadata.map_or(Value::Null, |row| text(&row.parent_company)),
    );
    details.insert(
        "geographic_focus".into(),
        metadata.map_or(json!([]), |row| json!(row.geographic_focus)),
    );
    details.insert(
        "topic_focus".into(),
        metadata.map_or(json!([]), |row| json!(row.topic_focus)),
    );
    details.insert(
        "claims".into(),
        Value::Array(
            data.source_claims
                .iter()
                .map(source_claim_payload)
                .collect(),
        ),
    );
    details.insert("analysis_scores".into(), json!(analysis_scores));
    (details, fields)
}

/// The hand-typed catalog ownership label of an outlet, with feed suffixes (` - N`) ignored.
fn catalog_ownership_label(source_name: &str) -> Option<String> {
    crate::source_catalog::configured_catalog()
        .iter()
        .find(|entry| entry.name.split(" - ").next().unwrap_or(&entry.name).trim() == source_name)
        .map(|entry| entry.ownership_label.trim().to_owned())
        .filter(|label| !label.is_empty())
}

/// Plan 05 section 4.8: when no category could be derived from the ownership chain, show the
/// catalog label marked as a catalog value rather than leaving the field empty.
fn apply_catalog_ownership_label(details: &mut Map<String, Value>, source_name: &str) {
    if details
        .get("ownership_category")
        .is_some_and(|category| !category.is_null())
    {
        return;
    }
    if let Some(label) = catalog_ownership_label(source_name) {
        details.insert(
            "ownership_category".into(),
            json!({ "category": label, "source": "catalog" }),
        );
    }
}

fn outlet(data: &AtlasEntityDetailData, ownership: Map<String, Value>) -> Option<EntityDetails> {
    let source_name = data.source_name.as_deref()?;
    let config = catalog_config_for(source_name);
    let (mut details, fields) = outlet_details(data, source_name, config.as_ref());
    details.insert(
        "funding_and_bias".into(),
        funding_and_bias(
            data,
            fields.funding_type.as_deref(),
            fields.bias_rating.as_deref(),
            fields.factual_reporting.as_deref(),
        ),
    );
    details.extend(ownership);
    apply_catalog_ownership_label(&mut details, source_name);
    details.insert(
        "revenue_mix".into(),
        super::revenue_mix::revenue_mix(&data.accepted_attribute_claims),
    );
    Some(EntityDetails {
        details,
        entity_kind: data
            .evidence_entity
            .as_ref()
            .map(|entity| entity.entity_kind.clone()),
        last_verified_at: data
            .source_claim_evidence
            .iter()
            .map(|row| row.retrieved_at)
            .max(),
    })
}

fn external_ids(data: &AtlasEntityDetailData) -> Value {
    let link_template = |scheme: &str| match scheme {
        "wikidata_qid" => Some("https://www.wikidata.org/wiki/{value}"),
        "cik" => {
            Some("https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={value}&type=10-K")
        }
        "littlesis_id" => Some("https://littlesis.org/entities/{value}"),
        "mbfc_id" => Some("https://mediabiasfactcheck.com/?s={value}"),
        _ => None,
    };
    Value::Array(
        data.external_ids
            .iter()
            .filter(|row| !INTERNAL_SCHEMES.contains(&row.scheme.as_str()))
            .map(|row| {
                json!({
                    "scheme": row.scheme,
                    "value": row.value,
                    "url": link_template(&row.scheme).map(|template| template.replace("{value}", &row.value)),
                })
            })
            .collect(),
    )
}

fn role_breakdown(connections: &[AtlasConnectionResponse]) -> Value {
    let mut counts = BTreeMap::<String, i64>::new();
    for item in connections {
        let role = item.edge.raw_relation_type.clone().unwrap_or_else(|| {
            serde_json::to_value(item.edge.relation_type)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default()
        });
        *counts.entry(role).or_default() += 1;
    }
    json!(counts)
}

fn legacy_organization_fields(org: &AtlasLegacyOrganizationRecord) -> Map<String, Value> {
    let website = text_or(org.website.as_deref(), org.official_website.as_deref());
    let mut fields = Map::new();
    fields.insert("funding_type".into(), text(&org.funding_type));
    fields.insert(
        "funding_sources".into(),
        list_or_empty(org.funding_sources.as_deref()),
    );
    fields.insert(
        "major_advertisers".into(),
        list_or_empty(org.major_advertisers.as_deref()),
    );
    fields.insert("annual_revenue".into(), text(&org.annual_revenue));
    fields.insert("website".into(), text(&website));
    fields.insert("wikipedia_url".into(), text(&org.wikipedia_url));
    fields.insert(
        "research_sources".into(),
        list_or_empty(org.research_sources.as_deref()),
    );
    fields.insert(
        "conflict_flags".into(),
        list_or_empty(org.conflict_flags.as_deref()),
    );
    fields.insert("media_bias_rating".into(), text(&org.media_bias_rating));
    fields.insert("factual_reporting".into(), text(&org.factual_reporting));
    fields
}

fn string_field(details: &Map<String, Value>, key: &str) -> Option<String> {
    details.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn organization(
    data: &AtlasEntityDetailData,
    connections: &[AtlasConnectionResponse],
    ownership: Map<String, Value>,
) -> Option<EntityDetails> {
    let entity = data.evidence_entity.as_ref()?;
    let mut details = Map::new();
    details.insert("organization_type".into(), json!(entity.record_kind));
    details.insert("legal_name".into(), json!(entity.canonical_name));
    details.insert("status".into(), json!(entity.status));
    details.insert("external_ids".into(), external_ids(data));
    details.insert("role_breakdown".into(), role_breakdown(connections));
    let legacy = data.legacy_organization.as_ref();
    if let Some(org) = legacy {
        details.extend(legacy_organization_fields(org));
    }
    let funding_and_bias = funding_and_bias(
        data,
        string_field(&details, "funding_type").as_deref(),
        string_field(&details, "media_bias_rating").as_deref(),
        string_field(&details, "factual_reporting").as_deref(),
    );
    details.insert("funding_and_bias".into(), funding_and_bias);
    details.extend(ownership);
    Some(EntityDetails {
        details,
        entity_kind: Some(entity.entity_kind.clone()),
        last_verified_at: legacy
            .and_then(|org| org.last_researched_at)
            .or(Some(entity.updated_at)),
    })
}

fn person(
    data: &AtlasEntityDetailData,
    connections: &[AtlasConnectionResponse],
    ownership: Map<String, Value>,
) -> Option<EntityDetails> {
    let entity = data.evidence_entity.as_ref()?;
    let mut details = Map::new();
    details.insert("canonical_name".into(), json!(entity.canonical_name));
    details.insert("status".into(), json!(entity.status));
    details.insert("external_ids".into(), external_ids(data));
    details.insert("role_breakdown".into(), role_breakdown(connections));
    details.extend(ownership);
    Some(EntityDetails {
        details,
        entity_kind: Some(entity.entity_kind.clone()),
        last_verified_at: Some(entity.updated_at),
    })
}

fn reporter_fields(reporter: &AtlasReporterDetailRecord) -> Map<String, Value> {
    let person_level_evidence = [
        &reporter.author_page_url,
        &reporter.canonical_author_url,
        &reporter.wikipedia_url,
        &reporter.wikidata_url,
    ]
    .into_iter()
    .flatten()
    .filter(|url| !url.is_empty())
    .collect::<Vec<_>>();
    let canonical = text_or(reporter.canonical_name.as_deref(), Some(&reporter.name));
    let topics = reporter
        .topics
        .as_ref()
        .filter(|topics| !topics.is_empty())
        .map_or(json!([]), |topics| json!(topics));
    let mut fields = Map::new();
    fields.insert("canonical_name".into(), text(&canonical));
    fields.insert("match_status".into(), text(&reporter.match_status));
    fields.insert("person_level_evidence".into(), json!(person_level_evidence));
    fields.insert(
        "career_history".into(),
        list_or_empty(reporter.career_history.as_deref()),
    );
    fields.insert(
        "institutional_affiliations".into(),
        list_or_empty(reporter.institutional_affiliations.as_deref()),
    );
    fields.insert("topics".into(), topics);
    fields.insert(
        "education".into(),
        list_or_empty(reporter.education.as_deref()),
    );
    fields.insert(
        "article_count".into(),
        json!(reporter.article_count.unwrap_or(0)),
    );
    fields.insert(
        "political_leaning".into(),
        text(&reporter.political_leaning),
    );
    fields.insert(
        "leaning_confidence".into(),
        text(&reporter.leaning_confidence),
    );
    fields.insert(
        "research_sources".into(),
        list_or_empty(reporter.research_sources.as_deref()),
    );
    fields.insert(
        "match_explanation".into(),
        text(&reporter.match_explanation),
    );
    fields
}

fn reporter(data: &AtlasEntityDetailData) -> Option<EntityDetails> {
    let reporter = data.reporter.as_ref()?;
    Some(EntityDetails {
        details: reporter_fields(reporter),
        entity_kind: Some("reporter".to_owned()),
        last_verified_at: reporter.last_researched_at,
    })
}

/// Build the details block for `entity_id`, or `None` when its backing record is unknown.
///
/// An id with no recognised prefix has empty details, as in FastAPI.
pub(super) fn entity_details(
    entity_id: &str,
    data: Option<&AtlasEntityDetailData>,
    connections: &[AtlasConnectionResponse],
    ownership: Map<String, Value>,
) -> Option<EntityDetails> {
    if entity_id.starts_with("outlet:") {
        outlet(data?, ownership)
    } else if entity_id.starts_with("organization:") {
        organization(data?, connections, ownership)
    } else if entity_id.starts_with("person:") {
        person(data?, connections, ownership)
    } else if entity_id.starts_with("reporter:") {
        reporter(data?)
    } else {
        Some(EntityDetails {
            details: Map::new(),
            entity_kind: None,
            last_verified_at: None,
        })
    }
}
