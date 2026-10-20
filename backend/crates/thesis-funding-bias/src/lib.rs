use std::collections::HashSet;
use std::error::Error;

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

use thesis_db::{sha256_hex, CalculationTraceWrite, Database, FundingBiasCatalogOutlet};
use thesis_search::entity_id::stable_source_id;
use thesis_search::funding_bias::{build_contingency_table, cramers_v};

mod derive;
mod merge;

use derive::derive_categories;
use merge::{merge_sparse, Merge};

/// The RSS catalog, embedded at compile time: edits to
/// `data/rss_sources.json` take effect only after a rebuild.
const CATALOG_JSON: &str = include_str!("../../../data/rss_sources.json");
const METHOD_VERSION: &str = "funding_bias_analysis/3.0";
const MEASUREMENT_NAME: &str = "funding_bias_association";
const PREREGISTRATION_ID: &str = "prereg_funding_bias_methodology_v3";
const PREREGISTRATION_TITLE: &str =
    "Derived ownership category and dominant revenue stream vs. MBFC bias-rating association (Rust)";

#[derive(Clone, Debug)]
struct CatalogOutlet {
    name: String,
    funding_type: Option<String>,
    bias_rating: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FundingBiasRunSummary {
    pub preregistration_id: String,
    pub trace_id: String,
    pub population_size: usize,
    pub n: u64,
    pub rows: usize,
    pub cols: usize,
    pub chi_square: Option<f64>,
    pub degrees_of_freedom: Option<usize>,
    pub cramers_v: Option<f64>,
    pub interpretation: Option<String>,
}

fn catalog_sources() -> Result<Vec<CatalogOutlet>, Box<dyn Error>> {
    // File order decides which "Name - Edition" entry wins, as with Python
    // dict iteration. IndexMap keeps that order without enabling serde_json's
    // workspace-wide `preserve_order` feature.
    let object: IndexMap<String, Value> = serde_json::from_str(CATALOG_JSON)?;
    let mut seen = HashSet::new();
    let mut outlets = Vec::new();
    for (raw_name, config) in &object {
        if !has_valid_feed(config) {
            continue;
        }
        let name = raw_name
            .split_once(" - ")
            .map_or(raw_name.as_str(), |(prefix, _)| prefix)
            .trim()
            .to_owned();
        if !seen.insert(name.clone()) {
            continue;
        }
        let fields = config.as_object();
        outlets.push(CatalogOutlet {
            name,
            funding_type: fields
                .and_then(|fields| fields.get("funding_type"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            bias_rating: fields
                .and_then(|fields| fields.get("bias_rating"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
    }
    Ok(outlets)
}

fn has_valid_feed(config: &Value) -> bool {
    match config.as_object().and_then(|fields| fields.get("url")) {
        Some(Value::String(url)) => !url.trim().is_empty(),
        Some(Value::Array(urls)) => urls
            .iter()
            .any(|url| url.as_str().is_some_and(|url| !url.trim().is_empty())),
        _ => false,
    }
}

fn methodology_specification() -> Value {
    serde_json::json!({
        "population": "Every outlet in the local RSS catalog (app.data.rss_sources) with a known bias_rating (an accepted evidence-spine claim, else the SourceMetadata value, else the catalog value) and a value on the funding axis of the analysis. Outlets missing either value are excluded and counted, never imputed.",
        "analyses": {
            "primary": "Derived ownership category x bias_rating. The category is computed from the ultimate owner reached through accepted and cited ownership links (directly_owns, owns_equity_in), by the same rule the Atlas dossier uses: government, private_equity, media_conglomerate, wealthy_private_owner, other_corporate. An outlet whose chain is missing or whose ultimate owner's kind is unknown is excluded, not guessed.",
            "secondary": "Dominant revenue stream x bias_rating. The stream is the largest accepted revenue_share claim (IRS Form 990 lines) of the outlet's latest period."
        },
        "measure": "A contingency table per analysis plus Cramer's V from its Pearson chi-square statistic: V = sqrt(chi2 / (n * (min(rows, cols) - 1))); chi2 = sum((observed - expected)^2 / expected) over every cell, expected[i][j] = row_total[i] * col_total[j] / n. Implemented in Rust by the thesis-search crate with f64 standard library operations; no scipy dependency.",
        "sparse_categories": "Before the statistic, the two smallest categories on the axis with the smaller smallest category are merged, repeatedly, until every expected cell count is at least 5. Every merge is reported in the result. If no axis has three categories left to merge, the result is marked not adequate and shown with that caveat.",
        "input_tiers": "Each outlet's category carries the weakest tier of the links that decided it (verified: all accepted; cited: a cited link was needed). The tier counts are reported next to the result.",
        "predicates_consulted": ["bias_rating", "directly_owns", "owns_equity_in", "revenue_share"],
        "algorithm_version": METHOD_VERSION,
        "limitations": [
            "MBFC bias ratings are a single rated source's own editorial judgment, not a ground-truth label for 'true' bias -- this measures agreement with MBFC's categorization, not reality.",
            "The population is this project's curated RSS catalog, not a representative or random sample of all media outlets.",
            "Only outlets with a derivable ownership category enter the primary analysis, and ownership evidence is gathered unevenly (large and well-documented owners first), so the sample is selected by data availability.",
            "Revenue streams come from Form 990 filings and exist only for US nonprofit outlets; the secondary analysis describes that group, not the catalog.",
            "An association statistic, even a large Cramer's V, shows correlation, not that funding or ownership causes a given bias rating -- confounds like country, language, and outlet size are not controlled for.",
            "Cramer's V is a biased estimator at small n (it tends to overstate association); no small-sample bias correction (e.g. Bergsma 2013) is applied here."
        ],
        "interpretation_bands": {
            "0.0-0.1": "negligible association",
            "0.1-0.2": "weak association",
            "0.2-0.4": "moderate association",
            "0.4-0.6": "relatively strong association",
            "0.6-1.0": "strong association"
        }
    })
}

fn canonical_json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{0008}' => output.push_str("\\b"),
            '\u{000c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character <= '\u{001f}' => {
                output.push_str(&format!("\\u{:04x}", character as u32));
            }
            character if character.is_ascii() => output.push(character),
            character if (character as u32) <= 0xffff => {
                output.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => {
                let scalar = character as u32 - 0x1_0000;
                let high = 0xd800 + (scalar >> 10);
                let low = 0xdc00 + (scalar & 0x3ff);
                output.push_str(&format!("\\u{high:04x}\\u{low:04x}"));
            }
        }
    }
    output.push('"');
    output
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => canonical_json_string(value),
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(canonical_json)
                .collect::<Vec<_>>()
                .join(",")
        ),
        Value::Object(values) => {
            let mut entries = values.iter().collect::<Vec<_>>();
            entries.sort_by(|left, right| left.0.cmp(right.0));
            format!(
                "{{{}}}",
                entries
                    .into_iter()
                    .map(|(key, value)| format!(
                        "{}:{}",
                        canonical_json_string(key),
                        canonical_json(value)
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
    }
}

fn interpretation(value: Option<f64>) -> Option<String> {
    let value = value?;
    Some(
        if value < 0.1 {
            "negligible association"
        } else if value < 0.2 {
            "weak association"
        } else if value < 0.4 {
            "moderate association"
        } else if value < 0.6 {
            "relatively strong association"
        } else {
            "strong association"
        }
        .to_owned(),
    )
}

fn round_six(value: Option<f64>) -> Option<f64> {
    value.map(|value| (value * 1_000_000.0).round_ties_even() / 1_000_000.0)
}

/// One outlet's value on a funding axis, with the tier of the evidence behind it.
struct Observation {
    outlet: String,
    value: String,
    tier: &'static str,
    bias: String,
}

/// One analysis: a contingency table over merged categories, its statistic, and how it was reached.
struct Analysis {
    axis: &'static str,
    outlets: Vec<String>,
    rows: Vec<String>,
    cols: Vec<String>,
    table: Vec<Vec<u64>>,
    statistic: thesis_search::funding_bias::CramersVResult,
    merges: Vec<Merge>,
    adequate: bool,
    tiers: BTreeMap<&'static str, usize>,
    fingerprint: Vec<(String, String, &'static str, String)>,
}

fn analyze(axis: &'static str, observations: &[Observation]) -> Result<Analysis, Box<dyn Error>> {
    let pairs = observations
        .iter()
        .map(|observation| (observation.value.clone(), observation.bias.clone()))
        .collect::<Vec<_>>();
    let merged = merge_sparse(&pairs, axis, "bias_rating");
    let (rows, cols, table) = build_contingency_table(&merged.pairs);
    let statistic = cramers_v(&table)?;
    let mut tiers = BTreeMap::new();
    for observation in observations {
        *tiers.entry(observation.tier).or_insert(0) += 1;
    }
    let mut fingerprint = observations
        .iter()
        .map(|observation| {
            (
                observation.outlet.clone(),
                observation.value.clone(),
                observation.tier,
                observation.bias.clone(),
            )
        })
        .collect::<Vec<_>>();
    fingerprint.sort();
    Ok(Analysis {
        axis,
        outlets: observations
            .iter()
            .map(|observation| observation.outlet.clone())
            .collect(),
        rows,
        cols,
        table,
        statistic,
        merges: merged.merges,
        adequate: merged.adequate,
        tiers,
        fingerprint,
    })
}

impl Analysis {
    /// The statistic's own note, or the caveat that expected counts stayed below 5 after merging.
    fn note(&self) -> Option<String> {
        self.statistic.note.map(str::to_owned).or_else(|| {
            (!self.adequate).then(|| {
                "Expected cell counts stay below 5 even after merging categories; read the table as a description of these outlets, not as a reliable association.".to_owned()
            })
        })
    }

    fn result(&self) -> Value {
        let chi_square = round_six(self.statistic.chi_square);
        let cramers_v = round_six(self.statistic.cramers_v);
        serde_json::json!({
            "axis": self.axis,
            "n": self.statistic.n,
            "table": self.table,
            "rows": self.rows,
            "cols": self.cols,
            "chi_square": chi_square,
            "degrees_of_freedom": self.statistic.degrees_of_freedom,
            "cramers_v": cramers_v,
            "interpretation": interpretation(cramers_v),
            "note": self.note(),
            "adequate": self.adequate,
            "merges": self.merges,
            "input_tiers": self.tiers,
        })
    }
}

/// Primary observations: outlets whose ownership category could be derived.
fn ownership_observations(
    population: &[thesis_db::FundingBiasSample],
    entities: &BTreeMap<String, String>,
    derived: &std::collections::HashMap<String, derive::Derived>,
) -> Vec<Observation> {
    population
        .iter()
        .filter_map(|sample| {
            let found = derived.get(entities.get(&sample.name)?)?;
            Some(Observation {
                outlet: sample.name.clone(),
                value: found.category.to_owned(),
                tier: found.tier,
                bias: sample.bias_rating.clone(),
            })
        })
        .collect()
}

/// Secondary observations: outlets with an accepted revenue mix.
fn revenue_observations(
    population: &[thesis_db::FundingBiasSample],
    entities: &BTreeMap<String, String>,
    streams: &std::collections::HashMap<String, thesis_db::DominantStream>,
) -> Vec<Observation> {
    population
        .iter()
        .filter_map(|sample| {
            let stream = streams.get(entities.get(&sample.name)?)?;
            Some(Observation {
                outlet: sample.name.clone(),
                value: stream.stream.clone(),
                tier: "verified",
                bias: sample.bias_rating.clone(),
            })
        })
        .collect()
}

pub async fn run(database: &Database) -> Result<FundingBiasRunSummary, Box<dyn Error>> {
    let specification = methodology_specification();
    let specification_hash = sha256_hex(canonical_json(&specification).as_bytes());
    database
        .ensure_funding_bias_preregistration(
            PREREGISTRATION_ID,
            PREREGISTRATION_TITLE,
            &specification_hash,
            specification,
        )
        .await?;

    let catalog = catalog_sources()?
        .into_iter()
        .map(|outlet| FundingBiasCatalogOutlet {
            outlet_id: stable_source_id(&outlet.name),
            name: outlet.name,
            catalog_funding_type: outlet.funding_type,
            catalog_bias_rating: outlet.bias_rating,
        })
        .collect::<Vec<_>>();
    let population = database.funding_bias_population(&catalog).await?;
    let outlet_ids = population
        .iter()
        .map(|sample| stable_source_id(&sample.name))
        .collect::<Vec<_>>();
    let by_outlet_id = database.outlet_entity_ids(&outlet_ids).await?;
    let entities = population
        .iter()
        .filter_map(|sample| {
            let entity = by_outlet_id.get(&stable_source_id(&sample.name))?;
            Some((sample.name.clone(), entity.clone()))
        })
        .collect::<BTreeMap<_, _>>();
    let entity_ids = entities.values().cloned().collect::<Vec<_>>();
    let derived = derive_categories(&entity_ids, &database.ownership_inputs().await?);
    let streams = database.dominant_revenue_streams(&entity_ids).await?;

    let primary = analyze(
        "ownership_category",
        &ownership_observations(&population, &entities, &derived),
    )?;
    let secondary = analyze(
        "dominant_revenue_stream",
        &revenue_observations(&population, &entities, &streams),
    )?;

    let identity = Value::Array(vec![
        Value::String(MEASUREMENT_NAME.to_owned()),
        Value::String(PREREGISTRATION_ID.to_owned()),
        Value::String(METHOD_VERSION.to_owned()),
        serde_json::json!([primary.fingerprint, secondary.fingerprint]),
    ]);
    let trace_digest = sha256_hex(canonical_json(&identity).as_bytes());
    let trace_id = format!("calc_{}", &trace_digest[..32]);
    let mut claim_ids = population
        .iter()
        .flat_map(|sample| sample.claim_ids.iter().cloned())
        .collect::<Vec<_>>();
    claim_ids.sort();
    claim_ids.dedup();
    let mut result = primary.result();
    result["secondary"] = secondary.result();
    result["excluded_without_ownership_category"] =
        Value::from(population.len() - primary.outlets.len());
    let subgraph = serde_json::json!({
        "preregistration_id": PREREGISTRATION_ID,
        "population_outlets": primary.outlets,
        "rows": primary.rows,
        "cols": primary.cols,
    });
    let mut traces = database
        .persist_calculation_traces(vec![CalculationTraceWrite {
            id: trace_id,
            measurement_name: MEASUREMENT_NAME.to_owned(),
            input_claim_ids: claim_ids,
            subgraph,
            algorithm_version: METHOD_VERSION.to_owned(),
            result,
        }])
        .await?;
    let trace = traces
        .pop()
        .ok_or("calculation trace insert did not return a trace")?;
    let cramers_v = round_six(primary.statistic.cramers_v);
    Ok(FundingBiasRunSummary {
        preregistration_id: PREREGISTRATION_ID.to_owned(),
        trace_id: trace.id,
        population_size: primary.outlets.len(),
        n: primary.statistic.n,
        rows: primary.statistic.rows,
        cols: primary.statistic.cols,
        chi_square: round_six(primary.statistic.chi_square),
        degrees_of_freedom: primary.statistic.degrees_of_freedom,
        cramers_v,
        interpretation: interpretation(cramers_v),
    })
}

#[cfg(test)]
mod tests {
    use super::{canonical_json, catalog_sources, interpretation, round_six};
    use serde_json::json;
    use thesis_search::entity_id::stable_source_id;

    #[test]
    fn an_inadequate_table_carries_the_small_count_caveat_in_its_note() {
        let observation = |outlet: &str, value: &str, bias: &str| super::Observation {
            outlet: outlet.to_owned(),
            value: value.to_owned(),
            tier: "verified",
            bias: bias.to_owned(),
        };
        let analysis = super::analyze(
            "ownership_category",
            &[
                observation("a", "government", "Center"),
                observation("b", "other_corporate", "Left"),
            ],
        )
        .expect("analysis");
        assert!(!analysis.adequate);
        assert!(analysis.result()["note"]
            .as_str()
            .is_some_and(|note| note.contains("below 5")));
    }

    #[test]
    fn catalog_deduplicates_editions_by_the_first_source_name() {
        let sources = catalog_sources().expect("checked-in catalog is valid JSON");
        assert!(sources.iter().any(|source| source.name == "BBC"));
        assert_eq!(
            sources.iter().filter(|source| source.name == "BBC").count(),
            1
        );
        assert_eq!(sources[0].name, "BBC");
    }

    #[test]
    fn outlet_id_uses_normalized_sha1_prefix() {
        assert_eq!(stable_source_id("BBC"), "outlet:0fbe2a58568b");
    }

    #[test]
    fn canonical_json_sorts_object_keys_and_escapes_non_ascii() {
        let value = json!({"z": "é", "a": ["x"]});
        assert_eq!(canonical_json(&value), r#"{"a":["x"],"z":"\u00e9"}"#);
    }

    #[test]
    fn six_decimal_rounding_precedes_interpretation_bands() {
        let rounded = round_six(Some(0.099_999_8));
        assert_eq!(rounded, Some(0.1));
        assert_eq!(interpretation(rounded).as_deref(), Some("weak association"));
    }
}
