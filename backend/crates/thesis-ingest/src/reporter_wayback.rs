//! Wayback CDX snapshot parsing and legacy reporter claims.

use std::collections::HashSet;

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

/// A validated CDX snapshot row for an author page.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Snapshot {
    /// The fourteen-digit UTC archive timestamp.
    pub timestamp: String,
    /// The archived original HTTP(S) URL reported by CDX.
    pub original_url: String,
    /// The captured HTTP response status code.
    pub status_code: String,
    /// The CDX content digest.
    pub digest: String,
}

/// A legacy reporter claim citing the archived existence of an author page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Claim {
    /// Legacy reporter claim category.
    pub claim_type: &'static str,
    /// Human-readable page-existence description.
    pub claim_value: String,
    /// Claim source label.
    pub source_type: &'static str,
    /// Stable Wayback snapshot citation.
    pub source_url: String,
    /// Captured legacy confidence; not an identity acceptance decision.
    pub confidence: f64,
}

/// Parse a CDX JSON header and rows into valid, first-seen snapshots.
///
/// Rows are accepted only when the required CDX columns are strings, status is
/// 200, the timestamp is a real calendar timestamp, and the original URL is a
/// credential-free HTTP(S) URL.
pub fn parse_snapshots(payload: &Value) -> Vec<Snapshot> {
    let Some(rows) = payload.as_array() else {
        return Vec::new();
    };
    let Some(header) = rows.first().and_then(Value::as_array) else {
        return Vec::new();
    };
    let Some(columns) = column_indices(header) else {
        return Vec::new();
    };

    let mut seen = HashSet::new();
    let mut snapshots = Vec::new();
    for row in rows.iter().skip(1).filter_map(Value::as_array) {
        let Some(timestamp) = row.get(columns[0]).and_then(Value::as_str) else {
            continue;
        };
        let Some(original_url) = row.get(columns[1]).and_then(Value::as_str) else {
            continue;
        };
        let Some(status_code) = row.get(columns[2]).and_then(Value::as_str) else {
            continue;
        };
        let Some(digest) = row.get(columns[3]).and_then(Value::as_str) else {
            continue;
        };
        if status_code != "200"
            || !is_valid_timestamp(timestamp)
            || safe_http_url(original_url).is_none()
            || !seen.insert(timestamp.to_owned())
        {
            continue;
        }
        snapshots.push(Snapshot {
            timestamp: timestamp.to_owned(),
            original_url: original_url.to_owned(),
            status_code: status_code.to_owned(),
            digest: digest.to_owned(),
        });
    }
    snapshots
}

/// Convert snapshots to legacy claims that establish page existence only.
///
/// This deliberately makes no claim about authorship, employment, or current
/// status. Invalid targets and invalid timestamps produce no citation.
pub fn claims_from_snapshots(snapshots: &[Snapshot], target_url: &str) -> Vec<Claim> {
    let Some(target_url) = safe_http_url(target_url) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    snapshots
        .iter()
        .filter_map(|snapshot| {
            if snapshot.status_code != "200"
                || !is_valid_timestamp(&snapshot.timestamp)
                || !seen.insert(snapshot.timestamp.as_str())
            {
                return None;
            }
            let year = &snapshot.timestamp[..4];
            Some(Claim {
                claim_type: "wayback_snapshot",
                claim_value: format!("Author page archived at {target_url} ({year})"),
                source_type: "wayback",
                source_url: snapshot_url(target_url.as_str(), &snapshot.timestamp)?,
                confidence: 0.9,
            })
        })
        .collect()
}

/// Return the stable Wayback citation for a valid HTTP(S) target and timestamp.
pub fn snapshot_url(target_url: &str, timestamp: &str) -> Option<String> {
    let target_url = safe_http_url(target_url)?;
    if !is_valid_timestamp(timestamp) {
        return None;
    }
    Some(format!(
        "https://web.archive.org/web/{timestamp}/{target_url}"
    ))
}

fn column_indices(header: &[Value]) -> Option<[usize; 4]> {
    let mut columns = [None; 4];
    for (index, value) in header.iter().enumerate() {
        let name = value.as_str()?;
        let column = match name {
            "timestamp" => 0,
            "original" => 1,
            "statuscode" => 2,
            "digest" => 3,
            _ => continue,
        };
        if columns[column].replace(index).is_some() {
            return None;
        }
    }
    Some([columns[0]?, columns[1]?, columns[2]?, columns[3]?])
}

fn is_valid_timestamp(timestamp: &str) -> bool {
    timestamp.len() == 14
        && timestamp.as_bytes().iter().all(u8::is_ascii_digit)
        && timestamp[..4].parse::<u16>().is_ok_and(|year| year > 0)
        && timestamp[12..]
            .parse::<u8>()
            .is_ok_and(|second| second < 60)
        && NaiveDateTime::parse_from_str(timestamp, "%Y%m%d%H%M%S").is_ok()
}

fn safe_http_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    let authority = value.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if !url.username().is_empty() || url.password().is_some() || authority.contains('@') {
        return None;
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{claims_from_snapshots, parse_snapshots, snapshot_url, Snapshot};

    #[test]
    fn parses_only_valid_cdx_rows_and_keeps_first_timestamp() {
        let payload = json!([
            ["timestamp", "original", "statuscode", "digest"],
            [
                "20240229010203",
                "https://news.example/author?x=a%2Fb%26c",
                "200",
                "first"
            ],
            [
                "20240229010203",
                "https://news.example/other",
                "200",
                "duplicate"
            ],
            [
                "20230229010203",
                "https://news.example/author",
                "200",
                "bad-date"
            ],
            [
                "20240229010260",
                "https://news.example/author",
                "200",
                "bad-time"
            ],
            [
                "20240229010203",
                "https://news.example/author",
                "404",
                "bad-status"
            ],
            [
                "20240229010203",
                "https://user:pass@news.example/author",
                "200",
                "credentials"
            ],
            [
                "20240229010203",
                "ftp://news.example/author",
                "200",
                "bad-scheme"
            ],
            [
                "20240229010203",
                "http://@news.example/author",
                "200",
                "empty-userinfo"
            ],
            [
                "2024022901020",
                "https://news.example/author",
                "200",
                "short-time"
            ],
            [
                "2024022901020x",
                "https://news.example/author",
                "200",
                "nondigit-time"
            ],
            ["20240229010203", "https://news.example/author", "200"],
            "not a row",
            [
                "20240229010203",
                "https://news.example/author",
                200,
                "numeric-status"
            ],
        ]);

        let snapshots = parse_snapshots(&payload);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].timestamp, "20240229010203");
        assert_eq!(snapshots[0].digest, "first");
        assert_eq!(snapshots[0].status_code, "200");
    }

    #[test]
    fn malformed_headers_are_rejected_and_named_columns_may_be_reordered() {
        assert!(parse_snapshots(&json!([["timestamp", "original", "statuscode"]])).is_empty());
        assert!(parse_snapshots(&json!([
            ["timestamp", "original", "statuscode", "digest"],
            ["too short"]
        ]))
        .is_empty());
        assert!(parse_snapshots(&json!([[
            "timestamp",
            "timestamp",
            "statuscode",
            "digest",
            "original"
        ]]))
        .is_empty());
        assert!(parse_snapshots(&json!([["timestamp", "original", 3, "digest"]])).is_empty());

        let reordered = json!([
            ["digest", "original", "statuscode", "timestamp"],
            [
                "sha",
                "https://news.example/author",
                "200",
                "20250102030405"
            ]
        ]);
        assert_eq!(parse_snapshots(&reordered)[0].digest, "sha");
    }

    #[test]
    fn claims_are_page_existence_citations_and_keep_query_escaping() {
        let snapshot = Snapshot {
            timestamp: "20240102030405".to_owned(),
            original_url: "https://news.example/author".to_owned(),
            status_code: "200".to_owned(),
            digest: "digest".to_owned(),
        };
        let target = "https://news.example/author?next=a%2Fb%26c";
        let claims = claims_from_snapshots(&[snapshot.clone(), snapshot], target);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].claim_type, "wayback_snapshot");
        assert_eq!(
            claims[0].claim_value,
            format!("Author page archived at {target} (2024)")
        );
        assert_eq!(claims[0].source_type, "wayback");
        assert_eq!(
            claims[0].source_url,
            "https://web.archive.org/web/20240102030405/https://news.example/author?next=a%2Fb%26c"
        );
        assert_eq!(claims[0].confidence, 0.9);
        assert!(!claims[0].claim_value.to_lowercase().contains("employ"));
        assert!(!claims[0].claim_value.to_lowercase().contains("authored"));
    }

    #[test]
    fn snapshot_url_rejects_credentials_and_invalid_timestamps() {
        assert!(snapshot_url("https://user:pass@news.example/author", "20240102030405").is_none());
        assert!(snapshot_url("https://news.example/author", "20230229030405").is_none());
        assert!(snapshot_url("file:///etc/passwd", "20240102030405").is_none());
    }
}
