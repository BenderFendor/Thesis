//! Standards-format proof bundles for accepted relationships.
//!
//! Mirrors `backend/app/services/evidence_export.py` and `evidence_export_formats.py`: BODS,
//! PROV-O, RO-Crate, a manifest of file hashes, a human-readable report, and a zip of the lot.
//! File contents use Python's `json.dumps(indent=2, sort_keys=True)` byte layout so hashes in
//! the manifest and crate agree with FastAPI's bundles for the same inputs.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;

use chrono::{DateTime, NaiveDateTime, Timelike, Utc};
use serde_json::{json, Map, Value};
use thesis_db::{
    sha256_hex, AtlasDocumentRecord, AtlasObservationRecord, AtlasSnapshotRecord,
    CalculationTraceRecord, RelationshipProofClaim, RelationshipProofData,
    RelationshipProofEndpoint,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime as ZipDateTime, ZipWriter};

const BUNDLE_VERSION: &str = "scoop-proof-bundle/2.0";
const BODS_STATEMENT_TYPES: [&str; 3] = [
    "personStatement",
    "entityStatement",
    "ownershipOrControlStatement",
];

/// Caller-supplied bundle parameters.
pub(crate) struct ProofOptions {
    pub as_of: NaiveDateTime,
    pub known_at: NaiveDateTime,
    pub generated_at: DateTime<Utc>,
    pub commit_sha: String,
    pub dataset_snapshot: String,
}

/// The relationship cannot be expressed as a valid bundle.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProofBundleError(pub String);

/// Python's `datetime.isoformat()` for a naive timestamp.
fn naive_iso(value: NaiveDateTime) -> String {
    let whole = value.format("%Y-%m-%dT%H:%M:%S");
    match value.nanosecond() / 1_000 {
        0 => whole.to_string(),
        micros => format!("{whole}.{micros:06}"),
    }
}

fn optional_iso(value: Option<NaiveDateTime>) -> Value {
    value.map_or(Value::Null, |value| Value::String(naive_iso(value)))
}

/// Python's `datetime.isoformat()` for a UTC-aware timestamp.
fn aware_iso(value: DateTime<Utc>) -> String {
    format!("{}+00:00", naive_iso(value.naive_utc()))
}

fn python_float(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "NaN".to_owned()
        } else if value > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        };
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` always contains an exponent");
    let exponent = exponent.parse::<i32>().expect("exponent is an integer");
    if (-4..16).contains(&exponent) {
        let plain = format!("{value}");
        return if plain.contains('.') {
            plain
        } else {
            format!("{plain}.0")
        };
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exponent.abs())
}

fn json_string(value: &str, output: &mut String) {
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{20}'..='\u{7e}' => output.push(character),
            _ => {
                let mut units = [0u16; 2];
                for unit in character.encode_utf16(&mut units) {
                    write!(output, "\\u{unit:04x}").expect("String write cannot fail");
                }
            }
        }
    }
    output.push('"');
}

struct Layout {
    indent: bool,
}

impl Layout {
    fn newline(&self, output: &mut String, depth: usize) {
        if self.indent {
            output.push('\n');
            output.push_str(&"  ".repeat(depth));
        }
    }

    fn separator(&self, output: &mut String) {
        output.push(',');
        if !self.indent {
            output.push(' ');
        }
    }
}

fn dump_number(number: &serde_json::Number, output: &mut String) {
    match number.as_f64().filter(|_| number.is_f64()) {
        Some(float) => output.push_str(&python_float(float)),
        None => output.push_str(&number.to_string()),
    }
}

fn dump_array(items: &[Value], layout: &Layout, depth: usize, output: &mut String) {
    output.push('[');
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            layout.separator(output);
        }
        layout.newline(output, depth + 1);
        dump_value(item, layout, depth + 1, output);
    }
    layout.newline(output, depth);
    output.push(']');
}

fn dump_object(fields: &Map<String, Value>, layout: &Layout, depth: usize, output: &mut String) {
    output.push('{');
    let sorted = fields.iter().collect::<BTreeMap<_, _>>();
    for (index, (key, item)) in sorted.into_iter().enumerate() {
        if index > 0 {
            layout.separator(output);
        }
        layout.newline(output, depth + 1);
        json_string(key, output);
        output.push_str(": ");
        dump_value(item, layout, depth + 1, output);
    }
    layout.newline(output, depth);
    output.push('}');
}

fn dump_value(value: &Value, layout: &Layout, depth: usize, output: &mut String) {
    match value {
        Value::Null => output.push_str("null"),
        Value::Bool(flag) => output.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => dump_number(number, output),
        Value::String(text) => json_string(text, output),
        Value::Array(items) if items.is_empty() => output.push_str("[]"),
        Value::Array(items) => dump_array(items, layout, depth, output),
        Value::Object(fields) if fields.is_empty() => output.push_str("{}"),
        Value::Object(fields) => dump_object(fields, layout, depth, output),
    }
}

/// `json.dumps(value, sort_keys=True)`, optionally with `indent=2`.
fn dumps(value: &Value, indent: bool, output: &mut String) {
    dump_value(value, &Layout { indent }, 0, output);
}

fn json_bytes(value: &Value) -> Vec<u8> {
    let mut output = String::new();
    dumps(value, true, &mut output);
    output.push('\n');
    output.into_bytes()
}

fn compact_json(value: &Value) -> String {
    let mut output = String::new();
    dumps(value, false, &mut output);
    output
}

/// Python's `html.escape(text)`.
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

fn object_or_empty(value: &Value) -> Value {
    match value {
        Value::Object(fields) if !fields.is_empty() => value.clone(),
        _ => Value::Object(Map::new()),
    }
}

fn relationship_value(data: &RelationshipProofData, relationship_id: &str) -> Value {
    let row = &data.relationship;
    json!({
        "id": relationship_id,
        "subject_entity_id": row.subject_entity_id,
        "predicate": row.predicate,
        "object_entity_id": row.object_entity_id,
        "qualifiers": object_or_empty(&row.qualifiers.0),
        "valid_from": optional_iso(row.valid_from),
        "valid_to": optional_iso(row.valid_to),
        "recorded_at": naive_iso(row.recorded_at),
        "retracted_at": optional_iso(row.retracted_at),
        "acceptance_policy_version": row.acceptance_policy_version,
        "status": row.status,
    })
}

fn entity_value(entity: &RelationshipProofEndpoint) -> Value {
    json!({
        "id": entity.id,
        "record_kind": entity.record_kind,
        "canonical_name": entity.canonical_name,
    })
}

fn claim_value(claim: &RelationshipProofClaim) -> Value {
    let mut observation_ids = claim.observation_ids.clone();
    observation_ids.sort_unstable();
    json!({
        "id": claim.id,
        "subject_entity_id": claim.subject_entity_id,
        "predicate": claim.predicate,
        "object_entity_id": claim.object_entity_id,
        "object_value": claim.object_value.as_ref().map(|value| &value.0),
        "qualifiers": object_or_empty(&claim.qualifiers.0),
        "valid_from": optional_iso(claim.valid_from),
        "valid_to": optional_iso(claim.valid_to),
        "recorded_at": naive_iso(claim.recorded_at),
        "retracted_at": optional_iso(claim.retracted_at),
        "asserted_by": claim.asserted_by,
        "evidence_class": claim.evidence_class,
        "status": claim.status,
        "method_version": claim.method_version,
        "observation_ids": observation_ids,
    })
}

fn observation_value(row: &AtlasObservationRecord) -> Value {
    json!({
        "id": row.id,
        "snapshot_id": row.snapshot_id,
        "locator": row.locator.0,
        "quoted_text": row.quoted_text,
        "structured_value": row.structured_value.as_ref().map(|value| &value.0),
        "context_before": row.context_before,
        "context_after": row.context_after,
        "extractor": row.extractor,
        "extractor_version": row.extractor_version,
        "ocr_confidence": row.ocr_confidence,
        "entailment": row.entailment,
    })
}

fn snapshot_value(row: &AtlasSnapshotRecord) -> Value {
    json!({
        "id": row.id,
        "document_id": row.document_id,
        "sha256_raw": row.sha256_raw,
        "retrieved_at": naive_iso(row.retrieved_at),
        "sha256_canonical_text": row.sha256_canonical_text,
        "extraction_tool": row.extraction_tool,
        "extraction_version": row.extraction_version,
    })
}

fn document_value(row: &AtlasDocumentRecord) -> Value {
    json!({
        "id": row.id,
        "source_url": row.source_url,
        "document_type": row.document_type,
        "title": row.title,
        "published_at": optional_iso(row.published_at),
        "source_class": row.source_class,
    })
}

fn trace_value(row: &CalculationTraceRecord) -> Value {
    json!({
        "id": row.id,
        "measurement_name": row.measurement_name,
        "input_claim_ids": row.input_claim_ids.0,
        "subgraph": row.subgraph.0,
        "algorithm_version": row.algorithm_version,
        "result": row.result.0,
        "created_at": naive_iso(row.created_at),
    })
}

/// Everything the format builders read, already shaped as Python's `BundleBuildOptions`.
struct Bundle {
    relationship: Value,
    subject: Value,
    object_entity: Value,
    claims: Vec<Value>,
    observations: Vec<Value>,
    snapshots: Vec<Value>,
    documents: Vec<Value>,
    traces: Vec<Value>,
    options: ProofOptions,
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn by_id(items: &[Value]) -> HashMap<String, &Value> {
    items.iter().map(|item| (text(item, "id"), item)).collect()
}

fn evidence_sources(bundle: &Bundle) -> Vec<Value> {
    let snapshots = by_id(&bundle.snapshots);
    let documents = by_id(&bundle.documents);
    bundle
        .observations
        .iter()
        .map(|observation| {
            let snapshot = snapshots.get(&text(observation, "snapshot_id")).copied();
            let document = snapshot
                .and_then(|snapshot| documents.get(&text(snapshot, "document_id")).copied());
            let field = |item: Option<&Value>, key: &str| {
                item.and_then(|item| item.get(key))
                    .cloned()
                    .unwrap_or(Value::Null)
            };
            json!({
                "observation_id": observation["id"],
                "snapshot_id": field(snapshot, "id"),
                "snapshot_sha256": field(snapshot, "sha256_raw"),
                "document_id": field(document, "id"),
                "document_type": field(document, "document_type"),
                "source_url": field(document, "source_url"),
                "locator": observation["locator"],
                "entailment": observation["entailment"],
            })
        })
        .collect()
}

fn source_block(bundle: &Bundle, sources: &[Value]) -> Value {
    json!({
        "type": ["officialRegister", "officialDocument"],
        "description": "Scoop immutable snapshots and locator-backed observations",
        "retrievedAt": aware_iso(bundle.options.generated_at),
        "assertedBy": bundle.claims.iter().map(|claim| claim["asserted_by"].clone()).collect::<Vec<_>>(),
        "evidence": sources,
    })
}

fn entity_statement(entity: &Value, statement_id: &str, source: &Value) -> Value {
    let kind = if entity["record_kind"] == "person" {
        "personStatement"
    } else {
        "entityStatement"
    };
    json!({
        "statementID": statement_id,
        "statementType": kind,
        "isComponent": false,
        "names": [{"fullName": entity["canonical_name"], "type": "unspecified"}],
        "entityType": {"type": entity["record_kind"]},
        "source": source,
    })
}

fn relationship_statement(
    relationship: &Value,
    subject_statement: &str,
    object_statement: &str,
    source: &Value,
) -> Value {
    let qualifiers = &relationship["qualifiers"];
    let band = qualifiers.get("pct_band").filter(|band| band.is_object());
    let bound = |key: &str| {
        band.and_then(|band| band.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let direct = if qualifiers.get("direct") == Some(&Value::Bool(false)) {
        "indirect"
    } else {
        "direct"
    };
    json!({
        "statementID": format!("relationship-{}", text(relationship, "id")),
        "statementType": "ownershipOrControlStatement",
        "subject": {"describedByEntityStatement": subject_statement},
        "interestedParty": {"describedByEntityStatement": object_statement},
        "interests": [{
            "type": relationship["predicate"],
            "directOrIndirect": direct,
            "share": qualifiers.get("pct").cloned().unwrap_or(Value::Null),
            "shareMinimum": bound("lower"),
            "shareMaximum": bound("upper"),
            "details": qualifiers,
            "startDate": relationship["valid_from"],
            "endDate": relationship["valid_to"],
        }],
        "source": source,
        "annotations": [{
            "motivation": "scoopAcceptancePolicy",
            "description": relationship["acceptance_policy_version"],
        }],
    })
}

fn bods_errors(statements: &[Value]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, statement) in statements.iter().enumerate() {
        let id = statement
            .get("statementID")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if id.is_empty() {
            errors.push(format!("statement {index} lacks statementID"));
        } else if !seen.insert(id.to_owned()) {
            errors.push(format!("duplicate statementID {id}"));
        }
        let label = if id.is_empty() {
            index.to_string()
        } else {
            id.to_owned()
        };
        let kind = statement
            .get("statementType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !BODS_STATEMENT_TYPES.contains(&kind) {
            errors.push(format!("statement {label} has unsupported statementType"));
        }
        if statement.get("source").is_none() {
            errors.push(format!("statement {label} lacks source"));
        }
    }
    errors
}

fn build_bods(bundle: &Bundle, sources: &[Value]) -> Result<Value, ProofBundleError> {
    let source = source_block(bundle, sources);
    let subject_statement = format!("entity-{}", text(&bundle.subject, "id"));
    let object_statement = format!("entity-{}", text(&bundle.object_entity, "id"));
    let statements = vec![
        entity_statement(&bundle.subject, &subject_statement, &source),
        entity_statement(&bundle.object_entity, &object_statement, &source),
        relationship_statement(
            &bundle.relationship,
            &subject_statement,
            &object_statement,
            &source,
        ),
    ];
    let errors = bods_errors(&statements);
    if !errors.is_empty() {
        return Err(ProofBundleError(format!(
            "invalid BODS export: {}",
            errors.join("; ")
        )));
    }
    Ok(json!({
        "publicationDetails": {
            "publicationDate": bundle.options.generated_at.date_naive().to_string(),
            "bodsVersion": "0.4",
            "publisher": {"name": "Scoop"},
            "license": "research-output",
        },
        "statements": statements,
    }))
}

fn build_prov(bundle: &Bundle) -> Value {
    let mut graph = Vec::new();
    for snapshot in &bundle.snapshots {
        graph.push(json!({
            "@id": format!("urn:scoop:snapshot:{}", text(snapshot, "id")),
            "@type": "prov:Entity",
            "scoop:sha256": snapshot["sha256_raw"],
            "prov:generatedAtTime": snapshot["retrieved_at"],
        }));
    }
    for observation in &bundle.observations {
        graph.push(json!({
            "@id": format!("urn:scoop:observation:{}", text(observation, "id")),
            "@type": "prov:Entity",
            "prov:wasDerivedFrom": {"@id": format!("urn:scoop:snapshot:{}", text(observation, "snapshot_id"))},
            "scoop:locator": observation["locator"],
            "scoop:entailment": observation["entailment"],
        }));
    }
    for claim in &bundle.claims {
        let derived = claim["observation_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|id| json!({"@id": format!("urn:scoop:observation:{}", id.as_str().unwrap_or_default())}))
            .collect::<Vec<_>>();
        graph.push(json!({
            "@id": format!("urn:scoop:claim:{}", text(claim, "id")),
            "@type": "prov:Entity",
            "prov:wasDerivedFrom": derived,
            "prov:wasAttributedTo": {"@id": format!("urn:scoop:agent:{}", text(claim, "asserted_by"))},
        }));
    }
    graph.push(json!({
        "@id": format!("urn:scoop:relationship:{}", text(&bundle.relationship, "id")),
        "@type": "prov:Entity",
        "prov:wasDerivedFrom": bundle.claims.iter()
            .map(|claim| json!({"@id": format!("urn:scoop:claim:{}", text(claim, "id"))}))
            .collect::<Vec<_>>(),
        "scoop:acceptancePolicy": bundle.relationship["acceptance_policy_version"],
    }));
    json!({
        "@context": {
            "prov": "http://www.w3.org/ns/prov#",
            "scoop": "https://example.org/scoop/vocab#",
        },
        "@graph": graph,
    })
}

fn reproduction(bundle: &Bundle) -> Value {
    let relationship_id = text(&bundle.relationship, "id");
    let dataset = &bundle.options.dataset_snapshot;
    json!({
        "commit": bundle.options.commit_sha,
        "dataset_snapshot": dataset,
        "command": format!(
            "python -m app.proof_suite.runner --relationship {relationship_id} --dataset {dataset}"
        ),
    })
}

fn build_proof(bundle: &Bundle, sources: &[Value]) -> Value {
    json!({
        "bundle_version": BUNDLE_VERSION,
        "relationship": bundle.relationship,
        "conclusion": {
            "subject": bundle.subject,
            "predicate": bundle.relationship["predicate"],
            "object": bundle.object_entity,
            "as_of": naive_iso(bundle.options.as_of),
            "known_at": naive_iso(bundle.options.known_at),
        },
        "claims": bundle.claims,
        "observations": bundle.observations,
        "evidence_sources": sources,
        "calculation_traces": bundle.traces,
        "excluded_alternatives": bundle.relationship["qualifiers"]
            .get("excluded_alternatives").cloned().unwrap_or_else(|| json!([])),
        "reproduction": reproduction(bundle),
    })
}

fn display_or(value: &Value, fallback: &str) -> String {
    match value {
        Value::Null => fallback.to_owned(),
        Value::String(text) if text.is_empty() => fallback.to_owned(),
        Value::String(text) => text.clone(),
        other => compact_json(other),
    }
}

fn report_row(source: &Value) -> String {
    let document_type = escape_html(&display_or(&source["document_type"], "document"));
    let snapshot_hash = escape_html(&display_or(&source["snapshot_sha256"], ""));
    let locator = escape_html(&compact_json(&source["locator"]));
    let entailment = escape_html(&display_or(&source["entailment"], ""));
    format!(
        "<tr><td>{document_type}</td><td><code>{snapshot_hash}</code></td>\
         <td><code>{locator}</code></td><td>{entailment}</td></tr>"
    )
}

fn human_report(bundle: &Bundle, sources: &[Value], proof: &Value) -> Vec<u8> {
    let relationship = &bundle.relationship;
    let subject = escape_html(&text(&bundle.subject, "canonical_name"));
    let predicate = escape_html(&text(relationship, "predicate"));
    let object = escape_html(&text(&bundle.object_entity, "canonical_name"));
    let rows = sources.iter().map(report_row).collect::<String>();
    let policy = escape_html(&display_or(
        &relationship["acceptance_policy_version"],
        "None",
    ));
    format!(
        "<!doctype html><html><head><meta charset='utf-8'><title>Scoop proof</title>\
         <style>body{{font:16px system-ui;max-width:1100px;margin:40px auto;padding:0 24px;}}\
         table{{border-collapse:collapse;width:100%}}th,td{{border:1px solid #bbb;padding:8px;\
         vertical-align:top}}code{{font-size:12px;word-break:break-all}}</style></head><body>\
         <h1>{subject} {predicate} {object}</h1>\
         <p><strong>As of:</strong> {as_of}</p>\
         <p><strong>Known at:</strong> {known_at}</p>\
         <p><strong>Acceptance policy:</strong> {policy}</p>\
         <p><strong>Claims:</strong> {claims}; <strong>observations:</strong> {observations}; \
         <strong>snapshots:</strong> {snapshots}.</p>\
         <h2>Evidence chain</h2><table><thead><tr><th>Document</th><th>Snapshot hash</th>\
         <th>Locator</th><th>Entailment</th></tr></thead><tbody>{rows}</tbody></table>\
         <h2>Reproduction</h2><pre>{command}</pre></body></html>",
        as_of = escape_html(&naive_iso(bundle.options.as_of)),
        known_at = escape_html(&naive_iso(bundle.options.known_at)),
        claims = bundle.claims.len(),
        observations = bundle.observations.len(),
        snapshots = bundle.snapshots.len(),
        command = escape_html(&text(&proof["reproduction"], "command")),
    )
    .into_bytes()
}

fn ids(items: &[Value], key: &str) -> Vec<Value> {
    items.iter().map(|item| item[key].clone()).collect()
}

fn manifest(bundle: &Bundle, files: &BTreeMap<String, Vec<u8>>) -> Value {
    let hashes = files
        .iter()
        .map(|(name, content)| (name.clone(), Value::String(sha256_hex(content))))
        .collect::<Map<_, _>>();
    json!({
        "bundle_version": BUNDLE_VERSION,
        "relationship_id": bundle.relationship["id"],
        "generated_at": aware_iso(bundle.options.generated_at),
        "as_of": naive_iso(bundle.options.as_of),
        "known_at": naive_iso(bundle.options.known_at),
        "commit_sha": bundle.options.commit_sha,
        "dataset_snapshot": bundle.options.dataset_snapshot,
        "claim_ids": ids(&bundle.claims, "id"),
        "observation_ids": ids(&bundle.observations, "id"),
        "snapshot_hashes": ids(&bundle.snapshots, "sha256_raw"),
        "calculation_trace_ids": ids(&bundle.traces, "id"),
        "files": hashes,
    })
}

fn ro_crate(bundle: &Bundle, files: &BTreeMap<String, Vec<u8>>) -> Value {
    let mut graph = vec![
        json!({
            "@id": "ro-crate-metadata.json",
            "@type": "CreativeWork",
            "about": {"@id": "./"},
            "conformsTo": {"@id": "https://w3id.org/ro/crate/1.1"},
        }),
        json!({
            "@id": "./",
            "@type": "Dataset",
            "name": format!("Scoop proof {}", text(&bundle.relationship, "id")),
            "datePublished": aware_iso(bundle.options.generated_at),
            "hasPart": files.keys().map(|name| json!({"@id": name})).collect::<Vec<_>>(),
        }),
    ];
    graph.extend(files.iter().map(|(name, content)| {
        json!({
            "@id": name,
            "@type": "File",
            "sha256": sha256_hex(content),
            "contentSize": content.len(),
        })
    }));
    json!({"@context": "https://w3id.org/ro/crate/1.1/context", "@graph": graph})
}

fn bundle_files(bundle: &Bundle) -> Result<BTreeMap<String, Vec<u8>>, ProofBundleError> {
    let sources = evidence_sources(bundle);
    let bods = build_bods(bundle, &sources)?;
    let prov = build_prov(bundle);
    let proof = build_proof(bundle, &sources);
    let mut files = BTreeMap::new();
    files.insert("proof.json".to_owned(), json_bytes(&proof));
    files.insert("bods.json".to_owned(), json_bytes(&bods));
    files.insert("prov.jsonld".to_owned(), json_bytes(&prov));
    files.insert(
        "calculation-trace/index.json".to_owned(),
        json_bytes(&Value::Array(bundle.traces.clone())),
    );
    files.insert(
        "snapshots/index.json".to_owned(),
        json_bytes(&Value::Array(bundle.snapshots.clone())),
    );
    files.insert(
        "observations/index.json".to_owned(),
        json_bytes(&Value::Array(bundle.observations.clone())),
    );
    files.insert(
        "claims/index.json".to_owned(),
        json_bytes(&Value::Array(bundle.claims.clone())),
    );
    files.insert(
        "human-readable-report.html".to_owned(),
        human_report(bundle, &sources, &proof),
    );
    files.insert(
        "manifest.json".to_owned(),
        json_bytes(&manifest(bundle, &files)),
    );
    files.insert(
        "ro-crate-metadata.json".to_owned(),
        json_bytes(&ro_crate(bundle, &files)),
    );
    Ok(files)
}

/// Zip with sorted names, fixed 1980-01-01 timestamps, and deflate compression.
fn zip_bundle(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    let mut archive = ZipWriter::new(&mut buffer);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(ZipDateTime::default());
    for (name, content) in files {
        archive
            .start_file(name.as_str(), options)
            .expect("in-memory zip entry starts");
        archive
            .write_all(content)
            .expect("in-memory zip entry writes");
    }
    archive.finish().expect("in-memory zip finishes");
    buffer.into_inner()
}

/// Build the proof bundle files for `data`, keyed by archive path.
pub(crate) fn build_proof_files(
    data: &RelationshipProofData,
    options: ProofOptions,
) -> Result<BTreeMap<String, Vec<u8>>, ProofBundleError> {
    let relationship_id = data.relationship.id.clone();
    let bundle = Bundle {
        relationship: relationship_value(data, &relationship_id),
        subject: entity_value(&data.subject),
        object_entity: entity_value(&data.object_entity),
        claims: data.claims.iter().map(claim_value).collect(),
        observations: data.observations.iter().map(observation_value).collect(),
        snapshots: data.snapshots.iter().map(snapshot_value).collect(),
        documents: data.documents.iter().map(document_value).collect(),
        traces: data.calculation_traces.iter().map(trace_value).collect(),
        options,
    };
    bundle_files(&bundle)
}

/// Build the zipped proof bundle for `data`.
pub(crate) fn build_proof_bundle(
    data: &RelationshipProofData,
    options: ProofOptions,
) -> Result<Vec<u8>, ProofBundleError> {
    build_proof_files(data, options).map(|files| zip_bundle(&files))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dumped(value: &Value, indent: bool) -> String {
        let mut output = String::new();
        dumps(value, indent, &mut output);
        output
    }

    #[test]
    fn indented_json_matches_python_layout() {
        let value = json!({"b": [1, 2.5, "é"], "a": {}, "c": [], "d": null});
        assert_eq!(
            dumped(&value, true),
            "{\n  \"a\": {},\n  \"b\": [\n    1,\n    2.5,\n    \"\\u00e9\"\n  ],\n  \"c\": [],\n  \"d\": null\n}"
        );
    }

    #[test]
    fn compact_json_uses_python_separators_and_surrogate_pairs() {
        let value = json!({"k": [1, "\u{1f600}"], "a": true});
        assert_eq!(
            dumped(&value, false),
            "{\"a\": true, \"k\": [1, \"\\ud83d\\ude00\"]}"
        );
    }

    #[test]
    fn floats_follow_python_repr() {
        for (value, expected) in [
            (1.0, "1.0"),
            (0.5, "0.5"),
            (60.0, "60.0"),
            (1e-5, "1e-05"),
            (1.5e16, "1.5e+16"),
            (1e22, "1e+22"),
            (123456789012345.0, "123456789012345.0"),
            (0.0001, "0.0001"),
        ] {
            assert_eq!(python_float(value), expected, "{value}");
        }
    }

    #[test]
    fn html_escape_quotes_like_python() {
        assert_eq!(escape_html("a&b<c>\"'"), "a&amp;b&lt;c&gt;&quot;&#x27;");
    }

    #[test]
    fn timestamps_omit_zero_microseconds() {
        let whole = chrono::NaiveDate::from_ymd_opt(2026, 1, 2)
            .and_then(|date| date.and_hms_opt(3, 4, 5))
            .expect("valid timestamp");
        assert_eq!(naive_iso(whole), "2026-01-02T03:04:05");
        let fractional = whole + chrono::Duration::microseconds(7);
        assert_eq!(naive_iso(fractional), "2026-01-02T03:04:05.000007");
        assert_eq!(aware_iso(whole.and_utc()), "2026-01-02T03:04:05+00:00");
    }

    #[test]
    fn duplicate_statement_ids_are_rejected() {
        let statement =
            json!({"statementID": "entity-1", "statementType": "entityStatement", "source": {}});
        let errors = bods_errors(&[statement.clone(), statement]);
        assert_eq!(errors, ["duplicate statementID entity-1"]);
    }
}
