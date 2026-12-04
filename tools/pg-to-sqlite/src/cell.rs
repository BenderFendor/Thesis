//! One PostgreSQL value, read through `to_jsonb`, as the value SQLite stores.
//!
//! Timestamps are re-encoded exactly as `sqlx-sqlite` 0.8.6 encodes chrono values,
//! so rows the app writes later compare equal to copied rows.

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub enum Cell {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

/// Convert one `to_jsonb` field, given the column's `information_schema` data type.
pub fn convert(data_type: &str, value: &Value) -> Result<Cell, String> {
    if value.is_null() {
        return Ok(Cell::Null);
    }
    match data_type {
        "integer" | "bigint" | "smallint" => value
            .as_i64()
            .map(Cell::Int)
            .ok_or_else(|| mismatch(data_type, value)),
        "double precision" | "real" | "numeric" => value
            .as_f64()
            .map(Cell::Real)
            .ok_or_else(|| mismatch(data_type, value)),
        "boolean" => value
            .as_bool()
            .map(|flag| Cell::Int(i64::from(flag)))
            .ok_or_else(|| mismatch(data_type, value)),
        "json" | "jsonb" | "ARRAY" => Ok(Cell::Text(value.to_string())),
        "bytea" => text(data_type, value)
            .and_then(|hex| decode_bytea(&hex))
            .map(Cell::Blob),
        "timestamp with time zone" => text(data_type, value)
            .and_then(|raw| zoned(&raw))
            .map(Cell::Text),
        "timestamp without time zone" => text(data_type, value)
            .and_then(|raw| naive(&raw))
            .map(Cell::Text),
        _ => text(data_type, value).map(Cell::Text),
    }
}

fn text(data_type: &str, value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| mismatch(data_type, value))
}

fn mismatch(data_type: &str, value: &Value) -> String {
    format!("unexpected JSON {value} for PostgreSQL {data_type}")
}

/// `to_jsonb` renders bytea as `\x` followed by lowercase hex.
fn decode_bytea(hex: &str) -> Result<Vec<u8>, String> {
    let digits = hex
        .strip_prefix("\\x")
        .ok_or_else(|| format!("bytea without \\x prefix: {hex:.20}"))?;
    if digits.len() % 2 != 0 {
        return Err("bytea hex has an odd length".to_owned());
    }
    (0..digits.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&digits[index..index + 2], 16).map_err(|error| error.to_string())
        })
        .collect()
}

/// `timestamptz` as RFC 3339 UTC with `+00:00`, as `sqlx-sqlite` encodes `DateTime<Utc>`.
fn zoned(raw: &str) -> Result<String, String> {
    let parsed = DateTime::parse_from_rfc3339(raw).map_err(|error| format!("{raw}: {error}"))?;
    Ok(parsed
        .with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::AutoSi, false))
}

/// `timestamp` as `YYYY-MM-DD HH:MM:SS[.f]`, as `sqlx-sqlite` encodes `NaiveDateTime`.
fn naive(raw: &str) -> Result<String, String> {
    let parsed = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f")
        .map_err(|error| format!("{raw}: {error}"))?;
    Ok(parsed.format("%F %T%.f").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn timestamps_match_sqlx_sqlite_encoding() {
        let zoned_value = "2026-12-04T15:04:05.25+00:00"
            .parse::<DateTime<Utc>>()
            .unwrap();
        assert_eq!(
            convert(
                "timestamp with time zone",
                &json!("2026-12-04T10:04:05.25-05:00")
            ),
            Ok(Cell::Text(
                zoned_value.to_rfc3339_opts(SecondsFormat::AutoSi, false)
            ))
        );
        assert_eq!(
            convert("timestamp without time zone", &json!("2026-12-04T10:04:05")),
            Ok(Cell::Text("2026-12-04 10:04:05".to_owned()))
        );
        assert_eq!(
            convert(
                "timestamp without time zone",
                &json!("2026-12-04T10:04:05.123456")
            ),
            Ok(Cell::Text("2026-12-04 10:04:05.123456".to_owned()))
        );
    }

    #[test]
    fn scalars_json_arrays_and_bytes_convert() {
        assert_eq!(convert("boolean", &json!(true)), Ok(Cell::Int(1)));
        assert_eq!(convert("bigint", &json!(42)), Ok(Cell::Int(42)));
        assert_eq!(
            convert("double precision", &json!(0.5)),
            Ok(Cell::Real(0.5))
        );
        assert_eq!(
            convert("jsonb", &json!({"a": [1]})),
            Ok(Cell::Text("{\"a\":[1]}".to_owned()))
        );
        assert_eq!(
            convert("ARRAY", &json!(["US", "FR"])),
            Ok(Cell::Text("[\"US\",\"FR\"]".to_owned()))
        );
        assert_eq!(
            convert("bytea", &json!("\\x00ff10")),
            Ok(Cell::Blob(vec![0, 255, 16]))
        );
        assert_eq!(convert("text", &Value::Null), Ok(Cell::Null));
    }

    #[test]
    fn type_mismatches_are_errors() {
        assert!(convert("integer", &json!("seven")).is_err());
        assert!(convert("bytea", &json!("00ff")).is_err());
        assert!(convert("bytea", &json!("\\x0")).is_err());
    }
}
