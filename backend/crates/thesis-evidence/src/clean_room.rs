//! Best-effort scanner for outlet-specific benchmark facts in evidence pipelines.
//!
//! This is a heuristic guard, not proof of a clean implementation. Keep it paired
//! with input mutation tests that verify pipeline outputs change with evidence.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

const ALIASES: &[&str] = &[
    "Washington Post",
    "WaPo",
    "WAPO",
    "New York Times",
    "NYT",
    "NY Times",
    "Wall Street Journal",
    "WSJ",
    "Reuters",
    "Fox News",
    "FNC",
    "Financial Times",
    "FT",
    "The Guardian",
    "Guardian",
    "BBC",
    "British Broadcasting Corporation",
    "Associated Press",
    "AP",
    "NPR",
    "National Public Radio",
    "POLITICO",
    "Politico",
    "The Economist",
    "Economist",
    "Philadelphia Inquirer",
    "Philly Inquirer",
    "Tampa Bay Times",
    "USA TODAY",
    "USA Today",
    "USAT",
    "NBC News",
    "NBC",
    "MSNBC",
    "ABC News",
    "ABC News Group",
    "CNN",
    "Cable News Network",
    "Sinclair",
    "Sinclair Broadcast Group",
    "Sinclair Inc",
    "Bezos",
    "Jeff Bezos",
    "Murdoch",
    "Rupert Murdoch",
    "Nash Holdings",
    "Woodbridge",
    "Versant",
];
const PIPELINE_MARKERS: &[&str] = &["adapter", "parser", "resolver", "extractor", "materialize"];
const EXCLUDED: &[&str] = &[
    "proof_suite",
    "tests",
    "fixtures",
    "docs",
    "alembic",
    ".git",
    "node_modules",
    "target",
];
const SUPPRESSION: &str = "clean-room-allow";
const ALLOWED_SUFFIXES: &[&str] = &[
    "app/models/evidence.py",
    "app/models/evidence_api.py",
    "app/models/atlas.py",
    "app/services/evidence_spine.py",
    "app/services/evidence_policy.py",
    "app/services/evidence_export.py",
    "app/services/ownership_math.py",
    "app/services/claim_comparison.py",
    "app/services/atlas_entity.py",
    "app/services/atlas_evidence_projection.py",
    "app/services/atlas_export.py",
    "app/services/atlas_graph.py",
    "app/services/atlas_graph_helpers.py",
    "app/services/atlas_graph_projection.py",
    "app/proof_suite/runner.py",
    "app/api/routes/wiki_evidence.py",
    "app/api/routes/wiki_atlas.py",
    "app/scripts/migrate_legacy_ownership_to_evidence.py",
    "crates/thesis-evidence/src/",
    "crates/thesis-ingest/src/",
    "crates/thesis-db/src/spine.rs",
    "crates/thesis-api/src/verification.rs",
    "crates/thesis-server/src/review_evidence.rs",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub path: PathBuf,
    pub line_number: usize,
    pub line: String,
    pub reason: &'static str,
    pub matched_term: &'static str,
}

fn normalize(text: &str) -> (Vec<char>, Vec<usize>) {
    let mut chars = Vec::new();
    let mut lines = Vec::new();
    let mut line = 1;
    let mut pending_space = false;
    for ch in text.chars() {
        if ch == '\n' {
            line += 1;
            pending_space = true;
        } else if ch.is_alphanumeric() {
            if pending_space && !chars.is_empty() {
                chars.push(' ');
                lines.push(line);
            }
            pending_space = false;
            chars.extend(ch.to_lowercase());
            lines.extend(std::iter::repeat_n(line, ch.to_lowercase().count()));
        } else {
            pending_space = true;
        }
    }
    (chars, lines)
}

fn normalized_term(term: &str) -> Vec<char> {
    normalize(term).0
}

fn word_char(ch: Option<&char>) -> bool {
    ch.is_some_and(|value| value.is_alphanumeric())
}

fn classify(window: &str) -> &'static str {
    let lower = window.to_lowercase();
    if ["if ", "elif ", "case ", "match "]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        "outlet-specific conditional"
    } else if [
        "owner:",
        "owner =",
        "owned_by:",
        "owned_by =",
        "parent:",
        "parent =",
        "expected_path:",
        "expected_path =",
        "hardcoded:",
        "hardcoded =",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        "outlet-specific fact table"
    } else if lower.contains("candidate_same_entity") || lower.contains("same_legal_record") {
        "test-specific identity decision"
    } else {
        "outlet-specific literal"
    }
}

fn suffix(path: &Path) -> String {
    path.components()
        .filter_map(|part| match part {
            Component::Normal(value) => Some(value.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn in_scope(path: &Path) -> bool {
    if path
        .file_name()
        .is_some_and(|name| matches!(name.to_str(), Some("clean_room.rs" | "corpus.rs")))
        || path.components().any(|part| {
            let value = part.as_os_str().to_string_lossy().to_lowercase();
            EXCLUDED.contains(&value.as_str())
        })
    {
        return false;
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if !["py", "ts", "tsx", "js", "mjs", "rs"].contains(&extension) {
        return false;
    }
    let normalized = suffix(path);
    path.components().any(|part| {
        let value = part.as_os_str().to_string_lossy().to_lowercase();
        PIPELINE_MARKERS.iter().any(|marker| value.contains(marker))
    }) || ALLOWED_SUFFIXES.iter().any(|ending| {
        if ending.ends_with('/') {
            normalized.contains(ending)
        } else {
            normalized.ends_with(ending)
        }
    })
}

pub fn scan_file(path: &Path) -> Vec<Violation> {
    if !in_scope(path) {
        return Vec::new();
    }
    match fs::read_to_string(path) {
        Ok(text) => scan_source(path, &text),
        Err(_) => Vec::new(),
    }
}

struct NormalizedSource<'a> {
    path: &'a Path,
    chars: &'a [char],
    lines_by_char: &'a [usize],
    lines: &'a [&'a str],
}

fn scan_source(path: &Path, text: &str) -> Vec<Violation> {
    let (normalized, line_map) = normalize(text);
    let lines = text.lines().collect::<Vec<_>>();
    let source = NormalizedSource {
        path,
        chars: &normalized,
        lines_by_char: &line_map,
        lines: &lines,
    };
    let mut spans = BTreeSet::new();
    let mut violations = ALIASES
        .iter()
        .flat_map(|alias| scan_alias(alias, &source, &mut spans))
        .collect::<Vec<_>>();
    violations.sort_by_key(|item| item.line_number);
    violations
}

fn scan_alias(
    alias: &'static str,
    source: &NormalizedSource<'_>,
    spans: &mut BTreeSet<(usize, usize)>,
) -> Vec<Violation> {
    let term = normalized_term(alias);
    if term.is_empty() || term.len() > source.chars.len() {
        return Vec::new();
    }
    (0..=source.chars.len() - term.len())
        .filter_map(|start| matching_violation(alias, &term, start, source, spans))
        .collect()
}

fn matching_violation(
    alias: &'static str,
    term: &[char],
    start: usize,
    source: &NormalizedSource<'_>,
    spans: &mut BTreeSet<(usize, usize)>,
) -> Option<Violation> {
    let end = start + term.len();
    if source.chars[start..end] != term[..]
        || word_char(
            start
                .checked_sub(1)
                .and_then(|index| source.chars.get(index)),
        )
        || word_char(source.chars.get(end))
    {
        return None;
    }
    let first_line = source.lines_by_char[start];
    let last_line = source.lines_by_char[end - 1];
    if !spans.insert((first_line, last_line)) {
        return None;
    }
    let source_line = source.lines.get(first_line - 1).copied().unwrap_or("");
    if source_line.contains(SUPPRESSION) {
        return None;
    }
    let window_start = first_line.saturating_sub(4);
    let window_end = (last_line + 2).min(source.lines.len());
    let window = source.lines[window_start..window_end].join("\n");
    Some(Violation {
        path: source.path.to_path_buf(),
        line_number: first_line,
        line: source_line.trim().to_owned(),
        reason: classify(&window),
        matched_term: alias,
    })
}

pub fn scan_paths(paths: &[PathBuf]) -> Vec<Violation> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_file() {
            files.push(path.clone());
        } else if path.is_dir() {
            collect_files(path, &mut files);
        }
    }
    files.sort();
    let mut violations = files
        .iter()
        .flat_map(|path| scan_file(path))
        .collect::<Vec<_>>();
    violations.sort_by(|a, b| a.path.cmp(&b.path).then(a.line_number.cmp(&b.line_number)));
    violations
}

fn collect_files(root: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !path.components().any(|part| {
                let value = part.as_os_str().to_string_lossy().to_lowercase();
                EXCLUDED.contains(&value.as_str())
            }) {
                collect_files(&path, files);
            }
        } else if path.is_file() {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_multiline_name_and_respects_word_boundaries() {
        let root = std::env::temp_dir().join(format!("clean-room-{}", std::process::id()));
        let file = root.join("services/ownership_resolver.rs");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &file,
            "let owner = \"Washington\nPost\";\nlet x = \"append draft\";",
        )
        .unwrap();
        let found = scan_file(&file);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line_number, 1);
        assert_eq!(found[0].matched_term, "Washington Post");
        assert_eq!(found[0].reason, "outlet-specific fact table");
        let identity = scan_source(&file, "same_legal_record = \"CNN\"");
        assert_eq!(identity[0].reason, "test-specific identity decision");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scans_allowlisted_pipeline_paths_and_classifies_outlet_decisions() {
        let root =
            std::env::temp_dir().join(format!("clean-room-allowlist-{}", std::process::id()));
        let pipeline = root.join("app/models/evidence.py");
        let generic = root.join("adapters/ownership_parser.py");
        fs::create_dir_all(pipeline.parent().unwrap()).unwrap();
        fs::create_dir_all(generic.parent().unwrap()).unwrap();
        fs::write(&pipeline, "if outlet == \"WaPo\":\n    owner = \"Bezos\"\n").unwrap();
        fs::write(
            &generic,
            "if registry_id:\n    candidates.append(registry_id)\n",
        )
        .unwrap();
        let matches = scan_file(&pipeline);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].reason, "outlet-specific conditional");
        assert_eq!(matches[1].reason, "outlet-specific conditional");
        assert!(scan_file(&generic).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn honors_explicit_suppression_and_excluded_paths() {
        let root =
            std::env::temp_dir().join(format!("clean-room-exclusion-{}", std::process::id()));
        let allowed = root.join("services/ownership_resolver.rs");
        let excluded = root.join("tests/ownership_resolver.rs");
        fs::create_dir_all(allowed.parent().unwrap()).unwrap();
        fs::create_dir_all(excluded.parent().unwrap()).unwrap();
        fs::write(&allowed, "// CNN clean-room-allow\n").unwrap();
        fs::write(&excluded, "let outlet = \"CNN\";").unwrap();
        assert!(scan_file(&allowed).is_empty());
        assert!(scan_file(&excluded).is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
