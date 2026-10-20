//! Ownership chain, downward control rollup, and outlet siblings for one Atlas entity.
//!
//! Mirrors `_ownership_context` in `backend/app/services/atlas_entity.py` and the root-walk
//! helpers in `atlas_evidence_projection.py`: cycle-guarded, depth-capped, accepted facts only.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use thesis_evidence::category::{ownership_category, ultimate_owner, OwnerLink};

use super::{
    AtlasConfidenceTier, AtlasEdgeResponse, AtlasEntityType, AtlasNodeResponse, AtlasRelationType,
};

/// Entity id (without its `type:` prefix) -> Wikidata classes.
pub(super) type EntityClasses = HashMap<String, Vec<String>>;

const INTEREST_PREDICATES: [&str; 2] = ["directly_owns", "owns_equity_in"];
const CONTROL_PREDICATES: [&str; 3] = ["directly_owns", "owns_equity_in", "controls"];
const MAX_CHAIN_DEPTH: usize = 12;
const MAX_CONTROL_DEPTH: usize = 6;

fn raw_in(edge: &AtlasEdgeResponse, predicates: &[&str]) -> bool {
    edge.raw_relation_type
        .as_deref()
        .is_some_and(|raw| predicates.contains(&raw))
}

/// Owned node id -> the interest edge to its owner; the higher percentage wins. `usable` decides
/// which edges count: accepted facts for the chain, accepted or cited for the category.
fn interest_index(
    edges: &[AtlasEdgeResponse],
    usable: fn(&AtlasEdgeResponse) -> bool,
) -> HashMap<&str, &AtlasEdgeResponse> {
    let mut index = HashMap::<&str, &AtlasEdgeResponse>::new();
    for edge in edges {
        if !usable(edge) || !raw_in(edge, &INTEREST_PREDICATES) {
            continue;
        }
        let replace = index.get(edge.target_id.as_str()).is_none_or(|existing| {
            edge.ownership_percentage.unwrap_or(0.0) > existing.ownership_percentage.unwrap_or(0.0)
        });
        if replace {
            index.insert(edge.target_id.as_str(), edge);
        }
    }
    index
}

fn walk_ownership_chain<'a>(
    start: &str,
    edge_by_owned: &HashMap<&str, &'a AtlasEdgeResponse>,
) -> Vec<&'a AtlasEdgeResponse> {
    let mut chain = Vec::new();
    let mut current = start;
    let mut seen = HashSet::from([start]);
    while chain.len() < MAX_CHAIN_DEPTH {
        let Some(edge) = edge_by_owned.get(current).copied() else {
            break;
        };
        if seen.contains(edge.source_id.as_str()) {
            break;
        }
        chain.push(edge);
        current = edge.source_id.as_str();
        seen.insert(current);
    }
    chain
}

fn accepted_or_cited(edge: &AtlasEdgeResponse) -> bool {
    edge.accepted_fact || matches!(edge.confidence_tier, Some(AtlasConfidenceTier::Strong))
}

/// The category of the ultimate owner reached through accepted and cited ownership links
/// (plan 05 section 4.8), with the tier that decided it: `verified` when every link is an accepted
/// fact, `cited` when a cited link was needed. `Null` when no owner is known or the ultimate
/// owner's kind is unknown: a category is never inferred from a partial chain.
fn derived_category(
    entity_id: &str,
    nodes: &HashMap<&str, &AtlasNodeResponse>,
    edges: &[AtlasEdgeResponse],
    classes: &EntityClasses,
) -> Value {
    let links: Vec<OwnerLink<'_>> = edges
        .iter()
        .filter(|edge| accepted_or_cited(edge) && raw_in(edge, &INTEREST_PREDICATES))
        .map(|edge| OwnerLink {
            owned: edge.target_id.as_str(),
            owner: edge.source_id.as_str(),
            percentage: edge.ownership_percentage,
            accepted: edge.accepted_fact,
        })
        .collect();
    let Some(top) = ultimate_owner(entity_id, &links, MAX_CHAIN_DEPTH) else {
        return Value::Null;
    };
    let Some(root) = nodes.get(top.owner) else {
        return Value::Null;
    };
    let entity = root
        .id
        .split_once(':')
        .map_or(root.id.as_str(), |(_, entity)| entity);
    let root_classes = classes.get(entity).map_or(&[][..], Vec::as_slice);
    let is_person = matches!(root.entity_type, AtlasEntityType::Person);
    let Some(category) = ownership_category(is_person, root_classes) else {
        return Value::Null;
    };
    let tier = if top.all_accepted {
        "verified"
    } else {
        "cited"
    };
    json!({
        "category": category,
        "source": "derived",
        "tier": tier,
        "owner_entity_id": root.id,
        "owner_label": root.label,
    })
}

fn controls_index(edges: &[AtlasEdgeResponse]) -> HashMap<&str, Vec<&AtlasEdgeResponse>> {
    let mut index = HashMap::<&str, Vec<&AtlasEdgeResponse>>::new();
    for edge in edges {
        if edge.accepted_fact && raw_in(edge, &CONTROL_PREDICATES) {
            index.entry(edge.source_id.as_str()).or_default().push(edge);
        }
    }
    index
}

fn walk_controls_downward<'a>(
    start: &str,
    index: &HashMap<&str, Vec<&'a AtlasEdgeResponse>>,
) -> Vec<&'a AtlasEdgeResponse> {
    let mut visited = HashSet::from([start]);
    let mut frontier = vec![start];
    let mut collected = Vec::new();
    for _ in 0..MAX_CONTROL_DEPTH {
        if frontier.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for node_id in frontier {
            for edge in index.get(node_id).into_iter().flatten() {
                if visited.insert(edge.target_id.as_str()) {
                    collected.push(*edge);
                    next.push(edge.target_id.as_str());
                }
            }
        }
        frontier = next;
    }
    collected
}

fn node_summary(node: &AtlasNodeResponse) -> serde_json::Map<String, Value> {
    let mut summary = serde_json::Map::new();
    summary.insert("entity_id".into(), json!(node.id));
    summary.insert("label".into(), json!(node.label));
    summary.insert("entity_type".into(), json!(node.entity_type));
    summary.insert("profile_path".into(), json!(node.profile_path));
    summary
}

fn with(mut base: serde_json::Map<String, Value>, extra: Value) -> Value {
    if let Value::Object(fields) = extra {
        base.extend(fields);
    }
    Value::Object(base)
}

fn chain_entries(
    entity_id: &str,
    nodes: &HashMap<&str, &AtlasNodeResponse>,
    fallback: &HashMap<&str, &AtlasNodeResponse>,
    edges: &[AtlasEdgeResponse],
) -> Vec<Value> {
    let mut chain = Vec::new();
    let self_node = nodes
        .get(entity_id)
        .or_else(|| fallback.get(entity_id))
        .copied();
    if let Some(node) = self_node {
        chain.push(with(
            node_summary(node),
            json!({"percentage": null, "percentage_range": null, "evidence_count": 0, "claim_ids": [], "confidence_tier": null}),
        ));
    }
    let by_owned = interest_index(edges, |edge| edge.accepted_fact);
    for edge in walk_ownership_chain(entity_id, &by_owned) {
        let Some(owner) = nodes.get(edge.source_id.as_str()) else {
            continue;
        };
        chain.push(with(
            node_summary(owner),
            json!({
                "percentage": edge.ownership_percentage,
                "percentage_range": edge.qualifiers.get("pct_range").cloned().unwrap_or(Value::Null),
                "evidence_count": edge.evidence_count,
                "claim_ids": edge.claim_ids,
                "confidence_tier": edge.confidence_tier,
            }),
        ));
    }
    chain
}

/// Candidate owners of `entity_id`: weaker than the accepted chain and never called facts. Each
/// carries its ladder tier (`strong` is cited, `likely` is reported) so the UI can label it.
fn reported_entries(
    entity_id: &str,
    nodes: &HashMap<&str, &AtlasNodeResponse>,
    edges: &[AtlasEdgeResponse],
) -> Vec<Value> {
    edges
        .iter()
        .filter(|edge| {
            !edge.accepted_fact && edge.target_id == entity_id && raw_in(edge, &CONTROL_PREDICATES)
        })
        .filter_map(|edge| {
            let owner = nodes.get(edge.source_id.as_str())?;
            Some(with(
                node_summary(owner),
                json!({
                    "relation_type": edge.raw_relation_type,
                    "percentage": edge.ownership_percentage,
                    "evidence_count": edge.evidence_count,
                    "claim_ids": edge.claim_ids,
                    "confidence_tier": edge.confidence_tier,
                    "accepted_fact": false,
                }),
            ))
        })
        .collect()
}

fn control_entries(
    entity_id: &str,
    nodes: &HashMap<&str, &AtlasNodeResponse>,
    edges: &[AtlasEdgeResponse],
) -> Vec<Value> {
    let index = controls_index(edges);
    walk_controls_downward(entity_id, &index)
        .into_iter()
        .filter_map(|edge| {
            let owned = nodes.get(edge.target_id.as_str())?;
            Some(with(
                node_summary(owned),
                json!({
                    "relation_type": edge.raw_relation_type,
                    "percentage": edge.ownership_percentage,
                    "evidence_count": edge.evidence_count,
                    "claim_ids": edge.claim_ids,
                    "confidence_tier": edge.confidence_tier,
                }),
            ))
        })
        .collect()
}

fn sibling_entries(
    entity_id: &str,
    nodes: &HashMap<&str, &AtlasNodeResponse>,
    edges: &[AtlasEdgeResponse],
) -> Vec<Value> {
    edges
        .iter()
        .filter(|edge| matches!(edge.relation_type, AtlasRelationType::SiblingViaOwner))
        .filter_map(|edge| {
            let sibling_id = if edge.source_id == entity_id {
                edge.target_id.as_str()
            } else if edge.target_id == entity_id {
                edge.source_id.as_str()
            } else {
                return None;
            };
            let sibling = nodes.get(sibling_id)?;
            Some(with(
                node_summary(sibling),
                json!({"evidence_count": edge.evidence_count, "claim_ids": edge.claim_ids}),
            ))
        })
        .collect()
}

fn index_by_id(nodes: &[AtlasNodeResponse]) -> HashMap<&str, &AtlasNodeResponse> {
    nodes.iter().map(|node| (node.id.as_str(), node)).collect()
}

/// The `ownership_chain`, `ownership_category`, `reported_ownership`, `controls`, and `siblings_via_owner` detail keys.
///
/// `nodes` and `edges` come from the wide ownership projection; `fallback_nodes` are the
/// entity's own neighborhood, consulted only for the chain's starting node.
pub(super) fn ownership_context(
    entity_id: &str,
    nodes: &[AtlasNodeResponse],
    edges: &[AtlasEdgeResponse],
    fallback_nodes: &[AtlasNodeResponse],
    classes: &EntityClasses,
) -> serde_json::Map<String, Value> {
    let by_id = index_by_id(nodes);
    let fallback = index_by_id(fallback_nodes);
    let mut context = serde_json::Map::new();
    context.insert(
        "ownership_chain".into(),
        Value::Array(chain_entries(entity_id, &by_id, &fallback, edges)),
    );
    context.insert(
        "ownership_category".into(),
        derived_category(entity_id, &by_id, edges, classes),
    );
    context.insert(
        "reported_ownership".into(),
        Value::Array(reported_entries(entity_id, &by_id, edges)),
    );
    context.insert(
        "controls".into(),
        Value::Array(control_entries(entity_id, &by_id, edges)),
    );
    context.insert(
        "siblings_via_owner".into(),
        Value::Array(sibling_entries(entity_id, &by_id, edges)),
    );
    context
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wiki_atlas::graph::connections::tests::{edge, edge_attributes, node};
    use crate::wiki_atlas::{AtlasEntityType, AtlasLifecycleState};

    fn owned(id: &str, source: &str, target: &str, predicate: &str, pct: f64) -> AtlasEdgeResponse {
        let attributes = edge_attributes(Some(1.0), 2, AtlasLifecycleState::Current, true);
        let mut item = edge(id, source, target, predicate, attributes);
        item.ownership_percentage = Some(pct);
        item.claim_ids = vec![format!("claim-{id}")];
        item
    }

    fn nodes(ids: &[&str]) -> Vec<AtlasNodeResponse> {
        ids.iter()
            .map(|id| node(id, id, AtlasEntityType::Organization))
            .collect()
    }

    fn classes(entity: &str, ids: &[&str]) -> EntityClasses {
        EntityClasses::from([(
            entity.to_owned(),
            ids.iter().map(|id| (*id).to_owned()).collect(),
        )])
    }

    #[test]
    fn the_category_comes_from_the_ultimate_owner_and_is_verified_when_every_link_is_accepted() {
        let items = nodes(&["a", "b", "c"]);
        let edges = [
            owned("e1", "b", "a", "owns_equity_in", 60.0),
            owned("e2", "c", "b", "directly_owns", 100.0),
        ];
        let context = ownership_context("a", &items, &edges, &[], &classes("c", &["Q1916382"]));
        let category = &context["ownership_category"];
        assert_eq!(category["category"], "media_conglomerate");
        assert_eq!(
            (category["source"].as_str(), category["tier"].as_str()),
            (Some("derived"), Some("verified"))
        );
        assert_eq!(category["owner_entity_id"], "c");
    }

    #[test]
    fn a_cited_link_makes_the_category_cited_and_an_unknown_owner_gives_none() {
        let items = nodes(&["a", "b"]);
        let mut cited = owned("e1", "b", "a", "directly_owns", 30.0);
        cited.accepted_fact = false;
        cited.confidence_tier = Some(AtlasConfidenceTier::Strong);
        let context = ownership_context(
            "a",
            &items,
            &[cited.clone()],
            &[],
            &classes("b", &["Q327333"]),
        );
        assert_eq!(context["ownership_category"]["category"], "government");
        assert_eq!(context["ownership_category"]["tier"], "cited");

        let unknown = ownership_context("a", &items, &[cited], &[], &EntityClasses::new());
        assert!(
            unknown["ownership_category"].is_null(),
            "an owner of unknown kind yields no category"
        );

        let mut reported = owned("e2", "b", "a", "directly_owns", 30.0);
        reported.accepted_fact = false;
        reported.confidence_tier = Some(AtlasConfidenceTier::Likely);
        let weak = ownership_context("a", &items, &[reported], &[], &classes("b", &["Q327333"]));
        assert!(
            weak["ownership_category"].is_null(),
            "a reported-only link never decides a category"
        );
    }

    #[test]
    fn a_candidate_owner_is_listed_as_reported_with_its_tier_and_stays_out_of_the_chain() {
        let items = nodes(&["a", "b"]);
        let mut candidate = owned("e1", "b", "a", "directly_owns", 30.0);
        candidate.accepted_fact = false;
        candidate.confidence_tier = Some(crate::wiki_atlas::AtlasConfidenceTier::Likely);
        let context = ownership_context("a", &items, &[candidate], &[], &EntityClasses::new());
        assert_eq!(
            context["ownership_chain"].as_array().expect("chain").len(),
            1
        );
        let reported = context["reported_ownership"].as_array().expect("reported");
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0]["entity_id"], "b");
        assert_eq!(reported[0]["confidence_tier"], "likely");
        assert_eq!(reported[0]["accepted_fact"], false);
    }

    #[test]
    fn chain_starts_at_the_entity_and_walks_to_the_root_owner() {
        let items = nodes(&["a", "b", "c"]);
        let edges = [
            owned("e1", "b", "a", "owns_equity_in", 60.0),
            owned("e2", "c", "b", "directly_owns", 100.0),
        ];
        let context = ownership_context("a", &items, &edges, &[], &EntityClasses::new());
        let chain = context["ownership_chain"].as_array().expect("chain");
        let ids = chain
            .iter()
            .map(|row| row["entity_id"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(chain[1]["percentage"], 60.0);
        assert_eq!(chain[1]["claim_ids"][0], "claim-e1");
        assert!(chain[0]["percentage"].is_null());
    }

    #[test]
    fn the_higher_percentage_owner_wins_and_cycles_stop() {
        let items = nodes(&["a", "b", "c"]);
        let edges = [
            owned("e1", "b", "a", "owns_equity_in", 10.0),
            owned("e2", "c", "a", "owns_equity_in", 70.0),
            owned("e3", "a", "c", "owns_equity_in", 50.0),
        ];
        let context = ownership_context("a", &items, &edges, &[], &EntityClasses::new());
        let chain = context["ownership_chain"].as_array().expect("chain");
        assert_eq!(chain.len(), 2, "a then c; c's owner a is already seen");
        assert_eq!(chain[1]["entity_id"], "c");
    }

    #[test]
    fn controls_walk_downward_breadth_first_without_revisits() {
        let items = nodes(&["a", "b", "c"]);
        let edges = [
            owned("e1", "a", "b", "controls", 0.0),
            owned("e2", "b", "c", "owns_equity_in", 40.0),
            owned("e3", "c", "a", "owns_equity_in", 5.0),
        ];
        let context = ownership_context("a", &items, &edges, &[], &EntityClasses::new());
        let controls = context["controls"].as_array().expect("controls");
        let targets = controls
            .iter()
            .map(|row| row["entity_id"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(targets, ["b", "c"]);
        assert_eq!(controls[0]["relation_type"], "controls");
    }

    #[test]
    fn unaccepted_edges_are_ignored_and_the_fallback_supplies_the_start_node() {
        let mut rejected = owned("e1", "b", "a", "owns_equity_in", 90.0);
        rejected.accepted_fact = false;
        let wide = nodes(&["b"]);
        let neighborhood = nodes(&["a"]);
        let context = ownership_context(
            "a",
            &wide,
            &[rejected],
            &neighborhood,
            &EntityClasses::new(),
        );
        let chain = context["ownership_chain"].as_array().expect("chain");
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0]["entity_id"], "a");
    }
}
