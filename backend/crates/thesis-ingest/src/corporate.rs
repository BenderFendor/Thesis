//! Normalize captured corporate-record assertions before evidence-spine persistence.

use serde_json::{Map, Value};

const CORPORATE_PREDICATES: [&str; 9] = [
    "brand_of",
    "operated_by",
    "directly_owns",
    "owns_equity_in",
    "controls",
    "funds",
    "advertising_inventory_sold_by",
    "formerly_known_as",
    "successor_of",
];
const MAX_DECIMAL_EXPANSION: usize = 4096;

/// One validated corporate statement and the source-specific fields needed by the spine writer.
#[derive(Clone, Debug, PartialEq)]
pub struct CorporateEvidenceRecord {
    /// Entity kind used to resolve the subject.
    pub subject_kind: String,
    /// External identifier scheme for the subject.
    pub subject_id_scheme: String,
    /// External identifier value for the subject.
    pub subject_id: String,
    /// Canonical label supplied for the subject.
    pub subject_name: String,
    /// Entity kind used to resolve the object.
    pub object_kind: String,
    /// External identifier scheme for the object.
    pub object_id_scheme: String,
    /// External identifier value for the object.
    pub object_id: String,
    /// Canonical label supplied for the object.
    pub object_name: String,
    /// Supported evidence-spine predicate.
    pub predicate: String,
    /// Evidence document type.
    pub document_type: String,
    /// Evidence class used by the acceptance policy.
    pub source_class: String,
    /// Current or historical state of the assertion.
    pub lifecycle_state: String,
    /// Typed qualifiers preserved from the source record.
    pub qualifiers: Value,
    /// Original structured record, retained for the observation.
    pub structured_value: Value,
    /// Optional quoted text from the source record.
    pub quoted_text: Option<String>,
}

/// Normalize one record using the captured adapter's corporate-record contract.
///
/// Returns `None` when either endpoint name is absent or the predicate is unsupported.
pub fn normalize_corporate_record(record: &Value) -> Option<CorporateEvidenceRecord> {
    let subject_name = record_text(record, "subject_name");
    let object_name = record_text(record, "object_name");
    let predicate = record_text(record, "predicate");
    if subject_name.is_empty()
        || object_name.is_empty()
        || !CORPORATE_PREDICATES.contains(&predicate.as_str())
    {
        return None;
    }

    let subject_id = record_text(record, "subject_id");
    let object_id = record_text(record, "object_id");
    let lifecycle_state = defaulted_text(record, "lifecycle_state", "current");
    let qualifiers = corporate_qualifiers(record, &lifecycle_state);
    Some(CorporateEvidenceRecord {
        subject_kind: defaulted_text(record, "subject_kind", "publication_brand"),
        subject_id_scheme: defaulted_text(record, "subject_id_scheme", "corporate_record"),
        subject_id: if subject_id.is_empty() {
            subject_name.clone()
        } else {
            subject_id
        },
        subject_name,
        object_kind: defaulted_text(record, "object_kind", "legal_entity"),
        object_id_scheme: defaulted_text(record, "object_id_scheme", "corporate_record"),
        object_id: if object_id.is_empty() {
            object_name.clone()
        } else {
            object_id
        },
        object_name,
        predicate,
        document_type: defaulted_text(record, "document_type", "official_company_record"),
        source_class: defaulted_text(record, "source_class", "own_site"),
        lifecycle_state,
        qualifiers,
        structured_value: record.clone(),
        quoted_text: record
            .get("quoted_text")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn record_text(record: &Value, key: &str) -> String {
    let Some(value) = record.get(key) else {
        return String::new();
    };
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) | Value::Null => return String::new(),
        Value::Number(number) if number.as_f64() == Some(0.0) => return String::new(),
        Value::Number(number) => number.to_string(),
        Value::Array(_) | Value::Object(_) => return String::new(),
    };
    text.trim().to_owned()
}

fn defaulted_text(record: &Value, key: &str, default: &str) -> String {
    let value = record_text(record, key);
    if value.is_empty() {
        default.to_owned()
    } else {
        value
    }
}

fn corporate_qualifiers(record: &Value, lifecycle_state: &str) -> Value {
    let mut qualifiers = Map::new();
    qualifiers.insert(
        "lifecycle_state".to_owned(),
        Value::String(lifecycle_state.to_owned()),
    );
    for key in [
        "event_type",
        "signed_at",
        "approved_at",
        "regulatory_review_at",
        "closed_at",
        "terminated_at",
        "reporting_date",
        "share_class",
        "direct",
        "value_type",
        "currency",
        "valid_through",
    ] {
        qualifiers.insert(
            key.to_owned(),
            record.get(key).cloned().unwrap_or(Value::Null),
        );
    }
    for key in [
        "voting_interest_min",
        "voting_interest_max",
        "economic_interest_min",
        "economic_interest_max",
        "beneficial_interest_min",
        "beneficial_interest_max",
        "amount",
    ] {
        qualifiers.insert(
            key.to_owned(),
            record
                .get(key)
                .and_then(decimal_string)
                .map_or(Value::Null, Value::String),
        );
    }
    Value::Object(qualifiers)
}

fn decimal_string(value: &Value) -> Option<String> {
    let raw = match value {
        Value::Null => return None,
        Value::String(text) if text.is_empty() => return None,
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    };
    normalize_decimal_string(&raw)
}

/// Expand a finite decimal into a non-exponent string without losing precision.
pub fn normalize_decimal_string(raw: &str) -> Option<String> {
    expand_decimal(raw)
}

fn expand_decimal(raw: &str) -> Option<String> {
    let (mantissa, exponent) = split_decimal_exponent(raw)?;
    let (negative, point, digits) = decimal_mantissa(mantissa)?;
    let decimal_point = i64::try_from(point)
        .ok()?
        .checked_add(i64::from(exponent))?;
    let mut normalized = place_decimal(&digits, decimal_point)?;
    trim_fractional_zeroes(&mut normalized);
    if negative {
        normalized.insert(0, '-');
    }
    Some(normalized)
}

fn split_decimal_exponent(raw: &str) -> Option<(&str, i32)> {
    match raw.find(['e', 'E']) {
        Some(index) => Some((&raw[..index], raw[index + 1..].parse::<i32>().ok()?)),
        None => Some((raw, 0)),
    }
}

fn decimal_mantissa(mantissa: &str) -> Option<(bool, usize, String)> {
    let negative = mantissa.starts_with('-');
    let unsigned = mantissa.strip_prefix(['-', '+']).unwrap_or(mantissa);
    let point = unsigned.find('.').unwrap_or(unsigned.len());
    let mut digits = String::with_capacity(unsigned.len());
    for character in unsigned.chars() {
        if character == '.' {
            continue;
        }
        if !character.is_ascii_digit() {
            return None;
        }
        digits.push(character);
    }
    (!digits.is_empty()).then_some((negative, point, digits))
}

fn place_decimal(digits: &str, decimal_point: i64) -> Option<String> {
    let digit_count = i64::try_from(digits.len()).ok()?;
    let zeroes = if decimal_point <= 0 {
        usize::try_from(decimal_point.checked_neg()?).ok()?
    } else if decimal_point > digit_count {
        usize::try_from(decimal_point.checked_sub(digit_count)?).ok()?
    } else {
        0
    };
    if zeroes > MAX_DECIMAL_EXPANSION {
        return None;
    }
    if decimal_point <= 0 {
        Some(format!("0.{}{digits}", "0".repeat(zeroes)))
    } else if decimal_point >= digit_count {
        Some(format!("{digits}{}", "0".repeat(zeroes)))
    } else {
        let split = usize::try_from(decimal_point).ok()?;
        Some(format!("{}.{}", &digits[..split], &digits[split..]))
    }
}

fn trim_fractional_zeroes(normalized: &mut String) {
    if normalized.contains('.') {
        while normalized.ends_with('0') {
            normalized.pop();
        }
        if normalized.ends_with('.') {
            normalized.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{normalize_corporate_record, normalize_decimal_string};

    #[test]
    fn corporate_record_uses_contract_defaults_and_name_identity_fallbacks() {
        let normalized = normalize_corporate_record(&json!({
            "subject_name": "  Example News  ",
            "object_name": " Example Holdings ",
            "predicate": "operated_by"
        }))
        .expect("valid corporate statement");

        assert_eq!(normalized.subject_name, "Example News");
        assert_eq!(normalized.subject_kind, "publication_brand");
        assert_eq!(normalized.subject_id_scheme, "corporate_record");
        assert_eq!(normalized.subject_id, "Example News");
        assert_eq!(normalized.object_kind, "legal_entity");
        assert_eq!(normalized.object_id, "Example Holdings");
        assert_eq!(normalized.document_type, "official_company_record");
        assert_eq!(normalized.source_class, "own_site");
        assert_eq!(normalized.lifecycle_state, "current");
        assert_eq!(normalized.qualifiers["lifecycle_state"], "current");
    }

    #[test]
    fn corporate_record_preserves_identifiers_source_fields_and_quote() {
        let normalized = normalize_corporate_record(&json!({
            "subject_name": "Example Brand",
            "subject_kind": "publication_brand",
            "subject_id_scheme": "domain",
            "subject_id": "example.test",
            "object_name": "Parent LLC",
            "object_kind": "public_company",
            "object_id_scheme": "cik",
            "object_id": "0001234",
            "predicate": "directly_owns",
            "document_type": "transaction_record",
            "source_class": "transaction_filing",
            "lifecycle_state": "historical",
            "quoted_text": "Parent owns Example Brand.",
            "amount": "1.2300",
            "direct": true,
            "event_type": "acquisition"
        }))
        .expect("valid corporate statement");

        assert_eq!(normalized.subject_id, "example.test");
        assert_eq!(normalized.object_kind, "public_company");
        assert_eq!(normalized.object_id_scheme, "cik");
        assert_eq!(normalized.object_id, "0001234");
        assert_eq!(normalized.document_type, "transaction_record");
        assert_eq!(normalized.source_class, "transaction_filing");
        assert_eq!(normalized.lifecycle_state, "historical");
        assert_eq!(
            normalized.quoted_text.as_deref(),
            Some("Parent owns Example Brand.")
        );
        assert_eq!(normalized.qualifiers["amount"], "1.23");
        assert_eq!(normalized.qualifiers["direct"], true);
        assert_eq!(normalized.qualifiers["event_type"], "acquisition");
    }

    #[test]
    fn corporate_record_rejects_missing_endpoints_and_unknown_predicates() {
        assert!(normalize_corporate_record(&json!({
            "subject_name": "Example",
            "object_name": "Parent",
            "predicate": "invented_predicate"
        }))
        .is_none());
        assert!(normalize_corporate_record(&json!({
            "subject_name": "Example",
            "predicate": "brand_of"
        }))
        .is_none());
        assert!(normalize_corporate_record(&json!({
            "subject_name": "  ",
            "object_name": "Parent",
            "predicate": "brand_of"
        }))
        .is_none());
    }

    #[test]
    fn decimal_expansion_is_exact_and_non_exponent() {
        assert_eq!(normalize_decimal_string("1.23e2").as_deref(), Some("123"));
        assert_eq!(normalize_decimal_string("1.2300").as_deref(), Some("1.23"));
        assert_eq!(
            normalize_decimal_string("-4.2e-3").as_deref(),
            Some("-0.0042")
        );
        assert_eq!(normalize_decimal_string("0.000").as_deref(), Some("0"));
        assert!(normalize_decimal_string("not a number").is_none());
    }
}
