//! Entity profiles: for entities with a Wikidata item, store the reader-facing context a profile
//! page shows (description, a Commons image with its credit line, key facts, the English Wikipedia
//! intro). This is description, not evidence: ownership and funding stay in the evidence spine.
//! Images are hotlinked from Commons with attribution and never copied.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{Database, EntityProfileWrite, ProfileFact};

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::wikidata_api::{self, Failure};

pub(crate) const PROFILE_JOB: JobSpec = JobSpec {
    name: "wikidata_entity_profiles",
    start_delay: Duration::from_secs(300),
    every: Duration::from_secs(900),
    timeout: Duration::from_secs(900),
    backoff_initial: Duration::from_secs(300),
    backoff_max: Duration::from_secs(7_200),
};

const COMMONS_API: &str = "https://commons.wikimedia.org/w/api.php";
const WIKIPEDIA_API: &str = "https://en.wikipedia.org/w/api.php";
/// Items per run; `wbgetentities` and Commons accept 50 ids or titles per request.
const BATCH: i64 = 50;
/// TextExtracts returns intro extracts for at most 20 pages per request.
const EXTRACT_BATCH: usize = 20;
/// A profile is read again after this many days.
const STALE_DAYS: i32 = 30;
/// Item-valued facts keep at most this many values.
const MAX_VALUES: usize = 5;
/// Longest stored Wikipedia intro, cut at a sentence end.
const MAX_EXTRACT_CHARS: usize = 900;
const THUMB_WIDTH: &str = "320";

#[derive(Clone, Copy, Debug, PartialEq)]
enum FactKind {
    Item,
    Time,
}

/// Facts shown on profiles, in display order. People and organizations use different ones; an
/// item simply lacks the properties that do not apply to it.
const FACTS: [(&str, &str, FactKind); 10] = [
    ("P569", "Born", FactKind::Time),
    ("P570", "Died", FactKind::Time),
    ("P27", "Citizenship", FactKind::Item),
    ("P106", "Occupation", FactKind::Item),
    ("P108", "Employer", FactKind::Item),
    ("P39", "Position held", FactKind::Item),
    ("P571", "Founded", FactKind::Time),
    ("P17", "Country", FactKind::Item),
    ("P159", "Headquarters", FactKind::Item),
    ("P452", "Industry", FactKind::Item),
];

/// What one Wikidata item gives before labels, image credits and extracts are looked up.
#[derive(Debug, Default, PartialEq)]
struct ParsedItem {
    /// A display name: the English or language-neutral label, else the English Wikipedia title.
    name: Option<String>,
    description: Option<String>,
    image_file: Option<String>,
    website: Option<String>,
    enwiki_title: Option<String>,
    /// `(property, label, values)`; item values are QIDs until labelled.
    facts: Vec<(&'static str, &'static str, FactKind, Vec<String>)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct ImageCredit {
    thumb_url: Option<String>,
    page_url: Option<String>,
    artist: Option<String>,
    license: Option<String>,
}

fn language_text<'a>(entity: &'a Value, field: &str) -> Option<&'a str> {
    ["en", "mul"]
        .into_iter()
        .find_map(|language| entity[field][language]["value"].as_str())
}

/// Main values of a property's statements, best rank first, deprecated ones dropped.
fn main_values<'a>(claims: &'a Value, property: &str) -> Vec<&'a Value> {
    let statements: Vec<&Value> = claims[property]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|statement| statement["rank"].as_str() != Some("deprecated"))
        .collect();
    let preferred: Vec<&Value> = statements
        .iter()
        .copied()
        .filter(|statement| statement["rank"].as_str() == Some("preferred"))
        .collect();
    let chosen = if preferred.is_empty() {
        statements
    } else {
        preferred
    };
    chosen
        .into_iter()
        .map(|statement| &statement["mainsnak"]["datavalue"]["value"])
        .filter(|value| !value.is_null())
        .collect()
}

/// A Wikidata time value at its stated precision: day, month or year.
fn format_time(value: &Value) -> Option<String> {
    let time = value["time"].as_str()?;
    let (sign, rest) = time.split_at(1);
    let date = rest.split('T').next()?;
    let mut parts = date.split('-');
    let year = parts.next()?.trim_start_matches('0');
    let month = parts.next().unwrap_or("00");
    let day = parts.next().unwrap_or("00");
    let era = if sign == "-" { " BCE" } else { "" };
    Some(match value["precision"].as_u64() {
        Some(11) if day != "00" => format!("{year}-{month}-{day}{era}"),
        Some(10) if month != "00" => format!("{year}-{month}{era}"),
        _ => format!("{year}{era}"),
    })
}

fn fact_values(claims: &Value, property: &str, kind: FactKind) -> Vec<String> {
    let values = main_values(claims, property).into_iter();
    let mut out: Vec<String> = match kind {
        FactKind::Item => values
            .filter_map(|value| value["id"].as_str().map(str::to_owned))
            .collect(),
        FactKind::Time => values.filter_map(format_time).take(1).collect(),
    };
    out.dedup();
    out.truncate(MAX_VALUES);
    out
}

/// Some items carry no English or language-neutral label (ARD, Y Combinator), yet have an English
/// Wikipedia article whose title names them; its disambiguation suffix is dropped.
fn display_name(entity: &Value) -> Option<String> {
    if let Some(label) = language_text(entity, "labels") {
        return Some(label.to_owned());
    }
    let title = entity["sitelinks"]["enwiki"]["title"].as_str()?;
    let name = match title.rsplit_once(" (") {
        Some((name, suffix)) if suffix.ends_with(')') => name,
        _ => title,
    };
    Some(name.to_owned())
}

fn parse_item(entity: &Value) -> ParsedItem {
    let claims = &entity["claims"];
    let first_string = |property: &str| {
        main_values(claims, property)
            .first()
            .and_then(|value| value.as_str())
            .map(str::to_owned)
    };
    ParsedItem {
        name: display_name(entity),
        description: language_text(entity, "descriptions").map(str::to_owned),
        image_file: first_string("P18"),
        website: first_string("P856"),
        enwiki_title: entity["sitelinks"]["enwiki"]["title"]
            .as_str()
            .map(str::to_owned),
        facts: FACTS
            .iter()
            .map(|(property, label, kind)| {
                (
                    *property,
                    *label,
                    *kind,
                    fact_values(claims, property, *kind),
                )
            })
            .filter(|(.., values)| !values.is_empty())
            .collect(),
    }
}

/// Entities keyed by the id that was asked for, following Wikidata's redirects.
fn entities_by_requested_id(response: &Value) -> BTreeMap<String, Value> {
    let mut found = BTreeMap::new();
    for (id, entity) in response["entities"].as_object().into_iter().flatten() {
        if entity.get("missing").is_some() {
            continue;
        }
        found.insert(id.clone(), entity.clone());
        if let Some(from) = entity["redirects"]["from"].as_str() {
            found.insert(from.to_owned(), entity.clone());
        }
    }
    found
}

/// Title rewrites a MediaWiki query reports (`normalized`, then `redirects`), applied in order.
fn resolve_title(query: &Value, title: &str) -> String {
    ["normalized", "redirects"]
        .into_iter()
        .fold(title.to_owned(), |current, key| {
            query[key]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry["from"].as_str() == Some(current.as_str()))
                .and_then(|entry| entry["to"].as_str())
                .map_or(current, str::to_owned)
        })
}

/// Pages of a MediaWiki `query` response keyed by title.
fn pages_by_title(query: &Value) -> BTreeMap<String, &Value> {
    query["pages"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, page)| Some((page["title"].as_str()?.to_owned(), page)))
        .collect()
}

/// Plain text of a Commons metadata field, which is often HTML (an artist's user-page link).
fn strip_html(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut in_tag = false;
    for character in raw.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn image_credit(page: &Value) -> ImageCredit {
    let info = &page["imageinfo"][0];
    let meta = |key: &str| {
        info["extmetadata"][key]["value"]
            .as_str()
            .map(strip_html)
            .filter(|text| !text.is_empty())
    };
    ImageCredit {
        thumb_url: info["thumburl"].as_str().map(str::to_owned),
        page_url: info["descriptionurl"].as_str().map(str::to_owned),
        artist: meta("Artist"),
        license: meta("LicenseShortName"),
    }
}

/// An intro cut to at most `MAX_EXTRACT_CHARS`, ending at the last full sentence that fits.
fn trim_extract(extract: &str) -> Option<String> {
    let text = extract.split("\n").next().unwrap_or("").trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() <= MAX_EXTRACT_CHARS {
        return Some(text.to_owned());
    }
    let cut: String = text.chars().take(MAX_EXTRACT_CHARS).collect();
    let end = cut.rfind(". ").map_or(cut.len(), |index| index + 1);
    Some(cut[..end].trim().to_owned())
}

fn label_facts(
    facts: &[(&'static str, &'static str, FactKind, Vec<String>)],
    labels: &BTreeMap<String, String>,
) -> Vec<ProfileFact> {
    facts
        .iter()
        .map(|(property, label, kind, values)| ProfileFact {
            property: (*property).to_owned(),
            label: (*label).to_owned(),
            values: values
                .iter()
                .filter_map(|value| match kind {
                    FactKind::Item => labels.get(value).cloned(),
                    FactKind::Time => Some(value.clone()),
                })
                .collect(),
        })
        .filter(|fact| !fact.values.is_empty())
        .collect()
}

#[derive(Default)]
struct Tally {
    stored: u64,
    with_image: u64,
    with_extract: u64,
    failed_requests: u64,
    limited: bool,
}

/// Run one request; a rate limit ends the run's lookups, another failure is counted and skipped.
async fn request(
    http: &Client,
    api: &str,
    params: &[(&str, &str)],
    tally: &mut Tally,
) -> Option<Value> {
    if tally.limited {
        return None;
    }
    match wikidata_api::get_from(http, api, params).await {
        Ok(value) => Some(value),
        Err(Failure::RateLimited(_)) => {
            tally.limited = true;
            None
        }
        Err(Failure::Other(message)) => {
            tracing::warn!(%message, api, "entity profile lookup failed");
            tally.failed_requests += 1;
            None
        }
    }
}

async fn fetch_items(
    http: &Client,
    qids: &[String],
    tally: &mut Tally,
) -> Option<BTreeMap<String, Value>> {
    let ids = qids.join("|");
    let response = request(
        http,
        wikidata_api::API,
        &[
            ("action", "wbgetentities"),
            ("ids", &ids),
            ("props", "labels|descriptions|claims|sitelinks"),
            ("languages", "en|mul"),
            ("sitefilter", "enwiki"),
        ],
        tally,
    )
    .await?;
    Some(entities_by_requested_id(&response))
}

async fn fetch_labels(
    http: &Client,
    qids: BTreeSet<String>,
    tally: &mut Tally,
) -> BTreeMap<String, String> {
    let qids: Vec<String> = qids.into_iter().collect();
    let mut labels = BTreeMap::new();
    for chunk in qids.chunks(BATCH as usize) {
        let ids = chunk.join("|");
        let params = [
            ("action", "wbgetentities"),
            ("ids", ids.as_str()),
            ("props", "labels"),
            ("languages", "en|mul"),
        ];
        let Some(response) = request(http, wikidata_api::API, &params, tally).await else {
            continue;
        };
        for (id, entity) in entities_by_requested_id(&response) {
            if let Some(label) = language_text(&entity, "labels") {
                labels.insert(id, label.to_owned());
            }
        }
    }
    labels
}

async fn fetch_image_credits(
    http: &Client,
    files: BTreeSet<String>,
    tally: &mut Tally,
) -> BTreeMap<String, ImageCredit> {
    let mut credits = BTreeMap::new();
    let titles: Vec<String> = files.iter().map(|file| format!("File:{file}")).collect();
    for chunk in titles.chunks(BATCH as usize) {
        let joined = chunk.join("|");
        let params = [
            ("action", "query"),
            ("prop", "imageinfo"),
            ("iiprop", "url|extmetadata"),
            ("iiurlwidth", THUMB_WIDTH),
            ("iiextmetadatafilter", "Artist|LicenseShortName"),
            ("titles", joined.as_str()),
        ];
        let Some(response) = request(http, COMMONS_API, &params, tally).await else {
            continue;
        };
        let pages = pages_by_title(&response["query"]);
        for title in chunk {
            let resolved = resolve_title(&response["query"], title);
            if let Some(page) = pages.get(&resolved) {
                credits.insert(
                    title.trim_start_matches("File:").to_owned(),
                    image_credit(page),
                );
            }
        }
    }
    credits
}

async fn fetch_extracts(
    http: &Client,
    titles: BTreeSet<String>,
    tally: &mut Tally,
) -> BTreeMap<String, String> {
    let titles: Vec<String> = titles.into_iter().collect();
    let mut extracts = BTreeMap::new();
    for chunk in titles.chunks(EXTRACT_BATCH) {
        let joined = chunk.join("|");
        let params = [
            ("action", "query"),
            ("prop", "extracts"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("exlimit", "20"),
            ("redirects", "1"),
            ("titles", joined.as_str()),
        ];
        let Some(response) = request(http, WIKIPEDIA_API, &params, tally).await else {
            continue;
        };
        let pages = pages_by_title(&response["query"]);
        for title in chunk {
            let resolved = resolve_title(&response["query"], title);
            let extract = pages
                .get(&resolved)
                .and_then(|page| page["extract"].as_str())
                .and_then(trim_extract);
            if let Some(extract) = extract {
                extracts.insert(title.clone(), extract);
            }
        }
    }
    extracts
}

/// Everything looked up for one batch, keyed for assembly.
struct Lookups {
    labels: BTreeMap<String, String>,
    credits: BTreeMap<String, ImageCredit>,
    extracts: BTreeMap<String, String>,
}

fn assemble(
    entity_id: &str,
    qid: &str,
    item: &ParsedItem,
    lookups: &Lookups,
) -> EntityProfileWrite {
    let credit = item
        .image_file
        .as_ref()
        .and_then(|file| lookups.credits.get(file))
        .cloned()
        .unwrap_or_default();
    EntityProfileWrite {
        entity_id: entity_id.to_owned(),
        qid: qid.to_owned(),
        description: item.description.clone(),
        image_file: item.image_file.clone(),
        image_thumb_url: credit.thumb_url,
        image_page_url: credit.page_url,
        image_artist: credit.artist,
        image_license: credit.license,
        facts: label_facts(&item.facts, &lookups.labels),
        official_website: item.website.clone(),
        wikipedia_title: item.enwiki_title.clone(),
        wikipedia_extract: item
            .enwiki_title
            .as_ref()
            .and_then(|title| lookups.extracts.get(title))
            .cloned(),
    }
}

async fn look_up(
    http: &Client,
    items: &BTreeMap<String, ParsedItem>,
    tally: &mut Tally,
) -> Lookups {
    let referenced: BTreeSet<String> = items
        .values()
        .flat_map(|item| item.facts.iter())
        .filter(|(_, _, kind, _)| matches!(kind, FactKind::Item))
        .flat_map(|(.., values)| values.iter().cloned())
        .collect();
    let files = items
        .values()
        .filter_map(|item| item.image_file.clone())
        .collect();
    let titles = items
        .values()
        .filter_map(|item| item.enwiki_title.clone())
        .collect();
    Lookups {
        labels: fetch_labels(http, referenced, tally).await,
        credits: fetch_image_credits(http, files, tally).await,
        extracts: fetch_extracts(http, titles, tally).await,
    }
}

fn retryable(error: thesis_db::sqlx::Error) -> JobError {
    JobError {
        message: error.to_string(),
        retryable: true,
    }
}

pub(crate) async fn profile_run(database: Database, http: Client) -> Result<JobReport, JobError> {
    let due = database
        .entities_needing_profile(STALE_DAYS, BATCH)
        .await
        .map_err(retryable)?;
    if due.is_empty() {
        return Ok(JobReport::skipped(
            "every entity with a Wikidata item has a recent profile",
        ));
    }
    let mut tally = Tally::default();
    let qids: Vec<String> = due.iter().map(|(_, qid)| qid.clone()).collect();
    let Some(entities) = fetch_items(&http, &qids, &mut tally).await else {
        return Err(JobError {
            message: "Wikidata did not return the batch of items".to_owned(),
            retryable: true,
        });
    };
    let items: BTreeMap<String, ParsedItem> = entities
        .iter()
        .map(|(qid, entity)| (qid.clone(), parse_item(entity)))
        .collect();
    let lookups = look_up(&http, &items, &mut tally).await;
    if tally.limited {
        // Store nothing half-built; the batch is read again on the next run.
        let mut report = JobReport::success(json!({ "stored": 0 }));
        report.status = thesis_db::JobRunStatus::Partial;
        report.detail =
            Some("Wikimedia rate-limited the lookups; the batch waits for the next run".to_owned());
        return Ok(report);
    }
    let empty = ParsedItem::default();
    for (entity_id, qid) in &due {
        let item = items.get(qid).unwrap_or(&empty);
        let profile = assemble(entity_id, qid, item, &lookups);
        if let Some(name) = &item.name {
            database
                .replace_placeholder_name(entity_id, qid, name)
                .await
                .map_err(retryable)?;
        }
        tally.with_image += u64::from(profile.image_thumb_url.is_some());
        tally.with_extract += u64::from(profile.wikipedia_extract.is_some());
        database
            .store_entity_profile(&profile)
            .await
            .map_err(retryable)?;
        tally.stored += 1;
    }
    Ok(JobReport::success(json!({
        "stored": tally.stored,
        "with_image": tally.with_image,
        "with_extract": tally.with_extract,
        "failed_requests": tally.failed_requests,
    })))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{format_time, parse_item, resolve_title, strip_html, trim_extract, FactKind};

    #[test]
    fn time_values_keep_their_precision() {
        assert_eq!(
            format_time(&json!({ "time": "+1931-03-11T00:00:00Z", "precision": 11 })).as_deref(),
            Some("1931-03-11")
        );
        assert_eq!(
            format_time(&json!({ "time": "+1979-00-00T00:00:00Z", "precision": 9 })).as_deref(),
            Some("1979")
        );
        assert_eq!(
            format_time(&json!({ "time": "-0044-03-15T00:00:00Z", "precision": 11 })).as_deref(),
            Some("44-03-15 BCE")
        );
    }

    #[test]
    fn an_item_gives_description_image_facts_and_enwiki_title() {
        let entity = json!({
            "descriptions": { "en": { "value": "media proprietor" } },
            "sitelinks": { "enwiki": { "title": "Rupert Murdoch" } },
            "claims": {
                "P18": [{ "rank": "normal", "mainsnak": { "datavalue": { "value": "Murdoch.jpg" } } }],
                "P569": [{ "rank": "normal", "mainsnak": { "datavalue": { "value": { "time": "+1931-03-11T00:00:00Z", "precision": 11 } } } }],
                "P27": [
                    { "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": "Q408" } } } },
                    { "rank": "deprecated", "mainsnak": { "datavalue": { "value": { "id": "Q145" } } } },
                    { "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": "Q30" } } } }
                ]
            }
        });
        let item = parse_item(&entity);
        assert_eq!(item.description.as_deref(), Some("media proprietor"));
        assert_eq!(item.image_file.as_deref(), Some("Murdoch.jpg"));
        assert_eq!(item.enwiki_title.as_deref(), Some("Rupert Murdoch"));
        assert_eq!(
            item.facts,
            vec![
                (
                    "P569",
                    "Born",
                    FactKind::Time,
                    vec!["1931-03-11".to_owned()]
                ),
                (
                    "P27",
                    "Citizenship",
                    FactKind::Item,
                    vec!["Q408".to_owned(), "Q30".to_owned()]
                ),
            ]
        );
    }

    #[test]
    fn an_unlabelled_item_is_named_by_its_wikipedia_title() {
        let labelled = json!({ "labels": { "mul": { "value": "ARD" } } });
        let titled = json!({ "sitelinks": { "enwiki": { "title": "ARD (broadcaster)" } } });
        let plain = json!({ "sitelinks": { "enwiki": { "title": "Y Combinator" } } });
        assert_eq!(super::display_name(&labelled).as_deref(), Some("ARD"));
        assert_eq!(super::display_name(&titled).as_deref(), Some("ARD"));
        assert_eq!(super::display_name(&plain).as_deref(), Some("Y Combinator"));
        assert_eq!(super::display_name(&json!({})), None);
    }

    #[test]
    fn titles_follow_normalization_then_redirects() {
        let query = json!({
            "normalized": [{ "from": "File:a_b.jpg", "to": "File:A b.jpg" }],
            "redirects": [{ "from": "File:A b.jpg", "to": "File:C.jpg" }]
        });
        assert_eq!(resolve_title(&query, "File:a_b.jpg"), "File:C.jpg");
        assert_eq!(resolve_title(&query, "File:other.jpg"), "File:other.jpg");
    }

    #[test]
    fn credits_and_extracts_are_plain_and_bounded() {
        assert_eq!(
            strip_html("<a href=\"//commons\">Jane  Doe</a>\n(photographer)"),
            "Jane Doe (photographer)"
        );
        assert_eq!(
            trim_extract("First line.\nSecond paragraph.").as_deref(),
            Some("First line.")
        );
        let long = "Sentence one is here. ".repeat(60);
        let trimmed = trim_extract(&long).expect("extract");
        assert!(trimmed.len() <= 900 && trimmed.ends_with('.'));
        assert_eq!(trim_extract("  "), None);
    }
}
