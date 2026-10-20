#[path = "organization_identity.rs"]
mod identity;
#[path = "organization_wikipedia.rs"]
mod wikipedia;

use identity::{official_site_matches, resolve_wikidata};
use wikipedia::search_wikipedia;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use thesis_api::entity_research::OrganizationResearchResponse;
use thesis_ingest::sec_facts::{first_sec_fact, latest_sec_fact};

use crate::providers::SafeHttpFetcher;

use super::http::{api_url, get_json};
use super::normalize::normalize_organization_name;

const WIKIPEDIA_API: &str = "https://en.wikipedia.org/w/api.php";
const WIKIDATA_API: &str = "https://www.wikidata.org/w/api.php";
const PROPUBLICA_API: &str = "https://projects.propublica.org/nonprofits/api/v2";
const SEC_TICKERS_URL: &str = "https://www.sec.gov/files/company_tickers.json";

#[derive(Clone, Debug)]
pub(super) struct OrganizationFacts {
    pub(super) response: OrganizationResearchResponse,
    pub(super) description: Option<String>,
    /// Wikidata item URL. Python keeps it in the internal org dict but the
    /// public `OrganizationResearchResponse` schema does not expose it.
    pub(super) wikidata_url: Option<String>,
}

pub(super) async fn research_organization(
    fetcher: &SafeHttpFetcher,
    name: String,
    website: Option<String>,
) -> OrganizationFacts {
    let normalized_name = normalize_organization_name(&name);
    let (nonprofit, wikidata) = tokio::join!(
        search_propublica(fetcher, &name),
        resolve_wikidata(fetcher, &name),
    );
    let sec = if normalized_name.is_empty() {
        None
    } else {
        search_sec(fetcher, &normalized_name).await
    };
    let wikidata = match wikidata {
        Some(candidate) => fetch_wikidata(fetcher, &candidate)
            .await
            .filter(|data| {
                official_site_matches(website.as_deref(), data.official_website.as_deref())
            })
            .map(|data| (candidate, data)),
        None => None,
    };
    let (wikidata_url, wikidata) = match wikidata {
        Some((qid, data)) => (
            Some(format!("https://www.wikidata.org/wiki/{qid}")),
            Some(data),
        ),
        None => (None, None),
    };
    let wikipedia = search_wikipedia(
        fetcher,
        &name,
        wikidata
            .as_ref()
            .and_then(|data| data.wikipedia_title.as_deref()),
    )
    .await;

    let mut result = OrganizationResearchResponse {
        id: None,
        name: name.clone(),
        normalized_name: Some(normalized_name),
        org_type: None,
        parent_org: None,
        ownership_percentage: None,
        funding_type: None,
        funding_sources: Vec::new(),
        major_advertisers: Vec::new(),
        ein: None,
        annual_revenue: None,
        top_donors: Vec::new(),
        media_bias_rating: None,
        factual_reporting: None,
        wikipedia_url: None,
        website: website.clone(),
        owned_by: Vec::new(),
        parent_orgs: Vec::new(),
        part_of: Vec::new(),
        subsidiaries: Vec::new(),
        headquarters: Vec::new(),
        inception: None,
        official_website: None,
        cik: None,
        conflict_flags: Vec::new(),
        research_sources: Some(Vec::new()),
        research_confidence: Some("low".to_owned()),
        cached: false,
    };
    let description = wikipedia.and_then(|wikipedia| {
        result.parent_org = wikipedia.parent;
        result.funding_type = wikipedia.funding_type;
        result.wikipedia_url = wikipedia.url;
        record_source(&mut result, "wikipedia", "medium");
        wikipedia.description
    });
    if let Some(wikidata) = wikidata {
        merge_wikidata(&mut result, wikidata);
    }
    if let Some(nonprofit) = nonprofit {
        merge_nonprofit(&mut result, nonprofit);
    }
    if let Some(sec) = sec {
        merge_sec(&mut result, sec);
    }

    OrganizationFacts {
        response: result,
        description,
        wikidata_url,
    }
}

fn merge_wikidata(result: &mut OrganizationResearchResponse, wikidata: WikidataData) {
    result.owned_by = wikidata.owned_by;
    result.parent_orgs = wikidata.parent_orgs;
    result.part_of = wikidata.part_of;
    result.headquarters = wikidata.headquarters;
    result.subsidiaries = wikidata.subsidiaries;
    result.inception = wikidata.inception;
    result.official_website = wikidata.official_website;
    result.org_type = result.org_type.take().or(wikidata.org_type);
    if result.parent_org.is_none() {
        result.parent_org = result.parent_orgs.first().cloned();
    }
    result.ownership_percentage = result
        .ownership_percentage
        .take()
        .or(wikidata.ownership_percentage);
    result.website = result
        .website
        .take()
        .or_else(|| result.official_website.clone());
    record_source(result, "wikidata", "medium");
}

fn merge_nonprofit(result: &mut OrganizationResearchResponse, nonprofit: NonprofitData) {
    if result.funding_type.as_deref() == Some("commercial")
        || matches!(result.org_type.as_deref(), Some("human" | "person"))
    {
        return;
    }
    result.ein = nonprofit.ein;
    result.annual_revenue = nonprofit.annual_revenue;
    result
        .funding_type
        .get_or_insert_with(|| "non-profit".to_owned());
    record_source(result, "propublica", "high");
}

fn merge_sec(result: &mut OrganizationResearchResponse, sec: SecData) {
    result.cik = Some(sec.cik);
    result.ein = result.ein.take().or(sec.ein);
    if !sec.tickers.is_empty() {
        result
            .funding_type
            .get_or_insert_with(|| "commercial".to_owned());
        result
            .org_type
            .get_or_insert_with(|| "public company".to_owned());
    }
    result.annual_revenue = result
        .annual_revenue
        .take()
        .or(sec.revenue)
        .or(sec.total_assets);
    record_source(result, "sec_edgar", "medium");
}

#[derive(Default)]
struct NonprofitData {
    ein: Option<String>,
    annual_revenue: Option<String>,
}

async fn search_propublica(fetcher: &SafeHttpFetcher, name: &str) -> Option<NonprofitData> {
    let endpoint = format!("{PROPUBLICA_API}/search.json");
    let search_url = api_url(&endpoint, &[("q", name)]);
    let search = get_json(fetcher, &search_url).await?;
    let organizations = search.get("organizations")?.as_array()?;
    let ein = unique_nonprofit_ein(organizations, name)?;
    if ein.is_empty() {
        return None;
    }
    let org_url = format!("{PROPUBLICA_API}/organizations/{ein}.json");
    let Some(record) = get_json(fetcher, &org_url).await else {
        return Some(NonprofitData {
            ein: Some(ein),
            annual_revenue: None,
        });
    };
    let latest = record
        .get("filings_with_data")
        .and_then(Value::as_array)
        .and_then(|filings| filings.first());
    Some(NonprofitData {
        ein: Some(ein),
        annual_revenue: latest
            .and_then(|filing| filing.get("totrevenue"))
            .and_then(value_string),
    })
}

fn value_string(value: &Value) -> Option<String> {
    if value.is_null() {
        None
    } else {
        Some(
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string()),
        )
    }
}

fn nonprofit_name_matches(raw_query: &str, candidate: &str) -> bool {
    let query = normalize_organization_name(raw_query);
    !query.is_empty() && query == normalize_organization_name(candidate)
}

fn unique_nonprofit_ein(organizations: &[Value], name: &str) -> Option<String> {
    let mut candidates = organizations
        .iter()
        .filter(|item| {
            item.get("name")
                .and_then(Value::as_str)
                .is_some_and(|candidate| nonprofit_name_matches(name, candidate))
        })
        .filter_map(|item| item.get("ein").and_then(value_string));
    let first = candidates.next()?;
    candidates.all(|ein| ein == first).then_some(first)
}

#[derive(Default)]
struct SecData {
    cik: String,
    ein: Option<String>,
    tickers: Vec<String>,
    revenue: Option<String>,
    total_assets: Option<String>,
}

async fn search_sec(fetcher: &SafeHttpFetcher, normalized_name: &str) -> Option<SecData> {
    let tickers = get_json(fetcher, SEC_TICKERS_URL).await?;
    let entries = tickers.as_object()?;
    let exact = entries.values().find(|entry| {
        entry
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|title| normalize_organization_name(title) == normalized_name)
    });
    let candidate = exact.or_else(|| {
        entries
            .values()
            .filter_map(|entry| {
                let title = entry.get("title")?.as_str()?;
                let score = token_overlap(normalized_name, &normalize_organization_name(title));
                (score > 0.7).then_some((score, entry))
            })
            .max_by(|left, right| left.0.total_cmp(&right.0))
            .map(|(_, entry)| entry)
    })?;
    let cik_value = candidate.get("cik_str")?.as_u64()?;
    let cik = format!("{cik_value:010}");
    let submissions_url = format!("https://data.sec.gov/submissions/CIK{cik}.json");
    let submissions = get_json(fetcher, &submissions_url).await;
    let facts_url = format!("https://data.sec.gov/api/xbrl/companyfacts/CIK{cik}.json");
    let facts = get_json(fetcher, &facts_url).await;
    let gaap = facts
        .as_ref()
        .and_then(|facts| facts.get("facts"))
        .and_then(|facts| facts.get("us-gaap"));
    Some(SecData {
        cik,
        ein: submissions
            .as_ref()
            .and_then(|submissions| submissions.get("ein"))
            .and_then(value_string),
        tickers: submissions
            .as_ref()
            .and_then(|submissions| submissions.get("tickers"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        revenue: gaap.and_then(|gaap| {
            first_sec_fact(
                gaap,
                &[
                    "RevenueFromContractWithCustomerExcludingAssessedTax",
                    "Revenues",
                    "SalesRevenueNet",
                ],
            )
        }),
        total_assets: gaap.and_then(|gaap| latest_sec_fact(gaap, "Assets")),
    })
}

#[derive(Default)]
struct WikidataData {
    owned_by: Vec<String>,
    parent_orgs: Vec<String>,
    part_of: Vec<String>,
    headquarters: Vec<String>,
    subsidiaries: Vec<String>,
    org_type: Option<String>,
    ownership_percentage: Option<String>,
    inception: Option<String>,
    official_website: Option<String>,
    wikipedia_title: Option<String>,
}

async fn fetch_wikidata(fetcher: &SafeHttpFetcher, qid: &str) -> Option<WikidataData> {
    let url = api_url(
        WIKIDATA_API,
        &[
            ("action", "wbgetentities"),
            ("ids", qid),
            ("props", "claims|labels|descriptions|sitelinks"),
            ("format", "json"),
            ("formatversion", "2"),
            ("languages", "en"),
        ],
    );
    let response = get_json(fetcher, &url).await?;
    let entity = response.get("entities")?.get(qid)?;
    let claims = entity.get("claims")?;
    let properties = ["P127", "P749", "P361", "P159", "P355", "P31"];
    let ids: BTreeSet<String> = properties
        .iter()
        .flat_map(|property| claim_item_ids(claims, property))
        .collect();
    let labels = fetch_labels(fetcher, &ids).await;
    let owned_by = claim_labels(claims, "P127", &labels);
    let parent_orgs = claim_labels(claims, "P749", &labels);
    let part_of = claim_labels(claims, "P361", &labels);
    let headquarters = claim_labels(claims, "P159", &labels);
    let subsidiaries = claim_labels(claims, "P355", &labels);
    let org_type = claim_labels(claims, "P31", &labels).into_iter().next();
    let inception = claim_value(claims, "P571", "time");
    let official_website = claim_string(claims, "P856");
    Some(WikidataData {
        owned_by,
        parent_orgs,
        part_of,
        headquarters,
        subsidiaries,
        org_type,
        ownership_percentage: None,
        inception,
        official_website,
        wikipedia_title: entity
            .get("sitelinks")
            .and_then(|links| links.get("enwiki"))
            .and_then(|link| link.get("title"))
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

async fn fetch_labels(
    fetcher: &SafeHttpFetcher,
    ids: &BTreeSet<String>,
) -> BTreeMap<String, String> {
    if ids.is_empty() {
        return BTreeMap::new();
    }
    let joined = ids.iter().cloned().collect::<Vec<_>>().join("|");
    let url = api_url(
        WIKIDATA_API,
        &[
            ("action", "wbgetentities"),
            ("ids", &joined),
            ("props", "labels"),
            ("format", "json"),
            ("formatversion", "2"),
            ("languages", "en"),
        ],
    );
    let Some(response) = get_json(fetcher, &url).await else {
        return BTreeMap::new();
    };
    response
        .get("entities")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|entities| entities.values())
        .filter_map(|entity| {
            Some((
                entity.get("id")?.as_str()?.to_owned(),
                entity
                    .get("labels")?
                    .get("en")?
                    .get("value")?
                    .as_str()?
                    .to_owned(),
            ))
        })
        .collect()
}

fn claim_item_ids(claims: &Value, property: &str) -> Vec<String> {
    claims
        .get(property)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|claim| {
            claim
                .get("mainsnak")?
                .get("datavalue")?
                .get("value")?
                .get("id")?
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

fn claim_labels(claims: &Value, property: &str, labels: &BTreeMap<String, String>) -> Vec<String> {
    claim_item_ids(claims, property)
        .into_iter()
        .filter_map(|id| labels.get(&id).cloned())
        .collect()
}

fn claim_string(claims: &Value, property: &str) -> Option<String> {
    let value = claims
        .get(property)?
        .as_array()?
        .first()?
        .get("mainsnak")?
        .get("datavalue")?
        .get("value")?;
    value.as_str().map(str::to_owned)
}

fn claim_value(claims: &Value, property: &str, key: &str) -> Option<String> {
    claims
        .get(property)?
        .as_array()?
        .first()?
        .get("mainsnak")?
        .get("datavalue")?
        .get("value")?
        .get(key)?
        .as_str()
        .map(str::to_owned)
}

fn extract_parent(text: &str) -> Option<String> {
    [
        "owned by ",
        "subsidiary of ",
        "parent company is ",
        "parent company ",
        "acquired by ",
    ]
    .into_iter()
    .find_map(|pattern| {
        let start = text
            .as_bytes()
            .windows(pattern.len())
            .position(|window| window.eq_ignore_ascii_case(pattern.as_bytes()))?
            + pattern.len();
        let tail = text.get(start..)?;
        let length = tail
            .char_indices()
            .find(|(_, character)| matches!(character, '.' | ',' | ';' | '\n'))
            .map(|(index, _)| index)
            .unwrap_or(tail.len());
        let value = tail.get(..length)?.trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

fn record_source(result: &mut OrganizationResearchResponse, source: &str, confidence: &str) {
    let sources = result.research_sources.get_or_insert_with(Vec::new);
    if !sources.iter().any(|existing| existing == source) {
        sources.push(source.to_owned());
    }
    if result.research_confidence.as_deref() == Some("low") || confidence == "high" {
        result.research_confidence = Some(confidence.to_owned());
    }
}

fn token_overlap(left: &str, right: &str) -> f64 {
    let left: BTreeSet<String> = left
        .split_whitespace()
        .map(|value| value.to_lowercase())
        .collect();
    let right: BTreeSet<String> = right
        .split_whitespace()
        .map(|value| value.to_lowercase())
        .collect();
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let overlap = left.intersection(&right).count();
    let union = left.union(&right).count();
    overlap as f64 / union as f64
}

#[cfg(test)]
mod tests {
    use super::nonprofit_name_matches;

    #[test]
    fn nonprofit_registry_match_requires_one_distinct_exact_identity() {
        let first = serde_json::json!({"name":"Example News Inc.", "ein":"123456789"});
        let duplicate = serde_json::json!({"name":"Example News", "ein":"123456789"});
        let other = serde_json::json!({"name":"Example News", "ein":"987654321"});
        assert_eq!(
            super::unique_nonprofit_ein(&[first.clone(), duplicate], "Example News"),
            Some("123456789".to_owned())
        );
        assert!(super::unique_nonprofit_ein(&[first, other], "Example News").is_none());
    }

    #[test]
    fn nonprofit_acronyms_do_not_establish_registry_identity() {
        assert!(!nonprofit_name_matches("ABC", "ABC Foundation"));
        assert!(!nonprofit_name_matches(
            "ABC",
            "ABC Hospital Foundation Inc."
        ));
        assert!(!nonprofit_name_matches(
            "Community News",
            "Community News Hospital Trust"
        ));
    }

    #[test]
    fn parent_extraction_preserves_original_unicode_offsets() {
        assert_eq!(
            super::extract_parent("İstanbul News is owned by News Trust. Other details."),
            Some("News Trust".to_owned())
        );
    }

    #[test]
    fn nonprofit_matching_requires_a_bounded_name_match() {
        // Registry names require an exact normalized legal name, not acronym expansion.
        assert!(!nonprofit_name_matches("NPR", "National Public Radio"));
        assert!(nonprofit_name_matches("NPR", "NPR Inc"));
        // Suffixes such as "Inc" are stripped first, so equal names match regardless of case.
        assert!(nonprofit_name_matches("npr", "NPR Inc"));
        assert!(!nonprofit_name_matches("npr", "Nprs Foundation Trust"));
        assert!(nonprofit_name_matches(
            "American Spectator Foundation",
            "American Spectator Foundation Inc."
        ));
        assert!(!nonprofit_name_matches("Reuters", "National Public Radio"));
    }
}
