//! Dossier sections for the Atlas entity inspector.
//!
//! Mirrors `_build_dossier_sections` in `backend/app/services/atlas_entity.py`: graph facts
//! become direct answers, and missing rows are reported as unknown rather than negative.

use serde::Serialize;
use serde_json::{Map, Value};
use utoipa::openapi::schema::{ObjectBuilder, Type};
use utoipa::openapi::{RefOr, Schema};
use utoipa::ToSchema;

use super::{AtlasConnectionResponse, AtlasEvidenceRefResponse, AtlasLifecycleState};

const KNOWN: &str = "known";
const NOT_RESEARCHED: &str = "not_researched";
const CHAIN_INCOMPLETE: &str = "chain_incomplete";

/// Every non-`known` state with the plain-language answer it carries.
const UNKNOWN_ANSWERS: [(&str, &str); 4] = [
    ("unknown", "Unknown."),
    (NOT_RESEARCHED, "Not researched."),
    ("source_unavailable", "Source unavailable."),
    (CHAIN_INCOMPLETE, "The legal chain is incomplete."),
];

fn state_schema() -> RefOr<Schema> {
    let states = std::iter::once(KNOWN).chain(UNKNOWN_ANSWERS.iter().map(|(state, _)| *state));
    ObjectBuilder::new()
        .schema_type(Type::String)
        .enum_values(Some(states))
        .into()
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DossierKey {
    Summary,
    IdentityPublicRecords,
    OwnershipControl,
    NewsroomPeople,
    FundingGovernmentAwards,
    AdvertisingSponsorship,
    PublishingDistribution,
    EvidenceConflictsFreshnessGaps,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = AtlasDossierStatement)]
pub(crate) struct DossierStatement {
    label: String,
    answer: String,
    #[schema(schema_with = state_schema)]
    state: &'static str,
    #[schema(required = false)]
    predicate: Option<String>,
    #[schema(required = false)]
    lifecycle_state: Option<AtlasLifecycleState>,
    #[schema(required = false)]
    evidence: Vec<AtlasEvidenceRefResponse>,
    #[schema(required = false)]
    #[schema(schema_with = super::free_form_object_schema)]
    qualifiers: Value,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = AtlasDossierSection)]
pub(crate) struct DossierSection {
    key: DossierKey,
    title: &'static str,
    #[schema(required = false)]
    statements: Vec<DossierStatement>,
}

const OWNER_PREDICATES: [&str; 5] = [
    "directly_owns",
    "owns_equity_in",
    "controls",
    "brand_of",
    "operated_by",
];

fn known(label: &str, answer: String) -> DossierStatement {
    DossierStatement {
        label: label.to_owned(),
        answer,
        state: KNOWN,
        predicate: None,
        lifecycle_state: None,
        evidence: Vec::new(),
        qualifiers: Value::Object(Map::new()),
    }
}

fn unknown(label: &str, state: &'static str) -> DossierStatement {
    let answer = UNKNOWN_ANSWERS
        .iter()
        .find_map(|(name, answer)| (*name == state).then_some(*answer))
        .unwrap_or_default();
    DossierStatement {
        answer: answer.to_owned(),
        state,
        ..known(label, String::new())
    }
}

fn from_connection(
    label: String,
    item: &AtlasConnectionResponse,
    with_qualifiers: bool,
) -> DossierStatement {
    let edge = &item.edge;
    DossierStatement {
        predicate: Some(edge.predicate.clone()),
        lifecycle_state: Some(edge.lifecycle_state),
        evidence: edge.evidence_preview.clone(),
        qualifiers: if with_qualifiers {
            edge.qualifiers.clone()
        } else {
            Value::Object(Map::new())
        },
        ..known(&label, item.entity.label.clone())
    }
}

/// Python truthiness for the JSON values the detail block can hold.
pub(super) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

fn first_truthy<'a>(details: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|key| details.get(*key))
        .find(|value| truthy(value))
}

fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn ownership_answer(
    connections: &[AtlasConnectionResponse],
    entity_id: &str,
    details: &Map<String, Value>,
) -> DossierStatement {
    let owner = connections.iter().find(|item| {
        item.edge.target_id == entity_id
            && item.edge.accepted_fact
            && matches!(item.edge.lifecycle_state, AtlasLifecycleState::Current)
            && OWNER_PREDICATES.contains(&item.edge.predicate.as_str())
    });
    match owner {
        Some(item) => from_connection("Current owner or operator".to_owned(), item, true),
        None => {
            let state = if details.get("parent_company").is_some_and(truthy) {
                CHAIN_INCOMPLETE
            } else {
                NOT_RESEARCHED
            };
            unknown("Current owner or operator", state)
        }
    }
}

fn identity_statement(details: &Map<String, Value>) -> DossierStatement {
    match first_truthy(details, &["legal_name", "canonical_name", "source_name"]) {
        Some(name) => known("Legal or canonical name", display(name)),
        None => unknown("Legal or canonical name", NOT_RESEARCHED),
    }
}

fn relationship_statements(
    items: &[&AtlasConnectionResponse],
    fallback: &str,
    with_qualifiers: bool,
) -> Vec<DossierStatement> {
    items
        .iter()
        .map(|item| {
            let label = if item.edge.predicate.is_empty() {
                fallback.to_owned()
            } else {
                item.edge.predicate.clone()
            };
            from_connection(label, item, with_qualifiers)
        })
        .collect()
}

fn relationship_section(
    key: DossierKey,
    title: &'static str,
    items: &[&AtlasConnectionResponse],
    fallback: &str,
    unknown_label: &str,
) -> DossierSection {
    let mut statements = relationship_statements(items, fallback, false);
    if statements.is_empty() {
        statements.push(unknown(unknown_label, NOT_RESEARCHED));
    }
    DossierSection {
        key,
        title,
        statements,
    }
}

fn evidence_coverage(
    ownership: &DossierStatement,
    connections: &[AtlasConnectionResponse],
) -> DossierStatement {
    if ownership.state == CHAIN_INCOMPLETE {
        return unknown("Known gaps", CHAIN_INCOMPLETE);
    }
    let cited: i64 = connections
        .iter()
        .map(|item| item.edge.evidence_count)
        .sum();
    let mut statement = known("Evidence coverage", format!("{cited} cited observations."));
    if connections.is_empty() {
        statement.state = NOT_RESEARCHED;
    }
    statement
}

fn pending_label(state: AtlasLifecycleState) -> Option<&'static str> {
    match state {
        AtlasLifecycleState::Proposed => Some("Proposed relationship"),
        AtlasLifecycleState::Pending => Some("Pending relationship"),
        AtlasLifecycleState::Disputed => Some("Disputed relationship"),
        _ => None,
    }
}

fn pending_statements(connections: &[AtlasConnectionResponse]) -> Vec<DossierStatement> {
    connections
        .iter()
        .filter_map(|item| {
            let label = pending_label(item.edge.lifecycle_state)?;
            Some(from_connection(label.to_owned(), item, true))
        })
        .collect()
}

fn in_group<'a>(
    connections: &'a [AtlasConnectionResponse],
    group: &str,
) -> Vec<&'a AtlasConnectionResponse> {
    connections
        .iter()
        .filter(|item| item.edge.display_group == group)
        .collect()
}

fn funding_statements(
    funding: &[&AtlasConnectionResponse],
    funding_type: Option<&Value>,
) -> Vec<DossierStatement> {
    let statements = relationship_statements(funding, "Funding relationship", true);
    match funding_type {
        Some(value) if statements.is_empty() && truthy(value) => {
            vec![known("Funding model", display(value))]
        }
        _ => statements,
    }
}

pub(crate) fn build_dossier_sections(
    entity_id: &str,
    details: &Map<String, Value>,
    connections: &[AtlasConnectionResponse],
) -> Vec<DossierSection> {
    let ownership = ownership_answer(connections, entity_id, details);
    let funding = in_group(connections, "funding_government_awards");
    let mut funding_rows = funding_statements(&funding, details.get("funding_type"));
    if funding_rows.is_empty() {
        funding_rows.push(unknown("Funding model", NOT_RESEARCHED));
    }
    let newsroom = match first_truthy(details, &["institutional_affiliations", "career_history"]) {
        Some(value) => known("Newsroom affiliations", display(value)),
        None => unknown("Newsroom affiliations", NOT_RESEARCHED),
    };
    let mut ownership_rows = vec![ownership.clone()];
    ownership_rows.extend(pending_statements(connections));
    let coverage = evidence_coverage(&ownership, connections);

    vec![
        DossierSection {
            key: DossierKey::Summary,
            title: "Summary",
            statements: vec![ownership],
        },
        DossierSection {
            key: DossierKey::IdentityPublicRecords,
            title: "Identity and public records",
            statements: vec![identity_statement(details)],
        },
        DossierSection {
            key: DossierKey::OwnershipControl,
            title: "Ownership and control",
            statements: ownership_rows,
        },
        DossierSection {
            key: DossierKey::NewsroomPeople,
            title: "Newsroom and people",
            statements: vec![newsroom],
        },
        DossierSection {
            key: DossierKey::FundingGovernmentAwards,
            title: "Funding and government awards",
            statements: funding_rows,
        },
        relationship_section(
            DossierKey::AdvertisingSponsorship,
            "Advertising and sponsorship",
            &in_group(connections, "advertising_sponsorship"),
            "Advertising relationship",
            "Advertising and sponsorship",
        ),
        relationship_section(
            DossierKey::PublishingDistribution,
            "Publishing and distribution",
            &in_group(connections, "publishing_distribution"),
            "Publishing relationship",
            "Publishing and distribution",
        ),
        DossierSection {
            key: DossierKey::EvidenceConflictsFreshnessGaps,
            title: "Evidence, conflicts, freshness, and known gaps",
            statements: vec![coverage],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn details(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn empty_graph_reports_not_researched_everywhere() {
        let sections = build_dossier_sections("outlet:a", &Map::new(), &[]);
        assert_eq!(sections.len(), 8);
        let value = serde_json::to_value(&sections).expect("serialize");
        assert_eq!(value[0]["key"], "summary");
        assert_eq!(value[0]["statements"][0]["answer"], "Not researched.");
        assert_eq!(value[0]["statements"][0]["qualifiers"], json!({}));
        assert_eq!(value[1]["statements"][0]["state"], "not_researched");
        assert_eq!(value[4]["statements"][0]["label"], "Funding model");
        assert_eq!(value[7]["statements"][0]["label"], "Evidence coverage");
        assert_eq!(value[7]["statements"][0]["answer"], "0 cited observations.");
        assert_eq!(value[7]["statements"][0]["state"], "not_researched");
    }

    #[test]
    fn parent_company_without_owner_edge_marks_chain_incomplete() {
        let info = details(json!({"parent_company": "Acme"}));
        let sections = build_dossier_sections("outlet:a", &info, &[]);
        let value = serde_json::to_value(&sections).expect("serialize");
        assert_eq!(value[0]["statements"][0]["state"], "chain_incomplete");
        assert_eq!(value[7]["statements"][0]["label"], "Known gaps");
    }

    #[test]
    fn identity_prefers_legal_then_canonical_then_source_name() {
        let info =
            details(json!({"legal_name": "", "canonical_name": "Canon", "source_name": "S"}));
        assert_eq!(identity_statement(&info).answer, "Canon");
        assert_eq!(identity_statement(&Map::new()).state, NOT_RESEARCHED);
    }

    #[test]
    fn funding_type_is_used_only_without_funding_edges() {
        let info = details(json!({"funding_type": "public"}));
        let sections = build_dossier_sections("outlet:a", &info, &[]);
        let value = serde_json::to_value(&sections).expect("serialize");
        assert_eq!(value[4]["statements"][0]["label"], "Funding model");
        assert_eq!(value[4]["statements"][0]["answer"], "public");
        assert_eq!(value[4]["statements"][0]["state"], "known");
    }

    #[test]
    fn newsroom_falls_back_to_career_history() {
        let info = details(json!({"institutional_affiliations": [], "career_history": "AP"}));
        let sections = build_dossier_sections("reporter:1", &info, &[]);
        let value = serde_json::to_value(&sections).expect("serialize");
        assert_eq!(value[3]["statements"][0]["answer"], "AP");
    }
}
