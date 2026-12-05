//! Disclosure signals for an article (plan 05 section 4.5, audit section 6): evidence-backed facts
//! that a reader may want next to the article, each with its source, tier and denominator. Ownership,
//! funding and recent country-context matches are computed from stored evidence; unsupported trade
//! and commodity context is reported as unavailable.

use std::collections::{BTreeMap, HashMap};

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use thesis_db::sqlx;
use thesis_db::{
    DebugArticleRequest, FunderDisclosureRecord, FundingEvidenceRecord, OwnershipInputs,
};
use thesis_evidence::category::{chain_owners, ultimate_owner, OwnerLink};
use thesis_evidence::mentions::{find_mentions, Candidate};
use thesis_search::entity_id::stable_source_id;
use utoipa::openapi::schema::{AdditionalProperties, ObjectBuilder, Type};
use utoipa::openapi::{RefOr, Schema};
use utoipa::{IntoParams, ToSchema};

use crate::AppState;

/// Longest article text accepted, in characters.
const MAX_TEXT_CHARS: usize = 200_000;
const MAX_CHAIN_DEPTH: usize = 12;
const EXCERPT_RADIUS: usize = 80;

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub(crate) struct DisclosureRequest {
    /// The outlet's catalog name, as in `/news/sources`.
    source: String,
    /// The article text to check.
    text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub(crate) struct DisclosureSignal {
    kind: &'static str,
    entity_id: String,
    entity_name: String,
    /// Ownership links between the outlet and this owner on the nearest path.
    chain_depth: usize,
    ultimate_owner: bool,
    /// `verified` when an all-accepted path leads to this owner; `cited` when a cited link is needed.
    tier: &'static str,
    occurrences: usize,
    start: usize,
    end: usize,
    excerpt: String,
    /// Provenance URL when the signal comes from a recorded source.
    source_url: Option<String>,
    /// Number of recorded candidate entities/events evaluated.
    denominator: usize,
    evidence_source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub(crate) struct UnavailableSignal {
    kind: &'static str,
    reason: &'static str,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct DisclosureResponse {
    source: String,
    /// The outlet's entity in the evidence graph; absent when it has none.
    #[schema(required = false)]
    outlet_entity_id: Option<String>,
    /// How many owners in the chain were checked against the text (the denominator).
    owners_checked: usize,
    signals: Vec<DisclosureSignal>,
    unavailable: Vec<UnavailableSignal>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct SourceDisclosureQuery {
    limit: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct SourceDisclosureArticleSignal {
    article_id: i64,
    url: String,
    title: String,
    signal: DisclosureSignal,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct SourceDisclosureResponse {
    source: String,
    sampled_articles: usize,
    signals: Vec<SourceDisclosureArticleSignal>,
    unavailable: Vec<UnavailableSignal>,
}

const MAX_ENTITY_ID_CHARS: usize = 64;

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct FundingEvidence {
    #[schema(required = true)]
    excerpt: Option<String>,
    #[schema(schema_with = json_object_schema)]
    locator: Value,
    sha256: String,
    snapshot_id: String,
    source_class: String,
    source_url: String,
}

fn funding_tier_schema() -> RefOr<Schema> {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .enum_values(Some(["verified", "cited", "reported"].iter().copied()))
        .build()
        .into()
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct FunderDisclosure {
    accepted: bool,
    #[schema(required = true)]
    amount: Option<f64>,
    claim_id: String,
    #[schema(required = true)]
    currency: Option<String>,
    entity_id: String,
    entity_name: String,
    evidence: Vec<FundingEvidence>,
    #[schema(required = true)]
    period: Option<String>,
    #[schema(required = true)]
    purpose: Option<String>,
    #[schema(schema_with = funding_tier_schema)]
    tier: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct EntityFundersResponse {
    entity_id: String,
    entity_name: String,
    funders: Vec<FunderDisclosure>,
    unavailable: Vec<UnavailableSignal>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct EntityFundersQuery {
    #[param(required = true, max_length = 64)]
    entity_id: Option<String>,
}

fn json_object_schema() -> RefOr<Schema> {
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .additional_properties(Some(AdditionalProperties::FreeForm(true)))
        .build()
        .into()
}

fn funder_query_error(
    input: Value,
    error_type: &str,
    message: &str,
    ctx: Option<Map<String, Value>>,
) -> crate::models::ValidationError {
    crate::models::ValidationError {
        loc: vec![
            crate::models::ValidationLocation::Text("query".to_owned()),
            crate::models::ValidationLocation::Text("entity_id".to_owned()),
        ],
        msg: message.to_owned(),
        error_type: error_type.to_owned(),
        input,
        ctx,
    }
}

fn parse_funder_entity_id(uri: &Uri) -> Result<String, crate::models::HttpValidationError> {
    let Query(query) = Query::<EntityFundersQuery>::try_from_uri(uri).map_err(|_| {
        crate::models::HttpValidationError {
            detail: vec![crate::models::ValidationError {
                loc: vec![crate::models::ValidationLocation::Text("query".to_owned())],
                msg: "Invalid query string".to_owned(),
                error_type: "query_parsing".to_owned(),
                input: Value::String(uri.query().unwrap_or_default().to_owned()),
                ctx: None,
            }],
        }
    })?;
    let Some(entity_id) = query.entity_id else {
        return Err(crate::models::HttpValidationError {
            detail: vec![funder_query_error(
                Value::Null,
                "missing",
                "Field required",
                None,
            )],
        });
    };
    let mut details = Vec::new();
    let character_count = entity_id.chars().count();
    if character_count > MAX_ENTITY_ID_CHARS {
        details.push(funder_query_error(
            Value::String(entity_id.clone()),
            "string_too_long",
            &format!("String should have at most {MAX_ENTITY_ID_CHARS} characters"),
            Some(Map::from_iter([(
                "max_length".to_owned(),
                Value::from(MAX_ENTITY_ID_CHARS),
            )])),
        ));
    }
    if entity_id.trim().is_empty()
        || entity_id
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        details.push(funder_query_error(
            Value::String(entity_id.clone()),
            "string_pattern_mismatch",
            "Entity ID must not be empty or contain whitespace/control characters",
            None,
        ));
    }
    if !details.is_empty() {
        return Err(crate::models::HttpValidationError { detail: details });
    }
    Ok(entity_id)
}

fn nonempty_text(value: Option<&String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty()).cloned()
}

fn stored_funding_evidence(record: &FunderDisclosureRecord) -> Option<FundingEvidence> {
    let snapshot_id = nonempty_text(record.snapshot_id.as_ref())?;
    let _observation_id = record
        .observation_id
        .as_deref()
        .filter(|observation_id| !observation_id.trim().is_empty())?;
    let sha256 = nonempty_text(record.sha256.as_ref())?;
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let locator = record.locator.as_ref()?.0.clone();
    if !locator.is_object() {
        return None;
    }
    Some(FundingEvidence {
        excerpt: record.excerpt.clone(),
        locator,
        sha256,
        snapshot_id,
        source_class: nonempty_text(record.source_class.as_ref())?,
        source_url: nonempty_text(record.source_url.as_ref())?,
    })
}

fn funding_period(qualifiers: &Value) -> Option<String> {
    let text = |key: &str| {
        qualifiers
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    };
    if let Some(period) = text("period") {
        return Some(period.to_owned());
    }
    match (text("period_start"), text("period_end")) {
        (Some(start), Some(end)) if start == end => Some(start.to_owned()),
        (Some(start), Some(end)) => Some(format!("{start} to {end}")),
        (Some(start), None) => Some(start.to_owned()),
        (None, Some(end)) => Some(end.to_owned()),
        (None, None) => None,
    }
}
fn funding_amount(qualifiers: &Value) -> Option<f64> {
    let amount = qualifiers.get("amount")?;
    let amount = amount
        .as_f64()
        .or_else(|| amount.as_str()?.parse::<f64>().ok())?;
    amount.is_finite().then_some(amount)
}

fn assemble_funders(
    entity_id: &str,
    records: Vec<FunderDisclosureRecord>,
) -> (Vec<FunderDisclosure>, bool) {
    let mut funders = BTreeMap::<String, FunderDisclosure>::new();
    let mut unusable_evidence = false;
    for record in records {
        if record.subject_entity_id != entity_id
            || record.funder_name.trim().is_empty()
            || !matches!(record.claim_status.as_str(), "accepted" | "candidate")
        {
            unusable_evidence = true;
            continue;
        }
        let accepted = record.claim_status == "accepted";
        let evidence = stored_funding_evidence(&record);
        if evidence.is_none() {
            unusable_evidence = true;
        }
        let claim_id = record.claim_id.clone();
        let funder = funders.entry(claim_id).or_insert_with(|| FunderDisclosure {
            accepted,
            amount: funding_amount(&record.qualifiers.0),
            claim_id: record.claim_id.clone(),
            currency: record
                .qualifiers
                .0
                .get("currency")
                .and_then(Value::as_str)
                .filter(|currency| !currency.trim().is_empty())
                .map(str::to_owned),
            entity_id: record.funder_entity_id.clone(),
            entity_name: record.funder_name.clone(),
            evidence: Vec::new(),
            period: funding_period(&record.qualifiers.0),
            purpose: record
                .qualifiers
                .0
                .get("purpose")
                .and_then(Value::as_str)
                .filter(|purpose| !purpose.trim().is_empty())
                .map(str::to_owned),
            tier: if accepted {
                "verified".to_owned()
            } else {
                "cited".to_owned()
            },
        });
        if let Some(evidence) = evidence {
            funder.evidence.push(evidence);
        }
    }
    let funders = funders
        .into_values()
        .filter(|funder| !funder.evidence.is_empty())
        .collect();
    (funders, unusable_evidence)
}

fn funder_unavailable(
    funders: &[FunderDisclosure],
    unusable_evidence: bool,
) -> Vec<UnavailableSignal> {
    let mut unavailable = vec![UnavailableSignal {
        kind: "funding_coverage",
        reason: "Funding-source coverage is incomplete; absence of a recorded claim is not evidence of no funding.",
    }];
    if funders.is_empty() {
        unavailable.push(UnavailableSignal {
            kind: "funders",
            reason: "No usable evidence-backed funding claims are recorded for this entity.",
        });
    }
    if unusable_evidence {
        unavailable.push(UnavailableSignal {
            kind: "funding_evidence",
            reason:
                "Some funding claims lack a complete, reviewable stored snapshot and were omitted.",
        });
    }
    unavailable
}

#[utoipa::path(
    get,
    path = "/api/wiki/disclosure-signals/funders",
    operation_id = "get_disclosure_signals_funders_api_wiki_disclosure_signals_funders_get",
    params(EntityFundersQuery),
    responses(
        (status = 200, description = "Evidence-backed funders for one entity", body = EntityFundersResponse),
        (status = 404, description = "Entity ID was not found"),
        (status = 422, description = "Validation Error", body = crate::models::HttpValidationError),
        (status = 500, description = "Database error")
    )
)]
pub(crate) async fn get_disclosure_signal_funders(
    State(state): State<AppState>,
    uri: Uri,
) -> Response {
    let entity_id = match parse_funder_entity_id(&uri) {
        Ok(entity_id) => entity_id,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, Json(error)).into_response(),
    };
    let requested_ids = [entity_id.clone()];
    let entity_names = match state.database.entity_names(&requested_ids).await {
        Ok(names) => names,
        Err(error) => {
            tracing::error!(%error, entity_id, "funder disclosure entity lookup failed");
            return rejection(StatusCode::INTERNAL_SERVER_ERROR, "database error");
        }
    };
    let Some(entity_name) = entity_names.get(&entity_id).cloned() else {
        return rejection(StatusCode::NOT_FOUND, "entity not found");
    };
    let records = match state
        .database
        .funder_disclosure_for_entity(&entity_id)
        .await
    {
        Ok(records) => records,
        Err(error) => {
            tracing::error!(%error, entity_id, "funder disclosure query failed");
            return rejection(StatusCode::INTERNAL_SERVER_ERROR, "database error");
        }
    };
    let (funders, unusable_evidence) = assemble_funders(&entity_id, records);
    Json(EntityFundersResponse {
        entity_id,
        entity_name,
        unavailable: funder_unavailable(&funders, unusable_evidence),
        funders,
    })
    .into_response()
}

/// Coverage caveats: a missing match is not evidence that no relationship or relevant event exists.
fn unavailable() -> Vec<UnavailableSignal> {
    vec![
        UnavailableSignal {
            kind: "funder_overlap",
            reason: "Funding evidence coverage is incomplete; absence of a match is not evidence of no funding.",
        },
        UnavailableSignal {
            kind: "foreign_principal",
            reason: "FARA payment coverage is incomplete; absence of a match is not evidence of no foreign-principal payments.",
        },
        UnavailableSignal {
            kind: "country_context",
            reason: "Only stored GDELT economic events from the last 90 days are checked; coverage is incomplete.",
        },
        UnavailableSignal {
            kind: "trade_commodity_context",
            reason: "Trade and commodity datasets are not loaded.",
        },
    ]
}

/// A slice of `text` around `start..end`, widened by `EXCERPT_RADIUS` bytes at character boundaries.
fn excerpt(text: &str, start: usize, end: usize) -> String {
    let mut from = start.saturating_sub(EXCERPT_RADIUS);
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = (end + EXCERPT_RADIUS).min(text.len());
    while !text.is_char_boundary(to) {
        to += 1;
    }
    text[from..to].trim().to_owned()
}

/// `owner_overlap` signals: owners in the chain above `outlet` that `text` names.
fn owner_overlap(
    text: &str,
    outlet: &str,
    inputs: &OwnershipInputs,
    names: &HashMap<String, String>,
) -> (usize, Vec<DisclosureSignal>) {
    let links: Vec<OwnerLink<'_>> = inputs
        .links
        .iter()
        .map(|link| OwnerLink {
            owned: &link.owned,
            owner: &link.owner,
            percentage: link.percentage,
            accepted: link.accepted,
        })
        .collect();
    let owners = chain_owners(outlet, &links, MAX_CHAIN_DEPTH);
    let top = ultimate_owner(outlet, &links, MAX_CHAIN_DEPTH).map(|top| top.owner);
    let candidates: Vec<Candidate<'_>> = owners
        .iter()
        .filter_map(|owner| {
            Some(Candidate {
                entity_id: owner.owner,
                name: names.get(owner.owner)?,
            })
        })
        .collect();
    let signals = find_mentions(text, &candidates)
        .into_iter()
        .filter_map(|mention| {
            let owner = owners
                .iter()
                .find(|owner| owner.owner == mention.entity_id)?;
            Some(DisclosureSignal {
                kind: "owner_overlap",
                ultimate_owner: top == Some(owner.owner),
                chain_depth: owner.depth,
                tier: if owner.all_accepted {
                    "verified"
                } else {
                    "cited"
                },
                excerpt: excerpt(text, mention.start, mention.end),
                entity_id: mention.entity_id,
                entity_name: mention.name,
                occurrences: mention.occurrences,
                start: mention.start,
                end: mention.end,
                source_url: None,
                denominator: owners.len(),
                evidence_source: "evidence_graph".to_owned(),
            })
        })
        .collect();
    (owners.len(), signals)
}

fn funding_overlap(text: &str, evidence: &[FundingEvidenceRecord]) -> Vec<DisclosureSignal> {
    let candidates = evidence
        .iter()
        .map(|record| Candidate {
            entity_id: record.funder_entity_id.as_str(),
            name: record.funder_name.as_str(),
        })
        .collect::<Vec<_>>();
    find_mentions(text, &candidates)
        .into_iter()
        .filter_map(|mention| {
            let record = evidence
                .iter()
                .find(|record| record.funder_entity_id == mention.entity_id)?;
            let foreign_payment = record.document_type == "fara_supplemental_payment";
            Some(DisclosureSignal {
                kind: if foreign_payment {
                    "foreign_principal"
                } else {
                    "funder_overlap"
                },
                entity_id: mention.entity_id,
                entity_name: mention.name,
                chain_depth: 0,
                ultimate_owner: false,
                tier: if record.claim_status == "accepted" {
                    "verified"
                } else {
                    "cited"
                },
                occurrences: mention.occurrences,
                start: mention.start,
                end: mention.end,
                excerpt: excerpt(text, mention.start, mention.end),
                source_url: Some(record.source_url.clone()),
                denominator: evidence.len(),
                evidence_source: record.source_class.clone(),
            })
        })
        .collect()
}

fn mentioned_countries(text: &str) -> Vec<(String, String, String)> {
    let raw: HashMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../../../data/country_aliases.json"))
            .expect("bundled country aliases are valid JSON");
    let names: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/countries.json"))
            .expect("bundled country names are valid JSON");
    let matcher = thesis_search::country_mentions::CountryAliases::new(&raw);
    matcher
        .extract(text)
        .into_iter()
        .filter_map(|iso2| {
            let aliases = raw.get(&iso2)?;
            let mut alpha3 = aliases
                .iter()
                .map(|alias| alias.trim())
                .filter(|alias| alias.len() == 3 && alias.chars().all(|c| c.is_ascii_alphabetic()))
                .map(str::to_ascii_uppercase)
                .collect::<Vec<_>>();
            alpha3.sort();
            alpha3.dedup();
            let [alpha3] = alpha3.as_slice() else {
                return None;
            };
            let name = names[&iso2]["name"].as_str()?.to_owned();
            Some((iso2, alpha3.clone(), name))
        })
        .collect()
}

async fn country_context(
    database: &thesis_db::Database,
    text: &str,
) -> Result<Vec<DisclosureSignal>, sqlx::Error> {
    let countries = mentioned_countries(text);
    if countries.len() < 2 {
        return Ok(Vec::new());
    }
    let codes = countries
        .iter()
        .map(|(_, alpha3, _)| alpha3.clone())
        .collect::<Vec<_>>();
    let events = database
        .disclosure_country_events(&codes, (Utc::now() - Duration::days(90)).naive_utc(), 20)
        .await?;
    let denominator = events.len();
    Ok(events
        .into_iter()
        .filter_map(|event| {
            let left = countries
                .iter()
                .find(|(_, code, _)| code == &event.actor1_country)?;
            let right = countries
                .iter()
                .find(|(_, code, _)| code == &event.actor2_country)?;
            Some(DisclosureSignal {
                kind: "country_context",
                entity_id: format!("country:{}:{}", left.0, right.0),
                entity_name: format!("{} and {}", left.2, right.2),
                chain_depth: 0,
                ultimate_owner: false,
                tier: "context",
                occurrences: 1,
                start: 0,
                end: 0,
                excerpt: event
                    .title
                    .unwrap_or_else(|| "GDELT economic event".to_owned()),
                source_url: event.url,
                denominator,
                evidence_source: format!(
                    "GDELT event {} ({})",
                    event.id,
                    event.event_root_code.unwrap_or_default()
                ),
            })
        })
        .collect())
}

async fn disclosure_for_text(
    database: &thesis_db::Database,
    source: &str,
    text: &str,
) -> Result<(Option<String>, usize, Vec<DisclosureSignal>), sqlx::Error> {
    let outlet_key = stable_source_id(source);
    let entities = database
        .outlet_entity_ids(std::slice::from_ref(&outlet_key))
        .await?;
    let outlet = entities.get(&outlet_key).cloned();
    let mut signals = Vec::new();
    let mut owners_checked = 0;
    let mut subjects = Vec::new();
    if let Some(outlet_id) = &outlet {
        subjects.push(outlet_id.clone());
        let inputs = database.ownership_inputs().await?;
        let links: Vec<OwnerLink<'_>> = inputs
            .links
            .iter()
            .map(|link| OwnerLink {
                owned: &link.owned,
                owner: &link.owner,
                percentage: link.percentage,
                accepted: link.accepted,
            })
            .collect();
        let owners = chain_owners(outlet_id, &links, MAX_CHAIN_DEPTH);
        owners_checked = owners.len();
        subjects.extend(owners.iter().map(|owner| owner.owner.to_owned()));
        let names = database.entity_names(&subjects).await?;
        signals.extend(owner_overlap(text, outlet_id, &inputs, &names).1);
    }
    let funding = database.funding_evidence_for_subjects(&subjects).await?;
    signals.extend(funding_overlap(text, &funding));
    signals.extend(country_context(database, text).await?);
    Ok((outlet, owners_checked, signals))
}

fn rejection(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "detail": message }))).into_response()
}

#[utoipa::path(
    post,
    path = "/api/wiki/disclosure-signals",
    operation_id = "post_disclosure_signals_api_wiki_disclosure_signals_post",
    request_body = DisclosureRequest,
    responses(
        (status = 200, description = "Successful Response", body = DisclosureResponse),
        (status = 422, description = "Validation Error")
    )
)]
pub(crate) async fn post_disclosure_signals(
    State(state): State<AppState>,
    Json(request): Json<DisclosureRequest>,
) -> Response {
    if request.source.trim().is_empty() || request.text.trim().is_empty() {
        return rejection(
            StatusCode::UNPROCESSABLE_ENTITY,
            "source and text must not be empty",
        );
    }
    if request.text.chars().count() > MAX_TEXT_CHARS {
        return rejection(StatusCode::UNPROCESSABLE_ENTITY, "text is too long");
    }
    let (outlet_entity, owners_checked, signals) =
        match disclosure_for_text(&state.database, &request.source, &request.text).await {
            Ok(result) => result,
            Err(_) => return rejection(StatusCode::INTERNAL_SERVER_ERROR, "database error"),
        };
    Json(DisclosureResponse {
        source: request.source,
        outlet_entity_id: outlet_entity,
        owners_checked,
        signals,
        unavailable: unavailable(),
    })
    .into_response()
}

#[utoipa::path(
    get,
    path = "/api/wiki/sources/{source_name}/disclosure-signals",
    operation_id = "get_source_disclosure_signals",
    params(
        ("source_name" = String, Path, description = "Exact source name"),
        ("limit" = Option<i64>, Query, description = "Number of stored articles to sample")
    ),
    responses(
        (status = 200, description = "Stored article disclosure signals", body = SourceDisclosureResponse),
        (status = 400, description = "Invalid sample limit")
    )
)]
pub(crate) async fn get_source_disclosure_signals(
    State(state): State<AppState>,
    Path(source_name): Path<String>,
    Query(query): Query<SourceDisclosureQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(20);
    if !(1..=50).contains(&limit) {
        return rejection(StatusCode::BAD_REQUEST, "limit must be between 1 and 50");
    }
    let page = match state
        .database
        .debug_articles(DebugArticleRequest {
            source: Some(source_name.clone()),
            missing_embeddings_only: false,
            published_before: None,
            published_after: None,
            sort_desc: true,
            limit,
            offset: 0,
        })
        .await
    {
        Ok(page) => page,
        Err(_) => return rejection(StatusCode::INTERNAL_SERVER_ERROR, "database error"),
    };
    let mut signals = Vec::new();
    for article in &page.articles {
        let text = article
            .content
            .as_deref()
            .or(article.summary.as_deref())
            .unwrap_or(&article.title)
            .chars()
            .take(MAX_TEXT_CHARS)
            .collect::<String>();
        let (_, _, article_signals) =
            match disclosure_for_text(&state.database, &source_name, &text).await {
                Ok(result) => result,
                Err(_) => return rejection(StatusCode::INTERNAL_SERVER_ERROR, "database error"),
            };
        signals.extend(
            article_signals
                .into_iter()
                .map(|signal| SourceDisclosureArticleSignal {
                    article_id: article.id,
                    url: article.url.clone(),
                    title: article.title.clone(),
                    signal,
                }),
        );
    }
    Json(SourceDisclosureResponse {
        source: source_name,
        sampled_articles: page.articles.len(),
        signals,
        unavailable: unavailable(),
    })
    .into_response()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        country_context, excerpt, funding_overlap, mentioned_countries, owner_overlap,
        parse_funder_entity_id, unavailable,
    };
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode, Uri};
    use chrono::{Duration, Utc};
    use serde_json::{json, Value};
    use thesis_db::{
        Database, FundingEvidenceRecord, OwnershipInputs, OwnershipLinkRow, SpineDocument,
        SpineStatement, StatementObject,
    };
    use tower::ServiceExt;
    use utoipa::OpenApi;

    fn funding_statement(
        subject: &str,
        funder: &str,
        document_id: &str,
        source_class: &str,
        raw_snapshot: &[u8],
        amount: Value,
        reviewer: Option<&str>,
    ) -> SpineStatement {
        SpineStatement {
            document: SpineDocument {
                id: document_id.to_owned(),
                source_url: format!("https://funders.example/{document_id}"),
                document_type: "government_award".to_owned(),
                source_class: source_class.to_owned(),
                title: Some(format!("Funding record {document_id}")),
            },
            raw_snapshot: raw_snapshot.to_vec(),
            retriever: "test".to_owned(),
            retriever_version: "1".to_owned(),
            content_type: Some("application/json".to_owned()),
            locator: json!({
                "record_id": document_id,
                "page": 1,
                "excerpt": format!("Stored evidence for {document_id}")
            }),
            structured_value: json!({"amount": amount.clone(), "currency": "USD"}),
            extractor: "test".to_owned(),
            extractor_version: "1".to_owned(),
            reviewed_by: reviewer.map(str::to_owned),
            subject_entity_id: subject.to_owned(),
            predicate: "funded_by".to_owned(),
            object: StatementObject::Entity(funder.to_owned()),
            qualifiers: json!({
                "amount": amount,
                "currency": "USD",
                "period": "FY2025",
                "purpose": format!("Grant from {document_id}")
            }),
            asserted_by: "test".to_owned(),
            evidence_class: source_class.to_owned(),
            method_version: "test/1".to_owned(),
        }
    }

    #[test]
    fn funder_entity_id_is_required_bounded_and_nonempty() {
        let missing: Uri = "/api/wiki/disclosure-signals/funders".parse().expect("URI");
        assert_eq!(
            parse_funder_entity_id(&missing)
                .expect_err("missing entity id rejected")
                .detail[0]
                .error_type,
            "missing"
        );
        let whitespace: Uri = "/api/wiki/disclosure-signals/funders?entity_id=%20"
            .parse()
            .expect("URI");
        assert_eq!(
            parse_funder_entity_id(&whitespace)
                .expect_err("whitespace entity id rejected")
                .detail[0]
                .error_type,
            "string_pattern_mismatch"
        );
        let overlong: Uri = format!(
            "/api/wiki/disclosure-signals/funders?entity_id={}",
            "x".repeat(65)
        )
        .parse()
        .expect("URI");
        assert_eq!(
            parse_funder_entity_id(&overlong)
                .expect_err("overlong entity id rejected")
                .detail[0]
                .ctx
                .as_ref()
                .expect("length context")["max_length"],
            json!(64)
        );
    }

    #[test]
    fn funder_openapi_exposes_bounded_query_and_frontend_response_fields() {
        let document: Value =
            serde_json::from_str(&crate::ApiDoc::openapi().to_json().expect("OpenAPI JSON"))
                .expect("valid OpenAPI");
        let operation = &document["paths"]["/api/wiki/disclosure-signals/funders"]["get"];
        assert_eq!(
            operation["operationId"],
            "get_disclosure_signals_funders_api_wiki_disclosure_signals_funders_get"
        );
        assert_eq!(
            operation["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/EntityFundersResponse"
        );
        let entity_id_parameter = operation["parameters"]
            .as_array()
            .expect("query parameters")
            .iter()
            .find(|parameter| parameter["name"] == "entity_id")
            .expect("entity_id query parameter");
        assert!(entity_id_parameter["required"].as_bool().unwrap_or(false));
        let query_schema = &entity_id_parameter["schema"];
        let max_length = query_schema["maxLength"].as_u64().or_else(|| {
            query_schema["anyOf"]
                .as_array()
                .and_then(|values| values.iter().find_map(|value| value["maxLength"].as_u64()))
        });
        assert_eq!(max_length, Some(64));
        let funder_schema = &document["components"]["schemas"]["FunderDisclosure"];
        let required = funder_schema["required"]
            .as_array()
            .expect("funder required fields");
        for field in [
            "accepted",
            "amount",
            "claim_id",
            "currency",
            "entity_id",
            "entity_name",
            "evidence",
            "period",
            "purpose",
            "tier",
        ] {
            assert!(required.iter().any(|value| value == field), "{field}");
        }
        assert_eq!(
            funder_schema["properties"]["tier"]["enum"],
            json!(["verified", "cited", "reported"])
        );
        assert_eq!(
            document["components"]["schemas"]["FundingEvidence"]["properties"]["locator"]["type"],
            "object"
        );
        let evidence_schema = &document["components"]["schemas"]["FundingEvidence"];
        let evidence_required = evidence_schema["required"]
            .as_array()
            .expect("evidence required fields");
        for field in [
            "excerpt",
            "locator",
            "sha256",
            "snapshot_id",
            "source_class",
            "source_url",
        ] {
            assert!(
                evidence_required.iter().any(|value| value == field),
                "{field}"
            );
        }
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn funder_route_returns_persisted_accepted_candidates_and_truthful_empty_state(
        pool: sqlx::SqlitePool,
    ) {
        let database = Database::from_pool(pool.clone());
        let subject = database
            .resolve_external_entity(
                "funder_route_test",
                "subject",
                "publication",
                "Example Outlet",
            )
            .await
            .expect("subject entity");
        let empty_subject = database
            .resolve_external_entity(
                "funder_route_test",
                "empty-subject",
                "publication",
                "Empty Outlet",
            )
            .await
            .expect("empty subject entity");
        let other_subject = database
            .resolve_external_entity(
                "funder_route_test",
                "other-subject",
                "publication",
                "Other Outlet",
            )
            .await
            .expect("other subject entity");
        let accepted_funder = database
            .resolve_external_entity(
                "funder_route_test",
                "accepted-funder",
                "legal_entity",
                "Accepted Grantor",
            )
            .await
            .expect("accepted funder");
        let candidate_funder = database
            .resolve_external_entity(
                "funder_route_test",
                "candidate-funder",
                "legal_entity",
                "Candidate Grantor",
            )
            .await
            .expect("candidate funder");
        let other_funder = database
            .resolve_external_entity(
                "funder_route_test",
                "other-funder",
                "legal_entity",
                "Other Grantor",
            )
            .await
            .expect("other funder");
        let accepted = database
            .record_statement(&funding_statement(
                &subject,
                &accepted_funder,
                "accepted-award",
                "government_record",
                b"accepted award snapshot",
                json!("1250.50"),
                Some("test:reviewer"),
            ))
            .await
            .expect("accepted statement");
        database
            .materialize_claim(&accepted.claim_id, "test:reviewer", false)
            .await
            .expect("accepted funding claim");
        let candidate = database
            .record_statement(&funding_statement(
                &subject,
                &candidate_funder,
                "candidate-award",
                "government_record",
                b"candidate award snapshot",
                json!(375.0),
                None,
            ))
            .await
            .expect("candidate statement");
        let mut unusable_statement = funding_statement(
            &subject,
            &accepted_funder,
            "unusable-award",
            "government_record",
            b"unusable award snapshot",
            json!(800.0),
            Some("test:reviewer"),
        );
        unusable_statement.locator = json!(["not an object locator"]);
        let unusable_claim = database
            .record_statement(&unusable_statement)
            .await
            .expect("unusable-evidence statement");
        database
            .materialize_claim(&unusable_claim.claim_id, "test:reviewer", false)
            .await
            .expect("unusable-evidence accepted claim");

        database
            .record_statement(&funding_statement(
                &other_subject,
                &other_funder,
                "other-outlet-award",
                "government_record",
                b"other outlet award snapshot",
                json!(900.0),
                None,
            ))
            .await
            .expect("other outlet funding statement");
        let (
            expected_snapshot_id,
            expected_sha256,
            expected_locator,
            expected_excerpt,
            expected_source_class,
            expected_source_url,
        ): (
            String,
            String,
            sqlx::types::Json<Value>,
            Option<String>,
            String,
            String,
        ) = sqlx::query_as(
            "SELECT snapshot.id, snapshot.sha256_raw, observation.locator, \
                    observation.quoted_text, document.source_class, document.source_url \
             FROM claim_evidence_links AS link \
             JOIN evidence_observations AS observation ON observation.id = link.observation_id \
             JOIN document_snapshots AS snapshot ON snapshot.id = observation.snapshot_id \
             JOIN evidence_documents AS document ON document.id = snapshot.document_id \
             WHERE link.claim_id = $1 ORDER BY observation.id LIMIT 1",
        )
        .bind(&accepted.claim_id)
        .fetch_one(&pool)
        .await
        .expect("stored accepted evidence");
        let app = crate::router(database);
        let response = app
            .clone()
            .oneshot(
                Request::get(format!(
                    "/api/wiki/disclosure-signals/funders?entity_id={subject}"
                ))
                .body(Body::empty())
                .expect("funders request"),
            )
            .await
            .expect("funders response");
        assert_eq!(response.status(), StatusCode::OK);
        let payload: Value = serde_json::from_slice(
            &to_bytes(response.into_body(), 16_384)
                .await
                .expect("funders body"),
        )
        .expect("funders JSON");
        assert_eq!(payload["entity_id"], subject);
        assert_eq!(payload["entity_name"], "Example Outlet");
        let funders = payload["funders"].as_array().expect("funder list");
        assert_eq!(funders.len(), 2);
        let accepted_payload = funders
            .iter()
            .find(|funder| funder["claim_id"].as_str() == Some(accepted.claim_id.as_str()))
            .expect("accepted funder response");
        assert!(accepted_payload["accepted"].as_bool().unwrap_or(false));
        assert_eq!(accepted_payload["tier"], "verified");
        assert_eq!(accepted_payload["amount"], 1_250.5);
        assert_eq!(accepted_payload["currency"], "USD");
        assert_eq!(accepted_payload["period"], "FY2025");
        assert_eq!(accepted_payload["purpose"], "Grant from accepted-award");
        let accepted_evidence = &accepted_payload["evidence"][0];
        assert_eq!(
            accepted_evidence["snapshot_id"].as_str(),
            Some(expected_snapshot_id.as_str())
        );
        assert_eq!(
            accepted_evidence["sha256"].as_str(),
            Some(expected_sha256.as_str())
        );
        assert_eq!(
            expected_sha256.len(),
            64,
            "snapshot stores a raw SHA-256 digest"
        );
        assert!(expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(accepted_evidence["locator"], expected_locator.0);
        assert_eq!(
            accepted_evidence["excerpt"].as_str(),
            expected_excerpt.as_deref()
        );
        assert_eq!(accepted_evidence["source_class"], expected_source_class);
        assert_eq!(accepted_evidence["source_url"], expected_source_url);
        let candidate_payload = funders
            .iter()
            .find(|funder| funder["claim_id"].as_str() == Some(candidate.claim_id.as_str()))
            .expect("candidate funder response");
        assert!(!candidate_payload["accepted"].as_bool().unwrap_or(true));
        assert_eq!(candidate_payload["tier"], "cited");
        assert!(candidate_payload["evidence"][0]["snapshot_id"]
            .as_str()
            .is_some_and(|snapshot_id| snapshot_id.starts_with("snap_")));
        assert!(payload["unavailable"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["kind"] == "funding_coverage")));
        assert!(payload["unavailable"]
            .as_array()
            .is_some_and(|items| { items.iter().any(|item| item["kind"] == "funding_evidence") }));

        let empty_response = app
            .oneshot(
                Request::get(format!(
                    "/api/wiki/disclosure-signals/funders?entity_id={empty_subject}"
                ))
                .body(Body::empty())
                .expect("empty funders request"),
            )
            .await
            .expect("empty funders response");
        assert_eq!(empty_response.status(), StatusCode::OK);
        let empty_payload: Value = serde_json::from_slice(
            &to_bytes(empty_response.into_body(), 16_384)
                .await
                .expect("empty funders body"),
        )
        .expect("empty funders JSON");
        assert_eq!(empty_payload["entity_id"], empty_subject);
        assert_eq!(empty_payload["entity_name"], "Empty Outlet");
        assert_eq!(empty_payload["funders"], json!([]));
        assert!(empty_payload["unavailable"]
            .as_array()
            .is_some_and(|items| { items.iter().any(|item| item["kind"] == "funders") }));
    }

    fn link(owned: &str, owner: &str, accepted: bool) -> OwnershipLinkRow {
        OwnershipLinkRow {
            owned: owned.to_owned(),
            owner: owner.to_owned(),
            percentage: None,
            accepted,
        }
    }

    fn setup() -> (OwnershipInputs, HashMap<String, String>) {
        let inputs = OwnershipInputs {
            links: vec![
                link("outlet", "parent", true),
                link("parent", "top", false),
                link("other", "stranger", true),
            ],
            ..OwnershipInputs::default()
        };
        let names = [
            ("parent", "Acme Media"),
            ("top", "Globex Holdings"),
            ("stranger", "Initech Group"),
        ]
        .into_iter()
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .collect();
        (inputs, names)
    }

    #[test]
    fn an_article_naming_a_chain_owner_gets_a_signal_with_tier_depth_and_denominator() {
        let (inputs, names) = setup();
        let text = "Acme Media announced a deal. Globex Holdings, its parent, confirmed. Initech Group was not involved.";
        let (checked, signals) = owner_overlap(text, "outlet", &inputs, &names);
        assert_eq!(checked, 2, "only owners above this outlet are checked");
        assert_eq!(
            signals.len(),
            2,
            "Initech Group owns another outlet, not this one"
        );
        assert_eq!(signals[0].entity_name, "Acme Media");
        assert_eq!(
            (
                signals[0].tier,
                signals[0].chain_depth,
                signals[0].ultimate_owner
            ),
            ("verified", 1, false)
        );
        assert_eq!(
            (
                signals[1].tier,
                signals[1].chain_depth,
                signals[1].ultimate_owner
            ),
            ("cited", 2, true)
        );
        assert_eq!(&text[signals[0].start..signals[0].end], "Acme Media");
        assert!(signals[1].excerpt.contains("Globex Holdings"));
    }

    #[test]
    fn no_chain_or_no_mention_gives_no_signal() {
        let (inputs, names) = setup();
        assert_eq!(
            owner_overlap("Acme Media spoke.", "unknown", &inputs, &names),
            (0, Vec::new())
        );
        let (checked, signals) = owner_overlap("Nothing relevant here.", "outlet", &inputs, &names);
        assert_eq!((checked, signals.len()), (2, 0));
    }

    #[test]
    fn excerpts_respect_character_boundaries() {
        let text = format!("{}Acme Media{}", "é".repeat(100), "é".repeat(100));
        let start = text.find("Acme").expect("start");
        let snippet = excerpt(&text, start, start + 10);
        assert!(snippet.contains("Acme Media"));
    }
    fn funding_record(
        funder_entity_id: &str,
        funder_name: &str,
        document_type: &str,
        claim_status: &str,
        source_class: &str,
    ) -> FundingEvidenceRecord {
        FundingEvidenceRecord {
            claim_id: format!("claim:{funder_entity_id}"),
            subject_entity_id: "outlet".to_owned(),
            funder_entity_id: funder_entity_id.to_owned(),
            funder_name: funder_name.to_owned(),
            claim_status: claim_status.to_owned(),
            document_type: document_type.to_owned(),
            source_class: source_class.to_owned(),
            source_url: format!("https://evidence.example/{funder_entity_id}"),
            qualifiers: sqlx::types::Json(json!({})),
        }
    }

    #[test]
    fn funder_overlap_emits_provenance_and_distinguishes_foreign_principals() {
        let evidence = vec![
            funding_record(
                "entity:grantor",
                "Northstar Foundation",
                "grant_award",
                "accepted",
                "government_record",
            ),
            funding_record(
                "entity:principal",
                "Republic of Arcadia",
                "fara_supplemental_payment",
                "candidate",
                "fara_record",
            ),
        ];
        let text =
            "Northstar Foundation funded this outlet. Republic of Arcadia paid for advocacy.";
        let signals = funding_overlap(text, &evidence);

        assert_eq!(signals.len(), 2);
        assert_eq!(signals[0].kind, "funder_overlap");
        assert_eq!(signals[0].tier, "verified");
        assert_eq!(
            signals[0].source_url.as_deref(),
            Some("https://evidence.example/entity:grantor")
        );
        assert_eq!(
            &text[signals[0].start..signals[0].end],
            "Northstar Foundation"
        );
        assert_eq!(signals[1].kind, "foreign_principal");
        assert_eq!(signals[1].tier, "cited");
        assert_eq!(signals[1].evidence_source, "fara_record");
        assert_eq!(
            &text[signals[1].start..signals[1].end],
            "Republic of Arcadia"
        );
    }

    #[test]
    fn country_mentions_resolve_iso3_and_unavailable_explains_coverage_limits() {
        let countries = mentioned_countries("France and Germany discussed a trade agreement.");
        assert_eq!(
            countries
                .iter()
                .map(|(iso2, iso3, name)| (iso2.as_str(), iso3.as_str(), name.as_str()))
                .collect::<Vec<_>>(),
            vec![("DE", "DEU", "Germany"), ("FR", "FRA", "France")]
        );
        let unavailable = unavailable();
        assert!(unavailable.iter().any(|item| {
            item.kind == "country_context" && item.reason.contains("last 90 days")
        }));
        assert!(unavailable.iter().any(|item| {
            item.kind == "trade_commodity_context" && item.reason.contains("not loaded")
        }));
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn country_context_uses_recent_economic_events_between_mentioned_countries(
        pool: sqlx::SqlitePool,
    ) {
        let database = thesis_db::Database::from_pool(pool.clone());
        let now = Utc::now().naive_utc();
        for (gdelt_id, actor1, actor2, event_code, published_at) in [
            ("disclosure-context-valid", "FRA", "DEU", "17", now),
            ("disclosure-context-unmentioned", "FRA", "USA", "17", now),
            ("disclosure-context-non-economic", "FRA", "DEU", "03", now),
            (
                "disclosure-context-old",
                "FRA",
                "DEU",
                "17",
                (Utc::now() - Duration::days(100)).naive_utc(),
            ),
        ] {
            sqlx::query(
                "INSERT INTO gdelt_events \
                 (gdelt_id, title, url, event_root_code, actor1_country, actor2_country, published_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(gdelt_id)
            .bind(format!("Context {gdelt_id}"))
            .bind(format!("https://events.example/{gdelt_id}"))
            .bind(event_code)
            .bind(actor1)
            .bind(actor2)
            .bind(published_at)
            .execute(&pool)
            .await
            .expect("insert GDELT event");
        }

        let signals = country_context(
            &database,
            "France and Germany announced a bilateral trade agreement.",
        )
        .await
        .expect("country context query");
        assert_eq!(signals.len(), 1);
        assert_eq!(signals[0].kind, "country_context");
        assert_eq!(signals[0].entity_id, "country:FR:DE");
        assert_eq!(signals[0].entity_name, "France and Germany");
        assert_eq!(
            signals[0].source_url.as_deref(),
            Some("https://events.example/disclosure-context-valid")
        );
        assert!(signals[0].excerpt.contains("disclosure-context-valid"));
        assert_eq!(signals[0].denominator, 1);
    }
}
